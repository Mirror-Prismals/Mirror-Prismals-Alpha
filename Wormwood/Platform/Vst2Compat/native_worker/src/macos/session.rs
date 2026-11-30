//! Intel Mach-O audio sessions on the Unicorn guest CPU.
use super::{
    cf::{Cf, CfCall},
    cxx::{ExitCall, ExitHandlers},
    frameworks::{FrameworkCall, Frameworks},
    guest::{EXEC, GateCall, GateValue, Guest, READ, WRITE},
    loader::Loader,
    macho::{Architecture, Binding, Image},
    math::MathCall,
    objc::{OBJC_ARENA_BYTES, Objc, ObjcCall},
    pthread::{PthreadCall, Pthreads},
    resources::{ResourceCall, ResourcePaths, Resources},
    shims::{HEAP_BYTES, REGION_HANDLE_BYTES, Shims},
    stdio::{DATA_BYTES as STDIO_BYTES, Stdio},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PAGE: usize = 4096;
const GATE_BYTES: usize = 8 * PAGE;
const MAX_MISSING_IMPORTS: usize = 4096;
const ARENA_BYTES: usize = 8 * 1024 * 1024;
const MAX_STATE: usize = 4 * 1024 * 1024;
const MAX_EVENTS: usize = 256;
const MAGIC: i32 = 0x5673_7450;

struct Effect {
    address: u64,
    dispatcher: u64,
    process: u64,
    setter: u64,
    getter: u64,
    programs: u32,
    parameters: usize,
    inputs: usize,
    outputs: usize,
    flags: u32,
    latency: i32,
    id: i32,
    version: i32,
}

impl Effect {
    fn read(guest: &Guest, arch: Architecture, address: u64) -> Result<Self, String> {
        let mut bytes = [0u8; 128];
        let width = arch.pointer_size();
        let max = if width == 8 { 128 } else { 84 };
        guest.read(address, &mut bytes[..max])?;
        let word = |offset| i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let pointer = |offset| decode_pointer(&bytes[offset..offset + width]);
        let (callbacks, counts, delay, id, replacing) = if width == 8 {
            (8, 40, 80, 112, 120)
        } else {
            (4, 20, 48, 72, 80)
        };
        if word(0) != MAGIC {
            return Err("Invalid VST2 effect magic".into());
        }
        let dispatcher = pointer(callbacks);
        let legacy_process = pointer(callbacks + width);
        let setter = pointer(callbacks + 2 * width);
        let getter = pointer(callbacks + 3 * width);
        let (programs, parameters, inputs, outputs) = (
            word(counts),
            word(counts + 4),
            word(counts + 8),
            word(counts + 12),
        );
        let process = match pointer(replacing) {
            0 => legacy_process,
            callback => callback,
        };
        if !(0..=4096).contains(&programs)
            || !(0..=4096).contains(&parameters)
            || !(0..=64).contains(&inputs)
            || !(1..=64).contains(&outputs)
            || dispatcher == 0
            || process == 0
            || (parameters != 0 && (setter == 0 || getter == 0))
        {
            return Err("Unsupported VST2 effect dimensions or function table".into());
        }
        Ok(Self {
            address,
            dispatcher,
            process,
            setter,
            getter,
            programs: programs as u32,
            parameters: parameters as usize,
            inputs: inputs as usize,
            outputs: outputs as usize,
            flags: word(counts + 16) as u32,
            latency: word(delay),
            id: word(id),
            version: word(id + 4),
        })
    }

    fn chunks(&self) -> bool {
        self.flags & 32 != 0
    }
}

fn decode_pointer(bytes: &[u8]) -> u64 {
    let mut word = [0u8; 8];
    word[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(word)
}

fn pointer_value(guest: &Guest, width: usize, address: u64) -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    guest.read(address, &mut bytes[..width])?;
    Ok(u64::from_le_bytes(bytes))
}

fn encode_pointer(arch: Architecture, pointer: u64, out: &mut Vec<u8>) -> Result<(), String> {
    if arch.pointer_size() == 4 && pointer > u32::MAX as u64 {
        return Err("Pointer exceeds i386 guest address space".into());
    }
    out.extend_from_slice(&pointer.to_le_bytes()[..arch.pointer_size()]);
    Ok(())
}

struct Scratch {
    start: u64,
    used: usize,
}

impl Scratch {
    fn put(&mut self, guest: &mut Guest, bytes: &[u8]) -> Result<u64, String> {
        let address = self.start + self.used as u64;
        self.used = self
            .used
            .checked_add(bytes.len().next_multiple_of(16))
            .filter(|&used| used <= ARENA_BYTES)
            .ok_or("VST2 guest scratch exhausted")?;
        if !bytes.is_empty() {
            guest.write(address, bytes)?;
        }
        Ok(address)
    }

    fn pointers(
        &mut self,
        guest: &mut Guest,
        arch: Architecture,
        values: &[u64],
    ) -> Result<u64, String> {
        let mut encoded = Vec::with_capacity(values.len() * arch.pointer_size());
        for &value in values {
            encode_pointer(arch, value, &mut encoded)?;
        }
        self.put(guest, &encoded)
    }
}

pub(crate) struct Session {
    guest: RefCell<Emulator>,
    arch: Architecture,
    identity: String,
    effect: Effect,
    scratch_start: u64,
    sample_rate: f64,
    block_size: usize,
    opened: bool,
    active: bool,
    started: bool,
    output: Vec<u8>,
    silence: Vec<u8>,
}

fn numeric_index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .ok_or("Invalid VST2 parameter index".into())
}

fn finite_pcm(bytes: &[u8]) -> bool {
    bytes
        .chunks_exact(4)
        .all(|word| f32::from_le_bytes(word.try_into().unwrap()).is_finite())
}

fn dispatch(
    guest: &mut Emulator,
    effect: &Effect,
    opcode: u32,
    index: usize,
    value: u64,
    pointer: u64,
    option: f32,
) -> Result<i64, String> {
    let result = guest.call(
        effect.dispatcher,
        &[
            effect.address,
            u64::from(opcode),
            index as u64,
            value,
            pointer,
        ],
        Some(option),
    )?;
    Ok(if guest.calls.host.architecture == Architecture::I386 {
        i64::from(result as i32)
    } else {
        result as i64
    })
}

struct HostCallback {
    architecture: Architecture,
    address: u64,
    time_address: u64,
    sample_rate: f64,
    block_size: usize,
    position: u64,
    rendering: bool,
}

impl HostCallback {
    fn invoke(&self, guest: &mut Guest, args: [u64; 6]) -> Result<u64, String> {
        let [_, opcode, _, value, pointer, _] = args;
        Ok(match opcode as u32 {
            1 => 2400,
            7 => {
                let position = self.position as f64;
                let mut time = [0; 88];
                for (index, field) in [
                    position,
                    self.sample_rate,
                    0.0,
                    position / self.sample_rate * 2.0,
                    120.0,
                    0.0,
                    0.0,
                    0.0,
                ]
                .into_iter()
                .enumerate()
                {
                    time[index * 8..index * 8 + 8].copy_from_slice(&field.to_le_bytes());
                }
                // Match the legacy worker's synthetic transport and validity mask.
                time[64..68].copy_from_slice(&4u32.to_le_bytes());
                time[68..72].copy_from_slice(&4u32.to_le_bytes());
                let playing =
                    u32::from(self.rendering && self.architecture == Architecture::I386) * 2;
                let flags = (value as u32 & (0x200 | 0x400 | 0x2000)) | playing;
                time[84..88].copy_from_slice(&flags.to_le_bytes());
                guest.write(self.time_address, &time)?;
                self.time_address
            }
            16 => self.sample_rate as u64,
            17 => self.block_size as u64,
            23 => 4, // Synthetic offline processing, as in the legacy worker.
            32 | 33 if pointer != 0 => {
                let name = match self.architecture {
                    Architecture::I386 => b"Cardinal\0".as_slice(),
                    Architecture::X86_64 => b"Cardinal VST2 Probe\0".as_slice(),
                };
                guest.write(pointer, name)?;
                1
            }
            34 => 1,
            38 if self.architecture == Architecture::I386 => 1, // English
            _ => 0,
        })
    }
}

fn unicorn_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("MIRROR_VST2_UNICORN") {
        return PathBuf::from(path)
            .canonicalize()
            .map_err(|e| format!("Unicorn library: {e}"));
    }
    let worker = std::env::current_exe().map_err(|e| e.to_string())?;
    let library = worker.with_file_name("libunicorn.2.dylib");
    if library.is_file() {
        return Ok(library);
    }
    Err("Set MIRROR_VST2_UNICORN to the Unicorn 2 dylib or place libunicorn.2.dylib beside the worker".into())
}

fn map_image(guest: &mut Guest, image: &Image) -> Result<(), String> {
    for segment in &image.segments {
        if segment.size == 0 {
            continue;
        }
        let size = usize::try_from(segment.size)
            .ok()
            .and_then(|n| n.checked_next_multiple_of(PAGE))
            .ok_or("Mach-O segment size overflow")?;
        let end = segment
            .offset
            .checked_add(segment.file_size)
            .ok_or("Mach-O segment file offset overflow")?;
        let bytes = image
            .data
            .get(segment.offset..end)
            .ok_or("Mach-O segment exceeds file length")?;
        guest.map(segment.address, size, segment.protection)?;
        if !bytes.is_empty() {
            guest.write(segment.address, bytes)?;
        }
    }
    Ok(())
}

struct Images<'a> {
    main: &'a Image,
    libraries: &'a [Image],
    exports: BTreeMap<String, u64>,
    weak_exports: BTreeSet<String>,
}

impl<'a> Images<'a> {
    fn new(main: &'a Image, libraries: &'a [Image]) -> Result<Self, String> {
        let mut result = Self {
            main,
            libraries,
            exports: BTreeMap::new(),
            weak_exports: BTreeSet::new(),
        };
        let mut mapped = 0u64;
        for image in std::iter::once(main).chain(libraries) {
            for segment in &image.segments {
                mapped = mapped
                    .checked_add(segment.size)
                    .ok_or("VST2 image memory size overflow")?;
            }
            for (name, &address) in &image.exports {
                let weak = image.weak_definitions.contains(name);
                if result.exports.contains_key(name) && !result.weak_exports.contains(name) {
                    if weak {
                        continue;
                    }
                    return Err(format!("Conflicting strong VST2 guest symbol {name}"));
                }
                result.exports.insert(name.clone(), address);
                if weak {
                    result.weak_exports.insert(name.clone());
                } else {
                    result.weak_exports.remove(name);
                }
            }
        }
        if mapped > 256 * 1024 * 1024 {
            return Err("Combined VST2 guest images exceed the memory limit".into());
        }
        Ok(result)
    }

    fn load_order(&self) -> impl Iterator<Item = &'a Image> {
        std::iter::once(self.main).chain(self.libraries)
    }

    fn initialization_order(&self) -> impl Iterator<Item = &'a Image> {
        self.libraries.iter().chain(std::iter::once(self.main))
    }

    fn resolve(
        &self,
        current: &Image,
        name: &str,
        weak_binding: bool,
        native: &BTreeMap<String, u64>,
    ) -> Option<u64> {
        let local = current.symbols.get(name).copied();
        if !weak_binding && local.is_some() && !current.weak_definitions.contains(name) {
            return local;
        }
        let system = native.get(name).copied();
        let exported = self.exports.get(name).copied();
        if self.weak_exports.contains(name) {
            system.or(exported).or(local)
        } else {
            exported.or(system).or(local)
        }
    }
}

fn load_libraries(request: &Value, image: &Image) -> Result<Vec<Image>, String> {
    let read = |key| {
        request
            .get(key)
            .map(|paths| paths.as_array().ok_or("Invalid VST2 guest library list"))
            .transpose()
    };
    let explicit = read("libraries")?;
    if image.arch == Architecture::I386 {
        if explicit.is_some_and(|paths| !paths.is_empty()) {
            return Err("Shared i386 VST2 guest libraries are unavailable".into());
        }
        return Ok(Vec::new());
    }
    let optional = read("optional_x86_64_libraries")?;
    let paths = explicit
        .into_iter()
        .flatten()
        .chain(optional.into_iter().flatten());
    let mut total = image.data.len();
    let mut result = Vec::new();
    for path in paths {
        if result.len() == 8 {
            return Err("Too many VST2 guest libraries".into());
        }
        let path = Path::new(
            path.as_str()
                .filter(|path| !path.is_empty())
                .ok_or("Invalid VST2 guest library path")?,
        );
        let library = Image::load_library(path, image.arch)?;
        total = total
            .checked_add(library.data.len())
            .ok_or("VST2 library size overflow")?;
        if total > 256 * 1024 * 1024 {
            return Err("Combined VST2 guest libraries exceed the size limit".into());
        }
        result.push(library);
    }
    Ok(result)
}

fn bindings(image: &Image) -> impl Iterator<Item = &Binding> + Clone {
    image.bindings.iter().chain(&image.stub_bindings)
}

enum Import {
    Libc(String),
    Math(MathCall),
    Framework(FrameworkCall),
    Loader(String),
    Exit(ExitCall),
    Resource(ResourceCall),
    Stdio(String),
    Pthread(PthreadCall),
    Objc(ObjcCall),
    Cf(CfCall),
}

struct GuestCalls {
    imports: BTreeMap<u64, Import>,
    shims: Shims,
    frameworks: Frameworks,
    loader: Loader,
    exit_handlers: ExitHandlers,
    resources: Resources,
    stdio: Stdio,
    pthreads: Pthreads,
    objc: Option<Objc>,
    cf: Cf,
    implemented: BTreeMap<String, u64>,
    exports: BTreeMap<String, u64>,
    host: HostCallback,
}

impl GuestCalls {
    fn invoke(&mut self, guest: &mut Guest, call: GateCall) -> Result<GateValue, String> {
        if call.address == self.host.address {
            return self.host.invoke(guest, call.args).map(GateValue::Integer);
        }
        match self
            .imports
            .get(&call.address)
            .ok_or("Unknown VST2 import gate")?
        {
            Import::Math(math) => math.dispatch(call),
            Import::Cf(routine) => self
                .cf
                .invoke(guest, *routine, call.args, &self.resources)
                .map(GateValue::Integer),
            Import::Objc(routine) => self
                .objc
                .as_mut()
                .ok_or("Invalid guest Objective-C mode")?
                .invoke(guest, *routine, call.args)
                .map(GateValue::Integer),
            Import::Pthread(routine) => self.pthreads.invoke(guest, *routine, &call),
            Import::Stdio(name) => self
                .stdio
                .invoke(guest, name, &call)
                .map(GateValue::Integer)
                .map_err(|e| format!("VST2 guest stdio {name}: {e}")),
            Import::Resource(routine) => self
                .resources
                .invoke(guest, *routine, &call)
                .map(GateValue::Integer),
            Import::Exit(routine) => {
                Ok(self
                    .exit_handlers
                    .invoke(*routine, self.host.architecture, call.args))
            }
            Import::Framework(routine) => self
                .frameworks
                .invoke(guest, *routine, call.args, &self.implemented)
                .map(GateValue::Integer),
            Import::Loader(name) => self
                .loader
                .invoke(guest, name, call.args, &self.implemented, &self.exports)
                .map(GateValue::Integer),
            Import::Libc(name) => self
                .shims
                .invoke(guest, name, call.args)
                .map(GateValue::Integer)
                .map_err(|e| format!("VST2 guest import {name}: {e}")),
        }
    }
}

struct Emulator {
    cpu: Guest,
    calls: GuestCalls,
    missing: Vec<String>,
    missing_base: u64,
    starting: bool,
    failed: bool,
}

impl Emulator {
    fn from_image(
        images: &Images<'_>,
        host: HostCallback,
        stdio_base: u64,
        allow_missing: bool,
        paths: (&Path, Option<&Path>),
    ) -> Result<Self, String> {
        let arch = images.main.arch;
        let (plugin, resource_root) = paths;
        let paths = ResourcePaths::new(plugin, resource_root)?;
        let headers = images
            .load_order()
            .map(|image| {
                image
                    .segments
                    .iter()
                    .find(|segment| segment.offset == 0 && segment.file_size > 0)
                    .map(|segment| segment.address)
            })
            .collect();
        let framework_data = stdio_base + STDIO_BYTES as u64;
        let objc_start = framework_data + PAGE as u64;
        let objc_end = objc_start + OBJC_ARENA_BYTES as u64;
        let heap = if arch == Architecture::X86_64 {
            objc_end
        } else {
            framework_data
        };
        let missing_base = heap + HEAP_BYTES as u64;
        let gate_stride = if arch == Architecture::I386 { 8 } else { 1 };
        let names: BTreeSet<_> = images
            .load_order()
            .flat_map(|current| {
                current
                    .imports
                    .iter()
                    .map(String::as_str)
                    .chain(bindings(current).map(|binding| binding.name.as_str()))
            })
            .collect();
        let mut gates = BTreeMap::new();
        let mut implemented = if arch == Architecture::X86_64 {
            Objc::data_exports(objc_start)
        } else {
            BTreeMap::new()
        };
        for (name, routine) in ExitCall::EXPORTS {
            let address = host.address + ((gates.len() + 1) * gate_stride) as u64;
            implemented.insert(name.to_owned(), address);
            gates.insert(address, Import::Exit(routine));
        }
        for name in names {
            if implemented.contains_key(name) {
                continue;
            }
            if let Some(address) = Stdio::data_symbol(arch, stdio_base, name)
                .or_else(|| Cf::data_symbol(arch, framework_data, name))
            {
                implemented.insert(name.to_owned(), address);
                continue;
            }
            let target = MathCall::from_symbol(name)
                .map(Import::Math)
                .or_else(|| FrameworkCall::from_symbol(name, arch).map(Import::Framework))
                .or_else(|| ResourceCall::from_symbol(name, arch).map(Import::Resource))
                .or_else(|| PthreadCall::from_symbol(name, arch).map(Import::Pthread))
                .or_else(|| CfCall::from_symbol(name, arch).map(Import::Cf))
                .or_else(|| ObjcCall::from_symbol(name, arch).map(Import::Objc))
                .or_else(|| Stdio::supports(name, arch).then(|| Import::Stdio(name.to_owned())))
                .or_else(|| Loader::supports(name).then(|| Import::Loader(name.to_owned())))
                .or_else(|| Shims::supports(name, arch).then(|| Import::Libc(name.to_owned())));
            if let Some(target) = target {
                let slot = gates.len() + 1; // The first gate is audioMaster.
                if slot >= GATE_BYTES / gate_stride {
                    return Err("Too many VST2 import gates".into());
                }
                let address = host.address + (slot * gate_stride) as u64;
                implemented.insert(name.to_owned(), address);
                gates.insert(address, target);
            }
        }
        let mut unresolved = BTreeSet::new();
        for current in images.load_order() {
            let weak: BTreeSet<_> = bindings(current)
                .filter(|b| b.weak)
                .map(|b| b.name.as_str())
                .collect();
            for name in &current.imports {
                if !weak.contains(name.as_str())
                    && images.resolve(current, name, false, &implemented).is_none()
                {
                    unresolved.insert(name.as_str());
                }
            }
            for binding in bindings(current) {
                if !binding.weak
                    && images
                        .resolve(current, &binding.name, false, &implemented)
                        .is_none()
                {
                    unresolved.insert(binding.name.as_str());
                }
            }
        }
        if unresolved.len() > MAX_MISSING_IMPORTS {
            return Err("Too many unresolved Mac VST2 imports".into());
        }
        let missing: Vec<_> = unresolved.into_iter().map(str::to_owned).collect();
        let addresses: BTreeMap<_, _> = missing
            .iter()
            .enumerate()
            .map(|(index, name)| {
                // Unresolved imports point to unmapped pages and fault on use.
                (
                    name.as_str(),
                    missing_base + (index * PAGE + PAGE / 2) as u64,
                )
            })
            .collect();
        if !missing.is_empty() && !allow_missing {
            return Err(format!(
                "Unimplemented Mac guest imports ({}): {}",
                missing.len(),
                missing
                    .iter()
                    .take(24)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        // A relocation into an unresolved object must stay on its guard page.
        // Do not let a large signed addend turn a guard into a valid pointer.
        let handle_base = missing_base + (missing.len() * PAGE) as u64;
        let loader_base = handle_base + 32768;
        let region_base = loader_base + 32768;
        let cf_handle_start = region_base + REGION_HANDLE_BYTES;
        let iterator_start = cf_handle_start + 65536;
        let guard_end = iterator_start + 16384;
        let resources = Resources::new(paths, headers, iterator_start..guard_end)?;
        let mut cpu = Guest::new(&unicorn_path()?, arch)?;
        for image in images.load_order() {
            if image.segments.iter().any(|segment| {
                segment.address < guard_end
                    && segment.address.saturating_add(segment.size) > missing_base
            }) {
                return Err("Mach-O image overlaps reserved guest addresses".into());
            }
            map_image(&mut cpu, image)?;
        }
        cpu.map(host.address, GATE_BYTES, READ | EXEC)?;
        let gate_span = ((gates.len() + 1) * gate_stride) as u64;
        cpu.write(host.address, &vec![0xc3; gate_span as usize])?;
        cpu.install_call_gates(host.address, host.address + gate_span - 1)?;
        let fast_math: Vec<_> = gates
            .iter()
            .filter_map(|(&address, gate)| {
                if let Import::Math(routine) = gate {
                    Some((address, *routine))
                } else {
                    None
                }
            })
            .collect();
        cpu.install_inline_math(&fast_math, gate_stride as u64)?;
        cpu.map(host.time_address, PAGE, READ | WRITE)?;
        cpu.map(heap, HEAP_BYTES, READ | WRITE)?;
        cpu.map(stdio_base, STDIO_BYTES, READ | WRITE)?;
        let objc = if arch == Architecture::X86_64 {
            cpu.map(objc_start, OBJC_ARENA_BYTES, READ | WRITE)?;
            let code = images
                .load_order()
                .flat_map(|image| &image.segments)
                .filter(|segment| segment.protection & EXEC != 0 && segment.size != 0)
                .map(|segment| segment.address..segment.address + segment.size)
                .collect();
            Some(Objc::new(objc_start..objc_end, code)?)
        } else {
            None
        };
        if arch == Architecture::X86_64 {
            cpu.map(framework_data, PAGE, READ | WRITE)?;
        }
        let constant_class = implemented
            .get("___CFConstantStringClassReference")
            .or_else(|| addresses.get("___CFConstantStringClassReference"))
            .copied();
        let cf = Cf::new(
            &mut cpu,
            arch,
            framework_data,
            cf_handle_start..iterator_start,
            constant_class,
        )?;
        let stdio = Stdio::new(
            &mut cpu,
            arch,
            stdio_base,
            heap + (HEAP_BYTES - PAGE) as u64,
            plugin,
            resource_root,
        )?;

        for image in images.load_order() {
            let resolve = |binding: &Binding| -> Result<u64, String> {
                let target = images.resolve(image, &binding.name, binding.weak, &implemented);
                if let Some(target) = target {
                    return target
                        .checked_add_signed(binding.addend)
                        .ok_or("Mach-O binding overflow".into());
                }
                if binding.weak {
                    return Ok(0);
                }
                let target = addresses
                    .get(binding.name.as_str())
                    .ok_or_else(|| format!("Undefined VST2 import {}", binding.name))?;
                // Keep unsupported pointers on their own unmapped pages.
                let half = (PAGE / 2) as i64;
                if !(-half..half).contains(&binding.addend) {
                    return Err(format!(
                        "Unresolved Mac guest import has an invalid addend: {}",
                        binding.name
                    ));
                }
                Ok(target.checked_add_signed(binding.addend).unwrap())
            };
            for binding in &image.bindings {
                let mut bytes = Vec::new();
                encode_pointer(arch, resolve(binding)?, &mut bytes)?;
                cpu.write(binding.address, &bytes)?;
            }
            for binding in &image.stub_bindings {
                let target = u32::try_from(resolve(binding)?)
                    .map_err(|_| "Mach-O jump stub exceeds i386 address space")?;
                let next = (binding.address as u32).wrapping_add(5);
                let mut jump = [0xe9, 0, 0, 0, 0];
                jump[1..].copy_from_slice(&target.wrapping_sub(next).to_le_bytes());
                cpu.write(binding.address, &jump)?;
            }
        }
        Ok(Self {
            cpu,
            calls: GuestCalls {
                imports: gates,
                shims: Shims::new(heap, arch, region_base),
                frameworks: Frameworks::new(handle_base..loader_base, constant_class),
                loader: Loader::new(arch, loader_base..region_base)?,
                exit_handlers: ExitHandlers::default(),
                resources,
                stdio,
                pthreads: Pthreads::default(),
                objc,
                cf,
                implemented,
                exports: images.exports.clone(),
                host,
            },
            missing,
            missing_base,
            starting: true,
            failed: false,
        })
    }

    fn fault(&self, error: String) -> String {
        self.cpu
            .fault_address()
            .and_then(|address| address.checked_sub(self.missing_base))
            .and_then(|offset| self.missing.get((offset / PAGE as u64) as usize))
            .map_or(error, |name| {
                format!("Unimplemented Mac guest import {name}")
            })
    }

    fn call(&mut self, address: u64, args: &[u64], option: Option<f32>) -> Result<u64, String> {
        let invoke = |guest: &mut Guest, call| self.calls.invoke(guest, call);
        let result = if self.starting {
            self.cpu
                .call_startup_with_typed_gates(address, args, option, invoke)
        } else {
            self.cpu
                .call_with_typed_gates(address, args, option, invoke)
        };
        self.record_guest_result(result)
    }

    fn record_guest_result<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        result.map_err(|error| {
            self.failed = true;
            self.fault(error)
        })
    }

    fn call_f32(&mut self, address: u64, args: &[u64]) -> Result<f32, String> {
        let result = self
            .cpu
            .call_f32_with_typed_gates(address, args, None, |guest, call| {
                self.calls.invoke(guest, call)
            });
        self.record_guest_result(result)
    }

    fn process(&mut self, address: u64, args: &[u64], frames: usize) -> Result<(), String> {
        self.calls.host.rendering = true;
        let result = self
            .cpu
            .call_audio_with_typed_gates(address, args, |guest, call| {
                self.calls.invoke(guest, call)
            });
        self.calls.host.rendering = false;
        self.record_guest_result(result)?;
        self.calls.host.position = self.calls.host.position.saturating_add(frames as u64);
        Ok(())
    }
}

impl Session {
    pub(crate) fn open(request: &Value) -> Result<Self, String> {
        let path = Path::new(
            request["plugin"]
                .as_str()
                .ok_or("Missing Mach-O VST2 path")?,
        );
        let requested = match request["architecture"].as_str().unwrap_or("auto") {
            "auto" => None,
            "x86_64" => Some(Architecture::X86_64),
            "i386" => Some(Architecture::I386),
            _ => return Err("Unsupported VST2 guest architecture".into()),
        };
        let sample_rate = request["sample_rate"]
            .as_f64()
            .filter(|rate| (8000.0..=384000.0).contains(rate))
            .ok_or("Invalid VST2 sample rate")?;
        let block_size = request["block_size"]
            .as_u64()
            .filter(|n| (1..=8192).contains(n))
            .ok_or("Invalid VST2 block size")? as usize;
        let image = Image::load(path, requested)?;
        let libraries = load_libraries(request, &image)?;
        let images = Images::new(&image, &libraries)?;
        let arch = image.arch;
        let identity = format!("{:x}", Sha256::digest(&image.data));
        let callback = if arch.pointer_size() == 8 {
            0x1200_0000_0000
        } else {
            0x7200_0000
        };
        let time_address = callback + GATE_BYTES as u64;
        let scratch_start = time_address + PAGE as u64;
        let host = HostCallback {
            architecture: arch,
            address: callback,
            time_address,
            sample_rate,
            block_size,
            position: 0,
            rendering: false,
        };
        let allow_missing = arch == Architecture::I386 || request["experimental"] == true;
        let resource_root = request["resource_root"].as_str().map(Path::new);
        let mut guest = Emulator::from_image(
            &images,
            host,
            scratch_start + ARENA_BYTES as u64,
            allow_missing,
            (path, resource_root),
        )?;
        guest.cpu.map(scratch_start, ARENA_BYTES, READ | WRITE)?;
        for initializer_image in images.initialization_order() {
            for &slot in &initializer_image.initializers {
                let function = pointer_value(&guest.cpu, arch.pointer_size(), slot)?;
                guest
                    .call(function, &[], None)
                    .map_err(|e| format!("VST2 guest initializer: {e}"))?;
            }
        }
        let effect_addr = guest
            .call(image.entry, &[callback], None)
            .map_err(|e| format!("VST2 guest entry: {e}"))?;
        let effect = Effect::read(&guest.cpu, arch, effect_addr)?;
        let mut session = Self {
            guest: RefCell::new(guest),
            arch,
            identity,
            effect,
            scratch_start,
            sample_rate,
            block_size,
            opened: false,
            active: false,
            started: false,
            output: Vec::new(),
            silence: vec![0; block_size * 4],
        };
        session.dispatch(0, 0, 0, 0, 0.0)?;
        session.opened = true;
        session.effect = Effect::read(&session.guest.get_mut().cpu, arch, effect_addr)?;
        session.dispatch(10, 0, 0, 0, sample_rate as f32)?;
        session.dispatch(11, 0, block_size as u64, 0, 0.0)?;
        session.dispatch(12, 0, 1, 0, 0.0)?;
        session.active = true;
        session.effect = Effect::read(&session.guest.get_mut().cpu, arch, effect_addr)?;
        session.dispatch(71, 0, 0, 0, 0.0)?;
        session.started = true;
        session.guest.get_mut().starting = false;
        Ok(session)
    }

    fn dispatch(
        &self,
        opcode: u32,
        index: usize,
        value: u64,
        pointer: u64,
        option: f32,
    ) -> Result<i64, String> {
        dispatch(
            &mut self.guest.borrow_mut(),
            &self.effect,
            opcode,
            index,
            value,
            pointer,
            option,
        )
        .map_err(|e| format!("VST2 guest dispatcher {opcode}: {e}"))
    }

    pub(crate) fn diagnostics(&self) -> Value {
        json!({"architecture":self.arch.name(), "guest":"Unicorn", "worker":"Rust"})
    }

    pub(crate) fn parameter_count(&self) -> usize {
        self.effect.parameters
    }

    pub(crate) fn outputs(&self) -> usize {
        self.effect.outputs
    }

    pub(crate) fn describe(&self) -> Result<Value, String> {
        Ok(json!({
            "architecture":self.arch.name(), "binary_sha256":self.identity,
            "unique_id":self.effect.id, "plugin_version":self.effect.version,
            "inputs":self.effect.inputs, "outputs":self.effect.outputs,
            "is_instrument":self.effect.flags & 256 != 0, "sample_rate":self.sample_rate,
            "block_size":self.block_size, "latency_frames":self.effect.latency,
            "parameters":self.parameter_info(None)?, "programs":self.effect.programs,
            "state_kind":if self.effect.chunks(){"chunk"}else{"parameters"},
            "native_editor_supported":false, "rosetta_used":false,
            "unresolved_imports":self.guest.borrow().missing,
        }))
    }

    pub(crate) fn get_parameter(&self, index: usize) -> Result<f32, String> {
        if index >= self.effect.parameters {
            return Err("Invalid VST2 parameter index".into());
        }
        let value = self
            .guest
            .borrow_mut()
            .call_f32(self.effect.getter, &[self.effect.address, index as u64])?;
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("Invalid normalized VST2 parameter from guest".into());
        }
        Ok(value)
    }

    pub(crate) fn set_parameter(&self, index: usize, value: f64) -> Result<(), String> {
        if index >= self.effect.parameters || !(0.0..=1.0).contains(&value) {
            return Err("Invalid VST2 parameter update".into());
        }
        self.guest.borrow_mut().call(
            self.effect.setter,
            &[self.effect.address, index as u64],
            Some(value as f32),
        )?;
        Ok(())
    }

    pub(crate) fn parameter_info(&self, indices: Option<&[usize]>) -> Result<Value, String> {
        let label = |opcode, index| -> Result<String, String> {
            let mut buffer = [0u8; 256];
            self.guest
                .borrow_mut()
                .cpu
                .write(self.scratch_start, &buffer)?;
            self.dispatch(opcode, index, 0, self.scratch_start, 0.0)?;
            self.guest
                .borrow()
                .cpu
                .read(self.scratch_start, &mut buffer)?;
            let size = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
            Ok(String::from_utf8_lossy(&buffer[..size]).into_owned())
        };
        let info = |index| -> Result<Value, String> {
            Ok(json!({"id":index,"value":self.get_parameter(index)?,
                "name":label(8,index)?,"units":label(6,index)?,"display":label(7,index)?}))
        };
        let values: Result<Vec<_>, _> = match indices {
            Some(indices) => indices.iter().copied().map(info).collect(),
            None => (0..self.effect.parameters).map(info).collect(),
        };
        Ok(Value::Array(values?))
    }

    pub(crate) fn process(&mut self, request: &Value, audio: &[u8]) -> Result<(), String> {
        let frames = request["frames"]
            .as_u64()
            .filter(|n| (1..=self.block_size as u64).contains(n))
            .ok_or("Invalid VST2 frame count")? as usize;
        let channel_bytes = frames * 4;
        if audio.len() != channel_bytes * self.effect.inputs || !finite_pcm(audio) {
            return Err("Invalid VST2 audio input".into());
        }
        if let Some(updates) = request.get("parameters") {
            for update in updates
                .as_array()
                .ok_or("Invalid VST2 parameter update list")?
            {
                let fields = update
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or("Invalid VST2 parameter pair")?;
                self.set_parameter(
                    numeric_index(&fields[0])?,
                    fields[1].as_f64().ok_or("Invalid VST2 parameter")?,
                )?;
            }
        }
        let mut scratch = Scratch {
            start: self.scratch_start,
            used: 0,
        };
        let guest = self.guest.get_mut();
        if let Some(events) = request.get("midi") {
            let events = events
                .as_array()
                .filter(|m| m.len() <= MAX_EVENTS)
                .ok_or("Invalid VST2 MIDI batch")?;
            if !events.is_empty() {
                let width = self.arch.pointer_size();
                let mut table = vec![0; width * 2];
                table[..4].copy_from_slice(&(events.len() as u32).to_le_bytes());
                for event in events {
                    let fields = event
                        .as_array()
                        .filter(|e| e.len() == 4)
                        .ok_or("Invalid VST2 MIDI event")?;
                    let value = |index: usize, maximum: u64| {
                        fields[index]
                            .as_u64()
                            .filter(|n| *n <= maximum)
                            .ok_or("Invalid VST2 MIDI event value")
                    };
                    let (offset, status, a, b) = (
                        value(0, frames as u64 - 1)?,
                        value(1, 0xef)?,
                        value(2, 127)?,
                        value(3, 127)?,
                    );
                    if status < 0x80 {
                        return Err("Invalid MIDI channel status".into());
                    }
                    let mut bytes = [0u8; 32];
                    bytes[0] = 1;
                    bytes[4] = 32;
                    bytes[8..12].copy_from_slice(&(offset as u32).to_le_bytes());
                    bytes[24..27].copy_from_slice(&[status as u8, a as u8, b as u8]);
                    encode_pointer(self.arch, scratch.put(&mut guest.cpu, &bytes)?, &mut table)?;
                }
                let address = scratch.put(&mut guest.cpu, &table)?;
                dispatch(guest, &self.effect, 25, 0, 0, address, 0.0)?;
            }
        }
        let inputs: Result<Vec<_>, _> = audio
            .chunks_exact(channel_bytes)
            .map(|c| scratch.put(&mut guest.cpu, c))
            .collect();
        let outputs: Result<Vec<_>, _> = (0..self.effect.outputs)
            .map(|_| scratch.put(&mut guest.cpu, &self.silence[..channel_bytes]))
            .collect();
        let (inputs, outputs) = (inputs?, outputs?);
        let in_table = scratch.pointers(&mut guest.cpu, self.arch, &inputs)?;
        let out_table = scratch.pointers(&mut guest.cpu, self.arch, &outputs)?;
        guest.process(
            self.effect.process,
            &[self.effect.address, in_table, out_table, frames as u64],
            frames,
        )?;
        self.output.resize(channel_bytes * outputs.len(), 0);
        for (address, channel) in outputs
            .into_iter()
            .zip(self.output.chunks_exact_mut(channel_bytes))
        {
            guest.cpu.read(address, channel)?;
        }
        if !finite_pcm(&self.output) {
            return Err("Non-finite VST2 guest output".into());
        }
        Ok(())
    }

    pub(crate) fn audio(&self) -> &[u8] {
        &self.output
    }

    pub(crate) fn save_state(&self) -> Result<Value, String> {
        if self.effect.chunks() {
            let width = self.arch.pointer_size();
            self.guest
                .borrow_mut()
                .cpu
                .write(self.scratch_start, &[0u8; 8][..width])?;
            let size = self.dispatch(23, 0, 0, self.scratch_start, 0.0)?;
            if !(1..=MAX_STATE as i64).contains(&size) {
                return Err("VST2 guest returned an invalid state chunk size".into());
            }
            let guest = self.guest.borrow();
            let address = pointer_value(&guest.cpu, width, self.scratch_start)?;
            let mut chunk = vec![0; size as usize];
            guest.cpu.read(address, &mut chunk)?;
            return Ok(
                json!({"version":1,"binary_sha256":self.identity,"kind":"chunk","data":STANDARD.encode(chunk)}),
            );
        }
        let program = if self.effect.programs > 0 {
            Some(self.dispatch(3, 0, 0, 0, 0.0)?)
        } else {
            None
        };
        let values: Result<Vec<_>, _> = (0..self.effect.parameters)
            .map(|index| self.get_parameter(index))
            .collect();
        Ok(
            json!({"version":1,"binary_sha256":self.identity,"kind":"parameters","program":program,"values":values?}),
        )
    }

    pub(crate) fn load_state(&self, state: &Value) -> Result<Value, String> {
        if state["version"] != 1 || state["binary_sha256"] != self.identity {
            return Err("State version or VST2 guest binary identity does not match".into());
        }
        if self.effect.chunks() && state["kind"] == "chunk" {
            let encoded = state["data"]
                .as_str()
                .filter(|s| s.len() <= MAX_STATE.div_ceil(3) * 4)
                .ok_or("Invalid VST2 encoded guest state")?;
            let chunk = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
            if chunk.is_empty() || chunk.len() > MAX_STATE {
                return Err("Invalid VST2 guest state size".into());
            }
            self.guest
                .borrow_mut()
                .cpu
                .write(self.scratch_start, &chunk)?;
            self.dispatch(24, 0, chunk.len() as u64, self.scratch_start, 0.0)?;
        } else if !self.effect.chunks() && state["kind"] == "parameters" {
            let values = state["values"]
                .as_array()
                .filter(|a| a.len() == self.effect.parameters)
                .ok_or("Invalid VST2 guest parameter state")?;
            let values: Result<Vec<_>, _> = values
                .iter()
                .map(|v| {
                    v.as_f64()
                        .filter(|n| (0.0..=1.0).contains(n))
                        .ok_or("Invalid VST2 guest parameter value")
                })
                .collect();
            let values = values?;
            if self.effect.programs > 0 {
                let program = state["program"]
                    .as_u64()
                    .filter(|n| *n < u64::from(self.effect.programs))
                    .ok_or("Invalid VST2 guest program")?;
                self.dispatch(2, 0, program, 0, 0.0)?;
            }
            for (index, value) in values.into_iter().enumerate() {
                self.set_parameter(index, value)?;
            }
        } else {
            return Err("VST2 guest state representation does not match the plug-in".into());
        }
        self.parameter_info(None)
    }

    pub(crate) fn editor_command(&self, operation: &str) -> Value {
        if operation == "hide_editor" {
            json!({"editor_open":false})
        } else {
            json!({"editor_open":false,"editor_error":"Original Mac editor requires the Mac editor worker"})
        }
    }

    pub(crate) fn pump_editor(&self) {}

    pub(crate) fn editor_open(&self) -> bool {
        false
    }
}

impl Session {
    pub(crate) fn close(mut self) -> Result<(), String> {
        self.shut_down()
    }

    fn shut_down(&mut self) -> Result<(), String> {
        // A guest trap can leave partial C++ state. Close the host-owned
        // resources when the emulator drops and never enter that guest again.
        if self.guest.get_mut().failed {
            return Ok(());
        }
        let lifecycle = [
            (std::mem::take(&mut self.started), 72),
            (std::mem::take(&mut self.active), 12),
            (std::mem::take(&mut self.opened), 1),
        ];
        for (enabled, opcode) in lifecycle {
            if enabled {
                self.dispatch(opcode, 0, 0, 0, 0.0)?;
            }
        }
        let guest = self.guest.get_mut();
        if !guest.calls.exit_handlers.is_empty() {
            let finalize = guest.calls.implemented["___cxa_finalize"];
            let deadline = Instant::now() + Duration::from_secs(2);
            for _ in 0..=4096 {
                guest
                    .call(finalize, &[0], None)
                    .map_err(|error| format!("VST2 guest exit handlers: {error}"))?;
                if guest.calls.exit_handlers.is_empty() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    break;
                }
            }
            guest.failed = true;
            return Err("VST2 guest exit handlers kept registering new callbacks".into());
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.shut_down();
    }
}
