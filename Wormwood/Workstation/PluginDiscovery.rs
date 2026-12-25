//! Control-thread preference; system folders are opt-in, independently of themes.
use std::sync::{Mutex,OnceLock,atomic::{AtomicBool,Ordering}};
use serde_json::json;
static RESCAN:AtomicBool=AtomicBool::new(false);
static ACTIVE:AtomicBool=AtomicBool::new(false);
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path()?.parent().map(|p|p.join("plugin-discovery.json"))}
fn read(path:&std::path::Path)->bool{std::fs::read(path).ok().and_then(|b|serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some_and(|v|v["scan_system_vst"]==true)}
fn state()->&'static Mutex<bool>{static VALUE:OnceLock<Mutex<bool>>=OnceLock::new();VALUE.get_or_init(||{let enabled=path().is_some_and(|p|read(&p));ACTIVE.store(enabled,Ordering::Relaxed);Mutex::new(enabled)})}
pub(crate) fn enabled()->bool{*state().lock().unwrap()}
pub(crate) fn scan_enabled()->bool{let _=enabled();ACTIVE.load(Ordering::Relaxed)}
pub(crate) fn take_rescan()->bool{RESCAN.swap(false,Ordering::Relaxed)}
pub(crate) fn set(enabled:bool)->Result<(),String>{let mut current=state().lock().map_err(|_|"Plugin settings unavailable")?;let path=path().ok_or("Plugin settings location unavailable")?;write(&path,enabled)?;if enabled{ACTIVE.store(true,Ordering::Relaxed);if !*current{RESCAN.store(true,Ordering::Relaxed);}}*current=enabled;Ok(())}
fn write(path:&std::path::Path,enabled:bool)->Result<(),String>{std::fs::create_dir_all(path.parent().ok_or("Missing plugin settings directory")?).map_err(|e|e.to_string())?;let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&json!({"scan_system_vst":enabled})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())}
#[cfg(test)]mod tests{use super::*;#[test]fn system_vst_scan_is_opt_in_and_round_trips(){let p=std::env::temp_dir().join(format!("mirror-plugin-discovery-{}.json",crate::platform_runtime::process_id()));assert!(!read(&p));write(&p,true).unwrap();assert!(read(&p));write(&p,false).unwrap();assert!(!read(&p));std::fs::remove_file(p).unwrap();}}

#[cfg(test)]mod session_tests{
 use super::*;
 #[test]#[ignore="Run alone with an isolated WORMWOOD_SETTINGS_PATH"]
 fn disabling_preserves_session_catalog_until_restart(){
  let p=path().unwrap();assert!(p.starts_with(std::env::temp_dir())||p.starts_with("/tmp"));
  set(true).unwrap();assert!(enabled());assert!(scan_enabled());assert!(take_rescan());assert!(!take_rescan());
  set(false).unwrap();assert!(!enabled());assert!(scan_enabled(),"existing session still needs its plug-ins for export/freeze");assert!(!read(&p),"next launch reads the saved off preference");assert!(!take_rescan());std::fs::remove_file(p).unwrap();
 }
}

pub(crate) fn fresh_session(){
    *state().lock().unwrap()=false;
    ACTIVE.store(false,Ordering::Relaxed);
    RESCAN.store(true,Ordering::Relaxed);
}
