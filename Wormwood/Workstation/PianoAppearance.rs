//! Piano-only preferences. The arrangement's appearance is never changed here.
use serde::{Serialize,Deserialize};
use std::sync::{Mutex,OnceLock,atomic::{AtomicUsize,Ordering}};
#[derive(Clone,Serialize,Deserialize)]#[serde(default)]pub(crate) struct Config{pub cameras:[usize;2],pub notes:String,pub background:String,pub key_rgb:bool,pub note_rgb:bool,pub rgb_divisor:f64,pub rgb_endpoints:bool,pub rgb_themes:std::collections::BTreeMap<String,Palette>}
impl Default for Config{fn default()->Self{Self{cameras:[crate::theatre::cameras::THEATRE_CAMERA;2],notes:"bubble".into(),background:"passthrough".into(),key_rgb:false,note_rgb:false,rgb_divisor:0.,rgb_endpoints:false,rgb_themes:Default::default()}}}
pub(crate) const STYLES:[(&str,&str);6]=[("bubble","Bubbles"),("gem","Gem"),("classic","Classic Minimal"),("modern","Modern Minimal"),("candy","Cardinal candy"),("pill","Pill")];
struct State{saved:Config,current:Config,source:Option<String>,parameters:[f32;3],revision:u64}
static STATE:OnceLock<Mutex<State>>=OnceLock::new();static STYLE:AtomicUsize=AtomicUsize::new(0);
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path().map(|p|p.with_file_name("piano-appearance.json"))}
fn state()->&'static Mutex<State>{STATE.get_or_init(||{let mut config=path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Config>(&b).ok()).unwrap_or_default();if !STYLES.iter().any(|v|v.0==config.notes){config.notes="bubble".into();}normalize(&mut config);let source=if config.background=="workspace"{None}else{match super::background::read_source(&config.background){Ok(s)=>s,Err(_)=>{config.background="plain".into();None}}};STYLE.store(STYLES.iter().position(|v|v.0==config.notes).unwrap_or(0),Ordering::Release);super::background::auxiliary_source(source.as_deref());let parameters=super::background::parameters_for(&config.background);Mutex::new(State{saved:config.clone(),current:config,source,parameters,revision:1})})}
pub(crate) fn config()->Config{state().lock().unwrap().current.clone()}
pub(crate) fn style_code()->usize{let _=state();STYLE.load(Ordering::Acquire)}
pub(crate) fn preview_style(index:usize){if let Some((id,_))=STYLES.get(index){let mut s=state().lock().unwrap();s.current.notes=(*id).into();s.revision+=1;STYLE.store(index,Ordering::Release);}}
pub(crate) fn preview_background(id:&str)->Result<(),String>{let source=if id=="workspace"{None}else{super::background::read_source(id)?};super::background::auxiliary_source(source.as_deref());let mut s=state().lock().unwrap();s.current.background=id.into();s.source=source;s.parameters=super::background::parameters_for(id);s.revision+=1;Ok(())}
pub(crate) fn restore(){let saved=state().lock().unwrap().saved.clone();state().lock().unwrap().current.cameras=saved.cameras;state().lock().unwrap().current.rgb_themes=saved.rgb_themes.clone();preview_palette(&saved);preview_style(STYLES.iter().position(|v|v.0==saved.notes).unwrap_or(0));let _=preview_background(&saved.background);}
pub(crate) fn save()->Result<(),String>{let mut s=state().lock().unwrap();let path=path().ok_or("Piano settings location unavailable")?;std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;let temp=path.with_extension("json.tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&s.current).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;s.saved=s.current.clone();Ok(())}
pub(crate) fn frame()->(u64,Option<String>,bool,[f32;3]){let s=state().lock().unwrap();(s.revision,s.source.clone(),s.current.background=="workspace",s.parameters)}
pub(crate) fn backgrounds()->Vec<super::background::Entry>{let mut v=vec![super::background::Entry{id:"workspace".into(),name:"Use workspace background".into(),path:None}];v.extend(super::background::entries().into_iter().filter(|e|!matches!(e.id.as_str(),"passthrough-vr")));v}

pub(crate) fn source_changed(path:&std::path::Path)->Result<bool,String>{let id=config().background;let stem=path.file_stem().and_then(|s|s.to_str()).unwrap_or("");let name=stem.strip_suffix(".params").unwrap_or(stem);if name!=id{return Ok(false);}if stem.ends_with(".params"){state().lock().unwrap().parameters=super::background::parameters_for(&id);}else{preview_background(&id)?;}Ok(true)}

// Zero selects the clip EDO. A custom divisor affects coloration only.
fn normalize(c:&mut Config){for i in &mut c.cameras{*i%=crate::theatre::cameras::CAMERA_IDS.len();}if !c.rgb_divisor.is_finite()||c.rgb_divisor<2.{c.rgb_divisor=0.;}else{c.rgb_divisor=c.rgb_divisor.min(4096.);}}
pub(crate) fn preview_palette(config:&Config){let mut s=state().lock().unwrap();s.current.key_rgb=config.key_rgb;s.current.note_rgb=config.note_rgb;s.current.rgb_divisor=config.rgb_divisor;s.current.rgb_endpoints=config.rgb_endpoints;normalize(&mut s.current);s.revision+=1;}
pub(crate) fn palette_action(action:u8,fine:bool){let mut c=config();match action{0=>c.key_rgb=!c.key_rgb,1=>c.note_rgb=!c.note_rgb,2=>c.rgb_endpoints=!c.rgb_endpoints,3=>c.rgb_divisor=0.,4|5=>{let d=if c.rgb_divisor==0.{18.}else{c.rgb_divisor};let step=if fine{0.1}else{1.};c.rgb_divisor=((d+if action==4{-step}else{step})*10.).round().clamp(20.,40960.)/10.;},_=>{}}preview_palette(&c);}
impl Config {
 pub(crate) fn rgb(&self,key:u8,edo:u16)->[f64;3]{
  let d=if self.rgb_divisor>=2.&&self.rgb_divisor.is_finite(){self.rgb_divisor.min(4096.)}else{f64::from(edo).max(2.)};
  let i=(i32::from(key)-60).rem_euclid(d.floor() as i32) as f64;
  let v=(16777215.*if self.rgb_endpoints{i/(d-1.)}else{(i+0.5)/d}).round() as u32;
  [((v>>16)&255)as f64/255.,((v>>8)&255)as f64/255.,(v&255)as f64/255.]
 }
}

#[derive(Clone,Serialize,Deserialize)]
pub(crate) struct Palette {key_rgb:bool,note_rgb:bool,rgb_divisor:f64,rgb_endpoints:bool}
pub(crate) fn remember_palette(theme:&str){if theme.is_empty(){return;}let mut s=state().lock().unwrap();let c=&s.current;let p=Palette{key_rgb:c.key_rgb,note_rgb:c.note_rgb,rgb_divisor:c.rgb_divisor,rgb_endpoints:c.rgb_endpoints};s.current.rgb_themes.insert(theme.into(),p);}
pub(crate) fn theme_palette(theme:&str,mut fallback:Config){if let Some(p)=state().lock().unwrap().current.rgb_themes.get(theme).cloned(){fallback.key_rgb=p.key_rgb;fallback.note_rgb=p.note_rgb;fallback.rgb_divisor=p.rgb_divisor;fallback.rgb_endpoints=p.rgb_endpoints;}preview_palette(&fallback);}

// The two choices share Apply/Cancel but never the active camera or pan.
pub(crate) fn camera(piano:bool)->usize{state().lock().unwrap().current.cameras[piano as usize]}
pub(crate) fn camera_label(piano:bool)->String{
    format!("Camera   {}   >",crate::theatre::cameras::CAMERA_IDS[camera(piano)].replace('_'," "))
}
pub(crate) fn cycle_camera(piano:bool){
    let mut s=state().lock().unwrap();
    let i=&mut s.current.cameras[piano as usize];
    *i=(*i+1)%crate::theatre::cameras::CAMERA_IDS.len();
    s.revision+=1;
}
pub(crate) fn revision()->u64{state().lock().unwrap().revision}
pub(crate) fn parameters()->[f32;3]{state().lock().unwrap().parameters}
pub(crate) fn inherit()->bool{state().lock().unwrap().current.background=="workspace"}
pub(crate) fn passthrough()->bool{
    let (direct,workspace)={let s=state().lock().unwrap();(s.current.background=="passthrough",s.current.background=="workspace")};
    direct || (workspace && super::background::selected()=="passthrough")
}

// The plain piano canvas is for MIDI. Keep explicitly themed editor backdrops.
pub(crate) fn editor_passthrough(automation:bool)->bool{
    if automation && state().lock().unwrap().current.background=="plain" {return true;}
    passthrough()
}

pub(crate) fn fresh_session(){
    let mut s=state().lock().unwrap();
    s.current=Config::default();s.saved=s.current.clone();s.source=None;
    s.parameters=super::background::parameters_for(&s.current.background);
    s.revision+=1;STYLE.store(0,Ordering::Release);
    super::background::auxiliary_source(None);
}
