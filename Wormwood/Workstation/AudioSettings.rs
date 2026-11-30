//! Device configuration is saved and applied outside audio callbacks.
use serde_json::{json,Value};
#[derive(Clone,serde::Serialize,serde::Deserialize)]
#[serde(default)]
pub(crate) struct Config {pub output:Option<String>,pub input:Option<String>,pub sample_rate:u32,pub buffer_frames:u32}
impl Default for Config {fn default()->Self{Self{output:None,input:None,sample_rate:48000,buffer_frames:256}}}
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path().map(|p|p.with_file_name("audio-settings.json"))}
impl Config {
 pub fn load()->Self{path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Self>(&b).ok()).filter(|c|[44100,48000,96000].contains(&c.sample_rate)&&[128,256,512,1024].contains(&c.buffer_frames)).unwrap_or_default()}
 fn save(&self)->Result<(),String>{let p=path().ok_or("Audio settings location unavailable")?;std::fs::create_dir_all(p.parent().unwrap()).map_err(|e|e.to_string())?;let temp=p.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(self).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,p).map_err(|e|e.to_string())}
}
#[derive(Default)]
pub(crate) struct Ui {pub open:bool,config:Config,devices:Vec<Value>,pub status:Value,pub error:Option<String>,pub runtime_error:Option<String>,pub restart:bool,pub test_sound:bool}
impl Ui {
 pub fn show(&mut self){self.open=true;self.config=Config::load();self.refresh();}
 fn refresh(&mut self){
  #[cfg(target_os="macos")]
  unsafe{
   unsafe extern "C" {fn ww_mac_audio_devices()->*mut std::ffi::c_char;fn free(p:*mut std::ffi::c_void);}
   let p=ww_mac_audio_devices();if p.is_null(){self.error=Some("Could not enumerate audio devices".into());return;}
   let result=serde_json::from_slice::<Vec<Value>>(std::ffi::CStr::from_ptr(p).to_bytes());free(p.cast());
   match result{Ok(v)=>{self.devices=v;self.error=None;},Err(e)=>self.error=Some(e.to_string())}
  }
 }
 pub fn action(&mut self,id:usize){match id{
  0|1=>{let input=id==1;let mut choices=vec![None];if input{choices.push(Some(String::new()));}choices.extend(self.devices.iter().filter(|d|d[if input{"inputs"}else{"outputs"}].as_u64().unwrap_or(0)>0).filter_map(|d|d["uid"].as_str().map(|s|Some(s.to_owned()))));let value=if input{&mut self.config.input}else{&mut self.config.output};let n=choices.iter().position(|v|v==value).unwrap_or(0);*value=choices[(n+1)%choices.len()].clone();},
  2=>{let v=[44100,48000,96000];self.config.sample_rate=v[(v.iter().position(|r|*r==self.config.sample_rate).unwrap_or(0)+1)%v.len()];},
  3=>{let v=[128,256,512,1024];self.config.buffer_frames=v[(v.iter().position(|r|*r==self.config.buffer_frames).unwrap_or(0)+1)%v.len()];},
  4=>self.refresh(),5=>{if self.status["transport"]["recording"]==true{self.error=Some("Stop recording before changing audio devices".into());}else{match self.config.save(){Ok(())=>{self.restart=true;self.error=None;},Err(e)=>self.error=Some(e)}}},
  6=>self.config=Config::default(),7=>self.test_sound=true,_=>{}
 }}
 fn name(&self,v:&Option<String>)->String{match v{None=>"System default".into(),Some(s)if s.is_empty()=>"Off (playback only)".into(),Some(s)=>self.devices.iter().find(|d|d["uid"]==*s).and_then(|d|d["name"].as_str()).unwrap_or(s).into()}}
 pub fn buttons(&self)->Vec<([f64;4],String,usize)>{vec![
 ([254.,152.,820.,44.],format!("Output: {}",self.name(&self.config.output)),0),
 ([254.,220.,820.,44.],format!("Input: {}",self.name(&self.config.input)),1),
 ([254.,288.,400.,44.],format!("Sample rate: {} Hz",self.config.sample_rate),2),
 ([674.,288.,400.,44.],format!("Buffer: {} frames",self.config.buffer_frames),3),
 ([254.,360.,240.,40.],"Refresh devices".into(),4),([514.,360.,290.,40.],"Apply & restart audio".into(),5),
 ([254.,418.,240.,40.],"Use system defaults".into(),6),([514.,418.,290.,40.],"Play test sound".into(),7)]}
 pub fn labels(&self)->Vec<([f64;4],String)>{let active=self.status["active"]==true;vec![
 ([254.,112.,820.,30.],if active{format!("Audio active · {} Hz",self.status["transport"]["sample_rate"])}else{"No active audio device".into()}),
 ([254.,478.,820.,28.],"Click a device, rate or buffer to cycle the available choices.".into()),
 ([254.,510.,820.,28.],"Output works without microphone access. Input Off disables capture.".into()),
 ([254.,552.,820.,58.],self.error.clone().or_else(||self.runtime_error.clone()).unwrap_or_else(||"Apply restarts only audio; your project stays open.".into()))]}
}
