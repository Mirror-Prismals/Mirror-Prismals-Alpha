//! Experimental block-level native plug-in rendering. Runs on the serialized
//! host control thread, never in the device callback and never a full mix.
use crate::base_system::layer_one::plugin_connection_system::Connection;
use super::{document::State,render_clock::Sequence};
use serde_json::{Value,json};
use std::collections::BTreeMap;
const MAX_FRAMES:usize=2048;
const MAX_TRACKS:usize=8;
pub(crate) const MAX_BATCH_FRAMES:usize=4096;
pub(crate) const MAX_BATCH_BLOCKS:usize=4;

struct Request {
 track:String,generation:u64,sequence:u64,rate:u32,start:u64,clock:[f64;4],
 audio:Vec<[f32;2]>,midi:Vec<(usize,usize,f32)>,held:Option<[f32;128]>,
}
impl Request {
 fn parse(v:&Value)->Result<Self,String>{
  let number=|key:&str,lo:f64,hi:f64|v[key].as_f64().filter(|x|x.is_finite()&&*x>=lo&&*x<=hi).ok_or_else(||format!("Invalid plug-in {key}"));
  let track=v["track"].as_str().filter(|s|!s.is_empty()&&s.len()<=128&&!s.contains('\0')).ok_or("Invalid plug-in track")?.to_owned();
  let generation=v["generation"].as_u64().filter(|v|*v>0).ok_or("Invalid plug-in generation")?;
  let sequence=v["sequence"].as_u64().ok_or("Invalid plug-in sequence")?;
  let rate=v["sample_rate"].as_u64().filter(|v|(8000..=192000).contains(v)).ok_or("Invalid plug-in sample rate")?as u32;
  let start=v["start_frame"].as_u64().filter(|v|*v<=rate as u64*86400).ok_or("Invalid plug-in timeline frame")?;
  let clock=[number("bpm",1.,1000.)?,number("quarters",0.,1440000.)?,number("numerator",1.,64.)?,number("denominator",1.,64.)?];
  if clock[2].fract()!=0.||clock[3].fract()!=0.{return Err("Invalid plug-in meter".into());}
  let pcm=v["audio"].as_array().filter(|a|!a.is_empty()&&a.len()<=MAX_FRAMES).ok_or("Plug-in audio needs 1..2048 stereo frames")?;
  if sequence.checked_add(pcm.len()as u64).is_none(){return Err("Plug-in sequence exhausted".into());}
  let mut audio=Vec::with_capacity(pcm.len());
  for sample in pcm{let pair=sample.as_array().filter(|p|p.len()==2).ok_or("Invalid stereo frame")?;let mut out=[0.;2];for c in 0..2{out[c]=pair[c].as_f64().filter(|x|x.is_finite()&&x.abs()<=16.).ok_or("Invalid plug-in sample")?as f32;}audio.push(out);}
  let held=if let Some(value)=v.get("held") {
   let values=value.as_array().filter(|a|a.len()==128).ok_or("Plug-in held snapshot needs 128 velocities")?;
   let mut held=[0.;128];for(i,value)in values.iter().enumerate(){held[i]=value.as_f64().filter(|v|v.is_finite()&&(0.0..=1.0).contains(v)).ok_or("Invalid held MIDI velocity")?as f32;}Some(held)
  }else{None};
  let empty=Vec::new();
  let events=if held.is_some()&&v.get("midi").is_none(){&empty}else{v["midi"].as_array().filter(|a|a.len()<=128).ok_or("Plug-in MIDI needs at most 128 note events")?};
  if held.is_some()&&!events.is_empty(){return Err("Use held snapshot or MIDI events, not both".into());}
  let mut midi=Vec::with_capacity(events.len());let mut previous=0;
  for e in events{let frame=e["frame"].as_u64().filter(|f|*f<pcm.len()as u64).ok_or("Invalid MIDI event frame")?as usize;
   let note=e["note"].as_u64().filter(|n|*n<128).ok_or("Invalid MIDI note")?as usize;
   let velocity=e["velocity"].as_f64().filter(|v|v.is_finite()&&(0.0..=1.0).contains(v)).ok_or("Invalid MIDI velocity")?as f32;
   if frame<previous{return Err("MIDI events must be in frame order".into());}previous=frame;midi.push((frame,note,velocity));}
  Ok(Self{track,generation,sequence,rate,start,clock,audio,midi,held})
 }
}
fn parse_batch(value:&Value)->Result<Vec<Request>,String>{
 let blocks=value["blocks"].as_array()
  .filter(|rows|(1..=MAX_BATCH_BLOCKS).contains(&rows.len()))
  .ok_or("Plug-in batch needs 1..4 blocks")?;
 let session=value["session_id"].as_str().filter(|id|!id.is_empty())
  .ok_or("Plug-in batch session required")?;
 let revision=value["revision"].as_u64().ok_or("Plug-in batch revision required")?;
 let mut requests:Vec<Request>=Vec::with_capacity(blocks.len());
 let mut frames=0;
 for block in blocks {
  if block.get("blocks").is_some() || block["session_id"].as_str()!=Some(session)
   || block["revision"].as_u64()!=Some(revision)
  {
   return Err("Plug-in batch session or revision mismatch".into());
  }
  let request=Request::parse(block)?;
  frames+=request.audio.len();
  if frames>MAX_BATCH_FRAMES {return Err("Plug-in batch exceeds 4096 stereo frames".into());}
  if let Some(previous)=requests.last() {
   if request.track!=previous.track || request.rate!=previous.rate
    || request.generation!=previous.generation
    || request.sequence!=previous.sequence+previous.audio.len() as u64
   {
    return Err("Plug-in batch requires contiguous blocks of one track and generation".into());
   }
  }
  requests.push(request);
 }
 Ok(requests)
}

struct Chain {connection:Connection,generation:u64,next:u64,rate:u32,held:[f32;128]}
#[derive(Default)]
pub(crate) struct Bridge {chains:BTreeMap<String,Chain>,failed:BTreeMap<String,u64>}
impl Bridge {
 pub fn clear(&mut self){self.chains.clear();self.failed.clear();}
 pub fn process(&mut self,state:&State,root:&str,value:&Value)->Result<Value,String>{
  if value.get("blocks").is_none() {
   return self.process_request(state,root,Request::parse(value)?);
  }
  // Validate the entire batch before advancing any stateful plug-in. A
  // transport or DSP error is not retried, since DSP state may have advanced.
  let requests=parse_batch(value)?;
  let replies=requests.into_iter()
   .map(|request|self.process_request(state,root,request))
   .collect::<Result<Vec<_>,_>>()?;
  Ok(json!({"ok":true,"blocks":replies}))
 }
 fn process_request(&mut self,state:&State,root:&str,request:Request)->Result<Value,String>{
  if self.failed.get(&request.track).is_some_and(|last|request.generation<=*last){return Err("Failed plug-in stream requires a new generation".into());}
  let track=state.tracks.get(&request.track).ok_or("Unknown plug-in track")?;
  if !matches!(track.kind.as_str(),"audio"|"midi"){return Err("Remote plug-ins require an audio or MIDI track".into());}
  if !state.plugins.has_track(&request.track,false){return Err("This track has no native plug-in chain".into());}
  if let Some(old)=self.chains.get(&request.track){
   if request.generation<old.generation{return Err("Stale plug-in generation".into());}
   if request.generation==old.generation&&(request.sequence!=old.next||request.rate!=old.rate){return Err("Plug-in stream changed; start a new generation at sequence zero".into());}
  }
  let replace=self.chains.get(&request.track).is_none_or(|old|old.generation!=request.generation);
  if replace {
   if request.sequence!=0{return Err("New plug-in generation must start at sequence zero".into());}
   if !self.chains.contains_key(&request.track)&&!self.failed.contains_key(&request.track)&&self.chains.len()+self.failed.len()>=MAX_TRACKS{return Err("Remote plug-in track limit reached".into());}
   let connection=state.plugins.clone_track(&request.track,&track.kind,request.rate,root)?;
   self.failed.remove(&request.track);
   self.chains.insert(request.track.clone(),Chain{connection,generation:request.generation,next:0,rate:request.rate,held:[0.;128]});
  }
  let key=request.track.clone();let result=render(self.chains.get_mut(&key).unwrap(),request);
  // Failed native processing has unknown internal state. Reuse requires a
  // freshly cloned chain and a new zero-based sequence, never a guessed retry.
  if result.is_err(){if let Some(chain)=self.chains.remove(&key){self.failed.insert(key,chain.generation);}}result
 }
}
fn render(chain:&mut Chain,mut request:Request)->Result<Value,String>{
 if let Some(held)=request.held {chain.held=held;}
 let mut at=0;let mut event=0;
 while at<request.audio.len(){
  while event<request.midi.len()&&request.midi[event].0==at{let(_,note,velocity)=request.midi[event];chain.held[note]=velocity;event+=1;}
  let until=request.midi.get(event).map_or(request.audio.len(),|e|e.0);
  let mut clock=request.clock;clock[1]+=at as f64/request.rate as f64*clock[0]/60.;
  chain.connection.process_clocked(&request.track,&mut request.audio[at..until],request.rate,request.start+at as u64,clock,&chain.held,Some(Sequence{generation:request.generation,frame:request.sequence+at as u64}))?;
  at=until;
 }
 if request.audio.iter().flatten().any(|v|!v.is_finite()){return Err("Native plug-in produced non-finite audio".into());}
 chain.next=request.sequence+request.audio.len()as u64;
 Ok(json!({"ok":true,"track":request.track,"generation":request.generation,"sequence":request.sequence,"sample_rate":request.rate,"audio":request.audio,"plugin_latency_frames":null}))
}

#[cfg(test)]mod tests{
 use super::*;
 fn packet()->Value{json!({"track":"a","generation":1,"sequence":0,"sample_rate":48000,"start_frame":0,"bpm":120.,"quarters":0.,"numerator":4,"denominator":4,"audio":[[1.,1.],[0.,0.],[0.,0.],[0.,0.]],"midi":[]})}
 #[test]fn remote_plugin_packet_rejects_unbounded_and_invalid_shapes(){let mut v=packet();assert!(Request::parse(&v).is_ok());for key in ["generation","sample_rate","numerator"]{let mut bad=v.clone();bad[key]=json!(0);assert!(Request::parse(&bad).is_err());}v["audio"]=json!(vec![[0.,0.];MAX_FRAMES+1]);assert!(Request::parse(&v).is_err());v=packet();v["midi"]=json!([{"frame":4,"note":60,"velocity":1.}]);assert!(Request::parse(&v).is_err());v["midi"]=json!([{"frame":2,"note":60,"velocity":1.},{"frame":1,"note":60,"velocity":0.}]);assert!(Request::parse(&v).is_err());v=packet();v["audio"][0]=json!([17.,0.]);assert!(Request::parse(&v).is_err());}

 #[test]fn remote_plugin_held_snapshot_replaces_all_voices_and_rejects_mixed_events(){
  let connection=Connection::default();connection.test_install_tail("a",true);
  let mut chain=Chain{connection,generation:1,next:0,rate:48000,held:[0.;128]};
  let mut request=packet();request.as_object_mut().unwrap().remove("midi");let mut held=vec![0.;128];held[60]=0.7;request["held"]=json!(held);
  render(&mut chain,Request::parse(&request).unwrap()).unwrap();assert_eq!(chain.held[60],0.7);
  request["held"]=json!(vec![0.;128]);render(&mut chain,Request::parse(&request).unwrap()).unwrap();assert!(chain.held.iter().all(|v|*v==0.));
  request["midi"]=json!([{"frame":0,"note":60,"velocity":1.}]);assert!(Request::parse(&request).is_err());
  request["midi"]=json!([]);request["held"]=json!(vec![0.;127]);assert!(Request::parse(&request).is_err());request["held"]=json!(vec![2.;128]);assert!(Request::parse(&request).is_err());
 }
 #[test]fn remote_plugin_effect_tail_and_note_events_use_existing_preparation_path(){
  let connection=Connection::default();connection.test_install_tail("a",false);let mut chain=Chain{connection,generation:1,next:0,rate:48000,held:[0.;128]};
  let first=render(&mut chain,Request::parse(&packet()).unwrap()).unwrap();assert_eq!(first["audio"],json!([[1.,1.],[0.5,0.5],[0.25,0.25],[0.125,0.125]]));assert_eq!(chain.connection.test_tail_counters(),(1,1));
  let mut next=packet();next["sequence"]=json!(4);next["audio"]=json!([[0.,0.]]);let result=render(&mut chain,Request::parse(&next).unwrap()).unwrap();assert_eq!(result["audio"],json!([[0.0625,0.0625]]));assert_eq!(chain.connection.test_tail_counters(),(1,2));
  chain.connection.test_install_tail("a",true);let mut notes=packet();notes["generation"]=json!(2);notes["midi"]=json!([{"frame":1,"note":60,"velocity":0.5},{"frame":3,"note":60,"velocity":0.}]);
  let result=render(&mut chain,Request::parse(&notes).unwrap()).unwrap();assert_eq!(result["audio"],json!([[0.,0.],[0.5,0.5],[0.75,0.75],[0.375,0.375]]));assert_eq!(chain.held[60],0.);assert_eq!(chain.connection.test_tail_counters(),(1,3));
 }
}

#[cfg(all(test,target_os="macos"))]mod native_tests{
 use super::*;
 #[test]fn remote_plugin_clones_and_processes_real_native_eq_without_changing_saved_insert(){
  let mut state=State::default();super::super::document::dispatch(&mut state,"PutTrack",&json!({"document_revision":0,"id":"a","name":"Audio","kind":"audio"})).unwrap();
  let added=state.plugins.command(&json!({"op":"add","track":"a","track_kind":"audio","stock":"LShaping","sample_rate":48000})).unwrap();let id=added["inserts"][0]["id"].as_u64().unwrap();state.plugins.command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":12.})).unwrap();
  let saved=state.plugins.command(&json!({"op":"save","id":id})).unwrap();
  let pcm:Vec<[f32;2]>=(0..256).map(|i|{let value=(i as f32*0.13).sin()*0.05;[value,value]}).collect();
  let mut request=json!({"track":"a","generation":1,"sequence":0,"sample_rate":48000,"start_frame":0,"bpm":120.,"quarters":0.,"numerator":4,"denominator":4,"audio":pcm,"midi":[]});
  let mut bridge=Bridge::default();let reply=bridge.process(&state,".",&request).unwrap();assert_eq!(reply["audio"].as_array().unwrap().len(),256);
  assert!(reply["audio"].as_array().unwrap().iter().zip(&pcm).any(|(out,input)|(out[0].as_f64().unwrap()-input[0]as f64).abs()>0.001));
  assert_eq!(state.plugins.command(&json!({"op":"save","id":id})).unwrap(),saved);
  assert!(bridge.process(&state,".",&request).is_err());request["sequence"]=json!(256);bridge.process(&state,".",&request).unwrap();
  request["generation"]=json!(2);request["sequence"]=json!(0);bridge.process(&state,".",&request).unwrap();
  request["generation"]=json!(1);assert!(bridge.process(&state,".",&request).is_err());
 }

 #[test]
 fn validated_native_batch_matches_serial_processing() {
  let mut state=State::default();
  super::super::document::dispatch(&mut state,"PutTrack",&json!({
   "document_revision":0,"id":"a","name":"Audio","kind":"audio"
  })).unwrap();
  let added=state.plugins.command(&json!({
   "op":"add","track":"a","track_kind":"audio","stock":"LShaping","sample_rate":48000
  })).unwrap();
  let id=added["inserts"][0]["id"].as_u64().unwrap();
  state.plugins.command(&json!({
   "op":"stock_parameter","id":id,"parameter":"gain_db","value":12.
  })).unwrap();
  let samples=|start:usize,len:usize|->Vec<[f32;2]>{
   (start..start+len).map(|i|{let value=(i as f32*0.13).sin()*0.05;[value,value]}).collect()
  };
  let first=json!({
   "session_id":"test","revision":3,"track":"a","generation":1,"sequence":0,
   "sample_rate":48000,"start_frame":32000,"bpm":120.,"quarters":1.,"numerator":4,
   "denominator":4,"audio":samples(0,768),"midi":[]
  });
  let mut second=first.clone();
  second["sequence"]=json!(768);
  // Timeline position can wrap while the DSP sequence stays monotonic.
  second["start_frame"]=json!(0);
  second["audio"]=json!(samples(768,1024));
  let batch=|first:&Value,second:&Value|json!({
   "session_id":"test","revision":3,"blocks":[first,second]
  });

  let mut reference=Bridge::default();
  let expected_first=reference.process(&state,".",&first).unwrap();
  let expected_second=reference.process(&state,".",&second).unwrap();
  let mut batch_bridge=Bridge::default();

  let mut invalid=second.clone();
  invalid["sequence"]=json!(769);
  assert!(batch_bridge.process(&state,".",&batch(&first,&invalid)).is_err());
  assert!(batch_bridge.chains.is_empty(),"invalid trailing block must not advance DSP");

  let result=batch_bridge.process(&state,".",&batch(&first,&second)).unwrap();
  assert_eq!(result,json!({"ok":true,"blocks":[expected_first,expected_second]}));
  let mut followup=second;
  followup["sequence"]=json!(1792);
  assert!(batch_bridge.process(&state,".",&followup).is_ok());
 }

}
