//! Independent cue preferences and auditions, using the normal DAW sound engine.
use super::{settings::{Settings,SoundChoice,SOUND_CUES},panel_layout::Viewport};
use serde_json::{json,Value};
use std::{path::{Path,PathBuf},sync::{mpsc,Arc,atomic::{AtomicBool,Ordering}}};
#[derive(Clone)]struct Variant{name:String,script:String}
#[derive(Default)]pub(crate) struct Setup{
 started:bool,pub step:usize,choices:[SoundChoice;9],saved:[SoundChoice;9],variants:Vec<Vec<Variant>>,
 picker:super::file_picker::Picker,picking_audio:bool,clock:f64,pending:Option<mpsc::Receiver<Result<PathBuf,String>>>,cancel:Arc<AtomicBool>,pub notice:Option<String>,
}
impl Setup{
 pub fn begin(&mut self,settings:&mut Settings){if self.started{return;}self.started=true;self.step=0;self.clock=10.;self.choices=settings.sound_choices();self.saved=self.choices.clone();
  let root=super::cardinal_theme::root();let catalog=std::fs::read(root.join("Procedures/chuck/daw/catalog.json")).ok().and_then(|b|serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
  self.variants=SOUND_CUES.iter().map(|(cue,_)|{let mut result=Vec::new();for entry in catalog[*cue].as_array().into_iter().flatten(){if let (Some(name),Some(script))=(entry["name"].as_str(),entry["script"].as_str()){let path=Path::new(script);if script.len()<4096&&!path.is_absolute()&&!path.components().any(|c|matches!(c,std::path::Component::ParentDir))&&root.join(path).is_file(){result.push(Variant{name:name.chars().take(80).collect(),script:script.into()});}}}if result.is_empty(){result.push(Variant{name:"Default".into(),script:format!("Procedures/chuck/daw/{cue}.ck")});}result}).collect();settings.preview_sound_choices(self.choices.clone());
 }
 pub fn tick(&mut self,dt:f64)->bool{let mut edited=false;
  #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_sound_editor_poll()->*mut std::ffi::c_char;fn free(p:*mut std::ffi::c_void);}let p=ww_sound_editor_poll();if !p.is_null(){free(p.cast());self.notice=Some("Sound saved. Preview it, then Continue to keep this choice.".into());edited=true;}}
  let moving=self.clock<1.5;if dt.is_finite(){self.clock+=dt.clamp(0.,0.1);}moving||edited||self.pending.is_some()}
 pub fn cancel(&mut self,settings:&mut Settings){self.cancel.store(true,Ordering::Release);self.pending=None;self.picker.close();self.choices=self.saved.clone();settings.clear_sound_choices_preview();self.started=false;}
 pub fn advance(&mut self,skip:bool,settings:&mut Settings)->Result<bool,String>{
  if self.pending.is_some(){return Err("Wait for the audio import to finish, or skip sound setup.".into());}
  if skip{self.choices[self.step]=self.saved[self.step].clone();}else{settings.save_sound_choices(self.choices.clone())?;self.saved=self.choices.clone();}
  self.notice=None;self.clock=10.;if self.step+1<SOUND_CUES.len(){self.step+=1;settings.preview_sound_choices(self.choices.clone());Ok(false)}else{settings.clear_sound_choices_preview();Ok(true)}
 }
 pub fn back(&mut self,settings:&mut Settings)->bool{if self.step==0||self.pending.is_some(){return false;}self.choices[self.step]=self.saved[self.step].clone();self.step-=1;self.clock=10.;self.notice=None;settings.preview_sound_choices(self.choices.clone());true}
 fn script(&self)->String{self.choices[self.step].script.clone().unwrap_or_else(||format!("Procedures/chuck/daw/{}.ck",SOUND_CUES[self.step].0))}
 fn resolved(&self)->PathBuf{let script=self.script();let p=PathBuf::from(&script);if p.is_absolute(){p}else{super::cardinal_theme::root().join(p)}}
 fn current_variant(&self)->Option<usize>{let script=self.script();self.variants.get(self.step)?.iter().position(|v|v.script==script)}
 pub fn name(&self)->String{self.current_variant().map(|i|self.variants[self.step][i].name.clone()).unwrap_or_else(||self.resolved().file_stem().unwrap_or_default().to_string_lossy().into_owned())}
 pub fn action(&mut self,id:usize,settings:&mut Settings)->Result<bool,String>{if self.pending.is_some()&&id!=9&&id!=10{return Err("Audio import is still running.".into());}self.notice=None;match id{
  0=>self.choices[self.step].muted=false,1=>self.choices[self.step].muted=true,
  2|3=>{let list=&self.variants[self.step];let at=self.current_variant().map(|i|if id==2{(i+list.len()-1)%list.len()}else{(i+1)%list.len()}).unwrap_or(0);let script=&list[at].script;self.choices[self.step].script=if script==&format!("Procedures/chuck/daw/{}.ck",SOUND_CUES[self.step].0){None}else{Some(script.clone())};},
  4=>{let path=self.resolved();if !path.is_file(){return Err("The selected sound script is missing".into());}settings.sound_preview=Some((path.to_string_lossy().into_owned(),self.choices[self.step].volume.max(1).min(100)as f64/100.));self.clock=0.;},
  5=>{let source=std::fs::read_to_string(self.resolved()).map_err(|e|e.to_string())?;let path=self.create(&source)?;self.choices[self.step].script=Some(path.to_string_lossy().into_owned());open_editor(&path)?;self.notice=Some("Edit and save your sound, then Preview it here.".into());},
  6=>{self.picking_audio=true;self.picker.open_sound_audio();},
  7=>{self.picking_audio=false;self.picker.open_custom_sound();},
  8=>{let mut path=self.resolved();if !path.starts_with(sound_directory()?){path=self.create(&std::fs::read_to_string(path).map_err(|e|e.to_string())?)?;self.choices[self.step].script=Some(path.to_string_lossy().into_owned());}open_editor(&path)?;},
  9=>{self.cancel.store(true,Ordering::Release);self.pending=None;for choice in &mut self.choices{choice.muted=true;}settings.save_sound_choices(self.choices.clone())?;self.saved=self.choices.clone();self.notice=Some("All workstation sound effects are off.".into());},
  10=>{self.cancel(settings);return Ok(true);},_=>{}
 }settings.preview_sound_choices(self.choices.clone());Ok(false)}
 fn create(&self,source:&str)->Result<PathBuf,String>{create_script(SOUND_CUES[self.step].0,source)}
 pub fn poll(&mut self,settings:&mut Settings){let Some(rx)=&self.pending else{return;};match rx.try_recv(){Ok(result)=>{self.pending=None;match result{Ok(path)=>{self.choices[self.step].script=Some(path.to_string_lossy().into_owned());settings.preview_sound_choices(self.choices.clone());self.notice=Some("Custom audio is ready. Preview it, then Continue to save.".into());},Err(e)=>self.notice=Some(e)}},Err(mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.notice=Some("Audio import stopped.".into());},Err(mpsc::TryRecvError::Empty)=>{}}}
 pub fn picker_open(&self)->bool{self.picker.open}
 pub fn picker_surface(&self,view:Viewport)->Value{self.picker.surface(view)}
 pub fn input(&mut self,raw:&Value,view:Viewport,settings:&mut Settings)->bool{
  if !self.picker.open{return false;}
  for event in raw["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16){self.picker.input(&json!({"left":event["left"],"pointer":event["pointer"]}),view);}
  self.picker.input(&json!({"left":raw["editor"]["left"],"pointer":raw["editor"]["pointer"],"wheel":raw["editor"]["wheel"],"escape":raw["editor"]["escape"],"browser_keys":raw["editor"]["browser_keys"]}),view);
  if let Some((files,false))=self.picker.take_selection(){if let Some(path)=files.first(){
   if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("ck")){
    let result=std::fs::read_to_string(path).map_err(|e|e.to_string()).and_then(|source|self.create(&source));
    match result{Ok(script)=>{self.choices[self.step].script=Some(script.to_string_lossy().into_owned());settings.preview_sound_choices(self.choices.clone());self.notice=Some("ChucK sound selected. Edit or preview it here.".into());},Err(e)=>self.notice=Some(e)}
   }else{
    self.cancel=Arc::new(AtomicBool::new(false));let cancel=self.cancel.clone();let path=path.clone();let cue=SOUND_CUES[self.step].0;let(tx,rx)=mpsc::channel();self.pending=Some(rx);self.notice=Some("Importing audio…".into());
    std::thread::spawn(move||{let result=import_audio_script(cue,&path,&cancel);let _=tx.send(result);});
   }
  }}true
 }

 pub fn buttons(&self)->Vec<([f64;4],String,usize)>{let off=self.choices[self.step].muted;let mut out=vec![
 ([24.,174.,294.,34.],format!("{}On",if !off{"[x] "}else{""}),0),([332.,174.,294.,34.],format!("{}Off",if off{"[x] "}else{""}),1),
 ([24.,222.,72.,34.],"Previous".into(),2),([554.,222.,72.,34.],"Next".into(),3),
 ([24.,274.,190.,36.],"Preview sound".into(),4),([230.,274.,190.,36.],"Create your own".into(),5),
 ([24.,326.,190.,34.],"Use audio file".into(),6),([230.,326.,190.,34.],"Choose custom file".into(),7),
 ([24.,554.,190.,32.],"All sounds off".into(),9),([432.,554.,194.,32.],"Skip sound setup".into(),10)];
 if self.choices[self.step].script.is_some(){out.push(([436.,274.,190.,36.],"Edit your sound".into(),8));}out}
 pub fn labels(&self)->Vec<([f64;4],String)>{vec![([24.,124.,602.,32.],format!("{} of 9  ·  {}",self.step+1,SOUND_CUES[self.step].1)),([110.,222.,434.,32.],self.name()),([24.,366.,602.,22.],"Preview auditions the sound even when its preference is Off.".into()),([24.,588.,602.,20.],self.notice.clone().unwrap_or_else(||"Continue saves this sound; Skip leaves its saved setting unchanged.".into()))]}
 pub fn illustration(&self,origin:[f64;2],scale:f64)->(Vec<Value>,Vec<Value>){
  let t=self.clock;let active=t<1.5;let pulse=if active{(1.-(t/0.65).clamp(0.,1.))as f64}else{0.};let mut faces=Vec::new();let mut labels=Vec::new();
  let mut rect=|x:f64,y:f64,w:f64,h:f64,color:[u8;3]|faces.push(json!({"rect":[origin[0]+x*scale,origin[1]+y*scale,w*scale,h*scale],"color":color,"alpha":1.0,"radius":6.*scale}));
  rect(24.,398.,602.,134.,[24,37,44]);let red=[151,35,57];let pale=[229,227,214];
  let caption=match self.step{
   0=>{rect(236.,431.,160.,58.,red);rect(310.+pulse*6.,450.+pulse*5.,12.,22.,pale);"Moving the pointer and clicking"},
   1=>{rect(273.,419.+pulse*10.,88.,80.-pulse*10.,red);"Pressing a keyboard key"},
   2=>{rect(80.+pulse*140.,419.,125.,92.,red);rect(440.-pulse*140.,419.,125.,92.,red);"Opening or closing a panel"},
   3=>{rect(234.,429.+pulse*7.,166.,62.-pulse*7.,red);"Pressing a workstation button"},
   4|5=>{let show=if self.step==4{1.-pulse}else{pulse};rect(120.+(1.-show)*180.,416.,410.*show.max(0.05),96.,red);"Entering or leaving the workstation"},
   6=>{for i in 0..6{rect(136.+i as f64*60.,438.,44.,44.,if active&&t>(i as f64*0.12){red}else{[60,74,80]});}"Starting the workstation"},
   8=>{rect(234.,429.,166.,62.,red);rect(308.+pulse*30.,451.,12.,22.,pale);"Hovering over a button · soft keycap"},
   _=>{rect(115.-pulse*70.,420.,180.,85.,red);rect(342.+pulse*70.,420.,180.,85.,[79,123,144]);"Switching workspaces"},
  };
  if self.step==1{labels.push(json!({"rect":[origin[0]+273.*scale,origin[1]+(431.+pulse*10.)*scale,88.*scale,44.*scale],"text":"K","size":22.*scale,"color":[245,238,220],"center":true}));}
  labels.push(json!({"rect":[origin[0]+36.*scale,origin[1]+503.*scale,578.*scale,24.*scale],"text":caption,"size":12.*scale,"color":[217,228,232],"center":true}));(faces,labels)
 }
}
fn sound_directory()->Result<PathBuf,String>{super::settings::preferences_path().and_then(|p|p.parent().map(|p|p.join("Sounds"))).ok_or("Custom sound folder is unavailable".into())}
pub(crate) fn open_editor(path:&Path)->Result<(),String>{
 #[cfg(target_os="macos")]unsafe{unsafe extern "C"{fn ww_background_edit_shader(path:*const std::ffi::c_char,mode:i32);}let p=std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|e|e.to_string())?;ww_background_edit_shader(p.as_ptr(),-1);Ok(())}
 #[cfg(not(target_os="macos"))]{Err("The sound code editor is currently available on macOS".into())}
}

pub(crate) fn create_script(cue:&str,source:&str)->Result<PathBuf,String>{if source.len()>262144{return Err("Sound script exceeds 256 KiB".into());}let dir=sound_directory()?;std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();let path=dir.join(format!("{cue}-{stamp}.ck"));std::fs::write(&path,source).map_err(|e|e.to_string())?;Ok(path)}

pub(crate) fn import_audio_script(cue:&str,path:&Path,cancel:&AtomicBool)->Result<PathBuf,String>{let converted=super::audio_import::import_file(path,&sound_directory()?.join("Audio"),cancel)?;if cancel.load(Ordering::Acquire){return Err("Audio import cancelled".into());}let quoted=serde_json::to_string(converted.to_str().ok_or("Audio path is not UTF-8")?).map_err(|e|e.to_string())?;create_script(cue,&format!("// Custom audio sound. Edit and preview in Wormwood.\nSndBuf sample => Gain level => dac.chan(17);\n{quoted} => sample.read;\n(me.args()>0 ? Std.atof(me.arg(0)) : 1.0) => level.gain;\nMath.min(sample.length()/second,5.0)::second => now;\n"))}
