//! Native desktop service adapters. Project/editing behavior remains shared.
//! These blocking dialogs are control-thread operations, never audio callbacks.
use std::{path::PathBuf,process::{Command,Output}};
use crate::platform_profile::{Target,CURRENT};

#[path = "Vst2Compat/WindowsHost.rs"]
pub(crate) mod windows_vst2;

// Each UI event loop owns its performance keyboard. Native stock editors
// query its current state on a click, including editors opened before Input On.
thread_local! {
    static PERFORMANCE_KEYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub(crate) fn stock_performance_keyboard(enabled: bool) {
    PERFORMANCE_KEYS.set(enabled);
}
#[unsafe(no_mangle)]
pub extern "C" fn ww_stock_performance_keyboard() -> bool {
    PERFORMANCE_KEYS.get()
}

#[test]
fn stock_keyboard_ownership_follows_the_performance_input_on_its_ui_thread() {
    use crate::workstation::midi_keyboard::Sender;
    let mut sender = Sender::default();
    sender.set_enabled(true);
    for mode in 0..3 {
        match mode {
            0 => sender.choose_mode(false),
            1 => sender.choose_mode(true),
            _ => sender.choose_full(),
        }
        stock_performance_keyboard(sender.enabled());
        assert!(ww_stock_performance_keyboard());
    }
    assert!(!std::thread::spawn(|| ww_stock_performance_keyboard()).join().unwrap());
    sender.set_enabled(false);
    stock_performance_keyboard(sender.enabled());
    assert!(!ww_stock_performance_keyboard());
}

pub(crate) fn cancel_restart(){
    #[cfg(target_os="macos")]
    unsafe {unsafe extern "C" {fn ww_game_cancel_restart();}ww_game_cancel_restart();}
}

/// macOS owns these grants; open the corresponding system privacy pane on the
/// control thread, rather than implying Mirror can revoke a grant itself.
pub(crate) fn open_privacy_settings(kind:usize)->Result<(),String>{
    if CURRENT!=Target::MacOS{return Err("Privacy settings are managed by your operating system.".into());}
    let url=privacy_settings_url(kind).ok_or("Unknown privacy setting")?;
    Command::new("/usr/bin/open").arg(url).spawn().map(|_|()).map_err(|e|format!("Open System Settings → Privacy & Security: {e}"))
}
fn privacy_settings_url(kind:usize)->Option<&'static str>{match kind{
    0=>Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"),
    1=>Some("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"),
    2=>Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Photos"),
    _=>None,
}}

pub(crate) fn settings_path()->Option<PathBuf>{
    settings_in(CURRENT,std::env::var_os("HOME").or_else(||std::env::var_os("USERPROFILE")).map(PathBuf::from),std::env::var_os("LOCALAPPDATA").map(PathBuf::from),std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
}
fn settings_in(target:Target,home:Option<PathBuf>,local:Option<PathBuf>,xdg:Option<PathBuf>)->Option<PathBuf>{
    let base=match target {
        Target::MacOS|Target::Ios=>home?.join("Library/Application Support"),
        Target::Windows=>local.or_else(||home.map(|p|p.join("AppData/Local")))?,
        Target::Linux=>xdg.or_else(||home.map(|p|p.join(".config")))?,
        _=>return None,
    };
    Some(base.join("MirrorPrismals/workstation-settings.json"))
}
fn powershell(script:&str)->Result<Output,String>{
    Command::new("powershell.exe").args(["-NoProfile","-STA","-NonInteractive","-Command",script]).output().map_err(|e|format!("Windows file dialog: {e}"))
}
fn path_result(output:Output,json:bool)->Result<Option<PathBuf>,String>{
    if !output.status.success(){
        if output.status.code()==Some(1)&&!json{return Ok(None);}
        return Err(format!("Native project dialog failed: {}",String::from_utf8_lossy(&output.stderr).trim()));
    }
    let raw=String::from_utf8(output.stdout).map_err(|_|"Project dialog returned invalid UTF-8")?;
    parse_path(&raw,json)
}
fn parse_path(raw:&str,json:bool)->Result<Option<PathBuf>,String>{
    let text=raw.trim_start_matches('\u{feff}');
    let text=text.strip_suffix("\r\n").or_else(||text.strip_suffix('\n')).unwrap_or(text);
    let value=if json{serde_json::from_str::<Option<String>>(text).map_err(|e|format!("Project dialog response: {e}"))?}else{Some(text.to_owned())};
    match value {
        None=>Ok(None),Some(value) if value.is_empty()=>Ok(None),
        Some(value)=>{let p=PathBuf::from(&value);if value.contains(['\n','\r','\0'])||!p.is_absolute(){return Err("Project dialog returned an invalid path".into());}Ok(Some(p))}
    }
}
pub(crate) fn choose_project(save:bool)->Result<Option<PathBuf>,String>{
    match CURRENT {
        #[cfg(target_os="macos")]
        Target::MacOS => {
            unsafe extern "C" { fn ww_project_choose(save:i32) -> *const std::ffi::c_char; }
            let p = unsafe { ww_project_choose(i32::from(save)) };
            if p.is_null() {return Ok(None)}
            Ok(Some(PathBuf::from(unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())))
        }
        Target::Linux=>{
            let mut command=Command::new("zenity");command.args(["--file-selection","--title=Mirror project","--file-filter=Mirror projects | *.wormwood","--file-filter=All files | *"]);
            if save{command.args(["--save","--confirm-overwrite","--filename=Untitled.wormwood"]);}
            path_result(command.output().map_err(|e|format!("Project dialog requires Zenity: {e}"))?,false)
        },
        Target::Windows=>{
            // Scripts are constant; selected paths are returned as JSON, never executed.
            let script=if save {r#"[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; $d=[System.Windows.Forms.SaveFileDialog]::new(); $d.Filter='Mirror projects (*.wormwood)|*.wormwood|All files (*.*)|*.*'; $d.DefaultExt='wormwood'; $d.AddExtension=$true; $d.OverwritePrompt=$true; $d.Title='Save Mirror project'; if($d.ShowDialog() -eq 'OK'){ConvertTo-Json -Compress -InputObject $d.FileName}else{'null'}; $d.Dispose()"#}
            else {r#"[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; $d=[System.Windows.Forms.OpenFileDialog]::new(); $d.Filter='Mirror projects (*.wormwood)|*.wormwood|All files (*.*)|*.*'; $d.CheckFileExists=$true; $d.Title='Open Mirror project'; if($d.ShowDialog() -eq 'OK'){ConvertTo-Json -Compress -InputObject $d.FileName}else{'null'}; $d.Dispose()"#};
            path_result(powershell(script)?,true)
        },
        _=>Err("This client uses its own project picker".into()),
    }
}
/// Configure conversion on the import worker; only locally selected paths enter here.
pub(crate) fn audio_converter(source:&std::path::Path,destination:&std::path::Path)->Result<Command,String>{
    let source=source.canonicalize().map_err(|e|e.to_string())?;
    let mut command=match CURRENT {
        Target::Linux|Target::Windows=>{
            let mut c=Command::new("ffmpeg");
            c.args(["-nostdin","-hide_banner","-loglevel","error","-i"]).arg(source)
                .args(["-f","wav","-acodec","pcm_f32le","-y"]).arg(destination);c
        },
        Target::MacOS|Target::Ios=>{
            let mut c=Command::new("/usr/bin/afconvert");
            c.args(["-f","WAVE","-d","LEF32"]).arg(source).arg(destination);c
        },
        _=>return Err("This client uses its own audio import service".into()),
    };
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    Ok(command)
}
/// Only a positive choice in a host-owned dialog authorizes native restore.
/// Project names and other document strings never enter the dialog commands.
pub(crate) fn allow_project_plugins()->bool {
    project_dialog(true)==Ok(1)
}
/// Same Save / Discard / Cancel values as the Cocoa adapter.
pub(crate) fn confirm_close()->Result<i32,String>{
    project_dialog(false)
}
fn project_dialog(plugins:bool)->Result<i32,String>{
    match CURRENT {
        #[cfg(target_os="macos")]
        Target::MacOS => {
            unsafe extern "C" {
                fn ww_project_confirm_quit()->i32;
                fn ww_project_allow_plugins()->i32;
            }
            Ok(unsafe {if plugins {ww_project_allow_plugins()} else {ww_project_confirm_quit()}})
        }
        Target::Linux if plugins=>Ok(i32::from(Command::new("zenity").args([
            "--question","--title=Mirror","--default-cancel",
            "--text=Enable installed plug-ins and load their saved data? Only enable them if you trust this project. Opening offline preserves settings.",
            "--ok-label=Enable Plug-ins","--cancel-label=Open Offline",
        ]).status().is_ok_and(|status|status.success()))),
        Target::Windows if plugins=>Ok(i32::from(powershell("Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('Enable installed plug-ins and load their saved data? Only enable them if you trust this project. Choose No to open offline and preserve settings.','Mirror',[System.Windows.Forms.MessageBoxButtons]::YesNo,[System.Windows.Forms.MessageBoxIcon]::Warning,[System.Windows.Forms.MessageBoxDefaultButton]::Button2).ToString()")
            .is_ok_and(|out|out.status.success() && String::from_utf8_lossy(&out.stdout).trim()=="Yes"))),
        Target::Linux=>{
            let out=Command::new("zenity").args(["--question","--title=Mirror","--text=Save your project before closing?","--ok-label=Save","--cancel-label=Cancel","--extra-button=Discard"]).output().map_err(|e|format!("Close confirmation requires Zenity: {e}"))?;
            if !out.status.success(){return Ok(0);}
            Ok(if String::from_utf8_lossy(&out.stdout).trim()=="Discard"{2}else{1})
        },
        Target::Windows=>{
            let out=powershell("Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('Save your project before closing?','Mirror',[System.Windows.Forms.MessageBoxButtons]::YesNoCancel,[System.Windows.Forms.MessageBoxIcon]::Question).ToString()")?;
            if !out.status.success(){return Err("Windows close confirmation failed".into());}
            Ok(match String::from_utf8_lossy(&out.stdout).trim(){"Yes"=>1,"No"=>2,_=>0})
        },
        _ if plugins=>Ok(0),
        _=>Ok(2), // Other clients own their close lifecycle outside these adapters.
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn privacy_settings_map_to_distinct_system_panes(){
        let panes:Vec<_>=(0..3).map(|id|privacy_settings_url(id).unwrap()).collect();
        assert!(panes[0].ends_with("Privacy_Microphone"));
        assert!(panes[1].ends_with("Privacy_FilesAndFolders"));
        assert!(panes[2].ends_with("Privacy_Photos"));
        assert_eq!(privacy_settings_url(3),None);
    }
    #[test]fn picker_paths_are_data_and_cancel_is_distinct(){
        assert!(parse_path("null",true).unwrap().is_none());
        assert!(parse_path("relative.wormwood",false).is_err());
        assert!(parse_path("\"/tmp/line\\nsecond.wormwood\"",true).is_err());
        let path=std::env::temp_dir().join("quoted ' project.wormwood ");
        let encoded=serde_json::to_string(&path.to_string_lossy()).unwrap();
        assert_eq!(parse_path(&encoded,true).unwrap(),Some(path));
    }
    #[test]fn native_settings_have_platform_owned_locations(){
        let home=Some(PathBuf::from("/person"));
        assert_eq!(settings_in(Target::Linux,home.clone(),None,None).unwrap(),PathBuf::from("/person/.config/MirrorPrismals/workstation-settings.json"));
        assert_eq!(settings_in(Target::Windows,home.clone(),Some(PathBuf::from("/appdata")),None).unwrap(),PathBuf::from("/appdata/MirrorPrismals/workstation-settings.json"));
        assert_eq!(settings_in(Target::MacOS,home,None,None).unwrap(),PathBuf::from("/person/Library/Application Support/MirrorPrismals/workstation-settings.json"));
        assert!(settings_in(Target::Web,None,None,None).is_none());
    }
}

// Local title playback is a device service; file paths never leave this machine.
pub(crate) fn title_music(paths:&[std::path::PathBuf])->Result<(),String>{native_ui_audio(&serde_json::json!(paths))}

// Reviewed native output boundary shared by title and onboarding playback.
pub(crate) fn independent_ui_audio() -> bool {
    // JACK hands the title client to the workstation. Cues then use its
    // preview path, whereas the Cocoa soundtrack continues independently.
    CURRENT.appkit()
}
// Only the independent player supplies a clock. The transport preview
// already passes through the regular observation tap.
static GUIDE_CLOCK: std::sync::OnceLock<unsafe extern "C" fn() -> f64> = std::sync::OnceLock::new();
pub(crate) fn onboarding_seconds() -> Option<f64> {
    let clock = GUIDE_CLOCK.get()?;
    let seconds = unsafe { clock() };
    (seconds.is_finite() && seconds >= 0.).then_some(seconds)
}
pub(crate) fn native_ui_audio(command:&serde_json::Value)->Result<(),String>{
    #[cfg(target_os="macos")]
    {
        unsafe extern "C" {
            fn ww_title_music_playlist(paths:*const std::ffi::c_char)->bool;
            fn ww_onboarding_seconds()->f64;
        }
        GUIDE_CLOCK.get_or_init(|| ww_onboarding_seconds);
        let value=serde_json::to_string(command).map_err(|e|e.to_string())?;
        let value=std::ffi::CString::new(value).map_err(|e|e.to_string())?;
        if unsafe{ww_title_music_playlist(value.as_ptr())} {return Ok(());}
        return Err("Title soundtrack could not open its audio file or start the audio output".into());
    }
    #[cfg(not(target_os="macos"))]
    {
        #[cfg(target_os="windows")]
        if CURRENT==Target::Windows{return crate::base_system::layer_one::jack_connection_system::title_command(command);}
        if command.as_array().is_some_and(|a|a.is_empty()){Ok(())}else{Err("Native UI audio unavailable".into())}
    }
}

// JACK's list operation exits with a driver initialization error even on
// success. Require a complete inventory rather than trusting the exit code.
fn jack_devices(text:&str)->Result<Vec<serde_json::Value>,String>{
    let (inventory,_)=text.split_once("End of list").ok_or("JACK returned an incomplete device list")?;
    let mut devices=Vec::new();
    for device in inventory.split("-------- device #").skip(1){
        let field=|key:&str|device.lines().filter_map(|s|s.split_once('=')).find(|(k,_)|k.trim()==key).map(|(_,v)|v.trim());
        let name=field("Name").filter(|s|!s.is_empty()).ok_or("Missing JACK device name")?;
        let count=|key|field(key).and_then(|v|v.parse::<usize>().ok()).ok_or("Invalid JACK channel count");
        devices.push(serde_json::json!({"name":name,"uid":name,"inputs":count("Max inputs")?,"outputs":count("Max outputs")?}));
    }
    if devices.is_empty(){return Err("JACK found no audio devices".into())}
    Ok(devices)
}
pub(crate) fn managed_devices()->Result<Vec<serde_json::Value>,String>{
    if std::env::var_os("WORMWOOD_JACK_SERVER").is_some(){return Err("External JACK server owns audio device selection".into())}
    let exe=std::env::var_os("WORMWOOD_JACKD").ok_or("Missing bundled JACK server")?;
    let out=Command::new(exe).args(["-n",&format!("MirrorInventory-{}",std::process::id()),"-d","portaudio","-l"]).output().map_err(|e|format!("JACK enumeration: {e}"))?;
    jack_devices(&String::from_utf8_lossy(&out.stdout)).or_else(|_|jack_devices(&String::from_utf8_lossy(&out.stderr)))
}
#[test]
fn jack_inventory_requires_complete_device(){
    let list="-------- device #12 ----\nName = ASIO::Focusrite USB ASIO\nMax inputs = 20\nMax outputs = 8\n*** End of list ***";
    let devices=jack_devices(list).unwrap();
    assert_eq!(devices[0]["inputs"],20);
    assert_eq!(devices[0]["uid"],"ASIO::Focusrite USB ASIO");
    assert!(jack_devices(&list[..50]).is_err());
}

// The shared loop owns retries, graph lifetime, and errors. Only the native
// permission adapter is permitted to call into the application event loop.
pub(crate) fn workstation_access_ready() -> bool {
    #[cfg(all(target_os="macos",not(test)))] {
        unsafe extern "C" { fn ww_workstation_access_status()->i32; }
        return unsafe {ww_workstation_access_status()==2};
    }
    #[cfg(any(not(target_os="macos"),test))] {true}
}

pub(crate) fn request_audio_access() {
    #[cfg(all(target_os="macos",not(test)))]
    unsafe {
        unsafe extern "C" {fn ww_workstation_retry_audio_access();}
        ww_workstation_retry_audio_access();
    }
}

// Service adapters return the same uid/name/channel packet. Keep UI choices,
// edit buffering, recording checks and graph restarts in the shared caller.
pub(crate) fn privacy_links_available() -> bool { CURRENT.appkit() }
pub(crate) fn validate_devices(input: Option<&str>, output: Option<&str>) -> Result<(),String> {
    CURRENT.devices().validate(input,output,std::env::var_os("WORMWOOD_JACK_SERVER").is_some())
}
pub(crate) fn audio_devices() -> Result<Vec<serde_json::Value>,String> {
    #[cfg(target_os="macos")]
    {
        unsafe extern "C" {
            fn ww_mac_audio_devices() -> *mut std::ffi::c_char;
            fn free(p:*mut std::ffi::c_void);
        }
        let p=unsafe {ww_mac_audio_devices()};
        if p.is_null() {return Err("Could not enumerate audio devices".into())}
        let result=serde_json::from_slice(unsafe {std::ffi::CStr::from_ptr(p)}.to_bytes());
        unsafe {free(p.cast())};
        return result.map_err(|error|error.to_string());
    }
    if CURRENT.devices().managed() {managed_devices()}
    else {Err("This audio service manages device selection outside Mirror".into())}
}

#[path = "ExportDialog.rs"]
pub(crate) mod export_dialog;

// Consume the native completion token here. A missing editor cannot publish
// a save notification, and must return a useful error when opened.
pub(crate) fn sound_editor_saved() -> bool {
    #[cfg(target_os="macos")]
    unsafe {
        unsafe extern "C" {
            fn ww_sound_editor_poll()->*mut std::ffi::c_char;
            fn free(p:*mut std::ffi::c_void);
        }
        let p=ww_sound_editor_poll();
        if !p.is_null() {free(p.cast());return true}
    }
    false
}
pub(crate) fn open_sound_editor(path:&std::path::Path)->Result<(),String>{
 #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_background_edit_shader(path:*const std::ffi::c_char,mode:i32);}let p=std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|e|e.to_string())?;ww_background_edit_shader(p.as_ptr(),-1);Ok(())}
 #[cfg(not(target_os="macos"))]{Err("The sound code editor is currently available on macOS".into())}
}


// System busy percentage, independent of the application's GPU timestamps.
// Never run a device query on the render or audio callback thread.
pub(crate) fn sample_gpu_usage() -> Option<std::thread::JoinHandle<Option<f64>>> {
    if !matches!(CURRENT,Target::MacOS | Target::Linux) {return None;}
    std::thread::Builder::new().name("Mirror GPU usage".into()).spawn(|| {
        match CURRENT {
            Target::MacOS => {
                let report=Command::new("/usr/sbin/ioreg").args(["-r","-c","IOAccelerator","-d","1"]).output().ok()?;
                if !report.status.success(){return None;}
                mac_gpu_percent(&String::from_utf8_lossy(&report.stdout))
            }
            Target::Linux => (0..16).filter_map(|n| {
                std::fs::read_to_string(format!("/sys/class/drm/card{n}/device/gpu_busy_percent")).ok()?
                    .trim().parse::<u8>().ok().filter(|v|*v<=100)
            }).max().map(f64::from),
            _ => None,
        }
    }).ok()
}
fn mac_gpu_percent(report:&str)->Option<f64>{
    report.split("\"Device Utilization %\"").skip(1).filter_map(|s|{
        s.trim_start().strip_prefix('=')?.trim_start().split(|c:char|!c.is_ascii_digit()).next()?
            .parse::<u8>().ok().filter(|v|*v<=100)
    }).max().map(f64::from)
}
#[cfg(test)]
#[test]
fn settings_gpu_usage_distinguishes_idle_from_unavailable(){
    assert_eq!(mac_gpu_percent(r#"{"Device Utilization %"=0}"#),Some(0.));
    assert_eq!(mac_gpu_percent(r#"{"Device Utilization %"=28,"Device Utilization %"=53}"#),Some(53.));
    assert_eq!(mac_gpu_percent(r#"{"Renderer Utilization %"=60}"#),None);
}

/// The macOS distribution embeds its package inventory in the signed app.
pub(crate) fn verify_mod_package(id: &str, root: &std::path::Path) -> Result<(), String> {
    match CURRENT {
        #[cfg(target_os="macos")]
        Target::MacOS => crate::instance_launcher::trust::verify(id, root),
        _ => {
            let _ = (id, root);
            Ok(())
        }
    }
}
