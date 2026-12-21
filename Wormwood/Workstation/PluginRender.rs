//! Native chains keep DSP state across natural timeline wraps. Output sequence
//! and generation are independent of wrapped project sample positions.
use super::{document::{Content,State},render_clock::{Clock,Sequence}};
pub(super) fn process_clocked(state:&State,track:&str,pcm:&mut[[f32;2]],rate:u32,clock:&Clock,muted:bool,live:Option<(u64,&[super::midi_capture::Voice])>,timeline_playing:bool)->Result<(),String>{
 process_latency_clocked(state,track,pcm,rate,clock,muted,live,timeline_playing,0)
}

pub(super) fn process_latency_clocked(state:&State,track:&str,pcm:&mut[[f32;2]],rate:u32,clock:&Clock,muted:bool,live:Option<(u64,&[super::midi_capture::Voice])>,timeline_playing:bool,input_latency:usize)->Result<(),String>{
 if state.plugins.has_unavailable_desktop_inserts(track,"playback") {
  pcm.fill([0.;2]);
  return Ok(());
 }
 process_latency_clocked_with(state,track,pcm,rate,clock,muted,live,timeline_playing,input_latency,
  |offset,samples,at,musical,held,sequence,tuned,bend,wheel| {
   state.plugins.process_bent_mapped(track,samples,rate,at,musical,held,sequence,tuned,bend,wheel,input_latency,
    &|chunk,delay|timing_at(state,clock,offset+chunk,delay,rate,Some(track)))
  })
}

pub(super) fn process_clocked_with(
 state:&State,track:&str,pcm:&mut[[f32;2]],rate:u32,clock:&Clock,muted:bool,
 live:Option<(u64,&[super::midi_capture::Voice])>,timeline_playing:bool,
 mut process:impl FnMut(usize,&mut [[f32;2]],u64,[f64;4],&[f32;128],Option<Sequence>,&[[f64;5]],f64)->Result<(),String>,
)->Result<(),String>{
 process_latency_clocked_with(state,track,pcm,rate,clock,muted,live,timeline_playing,0,|offset,pcm,at,musical,held,sequence,tuned,bend,_|process(offset,pcm,at,musical,held,sequence,tuned,bend))
}

/// Timeline address represented by audio already delayed on its way to a node.
/// A fresh generation has no preceding audio: do not synthesize an early note
/// or automation value by clamping a negative historical address to zero.
pub(super) fn delayed_frame(clock:&Clock,offset:usize,delay:usize)->Option<u64>{
 if delay==0{return Some(clock.at(offset));}
 if clock.sequence.is_some_and(|s|s.frame.saturating_add(offset as u64)<delay as u64){return None;}
 let at=clock.start as i128+offset as i128-delay as i128;
 if let Some((a,b))=clock.loop_range {
  let (a,b)=(a as i128,b as i128);
  if at>=b || (at<a && clock.start>=a as u64 && clock.sequence.is_some()) {
   return Some((a+(at-a).rem_euclid(b-a))as u64);
  }
 }
 (at>=0).then_some(at as u64)
}

pub(super) fn timing_at(state:&State,clock:&Clock,offset:usize,delay:usize,rate:u32,track:Option<&str>)->[f64;5]{
 let at=delayed_frame(clock,offset,delay).map(|at|at as f64).unwrap_or_else(|| {
  let elapsed=clock.sequence.map_or(clock.start.saturating_add(offset as u64),|s|s.frame.saturating_add(offset as u64));
  -((delay as u64).saturating_sub(elapsed).max(1)as f64)
 });
 let musical=musical_sample(state,track,at,rate);
 [at,musical[0],musical[1],musical[2],musical[3]]
}

fn musical_at(state:&State,track:&str,at:u64,rate:u32)->[f64;4]{musical_sample(state,Some(track),at as f64,rate)}
fn musical_sample(state:&State,track:Option<&str>,at:f64,rate:u32)->[f64;4]{
 if state.musical_time.multi_clock_mode {
  for id in state.clip_order.iter().rev(){let clip=&state.clips[id];
   if Some(clip.track.as_str())!=track{continue;}
   if let Content::Midi{bpm,numerator,denominator,..}=&clip.content {
    let seconds=at/rate as f64;
    if seconds>=clip.start && seconds<clip.start+clip.duration(){
     return [*bpm,(seconds-clip.start)*bpm/60.,*numerator as f64,*denominator as f64];
    }
   }
  }
 }
 let map=&state.musical_time.map;
 let seconds=at/rate as f64-map.zero_sample as f64/map.sample_rate;
 let quarters=map.quarter_at_seconds(seconds);let signature=map.position(quarters).signature;
 [map.tempo_at(quarters),quarters,signature.numerator as f64,signature.denominator as f64]
}

/// Maximal monotonic sections of a delayed clock. Initial unavailable history
/// is omitted, and every natural wrap starts a new section.
fn history_segments(clock:&Clock,delay:usize)->Vec<(usize,usize,u64)>{
 let elapsed=clock.sequence.map_or(clock.start,|sequence|sequence.frame);
 let mut prefix=(delay as u64).saturating_sub(elapsed);
 if !(clock.sequence.is_some() && clock.loop_range.is_some_and(|(a,_)|clock.start>=a)) {
  prefix=prefix.max((delay as u64).saturating_sub(clock.start));
 }
 let mut offset=prefix.min(clock.frames as u64)as usize;
 let mut result=Vec::new();
 while offset<clock.frames {
  let Some(start)=delayed_frame(clock,offset,delay)else{break;};
  let remaining=clock.frames-offset;
  let len=clock.loop_range.map_or(remaining,|(_,end)|end.saturating_sub(start).min(remaining as u64)as usize);
  if len==0{break;}
  result.push((offset,len,start));offset+=len;
 }
 result
}

fn add_history_cuts(clock:&Clock,delay:usize,edges:&[u64],grid:Option<u64>,cuts:&mut Vec<usize>){
 for (offset,len,start) in history_segments(clock,delay){
  cuts.extend([offset,offset+len]);let end=start+len as u64;
  let first=edges.partition_point(|edge|*edge<start);
  for edge in edges[first..].iter().take_while(|edge|**edge<end){cuts.push(offset+(*edge-start)as usize);}
  if let Some(step)=grid {
   let mut edge=(start/step+1)*step;
   while edge<end{cuts.push(offset+(edge-start)as usize);edge+=step;}
  }
 }
}

fn timing_edges(state:&State,track:&str,clock:&Clock,delays:&[usize],rate:u32)->Vec<u64>{
 let mut lo=u64::MAX;let mut hi=0;
 for delay in delays{for (_,len,start) in history_segments(clock,*delay){lo=lo.min(start);hi=hi.max(start+len as u64);}}
 if lo==u64::MAX{return Vec::new();}
 let mut edges=Vec::new();let frame=|seconds:f64|(seconds*rate as f64).ceil().max(0.)as u64;
 if state.musical_time.multi_clock_mode {
  for clip in state.clips.values().filter(|clip|clip.track==track && matches!(clip.content,Content::Midi{..})){
   edges.extend([frame(clip.start),frame(clip.start+clip.duration())]);
  }
 }
 let map=&state.musical_time.map;let zero=map.zero_sample as f64/map.sample_rate;
 for event in &map.signatures{edges.push(frame(zero+map.seconds_at(event.quarter)));}
 for region in &map.regions {
  let base=zero+map.seconds_at(region.start_quarter);
  let first=region.seconds.partition_point(|seconds|base+seconds<lo as f64/rate as f64);
  let end=region.seconds.partition_point(|seconds|base+seconds<=hi as f64/rate as f64);
  for seconds in &region.seconds[first..end]{edges.push(frame(base+seconds));}
 }
 edges.retain(|edge|*edge>=lo && *edge<=hi);edges.sort_unstable();edges.dedup();edges
}

// CC1 occupies intervals between captured wheel positions. Use the same
// content-window and repeat calculation as notes, including a seek mid-gesture.
fn modulation_intervals(
 clip:&super::document::Clip, windows:&[(f64,f64)], rate:u32,
 wheel:&mut Vec<(u64,u64,u8)>, edges:&mut Vec<u64>
) -> Result<(),String> {
 let Content::Midi{bpm,modulation,quarters,..}=&clip.content else {return Ok(())};
 if clip.style.muted || modulation.is_empty() {return Ok(())}
 let phase=clip.window.as_ref().map_or(0.,|w|w.offset);
 let seconds=60./bpm;
 let frame=|s:f64|((clip.start+s)*rate as f64).round().max(0.) as u64;
 for &(lo,hi) in windows {
  if hi<=clip.start || lo>=clip.start+clip.duration() {continue;}
  let (from,to)=clip.loop_range.map_or((lo-clip.start+phase,hi-clip.start+phase),|[a,b]|(a,b));
  let start=modulation.partition_point(|p|p.0*seconds<from).saturating_sub(1);
  for (i,&(q,value)) in modulation.iter().enumerate().skip(start) {
   if q*seconds>to {break;}
   let end=modulation.get(i+1).map_or(*quarters,|p|p.0);
   if end<=q {continue;}
   for [a,b] in super::clip_editing::occurrences(q*seconds,(end-q)*seconds,clip.loop_range,phase,clip.duration(),lo-clip.start,hi-clip.start)? {
    let (on,off)=(frame(a),frame(b));
    if off>on {
     if wheel.len()>=65536 {return Err("MIDI modulation exceeds render window capacity".into());}
     wheel.push((on,off,value));
     edges.extend([on,off]);
    }
   }
  }
 }
 Ok(())
}

pub(super) fn process_latency_clocked_with(
 state:&State,track:&str,pcm:&mut[[f32;2]],rate:u32,clock:&Clock,muted:bool,
 live:Option<(u64,&[super::midi_capture::Voice])>,timeline_playing:bool,input_latency:usize,
 mut process:impl FnMut(usize,&mut [[f32;2]],u64,[f64;4],&[f32;128],Option<Sequence>,&[[f64;5]],f64,u8)->Result<(),String>,
)->Result<(),String>{
 if rate==0 || pcm.len()!=clock.frames{return Err("Plug-in input does not match its render clock".into());}
 let frame=|s:f64|(s*rate as f64).round().max(0.)as u64;
 let mut wheel=Vec::new();let mut notes=Vec::new();let mut bends=Vec::new();let mut note_edges=Vec::new();
 let mut delays=vec![0,input_latency];for row in state.plugins.status()["inserts"].as_array().into_iter().flatten(){if row["track"]==track{if let Some(id)=row["id"].as_u64(){delays.push(input_latency.saturating_add(state.plugins.latency_before_insert(id)));}}}delays.sort_unstable();delays.dedup();
 let windows=delays.iter().flat_map(|d|history_segments(clock,*d)).map(|(_,len,start)|(start as f64/rate as f64,(start+len as u64+1)as f64/rate as f64)).collect::<Vec<_>>();
 for id in &state.clip_order {let clip=&state.clips[id];if !timeline_playing||clip.track!=track||super::rhythm_performance::suppressed(track){continue;}
  if matches!(&clip.content,Content::Midi{..}){
   modulation_intervals(clip,&windows,rate,&mut wheel,&mut note_edges)?;
   note_edges.extend([frame(clip.start),frame(clip.start+clip.duration())]);
   let mut scheduled=Vec::new();for &(lo,hi) in &windows{scheduled.extend(clip.midi_events(lo,hi)?);}scheduled.sort_by(|a,b|a.0.total_cmp(&b.0).then_with(||a.2.id.cmp(&b.2.id)));scheduled.dedup_by(|a,b|a.0==b.0&&a.1==b.1&&a.2.id==b.2.id);
   for (on_seconds,off_seconds,note) in scheduled{
    let on=frame(on_seconds);let off=frame(off_seconds).max(on+1);
    if note.bend!=0.{bends.push((on,off,note.bend));}
    notes.push((on,off,note.pitch,note.velocity as f32,note.tuning_cents,voice_id(&clip.id,&note.id,on)));
    note_edges.extend([on,off]);
   }
  }
 }
 note_edges.sort_unstable();note_edges.dedup();
 let control_step=(rate as u64/1000).max(1);
 let schedules=super::cc_automation::latency_schedules(state,track,input_latency,rate)?;
 let mut timing_delays=vec![0,input_latency];
 for row in state.plugins.status()["inserts"].as_array().into_iter().flatten(){
  if row["track"]==track && row["chain"].as_str().unwrap_or("playback")=="playback" {
   if let Some(id)=row["id"].as_u64(){timing_delays.push(input_latency.saturating_add(state.plugins.latency_before_insert(id)));}
  }
 }
 timing_delays.sort_unstable();timing_delays.dedup();
 let mut live_notes=Vec::new();let mut live_edges=Vec::new();
 let mut live_wheel:&[(u64,u8)]=&[];
 if let Some((capture_start,voices))=live{
  let device_end=capture_start.checked_add(pcm.len()as u64).ok_or("live MIDI capture clock overflow")?;
  let monitor=state.tracks.get(track).is_some_and(|t|t.io.monitors_input());
  if monitor {
   live_wheel=state.recording.midi.wheel(track);
   for &(when,_) in live_wheel {
    let at=when.saturating_add(input_latency as u64);
    if at>capture_start && at<device_end {live_edges.push((at-capture_start)as usize);}
   }
  }
  for v in voices.iter().filter(|v|v.track==track&&(v.preview||monitor)){
   let on=v.on.saturating_add(input_latency as u64);let off=v.off.unwrap_or(u64::MAX).saturating_add(input_latency as u64);
   if on<device_end&&off>capture_start{
    live_notes.push((on,off,v.pitch,v.velocity as f32,v.tuning_cents,voice_id("live",&v.pitch.to_string(),v.on)));
    for at in [on,off]{if at>capture_start&&at<device_end{live_edges.push((at-capture_start)as usize);}}
   }
  }
 }
 live_edges.sort_unstable();live_edges.dedup();
 // Prepare discontinuity positions once. Per-sample work below only maps
 // integer clocks; it never scans clips or evaluates the musical map.
 let history:Vec<_>=(0..pcm.len()).map(|i|delayed_frame(clock,i,input_latency)).collect();
 let mut cuts=vec![0,pcm.len()];
 cuts.extend(clock.spans().iter().map(|span|span.offset));
 cuts.extend(live_edges);
 add_history_cuts(clock,input_latency,&note_edges,(!bends.is_empty()).then_some(control_step),&mut cuts);
 for (delay,edges) in &schedules{add_history_cuts(clock,*delay,edges,Some(control_step),&mut cuts);}
 let timing_edges=timing_edges(state,track,clock,&timing_delays,rate);
 for delay in &timing_delays{add_history_cuts(clock,*delay,&timing_edges,None,&mut cuts);}
 cuts.sort_unstable();cuts.dedup();
 for pair in cuts.windows(2){let offset=pair[0];let count=pair[1]-offset;if count==0{continue;}
  let at=clock.at(offset);let effective=history[offset];let mut held=[0f32;128];let mut tuned=Vec::new();
  if !muted {
   if let Some(t)=effective{for &(on,off,key,v,cents,id)in &notes{if t>=on&&t<off{hold(&mut held,&mut tuned,key,v,cents,id,on)?;}}}
   if let Some((capture_start,_))=live{let device_at=capture_start+offset as u64;
    for &(on,off,key,v,cents,id)in &live_notes{if device_at>=on&&device_at<off{hold(&mut held,&mut tuned,key,v,cents,id,on)?;}}
   }
  }
  let musical=musical_at(state,track,at,rate);
  let sequence=clock.sequence.map(|s|Sequence{generation:s.generation,frame:s.frame+offset as u64});
  super::cc_automation::apply_compensated(state,track,clock,offset,rate,input_latency)?;
  let bend=if muted{0.}else{effective.map_or(0.,|t|channel_bend(&bends,t,control_step))};
  let mut modulation=effective.and_then(|t|wheel.iter().filter(|p|t>=p.0 && t<p.1)
    .max_by_key(|p|p.0)).map_or(0,|p|p.2);
  if let Some((start,_))=live {
   let now=start+offset as u64;
   // Returning the live wheel to zero releases control to recorded playback.
   if let Some((_,value))=live_wheel.iter().rev().find(|p|p.0.saturating_add(input_latency as u64)<=now) {
    if *value!=0 {modulation=*value;}
   }
  }
  process(offset,&mut pcm[offset..offset+count],at,musical,&held,sequence,&tuned,bend,if muted{0}else{modulation})?;
 }
 Ok(())
}

fn voice_id(clip:&str,note:&str,on:u64)->f64{use std::hash::{Hash,Hasher};let mut h=std::collections::hash_map::DefaultHasher::new();(clip,note,on).hash(&mut h);(h.finish()&((1u64<<52)-1))as f64}
fn hold(held:&mut[f32;128],tuned:&mut Vec<[f64;5]>,key:u8,velocity:f32,cents:f64,id:f64,on:u64)->Result<(),String>{
 let pitch=f64::from(key)+cents/100.;let anchor=pitch.round().clamp(0.,127.)as usize;let offset=(pitch-anchor as f64)*100.;
 if offset.abs()<1e-6{held[anchor]=held[anchor].max(velocity);}else{if tuned.len()>=128{return Err("Native instrument exceeds 128 tuned voices".into());}tuned.push([id,anchor as f64,offset,f64::from(velocity),on as f64]);}Ok(())
}

// Latest onset wins; equal onsets follow the document's stable clip/note order.
fn channel_bend(bends:&[(u64,u64,f64)],at:u64,step:u64)->f64 {
 bends.iter().filter(|b|at>=b.0&&at<b.1).max_by_key(|b|b.0)
  .map_or(0.,|b|super::note_bend::value(b.2,((at/step*step).max(b.0)-b.0)as f64/(b.1-b.0)as f64))
}
#[cfg(test)] mod bend_tests {
 use super::*;
 #[test] fn channel_bend_uses_latest_held_curve_then_resumes_and_recenters(){
  let bends=[(0,1000,2.),(250,750,-2.)];
  assert_eq!(channel_bend(&bends,0,8),0.);
  assert!(channel_bend(&bends,200,8)>0.);
  assert!(channel_bend(&bends,500,8)<0.);
  assert!(channel_bend(&bends,750,8)>0.);
  assert_eq!(channel_bend(&bends,1000,8),0.);
  assert_eq!(channel_bend(&bends,501,8),channel_bend(&bends,503,8));
 }
}

#[cfg(all(test,target_os="macos"))]
#[path="StockEqAutomationTests.rs"]
mod stock_eq_automation_tests;

#[cfg(test)] mod latency_tests {
 use super::*;
 use serde_json::json;
 fn edit(s:&mut State,hook:&str,mut v:serde_json::Value){v["document_revision"]=json!(s.revision);super::super::document::dispatch(s,hook,&v).unwrap();}
 fn fixture()->State {
  let mut s=State::default();
  edit(&mut s,"PutTrack",json!({"id":"midi","name":"MIDI","kind":"midi"}));
  edit(&mut s,"PutClip",json!({"id":"clip","track":"midi","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":1.,"notes":[{"id":"tap","quarter":0.,"length_quarters":0.0005,"pitch":60,"velocity":1.}]}));s
 }
 #[test]fn prepared_cuts_cover_delayed_edges_grids_and_loop_wraps(){
  for looped in [false,true]{for delay in [0,2,9]{
   let c=Clock{start:if looped{5}else{0},frames:23,sequence:Some(Sequence{generation:1,frame:0}),loop_range:looped.then_some((5,9))};
   let edges=[1,5,6,15];let mut cuts=vec![0,c.frames];add_history_cuts(&c,delay,&edges,Some(2),&mut cuts);cuts.sort_unstable();cuts.dedup();
   for i in 1..c.frames{let a=delayed_frame(&c,i,delay);let b=delayed_frame(&c,i-1,delay);
    let boundary=match(a,b){(Some(a),Some(b))=>a!=b+1||edges.contains(&a)||a/2!=b/2,(None,None)=>false,_=>true};
    if boundary{assert!(cuts.contains(&i),"missing cut loop={looped} delay={delay} i={i}");}
   }
  }}
 }
 #[test]fn recorded_modulation_uses_the_same_delay_and_clip_mute_as_notes(){
  let mut s=fixture();
  let clip=s.clips.get_mut("clip").unwrap();
  if let Content::Midi{modulation,..}=&mut clip.content{*modulation=vec![(1./4000.,66),(4./4000.,0)];}
  let mut pcm=[[0.;2];8];let clock=Clock{start:0,frames:8,sequence:Some(Sequence{generation:1,frame:0}),loop_range:None};
  let mut heard=[0;8];
  for muted in [false,true]{
   s.clips.get_mut("clip").unwrap().style.muted=muted;
   process_latency_clocked_with(&s,"midi",&mut pcm,8000,&clock,false,None,true,2,|offset,samples,_,_,_,_,_,_,wheel|{
    heard[offset..offset+samples.len()].fill(wheel);Ok(())
   }).unwrap();
   assert_eq!(heard,if muted{[0;8]}else{[0,0,0,66,66,66,0,0]});
  }
 }
 #[test]fn incoming_latency_delays_a_short_midi_tap_without_losing_its_duration(){
  let s=fixture();let mut pcm=[[0.;2];8];let clock=Clock{start:0,frames:8,sequence:Some(Sequence{generation:1,frame:0}),loop_range:None};let mut heard=[false;8];
  process_latency_clocked_with(&s,"midi",&mut pcm,8000,&clock,false,None,true,3,|offset,samples,at,_,held,sequence,_,_,_|{
   assert_eq!(at,offset as u64);assert_eq!(sequence.unwrap().frame,offset as u64);
   heard[offset..offset+samples.len()].fill(held[60]>0.);Ok(())
  }).unwrap();
  assert_eq!(heard,[false,false,false,true,true,false,false,false]);
 }
 #[test]fn history_wraps_only_after_a_generation_has_accumulated_audio(){
  let c=Clock{start:5,frames:8,sequence:Some(Sequence{generation:1,frame:0}),loop_range:Some((5,9))};
  assert_eq!(delayed_frame(&c,0,2),None);assert_eq!(delayed_frame(&c,1,2),None);assert_eq!(delayed_frame(&c,2,2),Some(5));
  let c=Clock{sequence:Some(Sequence{generation:1,frame:8}),..c};
  assert_eq!(delayed_frame(&c,0,2),Some(7));assert_eq!(delayed_frame(&c,1,2),Some(8));assert_eq!(delayed_frame(&c,2,2),Some(5));
 }
 #[test]fn mapped_insert_clock_uses_the_historical_clip_tempo_across_a_boundary(){
  let mut s=fixture();
  edit(&mut s,"PutClip",json!({"id":"clip","track":"midi","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":2.,"notes":[]}));
  edit(&mut s,"PutClip",json!({"id":"second","track":"midi","kind":"midi","start_seconds":1.,"bpm":60.,"length_quarters":2.,"notes":[]}));
  let c=Clock{start:8800,frames:1601,sequence:Some(Sequence{generation:1,frame:8800}),loop_range:None};
  let early=timing_at(&s,&c,0,1600,8000,Some("midi"));
  assert_eq!(early[0],7200.);assert_eq!(early[1],120.);assert!((early[2]-1.8).abs()<1e-10);
  let later=timing_at(&s,&c,1600,1600,8000,Some("midi"));
  assert_eq!(later[0],8800.);assert_eq!(later[1],60.);assert!((later[2]-0.1).abs()<1e-10);
 }
 #[test]fn audio_only_plugins_get_advancing_project_clock_and_unified_tempo(){
  let mut s=State::default();edit(&mut s,"PutTrack",json!({"id":"audio","name":"Audio","kind":"audio"}));
  assert_eq!(musical_at(&s,"audio",8000,8000),[120.,2.,4.,4.]);
  s.musical_time.multi_clock_mode=false;s.musical_time.map.bpm=90.;
  s.musical_time.map.zero_sample=24000;s.musical_time.map.sample_rate=48000.;
  assert_eq!(musical_at(&s,"audio",8000,8000),[90.,0.75,4.,4.]);
 }
}
