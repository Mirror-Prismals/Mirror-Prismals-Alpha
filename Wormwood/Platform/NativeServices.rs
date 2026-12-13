//! Native desktop service adapters. Project/editing behavior remains shared.
//! These blocking dialogs are control-thread operations, never audio callbacks.
use std::{path::PathBuf,process::{Command,Output}};
use crate::platform_profile::{Target,CURRENT};

#[path = "Vst2Compat/WindowsHost.rs"]
pub(crate) mod windows_vst2;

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
/// Same Save / Discard / Cancel values as the Cocoa adapter.
pub(crate) fn confirm_close()->Result<i32,String>{
    match CURRENT {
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
pub(crate) fn native_ui_audio(command:&serde_json::Value)->Result<(),String>{
    #[cfg(target_os="macos")]
    {
        unsafe extern "C" {fn ww_title_music_playlist(paths:*const std::ffi::c_char)->bool;}
        let value=serde_json::to_string(command).map_err(|e|e.to_string())?;
        let value=std::ffi::CString::new(value).map_err(|e|e.to_string())?;
        if unsafe{ww_title_music_playlist(value.as_ptr())} {return Ok(());}
        return Err("Title soundtrack could not open its audio file or start the audio output".into());
    }
    #[cfg(not(target_os="macos"))]
    {
        if command.as_array().is_some_and(|v|!v.is_empty()){eprintln!("Title soundtrack is unavailable on this native audio service; the title screen remains usable.");}
        Ok(())
    }
}
