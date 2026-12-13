//! Deterministic MIDI performance courses. Pure control-thread data; no audio
//! callback work, document mutation, wall clock, or randomized hash state.
use serde::{Serialize,Deserialize};
use serde_json::Value;
use serde_json::json;
use std::time::Instant;
static SUPPRESSED:std::sync::Mutex<Option<String>>=std::sync::Mutex::new(None);
pub(crate) fn suppressed(track:&str)->bool{SUPPRESSED.lock().unwrap().as_deref()==Some(track)}
#[derive(Default)]
pub(crate) struct Game{pub session:Option<Session>}
pub(crate) struct Session{pub course:Course,pub original:Value,pub take:Take,epoch:Instant,down:bool,pub playing:bool,pub finished:bool,releases:Vec<(f64,Tone)>}
impl Game{
 pub fn open(&mut self,clip:Value)->Result<(),String>{let course=Course::generate(&clip)?;*SUPPRESSED.lock().unwrap()=Some(course.track.clone());self.session=Some(Session{course,original:clip,take:Take::default(),epoch:Instant::now(),down:false,playing:false,finished:false,releases:vec![]});Ok(())}
 pub fn close(&mut self){self.session=None;*SUPPRESSED.lock().unwrap()=None;}
 pub fn active(&self)->bool{self.session.is_some()}
 pub fn update(&mut self,input:&Value,width:f64,height:f64)->Vec<Value>{
  let Some(s)=self.session.as_mut()else{return vec![]};let t=s.epoch.elapsed().as_secs_f64()-2.;let mut out=vec![];
  let down=input["left"]==true;let pressed=down&&!s.down;s.down=down;
  if input["focused"]==false{out.push(json!({"action":"close"}));return out;}
  if t>=0.&&!s.playing&&!s.finished{s.playing=true;out.push(json!({"action":"play"}));}
  let radius=32.;let p=serde_json::from_value::<[f64;2]>(input["pointer"].clone()).ok();
  if pressed{if let Some(p)=p{
   if p[1]<64.{if p[0]>width-140.{out.push(json!({"action":"close"}));}else if s.finished&&p[0]>width-300.{out.push(json!({"action":"apply"}));}}
   else if !s.finished{
    let candidate=s.course.targets.iter().enumerate().filter(|(i,g)|(g.seconds-t).abs()<=0.25&&!s.take.hits.iter().any(|h|h.target==*i)).filter(|(_,g)|{let x=g.position[0]*width;let y=80.+g.position[1]*(height-110.);(p[0]-x).hypot(p[1]-y)<=radius}).min_by(|a,b|(a.1.seconds-t).abs().total_cmp(&(b.1.seconds-t).abs())).map(|(i,_)|i);
    if let Some(index)=candidate{if let Ok(tones)=s.take.hit(&s.course,index,t){for tone in tones{out.push(json!({"action":"note","pitch":tone.pitch,"velocity":tone.velocity}));s.releases.push((t+tone.duration,tone.clone()));}}}
   }
  }}
  s.releases.retain(|(until,tone)|{if *until<=t{out.push(json!({"action":"note","pitch":tone.pitch,"velocity":0.}));false}else{true}});
  let end=s.course.targets.iter().flat_map(|g|g.tones.iter().map(move|n|g.seconds+n.duration)).fold(0.,f64::max)+0.5;
  if t>end&&!s.finished{s.finished=true;out.push(json!({"action":"pause"}));}
  out
 }
 pub fn overlay(&self,width:f64,height:f64)->Value{
  let Some(s)=&self.session else{return json!([])};let t=s.epoch.elapsed().as_secs_f64()-2.;let mut faces=vec![json!({"rect":[0.,0.,width,height],"color":[8,12,22],"alpha":1.,"radius":0.})];let mut labels=vec![];
  let title=if s.finished{format!("PERFORMANCE COMPLETE — {:.1}% | APPLY TIMING or CLOSE to discard",s.take.score(&s.course)*100.)}else if t<0.{format!("READY {:.0} — click circles as the rings arrive",(-t).ceil())}else{format!("MIDI PERFORMANCE | {:.1}% | {} hits",s.take.score(&s.course)*100.,s.take.hits.len())};
  labels.push(json!({"rect":[20.,12.,(width-330.).max(100.),40.],"text":title,"size":16.,"color":[230,240,250],"fit":true}));
  for(x,text)in [(width-130.,"CLOSE"),(width-290.,if s.finished{"APPLY TIMING"}else{""})]{labels.push(json!({"rect":[x,12.,145.,40.],"text":text,"size":15.,"color":[90,230,210],"fit":true}));}
  for(i,g)in s.course.targets.iter().enumerate(){if labels.len()>=250{break;}let delta=g.seconds-t;if !(-0.25..=1.2).contains(&delta)||s.take.hits.iter().any(|h|h.target==i){continue;}let x=g.position[0]*width;let y=80.+g.position[1]*(height-110.);let approach=32.+delta.max(0.)/1.2*48.;
   faces.push(json!({"rect":[x-approach,y-approach,approach*2.,approach*2.],"color":[60,115,150],"alpha":0.45,"radius":approach,"circle":true}));
   faces.push(json!({"rect":[x-32.,y-32.,64.,64.],"color":if delta.abs()<0.08{[110,250,210]}else{[45,160,200]},"alpha":1.,"radius":32.,"circle":true}));
   labels.push(json!({"rect":[x-24.,y-12.,48.,24.],"text":format!("{}",i+1),"size":16.,"center":true,"color":[0,10,20]}));
  }
  json!([{"clip":[0.,0.,width,height],"browser_faces":faces,"labels":labels}])
 }
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
pub(crate) struct Tone{pub id:String,pub pitch:u8,pub velocity:f64,pub duration:f64}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
pub(crate) struct Target{pub seconds:f64,pub position:[f64;2],pub tones:Vec<Tone>,pub slide:bool}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
pub(crate) struct Course{pub clip:String,pub track:String,pub bpm:f64,pub targets:Vec<Target>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
pub(crate) struct Hit{pub target:usize,pub performed_seconds:f64,pub offset_seconds:f64,pub points:u32}
#[derive(Default)]
pub(crate) struct Take{pub hits:Vec<Hit>}
fn finite(v:&Value,name:&str)->Result<f64,String>{v.as_f64().filter(|v|v.is_finite()).ok_or_else(||format!("Invalid MIDI {name}"))}
impl Course{
 pub fn generate(clip:&Value)->Result<Self,String>{
  if clip["kind"]!="midi"{return Err("Choose a MIDI clip".into());}
  let bpm=finite(&clip["bpm"],"tempo")?;if !(1. ..=1000.).contains(&bpm){return Err("Invalid MIDI tempo".into());}
  let source=clip["notes"].as_array().ok_or("Missing MIDI notes")?;
  if source.is_empty()||source.len()>8192{return Err("Course needs 1..8192 MIDI notes".into());}
  let mut notes=Vec::new();
  for n in source{
   let quarter=finite(&n["quarter"],"onset")?;
   let duration=finite(&n["length_quarters"],"length")?*60./bpm;
   let velocity=finite(&n["velocity"],"velocity")?;
   let pitch=n["pitch"].as_u64().filter(|p|*p<128).ok_or("Invalid MIDI pitch")? as u8;
   if quarter<0.||duration<=0.||!(0. ..=1.).contains(&velocity){return Err("Invalid MIDI note".into());}
   if velocity==0.{continue;}
   notes.push((quarter*60./bpm,Tone{id:n["id"].as_str().ok_or("Missing note identity")?.into(),pitch,velocity,duration}));
  }
  notes.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.pitch.cmp(&b.1.pitch)).then(a.1.id.cmp(&b.1.id)));
  let mut targets:Vec<Target>=Vec::new();
  for(seconds,tone)in notes{
   // Exact chords are one gesture. Nearby but unequal onsets remain separate
   // events and are connected by a slide, preserving their musical offsets.
   if let Some(last)=targets.last_mut(){if last.seconds==seconds{last.tones.push(tone);continue;}}
   let slide=targets.last().is_some_and(|t|seconds-t.seconds<0.18);
   targets.push(Target{seconds,position:[0.;2],tones:vec![tone],slide});
  }
  // Hash the musical content, not clip names/IDs or JSON insertion order.
  let mut seed=0xcbf29ce484222325u64;
  for t in &targets{for byte in t.seconds.to_bits().to_le_bytes().into_iter().chain(t.tones.iter().flat_map(|n|[n.pitch].into_iter().chain(n.duration.to_bits().to_le_bytes()).chain(n.velocity.to_bits().to_le_bytes()))){seed=(seed^byte as u64).wrapping_mul(0x100000001b3);}}
  let mut previous=[0.5,0.5];let mut previous_time=0.;
  for t in &mut targets{
   seed^=seed<<13;seed^=seed>>7;seed^=seed<<17;
   let angle=(seed as f64/u64::MAX as f64)*std::f64::consts::TAU;
   let distance=((t.seconds-previous_time)*0.35).clamp(0.035,0.24);
   t.position=[(previous[0]+angle.cos()*distance).clamp(0.12,0.88),(previous[1]+angle.sin()*distance).clamp(0.16,0.84)];
   previous=t.position;previous_time=t.seconds;
  }
  Ok(Self{clip:clip["id"].as_str().ok_or("Missing clip identity")?.into(),track:clip["track"].as_str().ok_or("Missing track identity")?.into(),bpm,targets})
 }
}
impl Take{
 /// A successful hit returns the complete chord for the live MIDI adapter.
 /// Misses emit nothing: the scheduled source notes must be suppressed by
 /// the performance owner, while every other track continues normally.
 pub fn hit<'a>(&mut self,c:&'a Course,index:usize,seconds:f64)->Result<&'a [Tone],String>{
  let target=c.targets.get(index).ok_or("Missing course target")?;
  if !seconds.is_finite()||seconds<0.||self.hits.iter().any(|h|h.target==index){return Err("Invalid or duplicate performance hit".into());}
  let offset=seconds-target.seconds;if offset.abs()>0.25{return Err("Outside hit window".into());}
  let points=(1000.*(1.-offset.abs()/0.25)).round()as u32;
  self.hits.push(Hit{target:index,performed_seconds:seconds,offset_seconds:offset,points});
  Ok(&target.tones)
 }
 pub fn score(&self,c:&Course)->f64{self.hits.iter().map(|h|h.points as f64).sum::<f64>()/(c.targets.len().max(1)as f64*1000.)}
 /// Reviewable replacement proposal. Only hit onsets move; misses, note
 /// lengths, velocities, pitches and other clip fields stay unchanged.
 pub fn proposal(&self,c:&Course,original:&Value)->Result<Value,String>{
  if Course::generate(original)?!=*c{return Err("MIDI changed during the performance; keep the take for review".into());}
  let mut result=original.clone();
  for hit in &self.hits{let target=&c.targets[hit.target];for n in result["notes"].as_array_mut().ok_or("Missing MIDI notes")?{if target.tones.iter().any(|t|n["id"]==t.id){n["quarter"]=serde_json::json!(hit.performed_seconds*c.bpm/60.);}}}
  let length=result["notes"].as_array().unwrap().iter().map(|n|n["quarter"].as_f64().unwrap_or(0.)+n["length_quarters"].as_f64().unwrap_or(0.)).fold(result["length_quarters"].as_f64().unwrap_or(4.),f64::max);
  result["length_quarters"]=json!(length);
  Ok(result)
 }
}
#[cfg(test)]mod tests{
 use super::*;use serde_json::json;
 fn clip()->Value{json!({"id":"c","track":"t","kind":"midi","bpm":120.,"notes":[{"id":"a","quarter":1.,"length_quarters":0.5,"pitch":60,"velocity":0.8},{"id":"b","quarter":1.,"length_quarters":1.,"pitch":64,"velocity":0.7},{"id":"c","quarter":1.1,"length_quarters":0.5,"pitch":67,"velocity":1.}]})}
 #[test]fn course_is_deterministic_and_chords_are_one_target(){let c=clip();let a=Course::generate(&c).unwrap();assert_eq!(a,Course::generate(&c).unwrap());assert_eq!(a.targets.len(),2);assert_eq!(a.targets[0].tones.len(),2);assert!(a.targets[1].slide);}
 #[test]fn game_screen_satisfies_the_production_surface_contract(){
  let mut game=Game::default();game.open(clip()).unwrap();
  for seconds in [0.,2.4,5.]{game.session.as_mut().unwrap().epoch=Instant::now()-std::time::Duration::from_secs_f64(seconds);
   let surface=json!({"groups":game.overlay(1512.,982.)});assert!(super::super::plugin_surface::valid(&surface),"{surface}");}
  game.close();
 }
 #[test]fn take_preserves_chords_and_rejects_stale_midi(){let c=clip();let course=Course::generate(&c).unwrap();let mut take=Take::default();assert_eq!(take.hit(&course,0,0.53).unwrap().len(),2);assert!(take.hit(&course,0,0.54).is_err());let p=take.proposal(&course,&c).unwrap();assert_eq!(p["notes"][0]["quarter"],1.06);assert_eq!(p["notes"][1]["quarter"],1.06);assert_eq!(p["notes"][2],c["notes"][2]);let mut changed=c;changed["bpm"]=json!(100.);assert!(take.proposal(&course,&changed).is_err());assert!(take.score(&course)>0.&&take.score(&course)<0.5);}
 #[test]fn mouse_hit_emits_chord_once_and_schedules_note_offs(){
  let mut game=Game::default();game.open(clip()).unwrap();
  game.session.as_mut().unwrap().epoch=Instant::now()-std::time::Duration::from_millis(2500);
  let position=game.session.as_ref().unwrap().course.targets[0].position;
  let input=json!({"focused":true,"left":true,"pointer":[position[0]*1000.,80.+position[1]*590.]});
  let commands=game.update(&input,1000.,700.);
  assert_eq!(commands.iter().filter(|c|c["action"]=="note"&&c["velocity"].as_f64().unwrap()>0.).count(),2);
  assert!(game.update(&input,1000.,700.).is_empty());
  game.session.as_mut().unwrap().epoch=Instant::now()-std::time::Duration::from_secs(4);
  let commands=game.update(&json!({"left":false,"focused":true}),1000.,700.);
  assert_eq!(commands.iter().filter(|c|c["action"]=="note"&&c["velocity"]==0.).count(),2);
  game.close();assert!(!game.active());assert!(!suppressed("t"));
 }
}
