//! Intel guest execution for the Mac VST2 worker. Guest pointers only address
//! Unicorn memory and never address memory in the Rust worker.

use std::{
    cell::{Cell, OnceCell},
    ffi::{CStr, c_char, c_int, c_void},
    path::Path,
    ptr::NonNull,
    rc::Rc,
    time::{Duration, Instant},
};

use libloading::Library;

use super::{macho::Architecture, math::MathCall};

pub(super) const PAGE_SIZE: usize = 4096;
pub(super) const READ: u32 = 1;
pub(super) const WRITE: u32 = 2;
pub(super) const EXEC: u32 = 4;

const STACK_SIZE: usize = 1024 * 1024;
const MAX_ARGUMENTS: usize = 16;
const MAX_CALLBACK_DEPTH: usize = 8;
const CALLBACK_STACK_GAP: u64 = 256;
const HOOK_CODE: c_int = 1 << 2;
// Unmapped and protection violations for read, write, and instruction fetch.
const HOOK_MEM_INVALID: c_int = 0b11_1111 << 4;
const I386_F32_RETURN: u64 = 16;
const I386_F32_RESUME: u64 = 32;
const I386_F64_RESUME: u64 = 48;

#[derive(Clone, Copy)]
struct Budget {
    instructions: usize,
    calls: usize,
    startup_math: Option<usize>,
    timeout: Duration,
}

struct CallState {
    instructions: usize,
    deadline: Instant,
}

const CONTROL: Budget = Budget {
    instructions: 5_000_000,
    calls: 4096,
    startup_math: None,
    timeout: Duration::from_secs(2),
};
const AUDIO: Budget = Budget {
    instructions: 0,
    ..CONTROL
};
// Some plug-ins build large lookup tables before starting the audio stream.
const STARTUP: Budget = Budget {
    instructions: 75_000_000,
    calls: 131_072,
    startup_math: Some(1_000_000),
    timeout: Duration::from_secs(20),
};

// Register IDs and modes from Unicorn 2.1.4's unicorn.h and x86.h.
const ARCH_X86: c_int = 4;
const MODE_32: c_int = 4;
const MODE_64: c_int = 8;
const EAX: c_int = 19;
const EFLAGS: c_int = 25;
const EIP: c_int = 26;
const ESP: c_int = 30;
const FPSW: c_int = 31;
const RAX: c_int = 35;
const RIP: c_int = 41;
const RSP: c_int = 44;
const XMM0: c_int = 122;
const XMM1: c_int = 123;
const FPCW: c_int = 246;
const FPTAG: c_int = 247;
const MXCSR: c_int = 249;
const SYSV_ARGUMENT_REGISTERS: [c_int; 6] = [39, 43, 40, 38, 106, 107];

type Engine = *mut c_void;
type Open = unsafe extern "C" fn(c_int, c_int, *mut Engine) -> c_int;
type Close = unsafe extern "C" fn(Engine) -> c_int;
type Version = unsafe extern "C" fn(*mut u32, *mut u32) -> u32;
type StrError = unsafe extern "C" fn(c_int) -> *const c_char;
type MemMap = unsafe extern "C" fn(Engine, u64, u64, u32) -> c_int;
type MemWrite = unsafe extern "C" fn(Engine, u64, *const c_void, u64) -> c_int;
type MemRead = unsafe extern "C" fn(Engine, u64, *mut c_void, u64) -> c_int;
type RegWrite = unsafe extern "C" fn(Engine, c_int, *const c_void, *mut usize) -> c_int;
type RegRead = unsafe extern "C" fn(Engine, c_int, *mut c_void, *mut usize) -> c_int;
type EmuStart = unsafe extern "C" fn(Engine, u64, u64, u64, usize) -> c_int;
type EmuStop = unsafe extern "C" fn(Engine) -> c_int;
type ContextAlloc = unsafe extern "C" fn(Engine, *mut *mut c_void) -> c_int;
type ContextSave = unsafe extern "C" fn(Engine, *mut c_void) -> c_int;
type ContextRestore = unsafe extern "C" fn(Engine, *mut c_void) -> c_int;
type ContextFree = unsafe extern "C" fn(*mut c_void) -> c_int;
type HookAdd = unsafe extern "C" fn(
    Engine,
    *mut usize,
    c_int,
    *mut c_void,
    *mut c_void,
    u64,
    u64,
    ...
) -> c_int;

struct Api {
    close: Close,
    strerror: StrError,
    mem_map: MemMap,
    mem_write: MemWrite,
    mem_read: MemRead,
    reg_write: RegWrite,
    reg_read: RegRead,
    emu_start: EmuStart,
    emu_stop: EmuStop,
    context_alloc: ContextAlloc,
    context_save: ContextSave,
    context_restore: ContextRestore,
    context_free: ContextFree,
    hook_add: HookAdd,
    _library: Library,
}

pub(super) struct Guest {
    api: Api,
    engine: NonNull<c_void>,
    arch: Architecture,
    stack_start: u64,
    stack_top: u64,
    return_gate: u64,
    hooks: Rc<Hooks>,
    gate_range: Option<(u64, u64)>,
    dispatching_gate: bool,
}

pub(super) struct GateCall {
    pub(super) address: u64,
    pub(super) args: [u64; 6],
    /// Address of the first stack argument (i386) or the first spilled
    /// argument after the register arguments (x86-64).
    pub(super) caller_stack: u64,
    arch: Architecture,
    xmm: [u64; 2],
}

impl GateCall {
    /// Read an argument to a function taking only f32 values.
    pub(super) fn float32(&self, argument: usize) -> Result<f32, String> {
        let words = match self.arch {
            Architecture::X86_64 => &self.xmm[..],
            Architecture::I386 => &self.args[..],
        };
        words
            .get(argument)
            .map(|bits| f32::from_bits(*bits as u32))
            .ok_or_else(|| "Missing f32 gate argument".into())
    }

    /// Read an argument to a function taking only f64 values.
    pub(super) fn float64(&self, argument: usize) -> Result<f64, String> {
        let bits = match self.arch {
            Architecture::X86_64 => self.xmm.get(argument).copied(),
            Architecture::I386 => self
                .args
                .chunks_exact(2)
                .nth(argument)
                .map(|pair| pair[0] | (pair[1] << 32)),
        };
        bits.map(f64::from_bits)
            .ok_or_else(|| "Missing f64 gate argument".into())
    }
}

pub(super) enum GateValue {
    Integer(u64),
    F32(f32),
    F64(f64),
    CallBatch(Vec<GuestCallback>),
    CallThenResumeGate(GuestCallback),
}

pub(super) struct GuestCallback {
    pub(super) address: u64,
    pub(super) argument: Option<u64>,
}

struct SavedContext {
    data: NonNull<c_void>,
    free: ContextFree,
}

impl Drop for SavedContext {
    fn drop(&mut self) {
        unsafe { (self.free)(self.data.as_ptr()) };
    }
}

struct Hooks {
    gate: Cell<u64>,
    fault: Cell<Option<u64>>,
    stop: EmuStop,
    inline_math: OnceCell<InlineMath>,
    remaining_callbacks: Cell<usize>,
    startup_math: Cell<Option<usize>>,
    math_failure: Cell<Option<MathFailure>>,
}

impl Hooks {
    fn reserve_callback(&self) -> bool {
        let Some(remaining) = self.remaining_callbacks.get().checked_sub(1) else {
            return false;
        };
        self.remaining_callbacks.set(remaining);
        true
    }

    fn reserve_math(&self) -> bool {
        match self.startup_math.get() {
            None => self.reserve_callback(),
            Some(0) => false,
            Some(remaining) => {
                self.startup_math.set(Some(remaining - 1));
                true
            }
        }
    }
}

#[derive(Clone, Copy)]
enum MathFailure {
    Budget,
    Access(c_int, u64),
}

struct InlineMath {
    arch: Architecture,
    gates: Box<[(u64, MathCall)]>,
    result_address: u64,
    mem_read: MemRead,
    mem_write: MemWrite,
    reg_read: RegRead,
    reg_write: RegWrite,
}

impl InlineMath {
    fn at(&self, address: u64) -> Option<MathCall> {
        let index = self
            .gates
            .binary_search_by_key(&address, |(addr, _)| *addr)
            .ok()?;
        Some(self.gates[index].1)
    }

    fn invoke(&self, engine: Engine, math: MathCall) -> Result<(), c_int> {
        let (arity, bytes) = math.signature();
        let mut args = [0; 2];
        let status = match self.arch {
            Architecture::X86_64 => {
                for (arg, reg) in args[..arity].iter_mut().zip([XMM0, XMM1]) {
                    *arg = self.read_register::<[u64; 2]>(engine, reg)?[0];
                }
                let output = [math.evaluate(args).xmm_bits(), 0];
                let mut size = size_of_val(&output);
                unsafe { (self.reg_write)(engine, XMM0, output.as_ptr().cast(), &mut size) }
            }
            Architecture::I386 => {
                let stack = u64::from(self.read_register::<u32>(engine, ESP)?) + 4;
                let mut input = [0; 16];
                let size = bytes * arity;
                let status = unsafe {
                    (self.mem_read)(engine, stack, input.as_mut_ptr().cast(), size as u64)
                };
                if status != 0 {
                    return Err(status);
                }
                for (arg, src) in args.iter_mut().zip(input[..size].chunks_exact(bytes)) {
                    let mut raw = [0; 8];
                    raw[..bytes].copy_from_slice(src);
                    *arg = u64::from_le_bytes(raw);
                }
                let output = math.evaluate(args).x87_input();
                unsafe {
                    (self.mem_write)(
                        engine,
                        self.result_address,
                        output.as_ptr().cast(),
                        output.len() as u64,
                    )
                }
            }
        };
        if status == 0 { Ok(()) } else { Err(status) }
    }

    fn read_register<T: Default>(&self, engine: Engine, register: c_int) -> Result<T, c_int> {
        let mut value = T::default();
        let mut size = size_of::<T>();
        let status =
            unsafe { (self.reg_read)(engine, register, (&raw mut value).cast(), &mut size) };
        if status == 0 { Ok(value) } else { Err(status) }
    }
}

type GateDispatch<'a> = dyn FnMut(&mut Guest, GateCall) -> Result<GateValue, String> + 'a;

impl Guest {
    pub(super) fn new(unicorn: &Path, arch: Architecture) -> Result<Self, String> {
        if !unicorn.is_absolute() {
            return Err("Unicorn requires an explicit absolute library path".into());
        }
        // The worker loads its configured, pinned Unicorn library, and keeps it
        // alive until after uc_close. All addresses used by the guest are virtual.
        let library = unsafe { Library::new(unicorn) }
            .map_err(|error| format!("Load Unicorn at {}: {error}", unicorn.display()))?;
        let version: Version = load(&library, b"uc_version\0")?;
        let mut major = 0;
        let mut minor = 0;
        unsafe { version(&mut major, &mut minor) };
        if (major, minor) != (2, 1) {
            return Err(format!("Expected Unicorn 2.1, found {major}.{minor}"));
        }
        let open: Open = load(&library, b"uc_open\0")?;
        let api = Api {
            close: load(&library, b"uc_close\0")?,
            strerror: load(&library, b"uc_strerror\0")?,
            mem_map: load(&library, b"uc_mem_map\0")?,
            mem_write: load(&library, b"uc_mem_write\0")?,
            mem_read: load(&library, b"uc_mem_read\0")?,
            reg_write: load(&library, b"uc_reg_write2\0")?,
            reg_read: load(&library, b"uc_reg_read2\0")?,
            emu_start: load(&library, b"uc_emu_start\0")?,
            emu_stop: load(&library, b"uc_emu_stop\0")?,
            context_alloc: load(&library, b"uc_context_alloc\0")?,
            context_save: load(&library, b"uc_context_save\0")?,
            context_restore: load(&library, b"uc_context_restore\0")?,
            context_free: load(&library, b"uc_context_free\0")?,
            hook_add: load(&library, b"uc_hook_add\0")?,
            _library: library,
        };
        let (mode, stack) = match arch {
            Architecture::X86_64 => (MODE_64, 0x0100_0000_0000),
            Architecture::I386 => (MODE_32, 0x7000_0000),
        };
        let mut engine = std::ptr::null_mut();
        api.check(unsafe { open(ARCH_X86, mode, &mut engine) }, "Open Unicorn")?;
        let engine = NonNull::new(engine).ok_or("Unicorn returned an empty engine")?;
        let stack_top = stack + STACK_SIZE as u64;
        let hooks = Rc::new(Hooks {
            gate: Cell::new(0),
            fault: Cell::new(None),
            stop: api.emu_stop,
            inline_math: OnceCell::new(),
            remaining_callbacks: Cell::new(0),
            startup_math: Cell::new(None),
            math_failure: Cell::new(None),
        });
        let mut guest = Self {
            api,
            engine,
            arch,
            stack_start: stack,
            stack_top: stack_top - 256,
            return_gate: stack_top + PAGE_SIZE as u64,
            hooks,
            gate_range: None,
            dispatching_gate: false,
        };
        guest.map(stack, STACK_SIZE, READ | WRITE)?;
        guest.map(guest.return_gate, PAGE_SIZE, READ | EXEC)?;
        // until = return_gate stops before this instruction. An INT3 makes an
        // accidental execution of the sentinel fail explicitly.
        guest.write(guest.return_gate, &[0xcc])?;
        if arch == Architecture::I386 {
            guest.install_float_return()?;
        }
        // begin > end registers the callback across the whole address space.
        guest.install_hook(HOOK_MEM_INVALID, record_memory_fault as *mut c_void, 1, 0)?;
        Ok(guest)
    }

    /// Intercept an inclusive range. The caller maps it as executable memory.
    pub(super) fn install_call_gates(&mut self, begin: u64, end: u64) -> Result<(), String> {
        self.check_range(begin, 1)?;
        self.check_range(end, 1)?;
        if begin == 0 || begin > end || (begin..=end).contains(&self.return_gate) {
            return Err("Invalid guest gate range".into());
        }
        if self.gate_range.is_some() {
            return Err("Guest call gates are already installed".into());
        }
        self.install_hook(HOOK_CODE, stop_at_gate as *mut c_void, begin, end)?;
        self.gate_range = Some((begin, end));
        Ok(())
    }

    /// Run scalar math at mapped gates without leaving Unicorn. i386 reserves
    /// space for FLD m64fp followed by RET at each enabled gate. x86-64 uses
    /// the existing RET after the hook sets XMM0.
    pub(super) fn install_inline_math(
        &mut self,
        gates: &[(u64, MathCall)],
        stride: u64,
    ) -> Result<(), String> {
        if gates.is_empty() {
            return Ok(());
        }
        let (begin, end) = self
            .gate_range
            .ok_or("No guest call gates for inline math")?;
        if stride
            < if self.arch == Architecture::I386 {
                7
            } else {
                1
            }
            || self.hooks.inline_math.get().is_some()
        {
            return Err("Invalid inline math gate configuration".into());
        }
        let mut gates = gates.to_vec();
        gates.sort_unstable_by_key(|(address, _)| *address);
        if gates.iter().any(|(address, _)| {
            !(begin..=end).contains(address) || !(*address - begin).is_multiple_of(stride)
        }) || gates.windows(2).any(|pair| pair[0].0 == pair[1].0)
        {
            return Err("Inline math gate must occupy a unique call gate slot".into());
        }
        let result_address = self.float_result() + 16;
        if self.arch == Architecture::I386 {
            let [a, b, c, d] = (result_address as u32).to_le_bytes();
            for &(address, _) in &gates {
                self.write(address, &[0xdd, 0x05, a, b, c, d, 0xc3])?;
            }
        }
        self.hooks
            .inline_math
            .set(InlineMath {
                arch: self.arch,
                gates: gates.into_boxed_slice(),
                result_address,
                mem_read: self.api.mem_read,
                mem_write: self.api.mem_write,
                reg_read: self.api.reg_read,
                reg_write: self.api.reg_write,
            })
            .map_err(|_| "Inline math gates were already installed".into())
    }

    /// Address of the first invalid guest fetch, read, or write in the last call.
    pub(super) fn fault_address(&self) -> Option<u64> {
        self.hooks.fault.get()
    }

    fn install_hook(
        &self,
        kind: c_int,
        callback: *mut c_void,
        begin: u64,
        end: u64,
    ) -> Result<(), String> {
        // uc_close removes hooks before this context is dropped. The callback
        // runs on the emulation thread and only touches the interior Cell.
        let context = Rc::as_ptr(&self.hooks).cast_mut();
        let mut handle = 0;
        let status = unsafe {
            (self.api.hook_add)(
                self.engine.as_ptr(),
                &mut handle,
                kind,
                callback,
                context.cast(),
                begin,
                end,
            )
        };
        self.api.check(status, "Install guest hook")
    }

    pub(super) fn map(
        &mut self,
        address: u64,
        size: usize,
        permissions: u32,
    ) -> Result<(), String> {
        let page = PAGE_SIZE as u64;
        self.check_range(address, size)?;
        if size == 0 || !address.is_multiple_of(page) || !size.is_multiple_of(PAGE_SIZE) {
            return Err("Guest mapping requires a nonempty page-aligned range".into());
        }
        if permissions & !(READ | WRITE | EXEC) != 0 {
            return Err("Unrecognized guest mapping permissions".into());
        }
        let status =
            unsafe { (self.api.mem_map)(self.engine.as_ptr(), address, size as u64, permissions) };
        if status != 0 {
            self.api
                .check(status, &format!("Map guest memory at {address:#x}"))?;
        }
        Ok(())
    }

    pub(super) fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), String> {
        self.check_range(address, bytes.len())?;
        if bytes.is_empty() {
            return Ok(());
        }
        let status = unsafe {
            (self.api.mem_write)(
                self.engine.as_ptr(),
                address,
                bytes.as_ptr().cast(),
                bytes.len() as u64,
            )
        };
        if status != 0 {
            self.api
                .check(status, &format!("Write guest memory at {address:#x}"))?;
        }
        Ok(())
    }

    pub(super) fn read(&self, address: u64, bytes: &mut [u8]) -> Result<(), String> {
        self.check_range(address, bytes.len())?;
        if bytes.is_empty() {
            return Ok(());
        }
        let status = unsafe {
            (self.api.mem_read)(
                self.engine.as_ptr(),
                address,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u64,
            )
        };
        if status != 0 {
            self.api
                .check(status, &format!("Read guest memory at {address:#x}"))?;
        }
        Ok(())
    }

    pub(super) fn call_with_typed_gates(
        &mut self,
        address: u64,
        args: &[u64],
        opt: Option<f32>,
        mut dispatch: impl FnMut(&mut Guest, GateCall) -> Result<GateValue, String>,
    ) -> Result<u64, String> {
        self.prepare_call(address, args, opt, self.return_gate)?;
        self.run_call(address, CONTROL, &mut dispatch)?;
        self.integer_result()
    }

    pub(super) fn call_startup_with_typed_gates(
        &mut self,
        address: u64,
        args: &[u64],
        opt: Option<f32>,
        mut dispatch: impl FnMut(&mut Guest, GateCall) -> Result<GateValue, String>,
    ) -> Result<u64, String> {
        self.prepare_call(address, args, opt, self.return_gate)?;
        self.run_call(address, STARTUP, &mut dispatch)?;
        self.integer_result()
    }

    /// Like a control call, but only the wall-clock and callback budgets apply. The
    /// instruction counter instruments every instruction and slows dense DSP.
    pub(super) fn call_audio_with_typed_gates(
        &mut self,
        address: u64,
        args: &[u64],
        mut dispatch: impl FnMut(&mut Guest, GateCall) -> Result<GateValue, String>,
    ) -> Result<u64, String> {
        self.prepare_call(address, args, None, self.return_gate)?;
        self.run_call(address, AUDIO, &mut dispatch)?;
        self.integer_result()
    }

    fn integer_result(&self) -> Result<u64, String> {
        match self.arch {
            Architecture::X86_64 => self.read_register(RAX),
            Architecture::I386 => self.read_register::<u32>(EAX).map(u64::from),
        }
    }

    pub(super) fn call_f32_with_typed_gates(
        &mut self,
        address: u64,
        args: &[u64],
        opt: Option<f32>,
        mut dispatch: impl FnMut(&mut Guest, GateCall) -> Result<GateValue, String>,
    ) -> Result<f32, String> {
        let return_address = match self.arch {
            Architecture::X86_64 => self.return_gate,
            Architecture::I386 => self.return_gate + I386_F32_RETURN,
        };
        self.prepare_call(address, args, opt, return_address)?;
        self.run_call(address, CONTROL, &mut dispatch)?;
        match self.arch {
            Architecture::X86_64 => self
                .read_register::<[u64; 2]>(XMM0)
                .map(|value| f32::from_bits(value[0] as u32)),
            Architecture::I386 => {
                let mut bytes = [0; 4];
                self.read(self.float_result(), &mut bytes)?;
                Ok(f32::from_le_bytes(bytes))
            }
        }
    }

    fn check_range(&self, address: u64, size: usize) -> Result<(), String> {
        let end = address
            .checked_add(size as u64)
            .ok_or("Guest address overflow")?;
        if self.arch == Architecture::I386 && end > u64::from(u32::MAX) + 1 {
            return Err("Guest address exceeds i386 address space".into());
        }
        Ok(())
    }

    fn install_float_return(&mut self) -> Result<(), String> {
        let result = self.float_result();
        self.map(result, PAGE_SIZE, READ | WRITE)?;
        // cdecl uses x87 ST(0) for float returns. Store and pop it to a
        // writable data page and then jump back to the common return gate.
        let mut stub = [0xd9, 0x1d, 0, 0, 0, 0, 0xe9, 0, 0, 0, 0];
        stub[2..6].copy_from_slice(&(result as u32).to_le_bytes());
        stub[7..].copy_from_slice(&(-27_i32).to_le_bytes());
        self.write(self.return_gate + I386_F32_RETURN, &stub)?;

        // Bring a native math result back into x87 without disturbing the
        // plug-in's other x87 registers. RET consumes the original caller PC.
        let data = ((result + 8) as u32).to_le_bytes();
        let [a, b, c, d] = data;
        self.write(
            self.return_gate + I386_F32_RESUME,
            &[0xd9, 0x05, a, b, c, d, 0xc3],
        )?;
        self.write(
            self.return_gate + I386_F64_RESUME,
            &[0xdd, 0x05, a, b, c, d, 0xc3],
        )
    }

    fn float_result(&self) -> u64 {
        self.return_gate + PAGE_SIZE as u64
    }

    fn prepare_call(
        &mut self,
        address: u64,
        args: &[u64],
        opt: Option<f32>,
        return_address: u64,
    ) -> Result<(), String> {
        if self.dispatching_gate {
            return Err("Nested guest execution from a call gate is unsupported".into());
        }
        self.hooks.fault.set(None);
        self.write_register(MXCSR, 0x1f80_u32)?;
        if self.arch == Architecture::I386 {
            self.write_register(FPCW, 0x037f_u16)?;
        }
        self.prepare_frame(address, args, opt, return_address, self.stack_top)
    }

    fn prepare_frame(
        &mut self,
        address: u64,
        args: &[u64],
        opt: Option<f32>,
        return_address: u64,
        stack_top: u64,
    ) -> Result<(), String> {
        self.check_range(address, 1)?;
        if address == 0 || address == self.return_gate || args.len() > MAX_ARGUMENTS {
            return Err("Invalid guest function address or argument count".into());
        }
        self.write_register(EFLAGS, 2_u32)?;
        match self.arch {
            Architecture::X86_64 => {
                self.write_register(RAX, u64::from(opt.is_some()))?;
                self.write_register(XMM0, [u64::from(opt.map_or(0, f32::to_bits)), 0])?;
                for (index, register) in SYSV_ARGUMENT_REGISTERS.into_iter().enumerate() {
                    self.write_register(register, args.get(index).copied().unwrap_or_default())?;
                }
                let spilled = args
                    .get(SYSV_ARGUMENT_REGISTERS.len()..)
                    .unwrap_or_default();
                let bytes = spilled.len() * 8;
                let sp = ((stack_top - bytes as u64) & !15) - 8;
                let mut stack = [0; (MAX_ARGUMENTS + 1) * 8];
                stack[..8].copy_from_slice(&return_address.to_le_bytes());
                for (slot, value) in stack[8..8 + bytes].chunks_exact_mut(8).zip(spilled) {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                self.write(sp, &stack[..8 + bytes])?;
                self.write_register(RSP, sp)
            }
            Architecture::I386 => {
                self.write_register(EAX, 0_u32)?;
                self.write_register(FPSW, 0_u16)?;
                self.write_register(FPTAG, 0xffff_u16)?;
                let bytes = (args.len() + usize::from(opt.is_some())) * 4;
                let sp = ((stack_top - bytes as u64) & !15) - 4;
                let mut stack = [0; (MAX_ARGUMENTS + 2) * 4];
                stack[..4].copy_from_slice(&(return_address as u32).to_le_bytes());
                let mut slots = stack[4..4 + bytes].chunks_exact_mut(4);
                for value in args {
                    let narrowed = *value as u32;
                    if *value != u64::from(narrowed)
                        && *value != (i64::from(narrowed as i32) as u64)
                    {
                        return Err("Guest argument exceeds i386 word size".into());
                    }
                    slots
                        .next()
                        .expect("reserved argument slot")
                        .copy_from_slice(&narrowed.to_le_bytes());
                }
                if let Some(opt) = opt {
                    slots
                        .next()
                        .expect("reserved float slot")
                        .copy_from_slice(&opt.to_le_bytes());
                }
                self.write(sp, &stack[..4 + bytes])?;
                self.write_register(ESP, sp as u32)
            }
        }
    }

    fn run_call(
        &mut self,
        address: u64,
        budget: Budget,
        dispatch: &mut GateDispatch<'_>,
    ) -> Result<(), String> {
        self.hooks.remaining_callbacks.set(budget.calls);
        self.hooks.startup_math.set(budget.startup_math);
        self.hooks.math_failure.set(None);
        let state = CallState {
            instructions: budget.instructions,
            deadline: Instant::now() + budget.timeout,
        };
        self.resume_call(address, &state, dispatch, 0)
    }

    fn resume_call(
        &mut self,
        address: u64,
        state: &CallState,
        dispatch: &mut GateDispatch<'_>,
        depth: usize,
    ) -> Result<(), String> {
        let mut instruction_pointer = address;
        loop {
            let remaining = state
                .deadline
                .saturating_duration_since(Instant::now())
                .as_micros() as u64;
            if remaining == 0 {
                break;
            }
            let status = unsafe {
                (self.api.emu_start)(
                    self.engine.as_ptr(),
                    instruction_pointer,
                    self.return_gate,
                    remaining,
                    state.instructions,
                )
            };
            let gate = self.hooks.gate.replace(0);
            if let Some(failure) = self.hooks.math_failure.take() {
                match failure {
                    MathFailure::Budget => break,
                    MathFailure::Access(code, address) => {
                        return self
                            .api
                            .check(code, &format!("Execute inline math gate at {address:#x}"));
                    }
                }
            }
            if status != 0 {
                let ip = self.instruction_pointer()?;
                self.api.check(
                    status,
                    &format!("Execute guest function at {address:#x} (stopped at {ip:#x})"),
                )?;
            }
            if gate == 0 {
                let ip = self.instruction_pointer()?;
                return if ip == self.return_gate {
                    Ok(())
                } else {
                    Err(format!(
                        "Guest call at {address:#x} did not return (stopped at {ip:#x})"
                    ))
                };
            }
            if !self.hooks.reserve_callback() {
                break;
            }
            let (call, saved_return) = self.read_gate(gate)?;
            let caller_stack = call.caller_stack;
            self.dispatching_gate = true;
            let result = dispatch(self, call);
            self.dispatching_gate = false;
            let result = match result? {
                GateValue::CallBatch(callbacks) => {
                    self.call_batch(&callbacks, caller_stack, state, dispatch, depth + 1)?;
                    GateValue::Integer(0)
                }
                GateValue::CallThenResumeGate(callback) => {
                    self.call_batch(&[callback], caller_stack, state, dispatch, depth + 1)?;
                    // The full caller context is restored. The gate still has
                    // its original arguments and its caller return frame.
                    instruction_pointer = gate;
                    continue;
                }
                value => value,
            };
            if Instant::now() >= state.deadline {
                break;
            }
            instruction_pointer = self.return_from_gate(result, saved_return, caller_stack)?;
            if instruction_pointer == self.return_gate {
                return Ok(());
            }
        }
        Err(format!(
            "Guest call at {address:#x} exceeded its callback/time budget"
        ))
    }

    fn call_batch(
        &mut self,
        callbacks: &[GuestCallback],
        caller_stack: u64,
        state: &CallState,
        dispatch: &mut GateDispatch<'_>,
        depth: usize,
    ) -> Result<(), String> {
        if callbacks.is_empty() {
            return Ok(());
        }
        if depth > MAX_CALLBACK_DEPTH {
            return Err("Guest callback nesting limit exceeded".into());
        }
        if callbacks.len() > self.hooks.remaining_callbacks.get() {
            return Err("Guest callback batch exceeds its remaining call budget".into());
        }
        // Keep the suspended gate's return address and its caller's SysV
        // red zone intact. Each sequential finalizer reuses the same frame.
        let lower = self.stack_start + PAGE_SIZE as u64;
        let pointer_bytes = match self.arch {
            Architecture::X86_64 => 8,
            Architecture::I386 => 4,
        };
        let stack_top = caller_stack
            .checked_sub(pointer_bytes + CALLBACK_STACK_GAP)
            .filter(|top| (lower..=self.stack_top).contains(top))
            .ok_or("Guest callback stack exhausted")?;
        let saved = self.save_context()?;
        for callback in callbacks {
            if !self.hooks.reserve_callback() || Instant::now() >= state.deadline {
                return Err("Guest callback batch exceeded its callback/time budget".into());
            }
            let args = callback.argument.as_slice();
            let result = self
                .prepare_frame(callback.address, args, None, self.return_gate, stack_top)
                .and_then(|()| self.resume_call(callback.address, state, dispatch, depth));
            // Preserve the suspended caller's GP, SIMD, and floating-point
            // state even if the finalizer did not follow the ABI or faulted.
            // Persistent guest memory writes are visible after the restore.
            let restored =
                unsafe { (self.api.context_restore)(self.engine.as_ptr(), saved.data.as_ptr()) };
            result?;
            self.api.check(restored, "Restore guest callback context")?;
        }
        Ok(())
    }

    fn save_context(&self) -> Result<SavedContext, String> {
        let mut context = std::ptr::null_mut();
        let allocated = unsafe { (self.api.context_alloc)(self.engine.as_ptr(), &mut context) };
        self.api
            .check(allocated, "Allocate guest callback context")?;
        let saved = SavedContext {
            data: NonNull::new(context)
                .ok_or("Unicorn returned an empty guest callback context")?,
            free: self.api.context_free,
        };
        let status = unsafe { (self.api.context_save)(self.engine.as_ptr(), saved.data.as_ptr()) };
        self.api.check(status, "Save guest callback context")?;
        Ok(saved)
    }

    fn instruction_pointer(&self) -> Result<u64, String> {
        match self.arch {
            Architecture::X86_64 => self.read_register(RIP),
            Architecture::I386 => self.read_register::<u32>(EIP).map(u64::from),
        }
    }

    fn read_gate(&self, address: u64) -> Result<(GateCall, u64), String> {
        let mut args = [0; 6];
        let mut xmm = [0; 2];
        let (saved_return, caller_stack) = match self.arch {
            Architecture::X86_64 => {
                for (value, register) in args.iter_mut().zip(SYSV_ARGUMENT_REGISTERS) {
                    *value = self.read_register(register)?;
                }
                let stack: u64 = self.read_register(RSP)?;
                let mut return_bytes = [0; 8];
                self.read(stack, &mut return_bytes)?;
                for (bits, register) in xmm.iter_mut().zip([XMM0, XMM1]) {
                    *bits = self.read_register::<[u64; 2]>(register)?[0];
                }
                (u64::from_le_bytes(return_bytes), stack + 8)
            }
            Architecture::I386 => {
                let stack = u64::from(self.read_register::<u32>(ESP)?);
                let mut words = [0; 7 * 4];
                self.read(stack, &mut words)?;
                let saved_return = u32::from_le_bytes(words[..4].try_into().unwrap());
                for (arg, bytes) in args.iter_mut().zip(words[4..].chunks_exact(4)) {
                    *arg = u64::from(u32::from_le_bytes(bytes.try_into().unwrap()));
                }
                (u64::from(saved_return), stack + 4)
            }
        };
        Ok((
            GateCall {
                address,
                args,
                caller_stack,
                arch: self.arch,
                xmm,
            },
            saved_return,
        ))
    }

    fn return_from_gate(
        &mut self,
        result: GateValue,
        saved_return: u64,
        caller_stack: u64,
    ) -> Result<u64, String> {
        match (self.arch, result) {
            (Architecture::X86_64, GateValue::Integer(value)) => self.write_register(RAX, value)?,
            (Architecture::X86_64, GateValue::F32(value)) => {
                self.write_register(XMM0, [u64::from(value.to_bits()), 0])?;
            }
            (Architecture::X86_64, GateValue::F64(value)) => {
                self.write_register(XMM0, [value.to_bits(), 0])?;
            }
            (Architecture::I386, GateValue::Integer(value)) => {
                self.write_register(EAX, value as u32)?
            }
            (Architecture::I386, GateValue::F32(value)) => {
                self.write(self.float_result() + 8, &value.to_le_bytes())?;
                return Ok(self.return_gate + I386_F32_RESUME);
            }
            (Architecture::I386, GateValue::F64(value)) => {
                self.write(self.float_result() + 8, &value.to_le_bytes())?;
                return Ok(self.return_gate + I386_F64_RESUME);
            }
            (_, GateValue::CallBatch(_) | GateValue::CallThenResumeGate(_)) => {
                return Err("Unresolved guest callback continuation".into());
            }
        }
        match self.arch {
            Architecture::X86_64 => self.write_register(RSP, caller_stack)?,
            Architecture::I386 => self.write_register(ESP, caller_stack as u32)?,
        }
        Ok(saved_return)
    }

    fn write_register<T>(&mut self, register: c_int, value: T) -> Result<(), String> {
        let mut size = size_of::<T>();
        let status = unsafe {
            (self.api.reg_write)(
                self.engine.as_ptr(),
                register,
                (&raw const value).cast(),
                &mut size,
            )
        };
        self.api.check(status, "Write guest register")
    }

    fn read_register<T: Default>(&self, register: c_int) -> Result<T, String> {
        let mut value = T::default();
        let mut size = size_of::<T>();
        let status = unsafe {
            (self.api.reg_read)(
                self.engine.as_ptr(),
                register,
                (&raw mut value).cast(),
                &mut size,
            )
        };
        self.api.check(status, "Read guest register")?;
        Ok(value)
    }
}

unsafe extern "C" fn stop_at_gate(engine: Engine, address: u64, _: u32, user_data: *mut c_void) {
    let hooks = unsafe { &*user_data.cast::<Hooks>() };
    if let Some(inline) = hooks.inline_math.get() {
        if let Some(math) = inline.at(address) {
            let failure = if hooks.reserve_math() {
                inline
                    .invoke(engine, math)
                    .err()
                    .map(|code| MathFailure::Access(code, address))
            } else {
                Some(MathFailure::Budget)
            };
            if let Some(failure) = failure {
                hooks.math_failure.set(Some(failure));
                unsafe { (hooks.stop)(engine) };
            }
            return;
        }
        // i386's FLD is six bytes; its following RET completes the same gate.
        if inline.arch == Architecture::I386
            && address
                .checked_sub(6)
                .and_then(|addr| inline.at(addr))
                .is_some()
        {
            return;
        }
    }
    hooks.gate.set(address);
    unsafe { (hooks.stop)(engine) };
}

unsafe extern "C" fn record_memory_fault(
    _: Engine,
    _: c_int,
    address: u64,
    _: c_int,
    _: i64,
    user_data: *mut c_void,
) -> bool {
    let hooks = unsafe { &*user_data.cast::<Hooks>() };
    if hooks.fault.get().is_none() {
        hooks.fault.set(Some(address));
    }
    false
}

impl Drop for Guest {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.engine.as_ptr()) };
    }
}

impl Api {
    fn check(&self, error: c_int, action: &str) -> Result<(), String> {
        if error == 0 {
            return Ok(());
        }
        let message = unsafe { CStr::from_ptr((self.strerror)(error)) }.to_string_lossy();
        Err(format!("{action}: {message}"))
    }
}

fn load<T: Copy>(library: &Library, name: &[u8]) -> Result<T, String> {
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(|error| format!("Load Unicorn symbol: {error}"))
}
