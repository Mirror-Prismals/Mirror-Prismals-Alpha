//! Prepared UI cues with independent callback-owned voices. No compilation,
//! allocation, file access or sample ownership changes occur in frame().
use super::{Queue,Vm,mirror_chuck_open,mirror_chuck_compile,mirror_chuck_run,mirror_chuck_active,message};
use crate::platform_runtime::CanonicalPath;
use std::{ffi::CString,path::{Path,PathBuf},sync::OnceLock,collections::BTreeMap,time::{Instant,Duration,SystemTime}};
const BANK:usize=64;
const VOICES:usize=64;
#[derive(Clone,Copy,Default)]struct Trigger{sample:usize,gain:f32}
pub(super) struct Shared{samples:[OnceLock<Box<[[f32;2]]>>;BANK],triggers:Queue<Trigger,256>}
impl Shared{
 pub fn new()->Self{Self{samples:std::array::from_fn(|_|OnceLock::new()),triggers:Queue::new(Trigger::default())}}
 pub fn trigger(&self,sample:usize,gain:f32)->Result<(),String>{
  if !gain.is_finite(){return Err("nonfinite feedback gain".into());}
  if self.triggers.push(Trigger{sample,gain}){Ok(())}else{Err("UI feedback trigger capacity exceeded".into())}
 }
}
struct Entry{slot:usize,path:PathBuf,stamp:Option<SystemTime>,checked:Instant}
pub(super) struct Cache{entries:BTreeMap<String,Entry>,rate:u32}
impl Cache{
 pub fn new(rate:u32)->Self{Self{entries:BTreeMap::new(),rate}}
 pub fn prepare(&mut self,shared:&Shared,root:&Path,relative:&str)->Result<usize,String>{
  if let Some(e)=self.entries.get_mut(relative){
   if e.checked.elapsed()<Duration::from_secs(1){return Ok(e.slot);}
   e.checked=Instant::now();
   if std::fs::metadata(&e.path).ok().and_then(|m|m.modified().ok())==e.stamp{return Ok(e.slot);}
  }
  let path=root.join(relative).mirror_canonicalize().map_err(|e|e.to_string())?;
  if !path.is_file()||path.extension().and_then(|e|e.to_str())!=Some("ck"){return Err("UI sound must be a local .ck file".into());}
  let slot=shared.samples.iter().position(|s|s.get().is_none()).ok_or("UI sample bank is full; reconnect audio to reload it")?;
  let (pcm,complete)=render_bounded(&path,self.rate)?;
  if !complete{return Err("UI cue requires live playback".into());}
  shared.samples[slot].set(pcm.into_boxed_slice()).map_err(|_|"UI sample slot already occupied")?;
  let stamp=std::fs::metadata(&path).ok().and_then(|m|m.modified().ok());
  self.entries.insert(relative.into(),Entry{slot,path,stamp,checked:Instant::now()});Ok(slot)
 }
}
pub(crate) fn render(path:&Path,rate:u32)->Result<Vec<[f32;2]>,String>{render_bounded(path,rate).map(|v|v.0)}
fn render_bounded(path:&Path,rate:u32)->Result<(Vec<[f32;2]>,bool),String>{
 let mut error=[0u8;512];let ptr=unsafe{mirror_chuck_open(rate,error.as_mut_ptr().cast(),error.len())};
 if ptr.is_null(){return Err(message(&error));}let vm=Vm(ptr);
 let path=CString::new(path.to_string_lossy().as_bytes()).map_err(|e|e.to_string())?;
 let gain=CString::new("1").unwrap();let id=unsafe{mirror_chuck_compile(vm.0,path.as_ptr(),gain.as_ptr(),error.as_mut_ptr().cast(),error.len())};
 if id==0{return Err(message(&error));}
 let mut result=Vec::new();let mut pcm=[0f32;128*18];
 // Bounded custom-cue rendering. Environmental shreds keep their live VM path.
 for _ in 0..((rate as usize*4).div_ceil(128)){
  if unsafe{mirror_chuck_run(vm.0,pcm.as_mut_ptr(),128)}==0{return Err("UI cue rendering failed".into());}
  result.extend(pcm.chunks_exact(18).map(|f|[f[17]+f[0],f[17]+f[1]]));
  if unsafe{mirror_chuck_active(vm.0,id)}==0{break;}
 }
 if let Some(last)=result.iter().rposition(|f|f.iter().any(|v|v.abs()>1e-8)){result.truncate(last+1);}else{return Err("UI cue generated no audio".into());}
 if result.iter().flatten().any(|v|!v.is_finite()){return Err("UI cue generated nonfinite audio".into());}
 Ok((result,unsafe{mirror_chuck_active(vm.0,id)}==0))
}
#[derive(Clone,Copy,Default)]struct Voice{sample:usize,cursor:usize,gain:f32,serial:u64,active:bool}
pub(super) struct Voices{voices:[Voice;VOICES],serial:u64}
impl Default for Voices{fn default()->Self{Self{voices:[Voice::default();VOICES],serial:0}}}
impl Voices{
 pub fn begin_block(&mut self,shared:&Shared){
  for _ in 0..255{let Some(t)=shared.triggers.pop()else{break;};
   let slot=self.voices.iter().position(|v|!v.active).unwrap_or_else(||self.voices.iter().enumerate().min_by_key(|(_,v)|v.serial).unwrap().0);
   self.serial=self.serial.saturating_add(1);self.voices[slot]=Voice{sample:t.sample,cursor:0,gain:t.gain,serial:self.serial,active:true};
  }
 }
 pub fn frame(&mut self,shared:&Shared)->[f32;2]{
  let mut out=[0.;2];for v in &mut self.voices{if !v.active{continue;}
   let Some(pcm)=shared.samples.get(v.sample).and_then(|s|s.get())else{v.active=false;continue;};
   if let Some(f)=pcm.get(v.cursor){out[0]+=f[0]*v.gain;out[1]+=f[1]*v.gain;v.cursor+=1;}else{v.active=false;}
  }out
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]
 fn concurrent_chuck_workers_compile_and_render_distinct_cues() {
     let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("Procedures/chuck/daw");
     let start=std::sync::Barrier::new(2);
     std::thread::scope(|scope| {
         let start=&start;
         for cue in ["button_hover.ck","button_click.ck"] {
             let path=root.join(cue);
             scope.spawn(move || {
                 start.wait();
                 for _ in 0..12 {
                     let pcm=render(&path,48000).unwrap();
                     assert!(pcm.iter().flatten().any(|s|s.abs()>0.001));
                 }
             });
         }
     });
 }
 #[test]fn rapid_cues_overlap_at_their_trigger_frames_without_a_backlog(){
  let s=Shared::new();s.samples[0].set(vec![[0.1,-0.2];20].into_boxed_slice()).unwrap();let mut v=Voices::default();
  for i in 0..10{s.trigger(0,1.).unwrap();v.begin_block(&s);let f=v.frame(&s);assert!((f[0]-0.1*(i+1)as f32).abs()<1e-6);}
  for _ in 0..21{v.frame(&s);}assert_eq!(v.frame(&s),[0.;2]);
 }
 #[test]fn saturated_polyphony_steals_oldest_instead_of_queueing_new_voices(){let s=Shared::new();s.samples[0].set(vec![[0.01;2];4].into_boxed_slice()).unwrap();let mut v=Voices::default();for _ in 0..100{s.trigger(0,1.).unwrap();}v.begin_block(&s);assert!((v.frame(&s)[0]-0.64).abs()<1e-6);for _ in 0..4{v.frame(&s);}assert_eq!(v.frame(&s),[0.;2]);assert!(s.triggers.pop().is_none());}
}
