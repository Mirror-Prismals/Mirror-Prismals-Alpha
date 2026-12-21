//! One VST2 plug-in per process. Each platform session owns its plug-in and
//! executes audio and control calls on the worker's owner thread.
#[cfg(windows)]
mod editor;
#[cfg(target_os = "macos")]
mod macos;
mod protocol_io;
#[cfg(windows)]
mod session;

#[cfg(target_os = "macos")]
use macos::session::Session;
use protocol_io::protocol_output;
use serde_json::{Value, json};
#[cfg(windows)]
use session::Session;
use std::{
    io::{self, BufReader, BufWriter, Read, Write},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

const VERSION: u64 = 1;
const MAX_JSON: usize = 8 * 1024 * 1024;
const MAX_AUDIO: usize = 1024 * 1024;
const EDITOR_PUMP: Duration = Duration::from_millis(15);

struct Request {
    control: Value,
    audio: Vec<u8>,
}

fn receive(input: &mut impl Read) -> Result<Option<Request>, String> {
    let mut header = [0u8; 8];
    if input.read(&mut header[..1]).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    input
        .read_exact(&mut header[1..])
        .map_err(|e| e.to_string())?;
    let control_len = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let audio_len = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if !(1..=MAX_JSON).contains(&control_len) || audio_len > MAX_AUDIO {
        return Err("Invalid VST2 worker message size".into());
    }
    let mut control = vec![0; control_len];
    input.read_exact(&mut control).map_err(|e| e.to_string())?;
    let control: Value = serde_json::from_slice(&control).map_err(|e| e.to_string())?;
    if !control.is_object() {
        return Err("VST2 worker control must be an object".into());
    }
    let mut audio = vec![0; audio_len];
    input.read_exact(&mut audio).map_err(|e| e.to_string())?;
    Ok(Some(Request { control, audio }))
}

fn send(output: &mut impl Write, message: &Value, audio: &[u8]) -> Result<(), String> {
    let control = serde_json::to_vec(message).map_err(|e| e.to_string())?;
    if control.len() > MAX_JSON || audio.len() > MAX_AUDIO {
        return Err("VST2 worker reply exceeds protocol limits".into());
    }
    let mut header = [0u8; 8];
    header[..4].copy_from_slice(&(control.len() as u32).to_le_bytes());
    header[4..].copy_from_slice(&(audio.len() as u32).to_le_bytes());
    output
        .write_all(&header)
        .and_then(|()| output.write_all(&control))
        .and_then(|()| output.write_all(audio))
        .and_then(|()| output.flush())
        .map_err(|e| e.to_string())
}

#[derive(Default)]
struct Worker {
    session: Option<Session>,
    metadata: Option<usize>,
}

impl Worker {
    fn operate(
        &mut self,
        request: &Request,
        id: u64,
        output: &mut impl Write,
    ) -> Result<bool, String> {
        let control = &request.control;
        if control["version"].as_u64() != Some(VERSION) {
            return Err("Invalid VST2 worker protocol version".into());
        }
        let op = control["op"]
            .as_str()
            .ok_or("Missing VST2 worker operation")?;
        if op != "process" && !request.audio.is_empty() {
            return Err("Only process requests accept audio payloads".into());
        }
        let mut audio = &[][..];
        let result = if op == "open" {
            if self.session.is_some() {
                return Err("Worker already owns a plug-in".into());
            }
            let start = Instant::now();
            let session = Session::open(control)?;
            let mut result = session.describe()?;
            self.session = Some(session);
            result["startup_seconds"] = json!(start.elapsed().as_secs_f64());
            result
        } else if op == "close" {
            let session = self.session.take().ok_or("Worker must be opened first")?;
            #[cfg(target_os = "macos")]
            session.close()?;
            #[cfg(windows)]
            drop(session);
            json!({})
        } else {
            let session = self.session.as_mut().ok_or("Worker must be opened first")?;
            match op {
                "parameters" => {
                    if let Some(index) = control.get("index") {
                        let index = index.as_u64().and_then(|i|usize::try_from(i).ok())
                            .filter(|i|*i<session.parameter_count()).ok_or("Invalid parameter index")?;
                        json!({"parameters":[{"id":index,"value":session.get_parameter(index)?}]})
                    } else {
                        json!({"parameters": session.parameter_info(None)?})
                    }
                }
                "set_parameter" => {
                    let index = control["index"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or("Invalid parameter index")?;
                    let value = control["value"].as_f64().ok_or("Invalid parameter value")?;
                    session.set_parameter(index, value)?;
                    json!({"value": session.get_parameter(index)?})
                }
                "save_state" => json!({"state": session.save_state()?}),
                "load_state" => json!({"parameters": session.load_state(&control["state"])?}),
                "toggle_editor" | "hide_editor" => session.editor_command(op),
                "process" => {
                    let start = Instant::now();
                    session.process(control, &request.audio)?;
                    let seconds = start.elapsed().as_secs_f64();
                    audio = session.audio();
                    let mut result = json!({
                        "process_seconds": seconds,
                        "frames": control["frames"],
                        "channels": session.outputs()
                    });
                    if control["parameter_metadata"] == true {
                        if control["parameters"]
                            .as_array()
                            .is_some_and(|params| !params.is_empty())
                        {
                            self.metadata = Some(0);
                        }
                        if let Some(index) =
                            self.metadata.filter(|&n| n < session.parameter_count())
                        {
                            result["parameter_info"] =
                                session.parameter_info(Some(&[index]))?[0].clone();
                            self.metadata =
                                (index + 1 < session.parameter_count()).then_some(index + 1);
                        }
                    }
                    result
                }
                _ => return Err("Unknown VST2 worker operation".into()),
            }
        };
        send(
            output,
            &json!({"version":VERSION, "id":id, "ok":true, "result":result}),
            audio,
        )?;
        Ok(op != "close")
    }

    fn run(&mut self, output: &mut impl Write) -> Result<(), String> {
        let (send_request, requests) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("vst2-pipe-reader".into())
            .spawn(move || {
                let mut input = BufReader::new(io::stdin().lock());
                loop {
                    let request = receive(&mut input);
                    let done = !matches!(request, Ok(Some(_)));
                    if send_request.send(request).is_err() || done {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        loop {
            if let Some(session) = &mut self.session {
                session.pump_editor();
            }
            let message = if self.session.as_ref().is_some_and(Session::editor_open) {
                match requests.recv_timeout(EDITOR_PUMP) {
                    Ok(request) => request,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            } else {
                match requests.recv() {
                    Ok(request) => request,
                    Err(_) => return Ok(()),
                }
            };
            let (id, result) = match message {
                Ok(None) => return Ok(()),
                Err(error) => (None, Err(error)),
                Ok(Some(request)) => match request.control["id"].as_u64() {
                    Some(id) => (Some(id), self.operate(&request, id, output)),
                    None => (None, Err("Invalid VST2 worker request ID".into())),
                },
            };
            match result {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                Err(error) => {
                    let mut reply = json!({"version":VERSION, "id":id, "ok":false, "error":error});
                    if let Some(session) = &self.session {
                        reply["diagnostics"] = session.diagnostics();
                    }
                    let _ = send(output, &reply, &[]);
                    return Err(error);
                }
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    let result = protocol_output()
        .map_err(|e| e.to_string())
        .and_then(|pipe| Worker::default().run(&mut BufWriter::new(pipe)));
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Mirror VST2 worker: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
