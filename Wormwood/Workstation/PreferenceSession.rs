use super::{Settings,library_path};
use std::{path::{Path,PathBuf},sync::{OnceLock,Mutex},fs};
use serde_json::Value;

fn retained(path:&Path)->bool{
    fs::read(path).ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v|v["onboarding_skip_new_worlds"]==true)
}
fn marker(base:&Path)->PathBuf{base.with_extension("active-profile")}
fn fresh(base:&Path)->PathBuf{
    let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    base.with_extension("profiles").join(format!("{nonce}-{}",crate::platform_runtime::process_id())).join("workstation-settings.json")
}
fn resolve(base:&Path)->PathBuf{
    let saved=match fs::read_to_string(marker(base)){
        Ok(id) if !id.is_empty() && id.len()<64 && id.bytes().all(|c|c.is_ascii_digit()||c==b'-') =>
            base.with_extension("profiles").join(id).join("workstation-settings.json"),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>base.to_owned(),
        _=>return fresh(base),
    };
    if retained(&saved){saved}else{fresh(base)}
}
fn active()->&'static Mutex<Option<PathBuf>>{
    static PROFILE:OnceLock<Mutex<Option<PathBuf>>>=OnceLock::new();
    PROFILE.get_or_init(||Mutex::new(library_path().map(|p|if crate::platform_profile::CURRENT.native_desktop(){resolve(&p)}else{p})))
}
pub(super) fn current()->Option<PathBuf>{active().lock().unwrap().clone()}

// Publish only a local directory identifier. No user-supplied absolute paths.
// All subsequent saves to the selected profile remain visible on next launch.
fn publish_at(base:&Path,path:&Path)->Result<(),String>{
    if base==path{return Ok(());}
    let parent=path.parent().ok_or("Missing profile directory")?;
    if parent.parent()!=Some(base.with_extension("profiles").as_path()){return Err("Invalid profile directory".into());}
    let id=parent.file_name().and_then(|v|v.to_str()).ok_or("Invalid profile name")?;
    let tmp=parent.join("selection.tmp");
    fs::write(&tmp,id).and_then(|_|fs::rename(tmp,marker(base))).map_err(|e|e.to_string())
}
pub(crate) fn publish(path:&Path)->Result<(),String>{
    publish_at(&library_path().ok_or("Missing settings location")?,path)
}
pub(crate) fn restart(settings:&mut Settings)->Result<(),String>{
    let base=library_path().ok_or("Missing settings location")?;
    let next=fresh(&base);
    fs::create_dir_all(next.parent().unwrap()).map_err(|e|e.to_string())?;
    publish_at(&base,&next)?;
    *active().lock().unwrap()=Some(next);
    use crate::workstation as ws;
    ws::plugin_discovery::fresh_session();
    ws::controls::fresh_session();
    ws::localization::fresh_session();
    ws::track_handles::fresh_session();
    ws::piano_appearance::fresh_session();
    ws::panel_pages::onboarding_defaults();
    ws::background::select("passthrough")?;
    *settings=Settings::default();
    settings.load();
    super::publish_feedback(&settings.sounds);
    Ok(())
}
pub(crate) fn next_world(settings:&mut Settings)->Result<(),String>{
    if crate::platform_profile::CURRENT.native_desktop() && current().is_some_and(|p|!retained(&p)){
        restart(settings)?;
    }
    Ok(())
}

// The AppKit pause menu can request graphics settings before the DAW opens.
// Copy into caller storage so no Rust allocation crosses the ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ww_preference_directory(out:*mut u8,capacity:usize)->bool{
    let Some(path)=current() else{return false;};
    let Some(dir)=path.parent().and_then(Path::to_str) else{return false;};
    if out.is_null() || dir.len()>=capacity{return false;}
    unsafe{
        std::ptr::copy_nonoverlapping(dir.as_ptr(),out,dir.len());
        *out.add(dir.len())=0;
    }
    true
}
