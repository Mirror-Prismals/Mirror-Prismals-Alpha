//! Monastery interactions and real elapsed-time incense consumption.
use crate::{audio::{V,add,sub,mul,dot,length,unit,vector},host::Host};
use serde_json::{json,Value};
use std::time::Instant;
pub(crate) const BURN_SECONDS:f64=1800.;
pub(crate) const STICK_LENGTH:f64=0.14;
#[derive(Default)]
pub(crate) struct State {
 epoch:Option<Instant>, pub lighter:bool, held:bool,
 pub ignition:Option<f64>, pub lit:Option<f64>, pub spent:bool,
 pub smoke_end:Option<f64>, event:Option<Value>, caption:Option<String>,
}
impl State {
 #[cfg(test)] pub(crate) fn set_elapsed(&mut self,seconds:f64){self.epoch=Some(Instant::now()-std::time::Duration::from_secs_f64(seconds));}
 pub fn now(&self)->f64 {self.epoch.map_or(0.,|t|t.elapsed().as_secs_f64())}
 pub fn remaining(&self,now:f64)->f64 {if self.spent{0.}else{self.lit.map_or(1.,|t|(1.-(now-t)/BURN_SECONDS).clamp(0.,1.))}}
 pub fn tip(&self,base:V,now:f64)->V {add(base,[0.,STICK_LENGTH*self.remaining(now),0.])}
 fn target(eye:V,ray:V,p:V)->bool {let d=sub(p,eye);let t=dot(d,ray);t>0.&&t<2.2&&length(sub(d,mul(ray,t)))<0.12}
 /// The physical burn uses an absolute monotonic clock, never frame-count or capped dt.
 fn evolve(&mut self,now:f64,flame:bool) {
  if self.lit.is_none()&&!self.spent {
   if flame {let start=*self.ignition.get_or_insert(now);if now-start>=2.{self.lit=Some(now);self.ignition=None;}}
   else {self.ignition=None;}
  }
  if let Some(start)=self.lit {if now-start>=BURN_SECONDS {self.spent=true;self.smoke_end=Some(start+BURN_SECONDS+5.);self.lit=None;}}
 }
 pub fn audicle(&self)->Option<u64>{self.event.as_ref().and_then(|e|e["audicle"].as_u64())}
 pub fn snapshot(&self,now:f64)->Value {json!({"audicle":self.audicle(),"lighter_held":self.lighter,"igniting":self.ignition.is_some(),"burning":self.lit.is_some(),"spent":self.spent,"remaining_seconds":self.remaining(now)*BURN_SECONDS,"remaining_length_m":self.remaining(now)*STICK_LENGTH,"caption":self.caption})}
 fn inner(&mut self,host:&mut Host,hook:&str,input:&Value)->Result<Value,String> {
  if hook=="Close" {if let Some(e)=self.event.take(){host.active_audicle=e["audicle"].as_u64();host.invoke("AudicleSystem.Cancel",e)?;}*self=Self::default();return Ok(Value::Null);}
  if hook=="Snapshot" {return Ok(self.snapshot(self.now()));}
  if hook!="Input"{return Err("unknown monastery hook".into());}
  self.epoch.get_or_insert_with(Instant::now);let now=self.now();
  let Some(site)=host.theatre.venue.as_ref().and_then(|v|v.monastery) else{return Ok(self.snapshot(now));};
  let eye=sub(vector(&input["view"]["position"])?,host.theatre.origin);let ray=unit(vector(&input["view"]["forward"])?);
  let held=input["window"]["flight"]["phone"]["interact"]==true;let pressed=held&&!self.held;self.held=held;
  let blocked=input["blocked"]==true || input["window"]["flight"]["focused"]==false || crate::terrain::nightworld::active(add(eye,host.theatre.origin));
  let visible=|p:V|host.theatre.venue.as_ref().is_some_and(|v|v.trace_local(eye,unit(sub(p,eye)),length(sub(p,eye))-0.03).is_none());
  let stick=!blocked&&Self::target(eye,ray,self.tip(site.incense(),now))&&visible(self.tip(site.incense(),now));
  let lighter=!blocked&&Self::target(eye,ray,site.lighter())&&visible(site.lighter());
  let consumed=!blocked&&(stick||lighter)&&held;
  let old_caption=self.caption.clone();self.caption=None;
  if lighter {self.caption=Some(if self.lighter{"F: put lighter back"}else{"F: pick up lighter"}.into());if pressed{self.lighter=!self.lighter;}}
  if stick {
   self.caption=Some(if self.spent{"F: place a fresh incense stick"}else if self.lit.is_some(){"Incense is burning — about 30 minutes per stick"}else if self.lighter{"Hold F: light incense"}else{"Pick up the lighter beside the incense"}.into());
   if pressed&&self.spent {if let Some(e)=self.event.take(){host.active_audicle=e["audicle"].as_u64();host.invoke("AudicleSystem.Finish",e)?;}self.spent=false;self.smoke_end=None;}
  }
  self.evolve(now,stick&&held&&self.lighter&&!self.spent);
  if (self.ignition.is_some()||self.lit.is_some())&&self.event.is_none(){let e=host.invoke("AudicleSystem.Create",Value::Null)?;host.active_audicle=e["audicle"].as_u64();self.event=Some(e.clone());host.invoke("AudicleSystem.Ready",e.clone())?;host.invoke("AudicleSystem.Go",e)?;}
  if self.ignition.is_none()&&self.lit.is_none()&&!self.spent {if let Some(e)=self.event.take(){host.active_audicle=e["audicle"].as_u64();host.invoke("AudicleSystem.Cancel",e)?;}}
  if self.spent&&self.smoke_end.is_some_and(|t|now>=t){if let Some(e)=self.event.take(){host.active_audicle=e["audicle"].as_u64();host.invoke("AudicleSystem.Finish",e)?;}}
  let mut out=self.snapshot(now);out["consumed_interact"]=json!(consumed);out["caption_changed"]=json!(old_caption!=self.caption);Ok(out)
 }
 pub fn dispatch(&mut self,host:&mut Host,hook:&str,input:&Value)->Result<Value,String>{let parent=host.active_audicle;let out=self.inner(host,hook,input);host.active_audicle=parent;out}
}
#[cfg(test)]mod tests {
 use super::*;
 #[test]fn monastery_ignition_consumption_and_ash(){let mut s=State::default();s.evolve(0.,true);s.evolve(1.9,true);assert!(s.lit.is_none());s.evolve(2.,true);assert_eq!(s.lit,Some(2.));assert!((s.remaining(902.)-0.5).abs()<1e-12);assert!((s.tip([0.;3],902.)[1]-0.07).abs()<1e-12);s.evolve(1802.,false);assert!(s.spent);assert!(s.lit.is_none());assert_eq!(s.remaining(1802.),0.);assert_eq!(s.smoke_end,Some(1807.));}
 #[test]fn monastery_aborted_ignition_and_absolute_time(){let mut s=State::default();s.evolve(0.,true);s.evolve(1.,false);s.evolve(5.,true);assert!(s.lit.is_none());s.evolve(7.,true);s.evolve(4000.,false);assert!(s.spent);assert_eq!(s.smoke_end,Some(1812.));}
 #[test]fn monastery_pick_requires_close_aim(){assert!(State::target([0.;3],[0.,0.,1.],[0.,0.,1.]));assert!(!State::target([0.;3],[0.,0.,1.],[0.,0.,3.]));assert!(!State::target([0.;3],[0.,0.,1.],[0.2,0.,1.]));}
}
