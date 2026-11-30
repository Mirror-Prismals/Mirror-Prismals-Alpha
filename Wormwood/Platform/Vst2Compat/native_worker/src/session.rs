use crate::editor::{self, Editor};
use base64::{Engine, engine::general_purpose::STANDARD};
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs::File,
    io::{Read, Seek, SeekFrom},
    mem::{align_of, offset_of, size_of},
    path::Path,
    ptr::{self, NonNull},
    slice,
    sync::atomic::{AtomicU32, Ordering},
};

const MAX_EVENTS: usize = 1024;
const MAX_PARAMETERS: u64 = 4096;
const MAX_STATE: usize = 4 * 1024 * 1024;
const EFFECT_MAGIC: i32 = 0x56737450;
const HAS_EDITOR: i32 = 1;
const PROGRAM_CHUNKS: i32 = 1 << 5;
const IS_SYNTH: i32 = 1 << 8;
const POINTER_64: bool = size_of::<usize>() == 8;
const PE_MACHINE: u16 = if POINTER_64 { 0x8664 } else { 0x014c };
const ARCHITECTURE: &str = if POINTER_64 { "x86_64" } else { "i386" };

// One plug-in per process. The callbacks can also be called on a thread
// created by the plug-in, so the published audio configuration is atomic.
static SAMPLE_RATE: AtomicU32 = AtomicU32::new(0);
static BLOCK_SIZE: AtomicU32 = AtomicU32::new(0);

type Dispatch = unsafe extern "C" fn(*mut Effect, i32, i32, isize, *mut c_void, f32) -> isize;
type Process = unsafe extern "C" fn(*mut Effect, *mut *mut f32, *mut *mut f32, i32);
type ProcessDouble = unsafe extern "C" fn(*mut Effect, *mut *mut f64, *mut *mut f64, i32);
type SetParameter = unsafe extern "C" fn(*mut Effect, i32, f32);
type GetParameter = unsafe extern "C" fn(*mut Effect, i32) -> f32;
type Entry = unsafe extern "C" fn(Dispatch) -> *mut Effect;

// See Audio/Plugins/native/Host/Vst2Abi.h for the VST2 layout. These are
// native Windows C calls, including cdecl on i386. The plug-in owns Effect.
#[repr(C)]
struct Effect {
    magic: i32,
    dispatcher: Option<Dispatch>,
    process: Option<Process>,
    set_parameter: Option<SetParameter>,
    get_parameter: Option<GetParameter>,
    programs: i32,
    parameters: i32,
    inputs: i32,
    outputs: i32,
    flags: i32,
    reserved1: isize,
    reserved2: isize,
    delay: i32,
    qualities1: i32,
    qualities2: i32,
    ratio: f32,
    object: *mut c_void,
    user: *mut c_void,
    unique_id: i32,
    version: i32,
    process_replacing: Option<Process>,
    process_double_replacing: Option<ProcessDouble>,
    future: [u8; 56],
}

#[derive(Clone, Copy)]
#[repr(C)]
struct MidiEvent {
    kind: i32,
    size: i32,
    offset: i32,
    flags: i32,
    length: i32,
    start: i32,
    data: [u8; 4],
    reserved: [u8; 4],
}

#[repr(C)]
struct Events {
    count: i32,
    reserved: isize,
    events: [*mut MidiEvent; MAX_EVENTS],
}

const _: () = {
    assert!(cfg!(target_endian = "little"));
    assert!(size_of::<Effect>() == if POINTER_64 { 192 } else { 144 });
    assert!(offset_of!(Effect, parameters) == if POINTER_64 { 44 } else { 24 });
    assert!(offset_of!(Effect, process_replacing) == if POINTER_64 { 120 } else { 80 });
    assert!(size_of::<MidiEvent>() == 32);
    assert!(offset_of!(Events, events) == if POINTER_64 { 16 } else { 8 });
};

#[repr(i32)]
enum Opcode {
    Open = 0,
    Close = 1,
    SetProgram = 2,
    GetProgram = 3,
    GetParameterUnits = 6,
    GetParameterDisplay = 7,
    GetParameterName = 8,
    SetSampleRate = 10,
    SetBlockSize = 11,
    MainsChanged = 12,
    GetChunk = 23,
    SetChunk = 24,
    ProcessEvents = 25,
    StartProcess = 71,
    StopProcess = 72,
}

unsafe extern "C" fn host_callback(
    _effect: *mut Effect,
    opcode: i32,
    index: i32,
    value: isize,
    _pointer: *mut c_void,
    _opt: f32,
) -> isize {
    match opcode {
        1 => 2400,
        15 => isize::from(editor::request_resize(index, value)),
        16 => SAMPLE_RATE.load(Ordering::Relaxed) as isize,
        17 => BLOCK_SIZE.load(Ordering::Relaxed) as isize,
        _ => 0,
    }
}

fn binary_identity(path: &Path) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
    {
        return Err("Expected a Windows VST2 DLL".into());
    }
    let mut file = File::open(path).map_err(|error| format!("Open VST2 DLL: {error}"))?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)
        .map_err(|error| format!("Read VST2 DOS header: {error}"))?;
    if &dos[..2] != b"MZ" {
        return Err("Expected a Windows PE DLL".into());
    }
    let pe_offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(u64::from(pe_offset)))
        .map_err(|error| error.to_string())?;
    let mut pe_header = [0; 6];
    file.read_exact(&mut pe_header)
        .map_err(|error| format!("Read VST2 PE header: {error}"))?;
    if &pe_header[..4] != b"PE\0\0"
        || u16::from_le_bytes([pe_header[4], pe_header[5]]) != PE_MACHINE
    {
        return Err("VST2 DLL and Windows worker bitness must match".into());
    }
    file.rewind().map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|error| format!("Hash VST2 DLL: {error}"))?;
    Ok(format!("{:x}", hasher.finalize()))
}

struct Plugin {
    effect: NonNull<Effect>,
    dispatch: Dispatch,
    process: Process,
    set_parameter: Option<SetParameter>,
    get_parameter: Option<GetParameter>,
    programs: i32,
    parameters: usize,
    inputs: usize,
    outputs: usize,
    flags: i32,
    unique_id: i32,
    version: i32,
    _library: Library,
}

impl Plugin {
    fn load(path: &Path) -> Result<Self, String> {
        // Search the supplied DLL's folder for adjacent dependencies as well as
        // the normal safe Windows locations. Loading executes plug-in code.
        let library = unsafe {
            Library::load_with_flags(
                path,
                LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )
        }
        .map_err(|error| format!("Load VST2 DLL: {error}"))?;
        // The named exports have VST2's cdecl entry signature. The DLL must be
        // a supported, trusted plug-in. The worker owns it until after effClose.
        let effect = unsafe {
            let entry = library
                .get::<Entry>(b"VSTPluginMain\0")
                .or_else(|_| library.get::<Entry>(b"main\0"))
                .map_err(|error| format!("Find VST2 entry point: {error}"))?;
            let pointer = entry(host_callback);
            NonNull::new(pointer)
                .filter(|pointer| pointer.as_ptr().addr() % align_of::<Effect>() == 0)
                .ok_or("DLL did not return a valid VST2 effect")?
        };
        // Read only the fields the ABI requires. A legacy plug-in can leave
        // unused or reserved fields uninitialized, so don't borrow all of Effect.
        unsafe {
            let fields = effect.as_ptr();
            if (*fields).magic != EFFECT_MAGIC {
                return Err("DLL did not return a valid VST2 effect".into());
            }
            let dispatch = (*fields)
                .dispatcher
                .ok_or("VST2 plug-in is missing its dispatcher")?;
            let process = (*fields)
                .process_replacing
                .ok_or("VST2 plug-in is missing processReplacing")?;
            let inputs = (*fields).inputs;
            let outputs = (*fields).outputs;
            let parameters = (*fields).parameters;
            let programs = (*fields).programs;
            if !(0..=2).contains(&inputs)
                || !(1..=2).contains(&outputs)
                || !(0..=MAX_PARAMETERS as i32).contains(&parameters)
                || programs < 0
            {
                return Err("Unsupported VST2 channels, parameters, or programs".into());
            }
            Ok(Self {
                effect,
                dispatch,
                process,
                set_parameter: (*fields).set_parameter,
                get_parameter: (*fields).get_parameter,
                programs,
                parameters: parameters as usize,
                inputs: inputs as usize,
                outputs: outputs as usize,
                flags: (*fields).flags,
                unique_id: (*fields).unique_id,
                version: (*fields).version,
                _library: library,
            })
        }
    }

    fn dispatch(
        &self,
        opcode: Opcode,
        index: i32,
        value: isize,
        pointer: *mut c_void,
        opt: f32,
    ) -> isize {
        // See the caller for each opcode's pointer and lifetime contract.
        unsafe {
            (self.dispatch)(
                self.effect.as_ptr(),
                opcode as i32,
                index,
                value,
                pointer,
                opt,
            )
        }
    }

    fn dispatch_editor(&self, opcode: i32, pointer: *mut c_void) -> isize {
        // The editor owns its HWND/rect storage on this same worker thread.
        unsafe { (self.dispatch)(self.effect.as_ptr(), opcode, 0, 0, pointer, 0.) }
    }

    fn lifecycle(&self, opcode: Opcode, value: isize, opt: f32) {
        self.dispatch(opcode, 0, value, ptr::null_mut(), opt);
    }
}

pub(crate) struct Session {
    plugin: Plugin,
    editor: Editor,
    title: String,
    identity: String,
    rate: f64,
    block_size: usize,
    input: Vec<f32>,
    output: Vec<f32>,
    events: Box<Events>,
    midi: Vec<MidiEvent>,
}

impl Session {
    pub(crate) fn open(request: &Value) -> Result<Self, String> {
        let path = request["plugin"]
            .as_str()
            .ok_or("Expected a Windows VST2 plug-in path")?;
        let path = Path::new(path)
            .canonicalize()
            .map_err(|error| format!("Resolve VST2 path: {error}"))?;
        let identity = binary_identity(&path)?;
        let rate = request["sample_rate"]
            .as_f64()
            .filter(|rate| (8000. ..=384000.).contains(rate))
            .ok_or("Invalid VST2 sample rate")?;
        let block_size = request["block_size"]
            .as_u64()
            .filter(|size| (1..=8192).contains(size))
            .ok_or("Invalid VST2 block size")? as usize;
        SAMPLE_RATE.store(rate as u32, Ordering::Relaxed);
        BLOCK_SIZE.store(block_size as u32, Ordering::Relaxed);
        let plugin = Plugin::load(&path)?;
        let input = Vec::with_capacity(block_size * plugin.inputs);
        let output = Vec::with_capacity(block_size * plugin.outputs);
        let title = format!(
            "{} · Mirror VST2",
            path.file_stem().unwrap_or_default().to_string_lossy()
        );
        plugin.lifecycle(Opcode::Open, 0, 0.);
        plugin.lifecycle(Opcode::SetSampleRate, 0, rate as f32);
        plugin.lifecycle(Opcode::SetBlockSize, block_size as isize, 0.);
        plugin.lifecycle(Opcode::MainsChanged, 1, 0.);
        plugin.lifecycle(Opcode::StartProcess, 0, 0.);
        Ok(Self {
            plugin,
            editor: Editor::default(),
            title,
            identity,
            rate,
            block_size,
            input,
            output,
            events: Box::new(Events {
                count: 0,
                reserved: 0,
                events: [ptr::null_mut(); MAX_EVENTS],
            }),
            midi: Vec::with_capacity(MAX_EVENTS),
        })
    }

    pub(crate) fn diagnostics(&self) -> Value {
        json!({ "architecture": ARCHITECTURE })
    }

    pub(crate) fn parameter_count(&self) -> usize {
        self.plugin.parameters
    }

    pub(crate) fn outputs(&self) -> usize {
        self.plugin.outputs
    }

    pub(crate) fn describe(&self) -> Result<Value, String> {
        // initialDelay is set by the plug-in during initialization.
        let latency_frames = unsafe { (*self.plugin.effect.as_ptr()).delay.max(0) };
        Ok(json!({
            "architecture": ARCHITECTURE, "binary_sha256": self.identity,
            "unique_id": self.plugin.unique_id, "plugin_version": self.plugin.version,
            "inputs": self.plugin.inputs, "outputs": self.plugin.outputs,
            "is_instrument": self.plugin.flags & IS_SYNTH != 0,
            "sample_rate": self.rate, "block_size": self.block_size, "latency_frames": latency_frames,
            "parameters": self.parameter_info(None)?, "programs": self.plugin.programs,
            "state_kind": if self.plugin.flags & PROGRAM_CHUNKS != 0 { "chunk" } else { "parameters" },
            "native_editor_supported": self.plugin.flags & HAS_EDITOR != 0,
        }))
    }

    pub(crate) fn get_parameter(&self, index: usize) -> Result<f32, String> {
        let getter = self
            .plugin
            .get_parameter
            .filter(|_| index < self.parameter_count())
            .ok_or("Invalid VST2 parameter index")?;
        let value = unsafe { getter(self.plugin.effect.as_ptr(), index as i32) };
        Ok(if value.is_finite() {
            value.clamp(0., 1.)
        } else {
            0.
        })
    }

    pub(crate) fn set_parameter(&self, index: usize, value: f64) -> Result<(), String> {
        let setter = self
            .plugin
            .set_parameter
            .filter(|_| index < self.parameter_count() && (0. ..=1.).contains(&value))
            .ok_or("Invalid VST2 parameter update")?;
        unsafe { setter(self.plugin.effect.as_ptr(), index as i32, value as f32) };
        Ok(())
    }

    pub(crate) fn parameter_info(&self, indices: Option<&[usize]>) -> Result<Value, String> {
        let get_info = |index| {
            let value = self.get_parameter(index)?;
            let label = |opcode| {
                let mut buffer = [0_u8; 256];
                self.plugin
                    .dispatch(opcode, index as i32, 0, buffer.as_mut_ptr().cast(), 0.);
                let length = buffer
                    .iter()
                    .position(|&byte| byte == 0)
                    .unwrap_or(buffer.len());
                String::from_utf8_lossy(&buffer[..length]).into_owned()
            };
            Ok(json!({
                "id": index, "value": value,
                "name": label(Opcode::GetParameterName),
                "units": label(Opcode::GetParameterUnits),
                "display": label(Opcode::GetParameterDisplay),
            }))
        };
        let parameters: Result<Vec<_>, String> = match indices {
            Some(indices) => indices.iter().copied().map(get_info).collect(),
            None => (0..self.parameter_count()).map(get_info).collect(),
        };
        Ok(Value::Array(parameters?))
    }

    pub(crate) fn process(&mut self, request: &Value, audio: &[u8]) -> Result<(), String> {
        let frames = request["frames"]
            .as_u64()
            .filter(|frames| (1..=self.block_size as u64).contains(frames))
            .ok_or("Invalid VST2 audio frame count")? as usize;
        if audio.len() != frames * self.plugin.inputs * size_of::<f32>() {
            return Err("Invalid VST2 audio payload size".into());
        }
        self.input.clear();
        for sample in audio.chunks_exact(4) {
            let value = f32::from_le_bytes(sample.try_into().unwrap());
            if !value.is_finite() {
                return Err("Non-finite input audio".into());
            }
            self.input.push(value);
        }
        if let Some(updates) = request.get("parameters") {
            let updates = updates.as_array().ok_or("Invalid VST2 parameter updates")?;
            for update in updates {
                let update = update
                    .as_array()
                    .filter(|fields| fields.len() == 2)
                    .ok_or("Invalid VST2 parameter update")?;
                self.set_parameter(
                    parameter_index(&update[0])?,
                    update[1].as_f64().ok_or("Invalid VST2 parameter value")?,
                )?;
            }
        }
        self.midi.clear();
        if let Some(events) = request.get("midi") {
            let events = events
                .as_array()
                .filter(|events| events.len() <= MAX_EVENTS)
                .ok_or("Invalid VST2 MIDI event count")?;
            for event in events {
                let fields = event
                    .as_array()
                    .filter(|fields| fields.len() == 4)
                    .ok_or("Invalid VST2 MIDI event")?;
                let field = |i: usize, min, max| {
                    fields[i]
                        .as_u64()
                        .filter(|value| (min..=max).contains(value))
                        .ok_or("Invalid VST2 MIDI event")
                };
                self.midi.push(MidiEvent {
                    kind: 1,
                    size: size_of::<MidiEvent>() as i32,
                    offset: field(0, 0, frames as u64 - 1)? as i32,
                    flags: 0,
                    length: 0,
                    start: 0,
                    data: [
                        field(1, 128, 255)? as u8,
                        field(2, 0, 127)? as u8,
                        field(3, 0, 127)? as u8,
                        0,
                    ],
                    reserved: [0; 4],
                });
            }
        }
        if !self.midi.is_empty() {
            self.events.count = self.midi.len() as i32;
            for (slot, event) in self.events.events.iter_mut().zip(&mut self.midi) {
                *slot = event;
            }
            self.plugin.dispatch(
                Opcode::ProcessEvents,
                0,
                0,
                ptr::from_mut(self.events.as_mut()).cast(),
                0.,
            );
        }
        // Pack adjacent channel planes and retain the allocation across calls.
        // Zero output just like the Python worker for partial-writing effects.
        self.output.resize(frames * self.plugin.outputs, 0.);
        self.output.fill(0.);
        let mut inputs = [ptr::null_mut(); 2];
        let mut outputs = [ptr::null_mut(); 2];
        for (slot, plane) in inputs.iter_mut().zip(self.input.chunks_exact_mut(frames)) {
            *slot = plane.as_mut_ptr();
        }
        for (slot, plane) in outputs.iter_mut().zip(self.output.chunks_exact_mut(frames)) {
            *slot = plane.as_mut_ptr();
        }
        // These pointers exclusively borrow live planes for this call. MIDI
        // storage stays valid for the duration of processReplacing as well.
        unsafe {
            (self.plugin.process)(
                self.plugin.effect.as_ptr(),
                inputs.as_mut_ptr(),
                outputs.as_mut_ptr(),
                frames as i32,
            );
        }
        if self.output.iter().any(|sample| !sample.is_finite()) {
            return Err("Non-finite plug-in audio".into());
        }
        Ok(())
    }

    pub(crate) fn audio(&self) -> &[u8] {
        // Windows x86/x86_64 f32 already uses the little-endian wire format.
        // u8 has alignment one and the copied slice cannot outlive the buffer.
        unsafe {
            slice::from_raw_parts(
                self.output.as_ptr().cast(),
                size_of_val(self.output.as_slice()),
            )
        }
    }

    pub(crate) fn save_state(&self) -> Result<Value, String> {
        let plugin = &self.plugin;
        if plugin.flags & PROGRAM_CHUNKS != 0 {
            for scope in [0, 1] {
                let mut pointer = ptr::null_mut::<u8>();
                let size = plugin.dispatch(
                    Opcode::GetChunk,
                    scope,
                    0,
                    ptr::from_mut(&mut pointer).cast(),
                    0.,
                );
                if !pointer.is_null() && (1..=MAX_STATE as isize).contains(&size) {
                    // VST2 owns the returned chunk until a subsequent call.
                    let bytes = unsafe { slice::from_raw_parts(pointer, size as usize) };
                    return Ok(json!({
                        "version": 1, "binary_sha256": self.identity,
                        "kind": "chunk", "scope": scope, "data": STANDARD.encode(bytes),
                    }));
                }
            }
        }
        let program = (plugin.programs > 0)
            .then(|| plugin.dispatch(Opcode::GetProgram, 0, 0, ptr::null_mut(), 0.));
        let values = (0..plugin.parameters)
            .map(|index| self.get_parameter(index))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(json!({
            "version": 1, "binary_sha256": self.identity, "kind": "parameters",
            "program": program, "values": values,
        }))
    }

    pub(crate) fn load_state(&self, state: &Value) -> Result<Value, String> {
        if state["version"] != 1 || state["binary_sha256"].as_str() != Some(&self.identity) {
            return Err("State is incompatible with this VST2 DLL".into());
        }
        let plugin = &self.plugin;
        match state["kind"].as_str() {
            Some("chunk") if plugin.flags & PROGRAM_CHUNKS != 0 => {
                let encoded = state["data"]
                    .as_str()
                    .filter(|data| data.len() <= MAX_STATE.div_ceil(3) * 4)
                    .ok_or("Invalid or oversized VST2 state chunk")?;
                let mut bytes = STANDARD
                    .decode(encoded)
                    .map_err(|_| "Invalid VST2 state encoding")?;
                if !(1..=MAX_STATE).contains(&bytes.len()) {
                    return Err("Invalid VST2 state chunk size".into());
                }
                let scope = state
                    .get("scope")
                    .map_or(Some(0), Value::as_i64)
                    .filter(|scope| (0..=1).contains(scope))
                    .ok_or("Invalid VST2 chunk scope")?;
                plugin.dispatch(
                    Opcode::SetChunk,
                    scope as i32,
                    bytes.len() as isize,
                    bytes.as_mut_ptr().cast(),
                    0.,
                );
            }
            Some("parameters") => {
                let parameters = state["values"]
                    .as_array()
                    .filter(|values| values.len() == plugin.parameters)
                    .ok_or("Invalid VST2 parameter state")?;
                if plugin.programs > 0 {
                    let program = state["program"]
                        .as_i64()
                        .filter(|program| (0..i64::from(plugin.programs)).contains(program))
                        .ok_or("Invalid VST2 program")?;
                    plugin.lifecycle(Opcode::SetProgram, program as isize, 0.);
                }
                for (index, value) in parameters.iter().enumerate() {
                    self.set_parameter(
                        index,
                        value.as_f64().ok_or("Invalid VST2 parameter value")?,
                    )?;
                }
            }
            _ => return Err("State representation is incompatible with this VST2 DLL".into()),
        }
        self.parameter_info(None)
    }

    pub(crate) fn editor_command(&mut self, operation: &str) -> Value {
        let plugin = &self.plugin;
        let dispatch = |opcode, pointer| plugin.dispatch_editor(opcode, pointer);
        if operation == "hide_editor" {
            self.editor.hide(dispatch);
            return json!({ "editor_open": false });
        }
        if plugin.flags & HAS_EDITOR == 0 {
            return json!({ "editor_open": false, "editor_error": "This VST2 plug-in has no native editor" });
        }
        match self.editor.toggle(&self.title, dispatch) {
            Ok(open) => json!({ "editor_open": open }),
            Err(error) => json!({ "editor_open": false, "editor_error": error }),
        }
    }

    pub(crate) fn pump_editor(&mut self) {
        if self.editor_open() {
            let plugin = &self.plugin;
            self.editor
                .pump(|opcode, pointer| plugin.dispatch_editor(opcode, pointer));
        }
    }

    pub(crate) fn editor_open(&self) -> bool {
        self.editor.is_open()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let plugin = &self.plugin;
        self.editor
            .hide(|opcode, pointer| plugin.dispatch_editor(opcode, pointer));
        plugin.lifecycle(Opcode::StopProcess, 0, 0.);
        plugin.lifecycle(Opcode::MainsChanged, 0, 0.);
        plugin.lifecycle(Opcode::Close, 0, 0.);
    }
}

fn parameter_index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .ok_or_else(|| "Invalid VST2 parameter index".into())
}
