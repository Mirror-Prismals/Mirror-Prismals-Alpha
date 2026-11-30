//! Windows VST2 discovery and process transport for the serialized plug-in host.
//! The JACK callback must never call this module.

use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

const MAX_JSON: usize = 8 * 1024 * 1024;
const MAX_AUDIO: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Architecture {
    X86,
    X64,
}

impl Architecture {
    pub(crate) fn inspect(path: &Path) -> std::io::Result<Option<Self>> {
        let mut file = File::open(path)?;
        let mut dos = [0; 64];
        file.read_exact(&mut dos)?;
        if &dos[..2] != b"MZ" {
            return Ok(None);
        }
        let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
        file.seek(SeekFrom::Start(offset.into()))?;
        let mut header = [0; 24];
        file.read_exact(&mut header)?;
        let characteristics = u16::from_le_bytes([header[22], header[23]]);
        if &header[..4] != b"PE\0\0" || characteristics & 0x2000 == 0 {
            return Ok(None);
        }
        Ok(match u16::from_le_bytes([header[4], header[5]]) {
            0x014c => Some(Self::X86),
            0x8664 => Some(Self::X64),
            _ => None,
        })
    }

    fn runtime_directory(self) -> &'static str {
        match self {
            Self::X86 => "python-x86",
            Self::X64 => "python-x64",
        }
    }

    fn native_worker(self) -> &'static str {
        match self {
            Self::X86 => "mirror-vst2-worker-x86.exe",
            Self::X64 => "mirror-vst2-worker-x64.exe",
        }
    }
}

pub(crate) struct Candidate {
    pub path: PathBuf,
    pub architecture: Architecture,
}

pub(crate) fn discover(user: &Path) -> Vec<Candidate> {
    let mut roots = vec![user.join("USER_VST2"), user.join("USER_PLUGINS")];
    for variable in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        let Some(programs) = std::env::var_os(variable).map(PathBuf::from) else {
            continue;
        };
        roots.extend([
            programs.join("VstPlugins"),
            programs.join("Steinberg/VstPlugins"),
            programs.join("Native Instruments/VSTPlugins 32 bit"),
            programs.join("Native Instruments/VSTPlugins 64 bit"),
        ]);
    }
    let mut visited = BTreeSet::new();
    let mut found = Vec::new();
    let mut directories: Vec<_> = roots.into_iter().map(|path| (path, 0)).collect();
    while let Some((directory, depth)) = directories.pop() {
        let Ok(directory) = directory.canonicalize() else {
            continue;
        };
        if !visited.insert(directory.clone()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if kind.is_dir() && depth < 8 && !extension.eq_ignore_ascii_case("vst3") {
                directories.push((path, depth + 1));
            } else if kind.is_file()
                && extension.eq_ignore_ascii_case("dll")
                && let Ok(Some(architecture)) = Architecture::inspect(&path)
            {
                found.push(Candidate { path, architecture });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

type Reply = Result<(Value, Vec<u8>), String>;

struct Request {
    id: u64,
    control: Vec<u8>,
    audio: Vec<u8>,
    reply: Sender<Reply>,
}

pub(crate) struct Worker {
    child: Child,
    io: Sender<Request>,
    sequence: u64,
    failed: bool,
}

impl Worker {
    pub(crate) fn start(root: &Path, architecture: Architecture) -> Result<Self, String> {
        let runtime = root.join("build/vst2-compat");
        let native = runtime.join(architecture.native_worker());
        let engine = std::env::var("MIRROR_VST2_ENGINE").unwrap_or_else(|_| "auto".into());
        let mut command = match engine.as_str() {
            "auto" if native.is_file() => Command::new(&native),
            "rust" if native.is_file() => Command::new(&native),
            "rust" => {
                return Err(format!(
                    "Missing Windows VST2 worker at {}",
                    native.display()
                ));
            }
            "auto" | "python" => Self::python_command(root, &runtime, architecture)?,
            _ => return Err("MIRROR_VST2_ENGINE must be auto, rust, or python".into()),
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Start Windows VST2 worker: {e}"))?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (io, queue) = mpsc::channel::<Request>();
        let thread = thread::Builder::new()
            .name("vst2-windows-pipe".into())
            .spawn(move || {
                while let Ok(request) = queue.recv() {
                    let result = exchange(&mut input, &mut output, &request);
                    let failed = result.is_err();
                    let _ = request.reply.send(result);
                    if failed {
                        break;
                    }
                }
            });
        if let Err(error) = thread {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.to_string());
        }
        Ok(Self {
            child,
            io,
            sequence: 0,
            failed: false,
        })
    }

    fn python_command(
        root: &Path,
        runtime: &Path,
        architecture: Architecture,
    ) -> Result<Command, String> {
        let override_name = match architecture {
            Architecture::X86 => "MIRROR_VST2_PYTHON_X86",
            Architecture::X64 => "MIRROR_VST2_PYTHON_X64",
        };
        let python = std::env::var_os(override_name)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                runtime
                    .join(architecture.runtime_directory())
                    .join("python.exe")
            });
        let script = root.join("Platform/Vst2Compat/worker.py");
        if !python.is_file() || !script.is_file() {
            return Err(format!(
                "Missing Windows VST2 worker runtime at {}",
                python.display()
            ));
        }
        let mut command = Command::new(python);
        command.arg("-c")
            .arg("import runpy,sys,pathlib; p=sys.argv[1]; sys.path.insert(0,str(pathlib.Path(p).parent)); runpy.run_path(p,run_name='__main__')")
            .arg(script);
        Ok(command)
    }

    pub(crate) fn request(
        &mut self,
        operation: &str,
        fields: Value,
        audio: Vec<u8>,
        timeout: Duration,
    ) -> Reply {
        if self.failed {
            return Err("Windows VST2 worker is no longer running".into());
        }
        self.sequence += 1;
        let mut fields = fields.as_object().cloned().ok_or("Invalid VST2 request")?;
        fields.insert("version".into(), json!(1));
        fields.insert("id".into(), json!(self.sequence));
        fields.insert("op".into(), json!(operation));
        let control = serde_json::to_vec(&fields).map_err(|e| e.to_string())?;
        if control.len() > MAX_JSON || audio.len() > MAX_AUDIO {
            return Err("VST2 worker request exceeds protocol limits".into());
        }
        let (reply, response) = mpsc::channel();
        let result = self
            .io
            .send(Request {
                id: self.sequence,
                control,
                audio,
                reply,
            })
            .map_err(|_| "Windows VST2 worker pipe closed".to_string())
            .and_then(|_| {
                response
                    .recv_timeout(timeout)
                    .map_err(|e| format!("Windows VST2 worker reply: {e}"))
            })
            .and_then(|result| result);
        if result.is_err() {
            self.stop();
        }
        result
    }

    fn stop(&mut self) {
        if !self.failed {
            self.failed = true;
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn exchange(input: &mut ChildStdin, output: &mut ChildStdout, request: &Request) -> Reply {
    let io_error = |e: std::io::Error| format!("Windows VST2 worker pipe: {e}");
    input
        .write_all(&(request.control.len() as u32).to_le_bytes())
        .map_err(io_error)?;
    input
        .write_all(&(request.audio.len() as u32).to_le_bytes())
        .map_err(io_error)?;
    input.write_all(&request.control).map_err(io_error)?;
    input.write_all(&request.audio).map_err(io_error)?;
    let mut sizes = [0; 8];
    output.read_exact(&mut sizes).map_err(io_error)?;
    let control = u32::from_le_bytes(sizes[..4].try_into().unwrap()) as usize;
    let audio = u32::from_le_bytes(sizes[4..].try_into().unwrap()) as usize;
    if !(1..=MAX_JSON).contains(&control) || audio > MAX_AUDIO {
        return Err("Invalid Windows VST2 worker response size".into());
    }
    let mut body = vec![0; control];
    output.read_exact(&mut body).map_err(io_error)?;
    let response: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if response["version"] != 1 || response["id"].as_u64() != Some(request.id) {
        return Err("Windows VST2 worker response identity mismatch".into());
    }
    if response["ok"] != true {
        return Err(response["error"]
            .as_str()
            .unwrap_or("Windows VST2 worker failed")
            .into());
    }
    let mut payload = vec![0; audio];
    output.read_exact(&mut payload).map_err(io_error)?;
    Ok((response["result"].clone(), payload))
}

const BLOCK: usize = 512;
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

struct Insert {
    row: Value,
    worker: Worker,
    rate: u32,
    inputs: usize,
    outputs: usize,
    held: [u8; 128],
}

#[derive(Default)]
pub(crate) struct Host {
    root: PathBuf,
    catalog: Vec<Candidate>,
    inserts: Vec<Insert>,
    next_id: u64,
    rate: Option<u32>,
}

impl Host {
    pub(crate) fn status(&self) -> Value {
        let catalog: Vec<_> = self
            .catalog
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let stem = entry.path.file_stem().unwrap_or_default().to_string_lossy();
                let bits = match entry.architecture {
                    Architecture::X86 => 32,
                    Architecture::X64 => 64,
                };
                json!({"index": index, "name": format!("{stem} ({bits}-bit)"), "format":"VST2",
                   "plugin_id": entry.path.to_string_lossy()})
            })
            .collect();
        json!({"available":true, "scanned":!self.root.as_os_str().is_empty(),
            "catalog":catalog, "inserts":self.inserts.iter().map(|entry| &entry.row).collect::<Vec<_>>()})
    }

    pub(crate) fn has_track(&self, track: &str, instrument_only: bool) -> bool {
        self.inserts.iter().any(|entry| {
            entry.row["track"] == track && (!instrument_only || entry.row["instrument"] == true)
        })
    }

    pub(crate) fn any(&self) -> bool {
        !self.inserts.is_empty()
    }

    pub(crate) fn latency(&self, track: &str, chain: &str) -> usize {
        if chain != "playback" {
            return 0;
        }
        self.inserts
            .iter()
            .filter(|entry| entry.row["track"] == track && entry.row["bypassed"] != true)
            .map(|entry| entry.row["latency_frames"].as_u64().unwrap_or(0) as usize)
            .sum()
    }

    pub(crate) fn command(&mut self, q: &Value) -> Result<Value, String> {
        match q["op"].as_str() {
            Some("scan") => {
                self.root = PathBuf::from(q["root"].as_str().ok_or("Missing plug-in host root")?);
                self.catalog = discover(Path::new(
                    q["user_root"].as_str().ok_or("Missing user library root")?,
                ));
            }
            Some("prepare_rate") => {
                self.rate = Some(
                    q["sample_rate"]
                        .as_u64()
                        .filter(|r| (8000..=384000).contains(r))
                        .ok_or("Invalid plug-in sample rate")? as u32,
                );
            }
            Some("add") => return self.add(q),
            Some("status" | "tick") => {}
            Some("hide") => {
                for entry in &mut self.inserts {
                    if entry.row["editor_open"] == true {
                        let _ = entry.editor_command("hide_editor");
                    }
                }
            }
            Some("remove" | "bypass" | "save" | "restore" | "toggle_editor") => {
                let index = self
                    .inserts
                    .iter()
                    .position(|entry| entry.row["id"] == q["id"])
                    .ok_or("Unknown Windows VST2 insert")?;
                let entry = &mut self.inserts[index];
                match q["op"].as_str().unwrap() {
                    "toggle_editor" => entry.editor_command("toggle_editor")?,
                    "remove" => {
                        let mut removed = self.inserts.remove(index);
                        let _ = removed.worker.request(
                            "close",
                            json!({}),
                            Vec::new(),
                            Duration::from_millis(500),
                        );
                    }
                    "bypass" => {
                        let bypassed = q["value"].as_bool().ok_or("Missing bypass state")?;
                        if bypassed && entry.row["instrument"] == true {
                            entry.release_notes()?;
                        }
                        entry.row["bypassed"] = json!(bypassed);
                    }
                    "save" => {
                        let (result, _) = entry.worker.request(
                            "save_state",
                            json!({}),
                            Vec::new(),
                            CONTROL_TIMEOUT,
                        )?;
                        return Ok(
                            json!({"state":serde_json::to_vec(&result["state"]).map_err(|e| e.to_string())?}),
                        );
                    }
                    "restore" => {
                        let state: Vec<u8> = serde_json::from_value(q["state"].clone())
                            .map_err(|e| e.to_string())?;
                        let state: Value =
                            serde_json::from_slice(&state).map_err(|e| e.to_string())?;
                        entry.worker.request(
                            "load_state",
                            json!({"state":state}),
                            Vec::new(),
                            CONTROL_TIMEOUT,
                        )?;
                    }
                    _ => unreachable!(),
                }
            }
            _ => return Err("This operation is unavailable for Windows VST2 inserts".into()),
        }
        Ok(self.status())
    }

    fn add(&mut self, q: &Value) -> Result<Value, String> {
        if q["chain"].as_str().unwrap_or("playback") != "playback" {
            return Err("Windows VST2 is available on playback inserts".into());
        }
        let index = q["index"]
            .as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .ok_or("Select a Windows VST2 plug-in")?;
        let entry = self
            .catalog
            .get(index)
            .ok_or("Unknown Windows VST2 plug-in")?;
        let track = q["track"]
            .as_str()
            .ok_or("Select a track before adding a plug-in")?;
        let rate = q["sample_rate"]
            .as_u64()
            .filter(|r| (8000..=384000).contains(r))
            .map(|r| r as u32)
            .or(self.rate)
            .unwrap_or(48000);
        let mut worker = Worker::start(&self.root, entry.architecture)?;
        let (info, _) = worker.request(
            "open",
            json!({"plugin":entry.path, "sample_rate":rate, "block_size":BLOCK}),
            Vec::new(),
            Duration::from_secs(15),
        )?;
        let instrument = info["is_instrument"] == true;
        if instrument && (q["track_kind"] != "midi" || self.has_track(track, true)) {
            return Err("Choose a MIDI track without an existing instrument".into());
        }
        let inputs = info["inputs"]
            .as_u64()
            .filter(|count| *count <= 2)
            .ok_or("Invalid VST2 input count")? as usize;
        let outputs = info["outputs"]
            .as_u64()
            .filter(|count| (1..=2).contains(count))
            .ok_or("Invalid VST2 output count")? as usize;
        let id = q["restore_id"]
            .as_u64()
            .unwrap_or_else(|| self.next_id.saturating_add(1));
        if id == 0 || self.inserts.iter().any(|entry| entry.row["id"] == id) {
            return Err("Invalid or duplicate Windows VST2 insert ID".into());
        }
        self.next_id = self.next_id.max(id);
        let row = json!({"id":id, "plugin_id":entry.path, "track":track, "chain":"playback",
            "name":self.status()["catalog"][index]["name"], "format":"VST2", "owner_kind":q["track_kind"],
            "instrument":instrument, "stock":false, "available":true, "bypassed":false,
            "latency_frames":info["latency_frames"], "native_editor_supported":info["native_editor_supported"],
            "editor_open":false});
        self.inserts.push(Insert {
            row,
            worker,
            rate,
            inputs,
            outputs,
            held: [0; 128],
        });
        let mut status = self.status();
        status["insert"] = json!(id);
        Ok(status)
    }

    pub(crate) fn process(
        &mut self,
        track: &str,
        pcm: &mut [[f32; 2]],
        rate: u32,
        held: &[f32; 128],
        reset: bool,
    ) -> Result<(), String> {
        for entry in self
            .inserts
            .iter_mut()
            .filter(|entry| entry.row["track"] == track && entry.row["bypassed"] != true)
        {
            if entry.rate != rate {
                return Err("Windows VST2 insert sample rate changed. Reload the insert at the current rate.".into());
            }
            if entry.row["available"] != true {
                if entry.row["instrument"] == true {
                    pcm.fill([0.; 2]);
                }
                continue;
            }
            if let Err(error) = entry.process(pcm, held, reset) {
                entry.row["available"] = json!(false);
                entry.row["unavailable_reason"] = json!(error);
                if entry.row["instrument"] == true {
                    pcm.fill([0.; 2]);
                }
                eprintln!("Windows VST2 worker: {error}");
            }
        }
        Ok(())
    }
}

impl Insert {
    fn editor_command(&mut self, operation: &str) -> Result<(), String> {
        let (result, _) = self
            .worker
            .request(operation, json!({}), Vec::new(), CONTROL_TIMEOUT)?;
        self.row["editor_open"] = result["editor_open"].clone();
        if let Some(error) = result["editor_error"].as_str() {
            return Err(error.into());
        }
        Ok(())
    }

    fn release_notes(&mut self) -> Result<(), String> {
        self.process(&mut [[0.; 2]], &[0.; 128], true)
    }

    fn process(
        &mut self,
        pcm: &mut [[f32; 2]],
        held: &[f32; 128],
        reset: bool,
    ) -> Result<(), String> {
        let mut midi = Vec::new();
        if self.row["instrument"] == true {
            for (note, velocity) in held.iter().enumerate() {
                let previous = self.held[note];
                let current = (velocity.clamp(0., 1.) * 127.).round() as u8;
                if previous != 0 && (reset || current == 0) {
                    midi.push([0, 0x80, note as u8, 0]);
                }
                if current != 0 && (reset || previous == 0) {
                    midi.push([0, 0x90, note as u8, current]);
                }
                self.held[note] = current;
            }
        }
        for chunk in pcm.chunks_mut(BLOCK) {
            let mut input = Vec::with_capacity(chunk.len() * self.inputs * 4);
            for channel in 0..self.inputs {
                for sample in chunk.iter() {
                    input.extend_from_slice(&sample[channel].to_le_bytes());
                }
            }
            let (_, output) = self.worker.request(
                "process",
                json!({"frames":chunk.len(), "midi":midi}),
                input,
                Duration::from_millis(500),
            )?;
            let frames = chunk.len();
            if output.len() != frames * self.outputs * 4 {
                return Err("Windows VST2 returned the wrong audio block size".into());
            }
            for (i, sample) in chunk.iter_mut().enumerate() {
                let at = |channel: usize| {
                    let start = (channel * frames + i) * 4;
                    f32::from_le_bytes(output[start..start + 4].try_into().unwrap())
                };
                *sample = [at(0), at(self.outputs - 1)];
            }
            midi.clear();
        }
        Ok(())
    }
}
