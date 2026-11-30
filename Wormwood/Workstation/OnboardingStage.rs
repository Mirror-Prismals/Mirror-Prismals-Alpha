//! Presentation-only choreography. Never writes clips, tracks or transport state.
use super::{panel_motion::{State as Motion,Edge},piano_roll::Editor,piano_workspace::Workspace};
use serde_json::{json,Value};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Hint{pub key:[usize;4],pub panels:[bool;4],pub panel:Option<Edge>,pub page:Option<usize>,pub piano:bool,pub dim:bool}
struct Saved{motion:Motion,piano:bool,spatial:bool,pages:[usize;4]}
pub(crate) struct Piano{pub editor:Editor,pub workspace:Workspace}
#[derive(Default)]
pub(crate) struct Stage{saved:Option<Saved>,hint:Option<Hint>,age:f64,pub piano:Option<Piano>}
impl Stage{
 pub fn hint(&self)->Option<Hint>{self.hint}
 pub fn update(&mut self,hint:Option<Hint>,motion:&mut Motion,piano:&mut bool,spatial:&mut bool,document:&Value,dt:f64)->Result<bool,String>{
  let Some(next)=hint else{
   if let Some(saved)=self.saved.take(){*motion=saved.motion;*piano=saved.piano;*spatial=saved.spatial;super::panel_pages::restore_active(saved.pages);self.hint=None;self.piano=None;return Ok(true);}
   return Ok(false);
  };
  if self.saved.is_none(){self.saved=Some(Saved{motion:motion.clone(),piano:*piano,spatial:*spatial,pages:super::panel_pages::config().active});}
  *piano=false;*spatial=false;
  let changing_layout=|hint:Hint|hint.key[0]==2&&hint.key[1]==3;
  if changing_layout(next)||self.hint.is_some_and(changing_layout){if let Some(saved)=&mut self.saved{saved.pages=super::panel_pages::config().active;}}
  let changed=self.hint!=Some(next);
  if changed{
   let reveal=self.hint.is_none_or(|old|old.panels!=next.panels);
   self.age=if reveal{0.}else{1.};self.hint=Some(next);
   for edge in Edge::ALL{motion.set_fullscreen(edge,false);motion.set_slim(edge,false);}
   motion.set_mobile_page(None);motion.set_preamp(false);
   if let Some(saved)=&self.saved{super::panel_pages::restore_active(saved.pages);}
   if let Some(page)=next.page{super::panel_pages::activate(page);}
   if next.piano&&self.piano.is_none(){self.piano=Some(piano_preview(document)?);}
   if !next.piano{self.piano=None;}
  }
  self.age+=if dt.is_finite(){dt.clamp(0.,0.1)}else{0.};
  for edge in Edge::ALL{let i=edge as usize;let fit_demo=next.key[0]==2&&next.key[1]<=1&&i>=2;let demo_open=!fit_demo||(self.age/3.).floor()as u64%2==0;motion.set_open(edge,next.panels[i]&&demo_open&&(self.age>=i as f64*0.09));}
  Ok(changed||self.age<0.65)
 }
}
fn piano_preview(document:&Value)->Result<Piano,String>{
 let found=document["clips"].as_array().into_iter().flatten().find(|c|c["kind"]=="midi"&&c["notes"].as_array().is_some_and(|n|!n.is_empty())).and_then(|c|c["id"].as_str());
 let fallback=json!({"revision":0,"tracks":[{"id":"onboarding-preview","name":"Theme preview","kind":"midi"}],"clips":[{"id":"onboarding-preview","track":"onboarding-preview","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":8.,"meter":{"numerator":4,"denominator":4},"notes":[
 {"id":"preview-1","pitch":60,"quarter":0.,"length_quarters":1.,"velocity":0.8},
 {"id":"preview-2","pitch":64,"quarter":1.,"length_quarters":1.5,"velocity":0.7},
 {"id":"preview-3","pitch":67,"quarter":2.5,"length_quarters":1.,"velocity":0.9},
 {"id":"preview-4","pitch":72,"quarter":4.,"length_quarters":2.,"velocity":0.75}]}]});
 let mut editor=Editor::default();
 let (doc,id)=if let Some(id)=found.filter(|id|editor.open(document,id).is_ok()){(document,id)}else{editor.open(&fallback,"onboarding-preview")?;(&fallback,"onboarding-preview")};
 let mut workspace=Workspace::default();workspace.focus_clip(doc,id);Ok(Piano{editor,workspace})
}
