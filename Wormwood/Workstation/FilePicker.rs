//! In-engine import navigation. Directory I/O stays on a worker, never the audio callback.
use std::{path::PathBuf, sync::mpsc};
use serde_json::{Value,json};
use super::{audio_import::Kind,panel_layout::Viewport};
#[derive(Clone)]
struct Entry {path:PathBuf, directory:bool}
#[derive(Default)]
pub(crate) struct Picker {
 sticker_json:bool,scripts:bool, sound_audio:bool, custom_sound:bool, vinyl:bool, wav_only:bool,
 pub open:bool, path:PathBuf, entries:Vec<Entry>, selected:Vec<usize>, first:usize,
 previous_left:bool, armed:Option<usize>, kind:Kind, error:Option<String>,
 scan:Option<mpsc::Receiver<Result<Vec<Entry>,String>>>, selection:Option<(Vec<PathBuf>,bool)>,
}
fn contains(r:[f64;4],p:[f64;2])->bool {p[0]>=r[0]&&p[1]>=r[1]&&p[0]<r[0]+r[2]&&p[1]<r[1]+r[3]}
fn home_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")))
}
impl Picker {
 pub fn open(&mut self,kind:Kind){self.sticker_json=false;self.vinyl=false;self.scripts=false;self.sound_audio=false;self.custom_sound=false;self.wav_only=false;self.kind=kind;self.open=true;self.previous_left=true;self.armed=None;self.selection=None;
  let path=if self.path.is_dir(){self.path.clone()}else{home_directory()};self.navigate(path);
 }
 pub fn open_vinyl(&mut self){
  self.open(Kind::Audio); self.vinyl=true; self.sound_audio=true;
  let path=if crate::platform_profile::CURRENT.touch() {std::env::var_os("HOME").map(PathBuf::from).map(|p|p.join("Documents")).unwrap_or_else(||self.path.clone())}else{self.path.clone()};
  self.navigate(path);
 }
 pub fn open_custom_sound(&mut self){self.open(Kind::Audio);self.custom_sound=true;self.navigate(self.path.clone());}
 pub fn open_sound_audio(&mut self){self.open(Kind::Audio);self.sound_audio=true;self.navigate(self.path.clone());}
 pub fn open_wav_sample(&mut self){self.open_sound_audio();self.wav_only=true;self.navigate(self.path.clone());}
 pub fn open_stickers(&mut self){self.open(Kind::Audio);self.sticker_json=true;self.navigate(self.path.clone());}
 pub fn open_scripts(&mut self){self.open(Kind::Audio);self.scripts=true;self.navigate(self.path.clone());}
 pub fn close(&mut self){self.open=false;self.scan=None;self.armed=None;}
 pub fn take_selection(&mut self)->Option<(Vec<PathBuf>,bool)>{self.selection.take()}
 fn navigate(&mut self,path:PathBuf){
  self.path=path.clone();self.entries.clear();self.selected.clear();self.first=0;self.error=None;
  let sticker_json=self.sticker_json;let kind=self.kind;let scripts=self.scripts;let sound_audio=self.sound_audio;let custom_sound=self.custom_sound;let vinyl=self.vinyl;let wav_only=self.wav_only;let(tx,rx)=mpsc::channel();self.scan=Some(rx);
  std::thread::spawn(move||{let result=(||{
   let mut entries=Vec::new();
   for entry in std::fs::read_dir(path).map_err(|e|e.to_string())? {
    let entry=entry.map_err(|e|e.to_string())?;let path=entry.path();
    if entry.file_name().to_string_lossy().starts_with('.') {continue;}
    let ext=path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let plugin=["vst","vst3","clap","component"].contains(&ext.as_str());
    let directory=path.is_dir()&&!plugin;
    let audio=["wav","wave","aif","aiff","mp3","m4a","aac","caf","flac"].contains(&ext.as_str());
    if directory || if sticker_json {ext=="json"}else if wav_only{matches!(ext.as_str(),"wav"|"wave")}else if vinyl&&crate::platform_profile::CURRENT.touch(){matches!(ext.as_str(),"wav"|"wave")}else if scripts {ext=="ck"} else if custom_sound{ext=="ck"||audio}else if sound_audio{audio}else {(plugin&&kind!=Kind::Audio) || ((audio || matches!(ext.as_str(),"mid"|"midi"))&&kind!=Kind::Plugins)} {entries.push(Entry{path,directory});}
    if entries.len()>=10000 {return Err("Folder exceeds 10,000 visible entries; choose a smaller folder.".into());}
   }
   entries.sort_by_key(|e|(!e.directory,e.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()));Ok(entries)
  })();let _=tx.send(result);});
 }
 fn frame(view:Viewport)->[f64;4]{let w=(760.*view.canvas_scale).min(view.width-16.).max(1.);let h=(560.*view.canvas_scale).min(view.height-16.).max(1.);[(view.width-w)*0.5,(view.height-h)*0.5,w,h]}
 fn rects(&self,view:Viewport)->Vec<[f64;4]>{let[x,y,w,h]=Self::frame(view);let c=(h/560.).min(w/760.);let mut r=Vec::new();
  for i in 0..6 {r.push([x+12.*c+i as f64*(w-24.*c)/6.,y+62.*c,(w-24.*c)/6.-4.*c,32.*c]);}
  for i in 0..self.visible(view){r.push([x+12.*c,y+108.*c+i as f64*30.*c,w-24.*c,30.*c]);}
  for i in 0..3 {r.push([x+12.*c+i as f64*(w-24.*c)/3.,y+h-44.*c,(w-24.*c)/3.-6.*c,32.*c]);}r
 }
 fn visible(&self,view:Viewport)->usize{let r=Self::frame(view);let c=(r[3]/560.).min(r[2]/760.);((r[3]-190.*c)/(30.*c)).floor().max(1.) as usize}
 pub fn input(&mut self,input:&Value,view:Viewport)->bool {
  if !self.open{return false;}
  if let Some(rx)=&self.scan {if let Ok(result)=rx.try_recv(){match result{Ok(entries)=>self.entries=entries,Err(e)=>self.error=Some(e)}self.scan=None;}}
  let left=input["left"]==true;let pressed=left&&!self.previous_left;let released=!left&&self.previous_left;self.previous_left=left;
  if input["escape"]==true||input["browser_keys"].as_array().is_some_and(|es|es.iter().any(|e|e[0]==256)){self.close();return true;}
  let pointer=serde_json::from_value::<[f64;2]>(input["pointer"].clone()).ok();let rects=self.rects(view);
  if let Some(p)=pointer {if contains(Self::frame(view),p){let wheel=input["wheel"][1].as_f64().unwrap_or(0.);if wheel!=0.{self.first=(self.first as isize-(wheel*3.).round() as isize).max(0) as usize;self.first=self.first.min(self.entries.len().saturating_sub(self.visible(view)));}}}
  let hit=pointer.and_then(|p|rects.iter().position(|r|contains(*r,p)));
  if pressed{self.armed=hit;}
  if released{let action=self.armed.take().filter(|a|Some(*a)==hit);if let Some(action)=action{
   if action<6 {let home=home_directory();let target=if crate::platform_profile::CURRENT.touch()&&self.vinyl {match action{0=>self.path.parent().unwrap_or(&self.path).to_owned(),1=>home.join("Documents"),_=>self.path.clone()}}else{match action{0=>self.path.parent().unwrap_or(&self.path).to_owned(),1=>home,2=>home.join("Desktop"),3=>home.join("Downloads"),4=>PathBuf::from("/Volumes"),_=>PathBuf::from("/")}};self.navigate(target);}
   else if action<6+self.visible(view){let index=self.first+action-6;if let Some(entry)=self.entries.get(index){if entry.directory {self.navigate(entry.path.clone());}else if let Some(i)=self.selected.iter().position(|v|*v==index){self.selected.remove(i);}else{if self.scripts||self.sound_audio||self.custom_sound{self.selected.clear();}self.selected.push(index);}}}
   else {match action-6-self.visible(view){0=>self.close(),1=>{if !self.selected.is_empty(){self.selection=Some((self.selected.iter().map(|i|self.entries[*i].path.clone()).collect(),false));self.close();}},_=>{if !self.sticker_json&&!self.scripts&&!self.sound_audio&&!self.custom_sound&&self.scan.is_none()&&self.error.is_none(){self.selection=Some((vec![self.path.clone()],true));self.close();}}}}
  }}true
 }
 pub fn surface(&self,view:Viewport)->Value{
  if !self.open{return Value::Null;}let r=Self::frame(view);let c=(r[3]/560.).min(r[2]/760.);let rects=self.rects(view);
  let mut labels=vec![json!({"text":if self.sticker_json{"IMPORT STICKER — select exported geometry JSON"}else if self.vinyl{if crate::platform_profile::CURRENT.touch(){"VINYL SIM — select a WAV from Mirror in Files"}else{"VINYL SIM — select an audio file"}}else if self.wav_only{"DRUM RACK — choose one WAV sample"}else if self.custom_sound{"CHOOSE SOUND — ChucK script or audio file"}else if self.sound_audio{"CHOOSE SOUND — select an audio file"}else if self.scripts{"CHOOSE SOUND — select a ChucK script"}else{"IMPORT — audio, MIDI or plugins · MIDI opens at the playhead"},"rect":[r[0]+12.*c,r[1]+8.*c,r[2]-24.*c,24.*c],"size":18.*c,"color":[245,235,220]}),json!({"text":self.path.to_string_lossy().chars().map(|c|if c.is_control(){' '}else{c}).take(120).collect::<String>(),"rect":[r[0]+12.*c,r[1]+34.*c,r[2]-24.*c,22.*c],"size":13.*c,"color":[210,205,195]})];
  let mut faces=vec![json!({"rect":r,"radius":8.*c,"color":[34,30,40],"alpha":1.})];
  for (i,rect) in rects.iter().enumerate(){let (text,selected)=if i<6{if self.vinyl&&crate::platform_profile::CURRENT.touch(){if i>1{continue;}(["Up","Documents"][i].to_owned(),false)}else{(["Up","Home","Desktop","Downloads","Volumes","Root"][i].to_owned(),false)}}else if i<6+self.visible(view){let index=self.first+i-6;let Some(e)=self.entries.get(index)else{continue;};(format!("{} {}",if e.directory{"[folder]"}else if self.selected.contains(&index){"[x]"}else{"[ ]"},e.path.file_name().unwrap_or_default().to_string_lossy()),self.selected.contains(&index))}else{(if self.sticker_json{["Cancel","Import geometry",""][i-6-self.visible(view)]}else if self.vinyl{["Cancel","Load deck",""][i-6-self.visible(view)]}else if self.wav_only{["Cancel","Use sample",""][i-6-self.visible(view)]}else if self.sound_audio||self.custom_sound{["Cancel","Use sound",""][i-6-self.visible(view)]}else if self.scripts{["Cancel","Choose script",""][i-6-self.visible(view)]}else{["Cancel","Import selected","Import this folder"][i-6-self.visible(view)]}.to_owned(),false)};
   faces.push(json!({"rect":rect,"radius":3.*c,"color":if selected{[96,68,112]}else{[54,47,62]},"alpha":1.}));labels.push(json!({"text":text.chars().map(|c|if c.is_control(){' '}else{c}).take(100).collect::<String>(),"rect":rect,"size":14.*c,"color":[245,235,220]}));
  }
  let status=if self.scan.is_some(){"Loading…".into()}else if let Some(e)=&self.error{e.clone()}else{format!("{} items · {} selected · scroll to browse",self.entries.len(),self.selected.len())};
  labels.push(json!({"text":status.chars().map(|c|if c.is_control(){' '}else{c}).take(200).collect::<String>(),"rect":[r[0]+12.*c,r[1]+r[3]-72.*c,r[2]-24.*c,22.*c],"size":13.*c,"color":[220,195,160]}));
  json!({"clip":[0.,0.,view.width,view.height],"labels":labels,"browser_faces":faces})
 }
}

#[cfg(test)]
mod tests {
 use super::*;
 fn view()->Viewport{Viewport{width:1000.,height:800.,canvas_scale:1.}}
 fn click(p:&mut Picker,index:usize){let r=p.rects(view())[index];let point=[r[0]+2.,r[1]+2.];p.input(&json!({"left":false,"pointer":point}),view());p.input(&json!({"left":true,"pointer":point}),view());p.input(&json!({"left":false,"pointer":point}),view());}
 #[test]fn selection_requires_matching_release_and_never_opens_os_dialog(){
  let mut p=Picker::default();p.open=true;p.entries=vec![Entry{path:PathBuf::from("/tmp/song.wav"),directory:false}];
  click(&mut p,6);assert_eq!(p.selected,vec![0]);
  let import_button=7+p.visible(view());click(&mut p,import_button);assert!(!p.open);assert_eq!(p.take_selection().unwrap(),(vec![PathBuf::from("/tmp/song.wav")],false));
 }
 #[test]fn escape_consumes_input_and_cancels_selection(){let mut p=Picker::default();p.open=true;assert!(p.input(&json!({"browser_keys":[[256,0]]}),view()));assert!(!p.open);assert!(p.take_selection().is_none());}
 #[test]fn directory_scan_filters_files_and_preserves_plugin_bundles(){
  let root=std::env::temp_dir().join(format!("mirror-picker-{}",crate::platform_runtime::process_id()));std::fs::create_dir_all(root.join("folder")).unwrap();std::fs::create_dir_all(root.join("Synth.vst3")).unwrap();std::fs::write(root.join("song.wav"),[]).unwrap();std::fs::write(root.join("ignore.txt"),[]).unwrap();
  let mut p=Picker::default();p.kind=Kind::Mixed;p.open=true;p.navigate(root.clone());let result=p.scan.take().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();assert_eq!(result.len(),3);assert!(result[0].directory);assert!(!result.iter().find(|e|e.path.ends_with("Synth.vst3")).unwrap().directory);std::fs::remove_dir_all(root).unwrap();
 }
 #[test]fn overlay_satisfies_native_surface_contract(){let mut p=Picker::default();p.open=true;assert!(super::super::plugin_surface::valid(&json!({"groups":[p.surface(view())]})));}
}
