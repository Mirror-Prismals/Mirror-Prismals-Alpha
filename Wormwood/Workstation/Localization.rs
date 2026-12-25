//! Control-thread localization and accessible input. Never called by audio.
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::{collections::{BTreeMap,VecDeque},sync::{Mutex,OnceLock}};
#[derive(Clone,Serialize,Deserialize)]#[serde(default)]pub(crate) struct Config{pub language:String,pub screen_reader:bool,pub keyboard_navigation:bool,pub spoken_guidance:bool,pub ink_grid:bool,pub reduced_motion:bool}
impl Default for Config{fn default()->Self{Self{language:"en".into(),screen_reader:true,keyboard_navigation:true,spoken_guidance:false,ink_grid:true,reduced_motion:false}}}
struct State{config:Config,strings:BTreeMap<String,String>,revision:u64}
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path().map(|p|p.with_file_name("accessibility.json"))}
pub(crate) fn languages()->Vec<Value>{serde_json::from_str(include_str!("../Procedures/Locales/catalog.json")).unwrap_or_default()}
fn strings(id:&str)->BTreeMap<String,String>{let p=super::cardinal_theme::root().join("Procedures/Locales").join(format!("{id}.json"));std::fs::read(p).ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok()).and_then(|v|serde_json::from_value(v["strings"].clone()).ok()).unwrap_or_default()}
fn state()->&'static Mutex<State>{static STATE:OnceLock<Mutex<State>>=OnceLock::new();STATE.get_or_init(||{let mut config=path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Config>(&b).ok()).unwrap_or_default();if !languages().iter().any(|l|l["id"]==config.language){config.language="en".into();}let strings=strings(&config.language);Mutex::new(State{config,strings,revision:1})})}
pub(crate) fn config()->Config{state().lock().unwrap().config.clone()}
pub(crate) fn revision()->u64{state().lock().unwrap().revision}
pub(crate) fn set(language:Option<&str>,reader:Option<bool>,speech:Option<bool>,motion:Option<bool>)->Result<(),String>{
 let mut s=state().lock().map_err(|_|"Language settings unavailable")?;let mut c=s.config.clone();
 if let Some(id)=language{if !languages().iter().any(|l|l["id"]==id){return Err("Unknown language".into());}c.language=id.into();}
 if let Some(v)=reader{c.screen_reader=v;}if let Some(v)=speech{c.spoken_guidance=v;}if let Some(v)=motion{c.reduced_motion=v;}
 let path=path().ok_or("Language settings location unavailable")?;std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&c).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;
 if s.config.language!=c.language{s.strings=strings(&c.language);}s.config=c;s.revision+=1;Ok(())
}
pub(crate) fn set_ink_grid(enabled:bool)->Result<(),String>{
 let mut s=state().lock().map_err(|_|"Accessibility settings unavailable")?;let mut c=s.config.clone();c.ink_grid=enabled;
 let path=path().ok_or("Settings location unavailable")?;std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;
 let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&c).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;s.config=c;s.revision+=1;Ok(())
}
pub(crate) fn set_keyboard(enabled:bool)->Result<(),String>{
 let mut s=state().lock().map_err(|_|"Accessibility settings unavailable")?;
 let mut c=s.config.clone();c.keyboard_navigation=enabled;
 let path=path().ok_or("Accessibility settings location unavailable")?;
 std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;
 let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&c).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
 std::fs::rename(temp,path).map_err(|e|e.to_string())?;s.config=c;s.revision+=1;Ok(())
}
fn translate(s:&str,map:&BTreeMap<String,String>)->String{
 if let Some(t)=map.get(s){return t.clone();}
 if let Some((a,b))=s.split_once(": "){if let Some(t)=map.get(a){return format!("{}: {}",t,map.get(b).map(String::as_str).unwrap_or(b));}}
 for prefix in ["[x] ","[ ] ","1. ","2. ","3. ","4. ","5. ","6. ","7. ","8. "]{if let Some(rest)=s.strip_prefix(prefix){if let Some(t)=map.get(rest){return format!("{prefix}{t}");}}}
 s.into()
}
pub(crate) fn text(s:&str)->String{translate(s,&state().lock().unwrap().strings)}
pub(crate) fn decorate(surface:&mut Value){
 let s=state().lock().unwrap();
 for group in surface["groups"].as_array_mut().into_iter().flatten(){
  for label in group["labels"].as_array_mut().into_iter().flatten(){if let Some(t)=label["text"].as_str(){let translated=translate(t,&s.strings);if translated.len()<=1024{label["text"]=json!(translated);}}}
  for item in group.get_mut("accessibility").and_then(Value::as_array_mut).into_iter().flatten(){if let Some(t)=item["label"].as_str(){item["label"]=json!(translate(t,&s.strings));}}
 }
 surface["accessibility_config"]=json!({"language":s.config.language,"reader":s.config.screen_reader,"keyboard":s.config.keyboard_navigation,"speech":s.config.spoken_guidance,"rtl":s.config.language=="ar","revision":s.revision});
}
#[derive(Clone,Copy)]struct Tap{point:[f64;2],down:bool}
static INPUT:Mutex<VecDeque<Tap>>=Mutex::new(VecDeque::new());
#[cfg(target_os="macos")]
#[unsafe(no_mangle)]pub extern "C" fn ww_accessibility_press(x:f64,y:f64)->bool{
 if ![x,y].iter().all(|v|v.is_finite()&&v.abs()<=32768.){return false;}let Ok(mut q)=INPUT.lock()else{return false;};if q.len()>14{return false;}q.push_back(Tap{point:[x,y],down:true});q.push_back(Tap{point:[x,y],down:false});true
}
pub(crate) fn input(raw:&Value)->Value{let mut v=raw.clone();if let Some(tap)=INPUT.lock().unwrap().pop_front(){v["editor"]["focused"]=json!(true);v["editor"]["transport_pointer_cancelled"]=json!(false);v["editor"]["pointer"]=json!(tap.point);v["editor"]["left"]=json!(tap.down);v["editor"]["transport_pointer_events"]=json!([{"pointer":tap.point,"left":tap.down}]);}v}
pub(crate) fn clear_input(){INPUT.lock().unwrap().clear();}
pub(crate) fn button(id:impl AsRef<str>,label:impl AsRef<str>,rect:[f64;4])->Value{json!({"id":id.as_ref(),"label":label.as_ref(),"rect":rect,"role":"button","enabled":true})}
pub(crate) fn slider(id:impl AsRef<str>,label:impl AsRef<str>,rect:[f64;4],value:f64,horizontal:bool)->Value{json!({"id":id.as_ref(),"label":label.as_ref(),"rect":rect,"role":"slider","value":value.clamp(0.,1.),"horizontal":horizontal,"enabled":true})}

pub(crate) fn fresh_session(){
 let mut s=state().lock().unwrap();
 s.config=Config::default();s.strings=strings(&s.config.language);s.revision+=1;
 clear_input();
}
