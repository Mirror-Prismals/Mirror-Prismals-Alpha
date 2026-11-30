//! Bounded opt-in monitor tap, written by audio preparation, never the device callback.
use std::sync::{atomic::{AtomicBool,Ordering},Mutex};
static ENABLED:AtomicBool=AtomicBool::new(false);
static QUEUE:Mutex<Vec<[f32;2]>>=Mutex::new(Vec::new());
pub(crate) fn enable(value:bool){ENABLED.store(value,Ordering::Relaxed);if let Ok(mut q)=QUEUE.lock(){q.clear();}}
pub(crate) fn push(frames:&[[f32;2]]){if !ENABLED.load(Ordering::Relaxed){return;}if let Ok(mut q)=QUEUE.try_lock(){let extra=q.len().saturating_add(frames.len()).saturating_sub(24000);if extra>0{let n=extra.min(q.len());q.drain(..n);}q.extend_from_slice(&frames[frames.len().saturating_sub(24000)..]);}}
pub(crate) fn drain()->Vec<u8>{let Ok(mut q)=QUEUE.lock()else{return Vec::new()};let mut bytes=Vec::with_capacity(q.len()*8);for f in q.drain(..){for x in f{bytes.extend_from_slice(&x.to_le_bytes());}}bytes}

// Publish the content, identity and revision together, never separate counters.
static SESSION:Mutex<serde_json::Value>=Mutex::new(serde_json::Value::Null);
pub(crate) fn publish(session:serde_json::Value)->Result<(),String>{*SESSION.lock().map_err(|_|"Session lock failed")?=session;Ok(())}
pub(crate) fn session(include_project:bool)->serde_json::Value {
    let Ok(session)=SESSION.lock() else {return serde_json::Value::Null;};
    match session.as_object() {
        Some(fields) if !include_project => serde_json::Value::Object(fields.iter()
            .filter(|(key,_)|key.as_str()!="project")
            .map(|(key,value)|(key.clone(),value.clone())).collect()),
        _ => session.clone(),
    }
}
