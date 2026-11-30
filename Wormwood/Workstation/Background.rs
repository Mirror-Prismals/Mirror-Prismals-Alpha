//! User-owned background shaders. Loading and compilation stay off audio callbacks.
use serde_json::{json,Value};
use std::{path::PathBuf,sync::{Mutex,OnceLock,atomic::{AtomicU64,Ordering}}};
#[derive(Clone)]pub(crate) struct Entry{pub id:String,pub name:String,pub path:Option<PathBuf>}
#[derive(Default)]struct State{loaded:bool,entries:Vec<Entry>,selected:String,source:Option<String>,error:Option<String>}
static STATE:OnceLock<Mutex<State>>=OnceLock::new();static REVISION:AtomicU64=AtomicU64::new(1);
fn state()->&'static Mutex<State>{STATE.get_or_init(||Mutex::new(State::default()))}
pub(crate) fn directory()->Result<PathBuf,String>{super::settings::preferences_path().and_then(|p|p.parent().map(|p|p.join("Backgrounds"))).ok_or("Background folder is unavailable".into())}
fn builtin_source(id:&str)->Option<&'static str>{match id{
 "aurora"=>Some(include_str!("../Procedures/Backgrounds/aurora.wgsl")),
 "rainbow"=>Some(include_str!("../Procedures/Backgrounds/rainbow.wgsl")),
 "pinwheel"=>Some(include_str!("../Procedures/Backgrounds/pinwheel.wgsl")),
 "pinwheel-classic"=>Some(include_str!("../Procedures/Backgrounds/pinwheel-classic.wgsl")),
 "true-color"=>Some(include_str!("../Procedures/Backgrounds/true-color.wgsl")),
 "mira-clone"=>Some(include_str!("../Procedures/Backgrounds/mira-clone.wgsl")),
 "oscilloscope"=>Some(include_str!("../Procedures/Backgrounds/oscilloscope.wgsl")),
 "reuben"=>Some(include_str!("../Procedures/Backgrounds/reuben.wgsl")),
 "water"=>Some(include_str!("../Procedures/Backgrounds/water.wgsl")),
 "layered-glass"=>Some(include_str!("../Procedures/Backgrounds/layered-glass.wgsl")),
 "video"=>Some(include_str!("../Procedures/Backgrounds/video.wgsl")),
 "red-wave"=>Some(include_str!("../Procedures/Backgrounds/red-wave.wgsl")),
 "gem"=>Some(include_str!("../Procedures/Backgrounds/gem.wgsl")),
 _=>None}}
fn legacy_hue_source(id:&str)->Option<&'static str>{match id{
 "gem"=>Some(include_str!("../Procedures/Backgrounds/Legacy/gem-hue-v1.wgsl")),
 "layered-glass"=>Some(include_str!("../Procedures/Backgrounds/Legacy/layered-glass-hue-v1.wgsl")),
 "water"=>Some(include_str!("../Procedures/Backgrounds/Legacy/water-hue-v1.wgsl")),
 "true-color"=>Some(include_str!("../Procedures/Backgrounds/Legacy/true-color-hue-v1.wgsl")),
 "mira-clone"=>Some(include_str!("../Procedures/Backgrounds/Legacy/mira-clone-hue-v1.wgsl")),
 "oscilloscope"=>Some(include_str!("../Procedures/Backgrounds/Legacy/oscilloscope-hue-v1.wgsl")),
 "aurora"=>Some(include_str!("../Procedures/Backgrounds/Legacy/aurora-hue-v1.wgsl")),
 "reuben"=>Some(include_str!("../Procedures/Backgrounds/Legacy/reuben-hue-v1.wgsl")),
 "red-wave"=>Some(include_str!("../Procedures/Backgrounds/Legacy/red-wave-v1.wgsl")),
 _=>None}}
fn initialize(s:&mut State)->Result<(),String>{
 if s.loaded{return Ok(());}let dir=directory()?;std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
 // The compiled catalog is authoritative. Publish it atomically, so one failed
 // file cannot leave the picker showing only the first few entries.
 let manifest:Value=serde_json::from_str(include_str!("../Procedures/Backgrounds/catalog.json")).map_err(|e|e.to_string())?;
 let mut entries=Vec::new();
 for item in manifest.as_array().ok_or("Invalid background catalog")?{
  let id=item["id"].as_str().ok_or("Missing background id")?;if !valid_id(id){return Err("Invalid background id".into());}
  let path=dir.join(format!("{id}.wgsl"));
  let source=builtin_source(id).ok_or("Missing bundled background shader")?;
  if !path.exists(){std::fs::write(&path,source).map_err(|e|e.to_string())?;}
  else if id=="pinwheel"&&std::fs::read_to_string(&path).ok().as_deref()==Some(include_str!("../Procedures/Backgrounds/Legacy/pinwheel-modern-v1.wgsl")){std::fs::write(&path,source).map_err(|e|e.to_string())?;}
  if legacy_hue_source(id).is_some_and(|old|std::fs::read_to_string(&path).ok().as_deref()==Some(old)){std::fs::write(&path,source).map_err(|e|e.to_string())?;}
  entries.push(Entry{id:id.into(),name:item["name"].as_str().unwrap_or(id).into(),path:Some(path)});
 }
 let mut extra:Vec<_>=std::fs::read_dir(&dir).map_err(|e|e.to_string())?.flatten().filter_map(|e|{let p=e.path();let id=p.file_stem()?.to_str()?.to_owned();(id!="binary-waterfall"&&id!="alternating-color"&&p.extension().is_some_and(|x|x=="wgsl")&&valid_id(&id)&&!entries.iter().any(|e|e.id==id)).then_some(Entry{name:id.replace('-'," "),id,path:Some(p)})}).collect();extra.sort_by(|a,b|a.id.cmp(&b.id));entries.extend(extra);s.entries=entries;s.loaded=true;Ok(())
}
fn valid_id(s:&str)->bool{!s.is_empty()&&s.len()<128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
pub(crate) fn entries()->Vec<Entry>{let mut s=state().lock().unwrap();if let Err(e)=initialize(&mut s){s.error=Some(e);}let mut out=vec![Entry{id:"plain".into(),name:"Plain".into(),path:None},Entry{id:"passthrough".into(),name:"Passthrough".into(),path:None}];out.extend(s.entries.iter().filter(|e|e.id!="pinwheel-classic").cloned());out}
pub(crate) fn select(id:&str)->Result<(),String>{
 let id=if matches!(id,"binary-waterfall"|"alternating-color"){"plain"}else{id};
 let mut s=state().lock().map_err(|_|"Background state unavailable")?;initialize(&mut s)?;
 let source=if id=="passthrough"{None}else if id=="plain"{None}else{let p=s.entries.iter().find(|e|e.id==id).and_then(|e|e.path.as_ref()).ok_or("Background is missing")?;let bytes=std::fs::read(p).map_err(|e|e.to_string())?;if bytes.len()>262144{return Err("Background shader exceeds 256 KiB".into());}let code=String::from_utf8(bytes).map_err(|e|e.to_string())?;validate(&code)?;Some(code)};
 CAPTURE.store(source.as_ref().is_some_and(|s|s.contains("audio_at(")||s.contains("simulation:")||s.contains("frame.levels"))||PIANO_CAPTURE.load(Ordering::Acquire),Ordering::Release);start_audio_input();
 if source.as_ref().is_some_and(|s|s.contains("video_at(")){start_video();}else if !PIANO_VIDEO.load(Ordering::Acquire){if let Some(v)=video_state().lock().unwrap().take(){v.cancel.store(true,Ordering::Release);}}
 s.selected=id.into();s.source=source;load_parameters(id);s.error=None;REVISION.fetch_add(1,Ordering::Release);Ok(())
}
pub(crate) fn revision()->u64{REVISION.load(Ordering::Acquire)}
pub(crate) fn source()->Option<String>{state().lock().ok()?.source.clone()}
pub(crate) fn selected()->String{state().lock().map(|s|if s.selected.is_empty(){"plain".into()}else{s.selected.clone()}).unwrap_or_else(|_|"plain".into())}
pub(crate) fn error()->Option<String>{state().lock().ok()?.error.clone()}
pub(crate) fn report(error:String){if let Ok(mut s)=state().lock(){s.error=Some(error);}}
pub(crate) fn edit(id:&str)->Result<(),String>{let entry=entry(id)?.and_then(|e|e.path).ok_or("Select a custom background to edit")?;
 #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_background_edit_shader(path:*const std::ffi::c_char,parameters:i32);}let p=std::ffi::CString::new(entry.to_string_lossy().as_bytes()).map_err(|e|e.to_string())?;ww_background_edit_shader(p.as_ptr(),std::fs::read_to_string(&entry).ok().map(|s|if s.contains("// Parameters: hue."){2}else{i32::from(s.contains("frame.parameters"))}).unwrap_or(0));Ok(())}
 #[cfg(not(target_os="macos"))]{Err(format!("Edit {} in your text editor",entry.display()))}
}
pub(crate) fn duplicate(id:&str)->Result<String,String>{let entry=entry(id)?.and_then(|e|e.path).ok_or("Select a custom background to duplicate")?;let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_millis();let id=format!("custom-{stamp}");let path=directory()?.join(format!("{id}.wgsl"));std::fs::copy(entry,&path).map_err(|e|e.to_string())?;let mut s=state().lock().unwrap();s.entries.push(Entry{id:id.clone(),name:format!("Custom {stamp}"),path:Some(path)});Ok(id)}
pub(crate) fn shader(code:&str)->String{format!("{}\n{}",include_str!("../Render/BackgroundHost.wgsl"),code)}
fn validate(code:&str)->Result<(),String>{let full=shader(code);let module=naga::front::wgsl::parse_str(&full).map_err(|e|e.emit_to_string(&full))?;naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).map_err(|e|e.to_string())?;Ok(())}
pub(crate) fn metadata()->Value{json!({"selected":selected(),"error":error()})}

use std::sync::{Arc,atomic::{AtomicBool,AtomicU32,AtomicUsize}};
const AUDIO_FRAMES:usize=2048;
static CAPTURE:AtomicBool=AtomicBool::new(false);
static AUDIO_INDEX:AtomicUsize=AtomicUsize::new(0);
static AUDIO:[AtomicU32;AUDIO_FRAMES*2]=[const{AtomicU32::new(0)};AUDIO_FRAMES*2];
/// A bounded observation tap: no locks, allocation, or file operations on audio.
pub(crate) fn audio_frame(frame:[f32;2]){if !CAPTURE.load(Ordering::Relaxed){return;}let i=AUDIO_INDEX.load(Ordering::Relaxed);for c in 0..2{AUDIO[(i%AUDIO_FRAMES)*2+c].store(frame[c].to_bits(),Ordering::Relaxed);}AUDIO_INDEX.store(i.wrapping_add(1),Ordering::Release);}
pub(crate) fn audio_snapshot()->Vec<[f32;4]>{
 if let Ok(file)=file_input().lock(){if let Some(file)=file.as_ref(){let n=file.source.samples.len()/file.source.channels;if n>0{let at=(file.started.elapsed().as_secs_f64()*file.source.sample_rate as f64)as usize;return (0..AUDIO_FRAMES).map(|i|{let s=file.source.stereo((at+i)%n);[s[0],s[1],0.,0.]}).collect();}}}
 let end=AUDIO_INDEX.load(Ordering::Acquire);(0..AUDIO_FRAMES).map(|i|{let at=(end.wrapping_add(i))%AUDIO_FRAMES;[f32::from_bits(AUDIO[at*2].load(Ordering::Relaxed)),f32::from_bits(AUDIO[at*2+1].load(Ordering::Relaxed)),0.,0.]}).collect()}
fn input_path()->Result<PathBuf,String>{Ok(directory()?.join("inputs.json"))}
fn inputs()->Value{input_path().ok().and_then(|p|std::fs::read(p).ok()).and_then(|s|serde_json::from_slice(&s).ok()).unwrap_or_else(||json!({}))}
fn store_input(key:&str,value:Value)->Result<(),String>{let mut data=inputs();data[key]=value;let path=input_path()?;let temp=path.with_extension("tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&data).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())}
struct Video {cancel:Arc<AtomicBool>,frame:Arc<Mutex<Vec<u32>>>}
static VIDEO:OnceLock<Mutex<Option<Video>>>=OnceLock::new();
fn video_state()->&'static Mutex<Option<Video>>{VIDEO.get_or_init(||Mutex::new(None))}
pub(crate) fn video_snapshot()->Vec<u32>{video_state().lock().ok().and_then(|v|v.as_ref().and_then(|v|v.frame.lock().ok().map(|f|f.clone()))).unwrap_or_else(||vec![0xff000000;512*288])}
fn start_video(){
 let mut slot=video_state().lock().unwrap();if let Some(old)=slot.take(){old.cancel.store(true,Ordering::Release);}
 let Some(path)=inputs()["video"].as_str().map(str::to_owned)else{return;};
 let cancel=Arc::new(AtomicBool::new(false));let frame=Arc::new(Mutex::new(vec![0xff000000;512*288]));*slot=Some(Video{cancel:cancel.clone(),frame:frame.clone()});
 #[cfg(target_os="macos")]std::thread::spawn(move||unsafe{
  unsafe extern "C"{fn ww_background_video_open(path:*const std::ffi::c_char)->*mut std::ffi::c_void;fn ww_background_video_read(p:*mut std::ffi::c_void,pixels:*mut u32,seconds:*mut f64)->i32;fn ww_background_video_close(p:*mut std::ffi::c_void);}
  let Ok(path)=std::ffi::CString::new(path)else{return;};let handle=ww_background_video_open(path.as_ptr());if handle.is_null(){report("The selected video could not be decoded".into());return;}
  let mut pixels=vec![0u32;512*288];let mut last:f64=-1.;let mut origin=std::time::Instant::now();
  while !cancel.load(Ordering::Acquire){let mut seconds=0.;if ww_background_video_read(handle,pixels.as_mut_ptr(),&mut seconds)==0{report("Video decoding stopped".into());break;}if !seconds.is_finite(){seconds=(last+1./30.).max(0.);}if seconds<last{origin=std::time::Instant::now();}last=seconds;
   let target=std::time::Duration::from_secs_f64(seconds.max(0.));while origin.elapsed()<target&&!cancel.load(Ordering::Acquire){std::thread::sleep(std::time::Duration::from_millis(4));}if cancel.load(Ordering::Acquire){break;}if let Ok(mut f)=frame.lock(){f.copy_from_slice(&pixels);}
  }ww_background_video_close(handle);
 });
}
pub(crate) fn choose_video()->Result<(),String>{
 #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_background_pick_video()->*mut std::ffi::c_char;fn free(p:*mut std::ffi::c_void);}let p=ww_background_pick_video();if p.is_null(){return Ok(());}let path=std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();free(p.cast());store_input("video",json!(path))?;start_video();Ok(())}
 #[cfg(not(target_os="macos"))]{Err("Video selection is currently available on macOS".into())}
}
pub(crate) fn video_label()->String{inputs()["video"].as_str().and_then(|p|std::path::Path::new(p).file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or_else(||"Choose video…".into())}

static POINTER:[AtomicU32;2]=[AtomicU32::new(0x3f000000),AtomicU32::new(0x3f000000)];
pub(crate) fn set_pointer(p:[f32;2]){for i in 0..2{if p[i].is_finite(){POINTER[i].store(p[i].to_bits(),Ordering::Relaxed);}}}
pub(crate) fn pointer()->[f32;2]{std::array::from_fn(|i|f32::from_bits(POINTER[i].load(Ordering::Relaxed)))}
struct FileInput{source:super::playback::Source,started:std::time::Instant}
static FILE_INPUT:OnceLock<Mutex<Option<FileInput>>>=OnceLock::new();static FILE_REVISION:AtomicU64=AtomicU64::new(0);
fn file_input()->&'static Mutex<Option<FileInput>>{FILE_INPUT.get_or_init(||Mutex::new(None))}
fn start_audio_input(){let revision=FILE_REVISION.fetch_add(1,Ordering::AcqRel)+1;*file_input().lock().unwrap()=None;if let Some(path)=inputs()["audio"].as_str().map(PathBuf::from){std::thread::spawn(move||{match super::drum_sample::read_timeline(&path){Ok(source)=>{if FILE_REVISION.load(Ordering::Acquire)==revision{*file_input().lock().unwrap()=Some(FileInput{source,started:std::time::Instant::now()});}},Err(e)=>report(e)}});}}
pub(crate) fn choose_audio()->Result<(),String>{
 #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_background_pick_audio()->*mut std::ffi::c_char;fn free(p:*mut std::ffi::c_void);}let p=ww_background_pick_audio();if p.is_null(){return Ok(());}let path=std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();free(p.cast());store_input("audio",json!(path))?;start_audio_input();Ok(())}
 #[cfg(not(target_os="macos"))]{Err("Audio file selection is currently available on macOS".into())}
}
pub(crate) fn use_output_audio()->Result<(),String>{store_input("audio",Value::Null)?;start_audio_input();Ok(())}
pub(crate) fn audio_label()->String{inputs()["audio"].as_str().and_then(|p|std::path::Path::new(p).file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or_else(||"DAW output".into())}

static PARAMETERS:[AtomicU32;3]=[AtomicU32::new(0x3f800000),AtomicU32::new(0),AtomicU32::new(0)];
pub(crate) fn parameters()->[f32;3]{std::array::from_fn(|i|f32::from_bits(PARAMETERS[i].load(Ordering::Relaxed)))}
fn load_parameters(id:&str){set_parameters(parameters_for(id));}
pub(crate) fn set_parameters(values:[f32;3]){for(i,v)in values.into_iter().enumerate(){if v.is_finite(){PARAMETERS[i].store(v.clamp(0.,1.).to_bits(),Ordering::Relaxed);}}}
pub(crate) fn save_parameters(id:&str)->Result<(),String>{
 let values=parameters();let dir=directory()?;let ids=if is_pinwheel(id){vec!["pinwheel","pinwheel-classic"]}else{vec![id]};
 for id in ids{if !valid_id(id){return Err("Invalid background id".into());}let path=dir.join(format!("{id}.params.json"));let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec(&values).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;}Ok(())
}
pub(crate) fn is_pinwheel(id:&str)->bool{matches!(id,"pinwheel"|"pinwheel-classic")}
pub(crate) fn same_choice(a:&str,b:&str)->bool{a==b||(is_pinwheel(a)&&is_pinwheel(b))}
fn entry(id:&str)->Result<Option<Entry>,String>{let mut s=state().lock().map_err(|_|"Background state unavailable")?;initialize(&mut s)?;Ok(s.entries.iter().find(|e|e.id==id).cloned())}
fn hue_control(id:&str)->bool{matches!(id,"red-wave"|"gem"|"layered-glass"|"water"|"true-color"|"mira-clone"|"oscilloscope"|"aurora"|"reuben")}
pub(crate) fn parameter_sliders(id:&str)->&'static [(usize,&'static str)]{if is_pinwheel(id){&[(1,"Sky hue"),(2,"Hills hue")]}else if hue_control(id){&[(0,"Hue")]}else{&[]}}
pub(crate) fn modern_pinwheel(modern:bool)->Result<String,String>{let values=parameters();let id=if modern{"pinwheel"}else{"pinwheel-classic"};select(id)?;set_parameters(values);save_parameters(id)?;Ok(id.into())}

pub(crate) fn poll_editor(){
 // Headless Rust tests have no AppKit main loop to service a synchronous
 // native editor poll. Native interaction is checked in the app fixture.
 if cfg!(test){return;}
 #[cfg(target_os="macos")]unsafe{
  unsafe extern "C"{fn ww_background_editor_poll()->*mut std::ffi::c_char;fn ww_background_editor_status(path:*const std::ffi::c_char,message:*const std::ffi::c_char);fn free(p:*mut std::ffi::c_void);}
  let p=ww_background_editor_poll();if p.is_null(){return;}let path=std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();free(p.cast());
  let id=selected();let file=std::path::Path::new(&path);let stem=file.file_stem().and_then(|s|s.to_str()).unwrap_or("");let name=stem.strip_suffix(".params").unwrap_or(stem);
  let result=super::piano_appearance::source_changed(file).and_then(|_|{if name==id{if stem.ends_with(".params"){load_parameters(&id);Ok(())}else{select(&id)}}else{Ok(())}});
  let message=match result{Ok(())=>"Saved. Live background updated.".to_owned(),Err(e)=>{report(e.clone());format!("Shader error: {e}")}};
  if let (Ok(path),Ok(message))=(std::ffi::CString::new(path),std::ffi::CString::new(message)){ww_background_editor_status(path.as_ptr(),message.as_ptr());}
 }
}

static PIANO_CAPTURE:AtomicBool=AtomicBool::new(false);
static PIANO_VIDEO:AtomicBool=AtomicBool::new(false);
pub(crate) fn read_source(id:&str)->Result<Option<String>,String>{if matches!(id,"plain"|"passthrough"|"alternating-color"|"binary-waterfall"){return Ok(None);}let path=entry(id)?.and_then(|e|e.path).ok_or("Background is missing")?;let bytes=std::fs::read(path).map_err(|e|e.to_string())?;if bytes.len()>262144{return Err("Background shader exceeds 256 KiB".into());}let code=String::from_utf8(bytes).map_err(|e|e.to_string())?;validate(&code)?;Ok(Some(code))}
pub(crate) fn auxiliary_source(code:Option<&str>){let audio=code.is_some_and(|s|s.contains("audio_at(")||s.contains("simulation:")||s.contains("frame.levels"));PIANO_CAPTURE.store(audio,Ordering::Release);let main=source();CAPTURE.store(audio||main.as_ref().is_some_and(|s|s.contains("audio_at(")||s.contains("simulation:")||s.contains("frame.levels")),Ordering::Release);let video=code.is_some_and(|s|s.contains("video_at("));PIANO_VIDEO.store(video,Ordering::Release);let needs=video&&video_state().lock().unwrap().is_none();if needs{start_video();}}

pub(crate) fn parameters_for(id:&str)->[f32;3]{let data=directory().ok().and_then(|p|std::fs::read(p.join(format!("{id}.params.json"))).ok()).and_then(|b|serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);std::array::from_fn(|i|data[i].as_f64().or_else(||data[i].as_bool().map(|v|if v{1.}else{0.})).unwrap_or(if i==0&&!hue_control(id){1.}else{0.}).clamp(0.,1.)as f32)}
