//! Session-host application flow shared by the CLI and the desktop sleep screen.
use crate::{host::Host, workstation::{host_audio, remote_control, session_history::History}};
use serde_json::{Value, json};
use std::{path::Path, time::{Duration, Instant}};

fn open(host: &mut Host, path: &Path) -> Result<(), String> {
    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    host.invoke("WorkstationDataSystem.ProjectOpen",json!({"path":path,"root":host.root().to_string_lossy(),"document_revision":snapshot["revision"]}))?;
    Ok(())
}
fn publish(history: &History) -> Result<(), String> {
    host_audio::publish(json!({"session_id":history.id,"revision":history.revision(),"history":history.list()?,"project":serde_json::from_slice::<Value>(&history.read(history.revision())?).map_err(|e|e.to_string())?}))
}
struct Screen;
impl Drop for Screen {fn drop(&mut self){unsafe{ww_host_screen_end();}}}
unsafe extern "C" {
    fn ww_host_screen_begin(url:*const std::ffi::c_char);
    fn ww_host_screen_poll() -> bool;
    fn ww_host_screen_end();
    fn ww_host_screen_link(url:*const std::ffi::c_char);
    fn ww_host_screen_local(url:*const std::ffi::c_char);
    fn ww_host_screen_action() -> u32;
    fn ww_host_screen_state(state:u32);
}

pub(super) fn run(host:&mut Host,input:&Value)->Result<Value,String>{
    let path=Path::new(input["project"].as_str().ok_or("Host mode requires an explicit project path")?);
    // Validate a desktop file before it can become an external-edit revision.
    open(host,path).map_err(|e|format!("Open host project: {e}"))?;
    let mut history=History::open(path).map_err(|e|format!("Open host history: {e}"))?;
    let bytes=history.read(history.revision()).map_err(|e|format!("Read host revision: {e}"))?;
    open(host,&history.stage(&bytes)?).map_err(|e|format!("Load host revision: {e}"))?;
    let sync_only=input["sync_only"]==true;
    let hosting_screen=input["hosting_screen"]==true;
    let legacy_plugins=std::env::var("WORMWOOD_PLUGIN_BRIDGE").as_deref()==Ok("1");
    // The Sleep screen enables paired first-party loopback access. The older
    // proxy and opt-in internet relay retain their separate environment gate.
    let plugin_enabled=sync_only&&(hosting_screen||legacy_plugins);
    let mut remote=remote_control::Server::start_local(plugin_enabled,legacy_plugins).map_err(|e|format!("Start local host: {e}"))?;
    let mut relay_error=false;
    let mut relay=match crate::workstation::session_relay::Relay::start(&remote.pairing_url){Ok(relay)=>relay,Err(error)=>{relay_error=true;eprintln!("{error}; local hosting remains available.");None}};
    publish(&history)?;
    let screen=if hosting_screen {
        let text=std::ffi::CString::new(remote.pairing_url.as_str()).map_err(|e|e.to_string())?;
        unsafe{ww_host_screen_begin(text.as_ptr());ww_host_screen_state(if relay.is_some(){1}else if relay_error {3}else{0});} Some(Screen)
    }else{None};
    let mut plugin_bridge=crate::workstation::remote_plugin::Bridge::default();
    host_audio::enable(!sync_only);
    let duration=input["seconds"].as_u64().map(|seconds|Duration::from_secs(seconds.clamp(1,86400)));
    let started=Instant::now();
    let mut fatal=None;
    let result=(||{
        if !sync_only {host.invoke("EnvironmentAudioSystem.Begin",json!({"mode":"stereo"}))?;}
        while duration.is_none_or(|duration|started.elapsed()<duration) {
            if let Some(link)=relay.as_ref().and_then(|relay|relay.link()){
                if screen.is_some(){let link=std::ffi::CString::new(link).map_err(|e|e.to_string())?;unsafe{ww_host_screen_link(link.as_ptr());}}
                else {eprintln!("Mirror encrypted sync: {link}");}
            }
            if relay.as_mut().is_some_and(|relay|relay.failed()){
                // Reap the failed helper and leave retry as an explicit user
                // action. An unattended retry must not consume registrations.
                relay=None;
                if screen.is_some(){let link=std::ffi::CString::new(remote.pairing_url.as_str()).map_err(|e|e.to_string())?;unsafe{ww_host_screen_local(link.as_ptr());ww_host_screen_state(3);}}
                eprintln!("Encrypted relay disconnected; local hosting remains available.");
            }
            if screen.is_some() && unsafe{ww_host_screen_poll()} {break;}
            if screen.is_some() && unsafe{ww_host_screen_action()}==1 {
                let local=std::ffi::CString::new(remote.pairing_url.as_str()).map_err(|e|e.to_string())?;
                // Clearing the helper also clears this pairing lifetime. The
                // existing loopback session keeps running in either mode.
                if relay.is_some(){
                    relay=None;
                    unsafe{ww_host_screen_local(local.as_ptr());}
                }else{
                    unsafe{ww_host_screen_local(local.as_ptr());ww_host_screen_state(1);}
                    match crate::workstation::session_relay::Relay::enable(&remote.pairing_url){
                        Ok(started)=>relay=Some(started),
                        Err(error)=>{unsafe{ww_host_screen_state(3);}eprintln!("{error}; local hosting remains available.");}
                    }
                }
            }
            remote.pump(|name,value|{
                if fatal.is_some(){return Err("Host stopped after a storage error".into());}
                if name=="plugin-capabilities" {
                    return Ok(json!({"ok":true,"enabled":plugin_enabled,"max_frames":2048,"max_batch_frames":crate::workstation::remote_plugin::MAX_BATCH_FRAMES,"max_batch_blocks":crate::workstation::remote_plugin::MAX_BATCH_BLOCKS,"max_tracks":8,"held":true,"session_id":history.id,"revision":history.revision(),"transport":"local","plugin_latency_frames":null}));
                }
                if name=="plugin-process" {
                    if !plugin_enabled{return Err("Remote plug-in processing is not enabled on this host".into());}
                    if value["session_id"].as_str()!=Some(&history.id)||value["revision"].as_u64()!=Some(history.revision()){return Err("Plug-in request does not match the current host session revision".into());}
                    let root=host.root().to_string_lossy().into_owned();
                    return host.workstation.with(|state|plugin_bridge.process(state,&root,&value));
                }
                if name!="session-update" {
                    if sync_only && name=="EnvironmentAudioSystem.Status" {return Ok(json!({"session_available":true,"transport":null}));}
                    if sync_only {return Err("Sync-only host does not run audio transport".into());}
                    return host.invoke(name,value);
                }
                if value["session_id"].as_str()!=Some(&history.id) {return Err("This copy belongs to a different host session".into());}
                if value["revision"].as_u64()!=Some(history.revision()) {return Err("Session changed; refresh history before sending edits. Your local copy is unchanged.".into());}
                let previous=history.read(history.revision())?;
                let restoring=value.get("restore_revision").is_some();
                let bytes=if restoring {
                    history.read(value["restore_revision"].as_u64().ok_or("Invalid restore revision")?)?
                }else{serde_json::to_vec(&value["project"]).map_err(|e|e.to_string())?};
                let project:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let old:Value=serde_json::from_slice(&previous).map_err(|e|e.to_string())?;
                if project["plugins"]!=old["plugins"] {return Err("Sync cannot change desktop plug-in state yet".into());}
                let current=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                if current["transport"]["playing"]==true || current["transport"]["recording"]==true {return Err("Stop the host before sending a session update".into());}
                // ProjectOpen validates in a new document before swapping the live state.
                // Stage first, publish durable HEAD only after this validation succeeds.
                open(host,&history.stage(&bytes)?)?;
                match history.commit(history.revision(),&bytes,if restoring {"restore"}else{"web"}) {
                    Ok(revision)=>{plugin_bridge.clear();publish(&history)?;Ok(json!({"ok":true,"revision":revision,"session_id":history.id}))},
                    Err(error)=>{
                        let rollback=history.stage(&previous).and_then(|path|open(host,&path));
                        let error=format!("Session could not be saved: {error}. Host stopped; previous content restore: {}",if rollback.is_ok(){"complete"}else{"failed"});
                        fatal=Some(error.clone());Err(error)
                    }
                }
            });
            if let Some(error)=fatal.take(){return Err(error);}
            if !sync_only {host.invoke("EnvironmentAudioSystem.Pump",Value::Null)?;}
            std::thread::sleep(Duration::from_millis(if plugin_enabled {1}else{5}));
        }
        Ok(json!({"mode":"session_host","graphics":false,"audio_started":!sync_only,"revision":history.revision(),"elapsed_seconds":started.elapsed().as_secs_f64()}))
    })();
    host_audio::enable(false);
    drop(relay);
    drop(remote);
    host_audio::publish(Value::Null)?;
    drop(screen);
    let cleanup=if sync_only {Ok(Value::Null)}else{host.invoke("EnvironmentAudioSystem.Close",Value::Null)};
    result.and_then(|value|cleanup.map(|_|value))
}

pub(super) fn sleep(host:&mut Host)->Result<Value,String>{
    let status=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
    if status["transport"]["recording"]==true {return Err("Stop recording before entering Sleep (Host)".into());}
    if status["transport"].is_object() {host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;}
    let mut project=std::mem::take(&mut host.audio_workstation.project);
    project.set_enabled(true);
    project.pump(host);
    let saved=project.error.take().map_or_else(||project.flush(host),Err);
    host.audio_workstation.project=project;
    saved?;
    let path=crate::workstation::audio_library::user_root(host.root()).join("Workstation/Current.wormwood");
    let result=run(host,&json!({"project":path,"hosting_screen":true,"sync_only":true}));
    // Persist the returned revision in the normal desktop project as well.
    let mut project=std::mem::take(&mut host.audio_workstation.project);
    let saved=project.flush(host);
    host.audio_workstation.project=project;
    result.and_then(|value|saved.map(|_|value))
}
