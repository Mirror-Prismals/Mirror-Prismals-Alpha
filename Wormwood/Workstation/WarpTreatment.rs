//! Clip-owned warp timing and one cancellable render worker. Legacy project
//! clock maps remain supported until explicitly edited into local coordinates.
//! Source/spectral PCM is immutable, and cancelled jobs never publish.
use super::{document::{Content, State}, playback::Source, warp_dsp, warp_map::{Map, Marker}};
use serde_json::{Value,json};
use std::{collections::BTreeMap, sync::{Arc,atomic::{AtomicBool,Ordering}},thread::JoinHandle};
const MAX_VALUES:usize=16_777_216;
pub(super) const MAX_MARKERS:usize=65_536;
/// Immutable authoritative clock snapshot. Breakpoints must contain every
/// slope change between the requested seconds; conversions must extrapolate.
pub(crate) trait Clock:Send+Sync {
 fn revision(&self)->u64;
 fn cache_identity(&self)->Vec<u64>{vec![self.revision()]}
 fn for_sample_rate(&self,_rate:u32)->Result<Option<Arc<dyn Clock>>,String>{Ok(None)}
 fn seconds_to_beat(&self,seconds:f64)->Result<f64,String>;
 fn beat_to_seconds(&self,beat:f64)->Result<f64,String>;
 fn breakpoints(&self,start:f64,end:f64)->Result<Vec<f64>,String>;
}
#[derive(Clone,PartialEq,Eq)] struct Key(Vec<u64>);
#[derive(Clone)] struct Cache {key:Key, source:Source, input:Source}
#[derive(Clone,serde::Serialize,serde::Deserialize)] pub(super) struct Entry {pub source_id:String,pub map:Map,bpm:f64,dry_duration:f64,#[serde(default)] local:bool,#[serde(default)] beat_one_source:f64,#[serde(default)] bpm_estimated:bool,#[serde(skip)] cache:Option<Cache>,#[serde(skip)] failed:Option<(Key,String,Source)>}
struct Work {id:String,key:Key,input:Source,cancel:Arc<AtomicBool>,handle:JoinHandle<Result<Option<Source>,String>>}
impl Entry {
    /// Turning warp back on must not expand a punched piece into the new take.
    pub(super) fn set_unwarped_length(&mut self, seconds:f64) {
        debug_assert!(!self.map.enabled);
        self.dry_duration=seconds;
        self.failed=None;
        self.cache=None;
    }
}
#[derive(Default)] pub(super) struct Engine {pub clock:Option<Arc<dyn Clock>>,pub entries:BTreeMap<String,Entry>,work:Option<Work>}
impl Drop for Engine {fn drop(&mut self){if let Some(w)=&self.work{w.cancel.store(true,Ordering::Relaxed);}}}
impl Engine {pub(super) fn frozen(&self)->Self{Self{clock:self.clock.clone(),entries:self.entries.clone(),work:None}}}
impl Engine {
    // Prepending time can retag the pending render. A rejected edit must
    // restore its key without dropping (and cancelling) the worker.
    pub(super) fn clock_rollback(&self) -> impl FnOnce(&mut Self, &Self) + use<> {
        let key = self.work.as_ref().map(|w| w.key.clone());
        move |engine, old| {
            engine.clock.clone_from(&old.clock);
            engine.entries.clone_from(&old.entries);
            if let (Some(w), Some(key)) = (&mut engine.work, key) { w.key = key; }
        }
    }
}
fn clock(state:&State,rate:u32)->Result<Arc<dyn Clock>,String>{let current=state.warp.clock.as_ref().ok_or_else(||"Warp requires an authoritative project tempo map.".to_owned())?.clone();Ok(current.for_sample_rate(rate)?.unwrap_or(current))}
// New clips own elapsed-time warp coordinates; legacy maps retain their clock
// until explicitly edited. One map unit is one second, independent of tempo.
struct LocalClock;
impl Clock for LocalClock {
 fn revision(&self)->u64{0}
 fn cache_identity(&self)->Vec<u64>{vec![0x434c49504c4f4341]}
 fn seconds_to_beat(&self,s:f64)->Result<f64,String>{if s.is_finite(){Ok(s)}else{Err("finite clip time required".into())}}
 fn beat_to_seconds(&self,b:f64)->Result<f64,String>{self.seconds_to_beat(b)}
 fn breakpoints(&self,_start:f64,_end:f64)->Result<Vec<f64>,String>{Ok(Vec::new())}
}
fn entry_clock(state:&State,id:&str,rate:u32)->Result<Arc<dyn Clock>,String>{
 if state.warp.entries.get(id).is_some_and(|e|e.local){Ok(Arc::new(LocalClock))}else{clock(state,rate)}
}
// A conservative pulse-spacing estimate, not a claim about meter/downbeats.
fn estimate_bpm(onsets:&[super::source_transients::Transient],rate:u32,first:f64,last:f64)->Option<f64>{
 let hits:Vec<f64>=onsets.iter().filter(|m|m.source_frame as f64>=first&&m.source_frame as f64<=last)
   .take(512).map(|m|m.source_frame as f64/rate as f64).collect();
 if hits.len()<4{return None;}
 let mut votes=[0f64;121];let mut count=0.;
 for pair in hits.windows(2){let interval=pair[1]-pair[0];if !(0.15..=2.).contains(&interval){continue;}
  let mut bpm=60./interval;while bpm<60.{bpm*=2.;}while bpm>180.{bpm*=0.5;}
  for(i,v)in votes.iter_mut().enumerate(){let delta=(60.+i as f64-bpm)/2.;*v+=(-0.5*delta*delta).exp();}count+=1.;
 }
 let (i,v)=votes.iter().enumerate().max_by(|a,b|a.1.total_cmp(b.1))?;
 (count>=3.&&*v/count>=0.35).then_some(60.+i as f64)
}
fn data<'a>(state:&'a State,id:&str)->Result<(&'a str,f64,f64,f64,&'a Source),String>{
 let c=state.clips.get(id).ok_or("unknown audio clip")?;
 let Content::Audio{source,offset,duration}=&c.content else{return Err("warp requires an audio clip".into())};
 Ok((source, c.start,*offset,*duration,super::clip_treatment::render_source(state,id,source)?))
}
fn map_local(clock:&dyn Clock,map:&Map,start:f64,offset:f64,rate:u32,local:f64)->Result<f64,String>{
 let base=clock.seconds_to_beat(start)?;
 let beat=clock.seconds_to_beat(start+local)?-base+map.beat_at_source(offset*rate as f64);
 Ok(map.source_at_beat(beat))
}
pub(super) fn source_span(state:&State,id:&str)->Result<(usize,usize),String>{
 let (_,start,offset,duration,source)=data(state,id)?;let rate=source.sample_rate;
 let first=(offset*rate as f64).round() as usize;
 let end=if let Some(e)=state.warp.entries.get(id).filter(|e|e.map.enabled){map_local(entry_clock(state,id,rate)?.as_ref(),&e.map,start,offset,rate,duration)?}else{(offset+duration)*rate as f64};
 if !end.is_finite()||end<=first as f64||end.round()>i64::MAX as f64/4.{return Err("warp range exceeds supported source coordinates".into())}
 Ok((first,end.round() as usize))
}
fn duration_for(clock:&dyn Clock,map:&Map,start:f64,offset:f64,rate:u32,source_end:f64)->Result<f64,String>{
 let base=clock.seconds_to_beat(start)?;let span=map.beat_at_source(source_end)-map.beat_at_source(offset*rate as f64);
 let duration=clock.beat_to_seconds(base+span)?-start;
 if !duration.is_finite()||duration<=0.||duration*rate as f64>MAX_VALUES as f64/2.||start+duration>86400.{return Err("warped clip exceeds time or cache bounds".into())}Ok(duration)
}
fn initial(state:&State,id:&str)->Result<Entry,String>{
 let (source_id,_,offset,duration,source)=data(state,id)?;
 let onsets=state.transient_cache.borrow_mut().marks(source)?;
 let first=offset*source.sample_rate as f64;let last=(offset+duration)*source.sample_rate as f64;
 let predicted=estimate_bpm(&onsets,source.sample_rate,first,last);
 let mut markers=vec![Marker{beat:0.,source:first,manual:true},Marker{beat:duration,source:last,manual:true}];
 for onset in onsets.iter(){let frame=onset.source_frame as f64;
  if frame>first+1.&&frame<last-1.&&markers.len()<4096{markers.push(Marker{beat:(frame-first)/source.sample_rate as f64,source:frame,manual:false});}
 }
 let map=Map::from_markers(markers)?;
 Ok(Entry{source_id:source_id.into(),map,bpm:predicted.unwrap_or(120.),dry_duration:duration,local:true,beat_one_source:first,bpm_estimated:predicted.is_some(),cache:None,failed:None})
}
pub(super) fn edit(state:&mut State,hook:&str,input:&Value)->Result<(),String>{
 let id=input["id"].as_str().ok_or("audio clip id required")?;let mut entry=state.warp.entries.get(id).cloned().map(Ok).unwrap_or_else(||initial(state,id))?;

 let (_,start,offset,duration,source)=data(state,id)?;let rate=source.sample_rate;
 // Freeze the audible legacy timing before adopting a clip-owned grid.
 if !entry.local && hook=="SetWarpMap"{
  let c=clock(state,rate)?;let base=c.seconds_to_beat(start)?;let origin=entry.map.beat_at_source(offset*rate as f64);
  let markers=entry.map.markers().iter().map(|m|Ok(Marker{beat:c.beat_to_seconds(base+m.beat-origin)?-start,source:m.source,manual:m.manual})).collect::<Result<Vec<_>,String>>()?;
  entry.map.replace(markers)?;entry.local=true;entry.beat_one_source=offset*rate as f64;
 }
 if hook=="SetClipWarp" {entry.map.enabled=input["enabled"].as_bool().ok_or("enabled boolean required")?;}
 else if hook=="SetWarpMap" {
  let c:Arc<dyn Clock>=if entry.local{Arc::new(LocalClock)}else{clock(state,rate)?};let base=c.seconds_to_beat(start)?;
  let origin=entry.map.beat_at_source(offset*rate as f64);
  let mut markers=if let Some(values)=input["markers"].as_array().filter(|m|m.len()<=4096) {
   values.iter().map(|m|Ok(Marker{beat:if let Some(seconds)=m["destination_seconds"].as_f64(){if !seconds.is_finite(){return Err("finite marker time required".into())}c.seconds_to_beat(start+seconds)?-base+origin}else{m["destination_beat"].as_f64().ok_or("destination_beat required")?},source:m["source_frame"].as_f64().ok_or("source_frame required")?,manual:m["manual"]!=false})).collect::<Result<Vec<_>,String>>()?
  }else if input.get("bpm").is_some()||input.get("beat_one_source").is_some(){entry.map.markers().to_vec()}else{return Err("bounded markers required".into())};
  if let Some(bpm)=input.get("bpm") {
   let bpm=bpm.as_f64().filter(|b|b.is_finite()&&(20. ..=400.).contains(b)).ok_or("clip BPM must be20..400")?;
   if !entry.local {for m in &mut markers {let seconds=c.beat_to_seconds(base+m.beat-origin)?-start;let seconds=seconds*entry.bpm/bpm;m.beat=c.seconds_to_beat(start+seconds)?-base+origin;}}
   entry.bpm=bpm;entry.bpm_estimated=false;
  }
  entry.map.replace(markers)?;
  if let Some(value)=input.get("beat_one_source"){
   let frame=value.as_f64().filter(|v|v.is_finite()&&*v>=offset*rate as f64&&*v<=(offset+entry.dry_duration)*rate as f64).ok_or("beat one must lie within the clip source")?;
   entry.beat_one_source=frame;
  }
  if let Some(p)=input.get("transpose_semitones"){let p=p.as_f64().filter(|p|p.is_finite()&&(-24. ..=24.).contains(p)).ok_or("transpose must be -24..24 semitones")?;entry.map.transpose_semitones=p;}
 }else{return Err("unknown warp edit".into())}
 let duration=if hook=="SetClipWarp"{entry.dry_duration}else{duration};
 if duration<=0.{return Err("warp range exceeds decoded source".into())}
 let c:Arc<dyn Clock>=if entry.local{Arc::new(LocalClock)}else{clock(state,rate)?};let base=c.seconds_to_beat(start)?;let origin=entry.map.beat_at_source(offset*rate as f64);
 let pitch=2f64.powf(entry.map.transpose_semitones/12.);
 for pair in entry.map.markers().windows(2).filter(|_|entry.map.enabled){let a=c.beat_to_seconds(base+pair[0].beat-origin)?;let b=c.beat_to_seconds(base+pair[1].beat-origin)?;let ratio=(pair[1].source-pair[0].source)/((b-a)*rate as f64)/pitch;if !(0.25..=4.).contains(&ratio){return Err("warp segment exceeds supported1:4 to4:1 stretch range".into())}}
 let retained:usize=state.warp.entries.iter().filter(|(k,_)|k.as_str()!=id).map(|(_,e)|e.map.markers().len()).sum();
 if retained+entry.map.markers().len()>MAX_MARKERS{return Err("document warp marker capacity reached".into())}
 // Retain the last completed render for auditioning while this edit prepares.
 entry.failed=None;
 if hook=="SetClipWarp" {let old=state.clips[id].content.clone();if let Content::Audio{duration:previous,..}=old{let factor=duration/previous;let clip=state.clips.get_mut(id).unwrap();if let Some(r)=&mut clip.loop_range{r[0]*=factor;r[1]*=factor;}if let Some(w)=&mut clip.window{w.offset*=factor;}}}
 if let Content::Audio{duration:d,..}=&mut state.clips.get_mut(id).unwrap().content{*d=duration;}
 state.warp.entries.insert(id.into(),entry);Ok(())
}
pub(super) fn moved_duration(state:&State,id:&str,start:f64)->Result<Option<f64>,String>{
 let Some(e)=state.warp.entries.get(id).filter(|e|e.map.enabled)else{return Ok(None)};
 let(_,_,offset,_,source)=data(state,id)?;let(_,end)=source_span(state,id)?;
 duration_for(entry_clock(state,id,source.sample_rate)?.as_ref(),&e.map,start,offset,source.sample_rate,end as f64).map(Some)
}
pub(super) fn validate_source_replacement(state:&State,id:&str,source:&Source)->Result<(),String>{
 for e in state.warp.entries.values().filter(|e|e.source_id==id){
  if state.sources.get(id).is_some_and(|old|old.sample_rate!=source.sample_rate){return Err("warp source replacement must retain its sample rate".into())}
  if state.sources.get(id).is_some_and(|old|source.samples.len()/source.channels<old.samples.len()/old.channels)&&e.map.markers().iter().any(|m|m.source>source.samples.len() as f64/source.channels as f64){return Err("replacement source would truncate warp markers".into())}
 }Ok(())
}
pub(super) struct ClockChange {next:Arc<dyn Clock>,durations:Vec<(String,f64)>,caches:Vec<(String,Cache)>,pending_key:Option<Key>}
pub(super) fn prepare_clock_change(state:&State,next:Arc<dyn Clock>,shift:f64)->Result<ClockChange,String>{
 if !shift.is_finite()||shift<0.{return Err("invalid clock translation".into())}
 let mut durations=Vec::new();let mut caches=Vec::new();let mut pending_key=None;
 for(id,e)in &state.warp.entries{if e.map.enabled&&!e.local{
  let(_,start,offset,duration,source)=data(state,id)?;
  let old=clock(state,source.sample_rate)?;let end=map_local(old.as_ref(),&e.map,start,offset,source.sample_rate,duration)?;
  let target=next.for_sample_rate(source.sample_rate)?.unwrap_or_else(||next.clone());
  let duration_next=duration_for(target.as_ref(),&e.map,start+shift,offset,source.sample_rate,end)?;
  let old_plan=plan_at(state,id,old,start,duration)?;
  let new_plan=plan_at(state,id,target,start+shift,duration_next)?;
  // A pure origin translation can introduce sub-ULP cancellation in absolute
  // seconds. Keep the prior PCM for sub-1e-7-sample anchor differences during
  // rebases only; actual rate/origin changes of a sample still invalidate it.
  let same=old_plan.3==new_plan.3&&old_plan.4.to_bits()==new_plan.4.to_bits()
    &&old_plan.2.len()==new_plan.2.len()&&old_plan.2.iter().zip(&new_plan.2).all(|(a,b)|(a.destination.to_bits()==b.destination.to_bits()||(shift>0.&&(a.destination-b.destination).abs()<=1e-7))&&a.source.to_bits()==b.source.to_bits());
  if same{
   if let Some(c)=e.cache.as_ref().filter(|c|c.key==old_plan.0){let mut c=c.clone();c.key=new_plan.0.clone();caches.push((id.clone(),c));}
   if state.warp.work.as_ref().is_some_and(|w|w.id==*id&&w.key==old_plan.0&&!w.cancel.load(Ordering::Relaxed)){pending_key=Some(new_plan.0);}
  }
  durations.push((id.clone(),duration_next));
 }}Ok(ClockChange{next,durations,caches,pending_key})
}
pub(super) fn apply_clock_change(state:&mut State,change:ClockChange){
 for(id,d)in change.durations{if let Content::Audio{duration,..}=&mut state.clips.get_mut(&id).expect("preflighted warp clip").content{*duration=d;}}
 state.warp.clock=Some(change.next);for e in state.warp.entries.values_mut().filter(|e|!e.local){e.cache=None;e.failed=None;}
 for(id,cache)in change.caches{state.warp.entries.get_mut(&id).expect("preflighted warp cache").cache=Some(cache);}
 if let(Some(key),Some(work))=(change.pending_key,state.warp.work.as_mut()){work.key=key;}
}
pub(super) fn install_clock(state:&mut State,next:Arc<dyn Clock>)->Result<(),String>{let change=prepare_clock_change(state,next,0.)?;apply_clock_change(state,change);Ok(())}

fn plan(state:&State,id:&str)->Result<(Key,Source,Vec<warp_dsp::Anchor>,usize,f64),String>{
 let(_,start,_,duration,source)=data(state,id)?;plan_at(state,id,entry_clock(state,id,source.sample_rate)?,start,duration)
}
fn plan_at(state:&State,id:&str,clock:Arc<dyn Clock>,start:f64,duration:f64)->Result<(Key,Source,Vec<warp_dsp::Anchor>,usize,f64),String>{
 let e=state.warp.entries.get(id).ok_or("missing warp map")?;let(_,_,offset,_,source)=data(state,id)?;let rate=source.sample_rate as f64;
 let end=map_local(clock.as_ref(),&e.map,start,offset,source.sample_rate,duration)?;
 if !end.is_finite()||end<=offset*rate||end>i64::MAX as f64/4.{return Err("warp range exceeds supported source coordinates".into())}
 let base=clock.seconds_to_beat(start)?;let origin=e.map.beat_at_source(offset*rate);
 let mut anchors=Vec::new();for m in e.map.markers(){anchors.push(warp_dsp::Anchor{destination:(clock.beat_to_seconds(base+m.beat-origin)?-start)*rate,source:m.source});}
 let first=anchors.first().ok_or("empty map")?.destination/rate+start;let last=anchors.last().unwrap().destination/rate+start;
 let breaks=clock.breakpoints(first,last)?;if breaks.len()>4096{return Err("tempo schedule exceeds4096 breakpoints".into())}for s in breaks {if s>first&&s<last{anchors.push(warp_dsp::Anchor{destination:(s-start)*rate,source:map_local(clock.as_ref(),&e.map,start,offset,source.sample_rate,s-start)?});}}
 anchors.sort_by(|a,b|a.destination.total_cmp(&b.destination));anchors.dedup_by(|a,b|a.destination==b.destination);
 if anchors.len()>4096{return Err("tempo/warp schedule exceeds4096 anchors".into())}
 let frames=(duration*rate).round() as usize;let pitch=2f64.powf(e.map.transpose_semitones/12.);
 let mut words=clock.cache_identity();words.extend([if e.local{0}else{start.to_bits()},offset.to_bits(),duration.to_bits(),rate.to_bits(),pitch.to_bits(),source.samples.as_ptr() as usize as u64,source.samples.len() as u64,source.channels as u64]);
 for a in &anchors{words.extend([a.destination.to_bits(),a.source.to_bits()]);}
 Ok((Key(words),source.clone(),anchors,frames,pitch))
}
fn identity(anchors:&[warp_dsp::Anchor],pitch:f64)->bool{if (pitch-1.).abs()>1e-8{return false}let origin=anchors[0].source-anchors[0].destination;anchors.iter().all(|a|(a.source-origin-a.destination).abs()<1e-5)}
/// At most one OS worker per document. Called on the control thread once/frame.
/// Returns true only when a current result/error is published.
pub(super) fn pump(state:&mut State)->bool{
 let plans:Vec<_>=state.warp.entries.iter().filter(|(_,e)|e.map.enabled).map(|(id,_)|(id.clone(),plan(state,id))).collect();
 let mut changed=false;
 for(id,p)in &plans{if let Some(e)=state.warp.entries.get_mut(id){if e.cache.as_ref().is_some_and(|c|!p.as_ref().is_ok_and(|p|compatible_cache(c,&p.1,p.3))){e.cache=None;}if e.failed.as_ref().is_some_and(|f|!p.as_ref().is_ok_and(|p|p.0==f.0)){e.failed=None;}}}
 if let Some(work)=&state.warp.work{let wanted=plans.iter().any(|(id,p)|*id==work.id&&p.as_ref().is_ok_and(|p|p.0==work.key));if !wanted{work.cancel.store(true,Ordering::Relaxed);}}
 if state.warp.work.as_ref().is_some_and(|w|w.handle.is_finished()){
  let work=state.warp.work.take().unwrap();let wanted=plans.iter().any(|(id,p)|*id==work.id&&p.as_ref().is_ok_and(|p|p.0==work.key));
  let result=work.handle.join().unwrap_or_else(|_|Err("warp worker failed".into()));
  if wanted{if let Some(e)=state.warp.entries.get_mut(&work.id){match result{Ok(Some(source))=>{e.cache=Some(Cache{key:work.key,source,input:work.input});e.failed=None;changed=true},Ok(None)=>{},Err(error)=>{e.failed=Some((work.key,error,work.input));changed=true}}}}
 }
 if state.warp.work.is_none(){
  for(id,plan)in plans{
   let(key,source,anchors,frames,pitch)=match plan{Ok(p)=>p,Err(_)=>continue};
   let e=&state.warp.entries[&id];if identity(&anchors,pitch){continue}if e.cache.as_ref().is_some_and(|c|c.key==key)||e.failed.as_ref().is_some_and(|e|e.0==key){continue}
   let mut retained:usize=state.warp.entries.values().filter_map(|e|e.cache.as_ref()).map(|c|c.source.samples.len()).sum();
   // Prefer continuous audition, but never make a previously renderable clip
   // fail solely because its old render occupies the replacement's budget.
   let required=frames.checked_mul(2).and_then(|v|v.checked_add(retained));
   let working_with_old=source.samples.len()/source.channels*8+((frames as f64*pitch).ceil() as usize)*12+frames*8+4*1024*1024+retained*4;
   if required.is_none_or(|v|v>MAX_VALUES)||working_with_old>256*1024*1024{
    if let Some(old)=state.warp.entries.get_mut(&id).unwrap().cache.take(){retained-=old.source.samples.len();changed=true;}
   }
   let budget=frames.checked_mul(2).and_then(|v|v.checked_add(retained)).is_some_and(|v|v<=MAX_VALUES);
   let working=source.samples.len()/source.channels*8+((frames as f64*pitch).ceil() as usize)*12+frames*8+4*1024*1024+retained*4;
   if !budget||working>256*1024*1024{state.warp.entries.get_mut(&id).unwrap().failed=Some((key,"warp cache memory capacity reached".into(),source.clone()));changed=true;continue}
   let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();let input=source.clone();let rate=source.sample_rate;let channels=source.channels;
   let handle=std::thread::Builder::new().name("Cardinal warp".into()).spawn(move||{
    // Analysis stays off the control and device threads, including cache misses.
    let transients=super::source_transients::detect(&source.samples,channels,rate)?
      .into_iter().map(|m|m.source_frame).collect::<Vec<_>>();
    if worker_cancel.load(Ordering::Relaxed){return Ok(None)}
    let source_end=anchors.last().unwrap().source.ceil().max(0.) as usize;let left:Vec<f32>=source.samples.chunks_exact(channels).take(source_end).map(|f|f[0]).collect();let right:Vec<f32>=if channels>1{source.samples.chunks_exact(channels).take(source_end).map(|f|f[1]).collect()}else{Vec::new()};
    let result=warp_dsp::render_with_transients(warp_dsp::Input{left:&left,right:&right,anchors:&anchors,frames,sample_rate:rate as f64,pitch},Some(&worker_cancel),&transients)?;
    Ok(result.map(|o|Source{sample_rate:rate,channels:2,samples:o.left.into_iter().zip(o.right).flat_map(|(a,b)|[a,b]).collect::<Vec<_>>().into()}))
   });
   match handle{Ok(handle)=>state.warp.work=Some(Work{id,key,input,cancel,handle}),Err(error)=>{state.warp.entries.get_mut(&id).unwrap().failed=Some((key,error.to_string(),input));changed=true}}
   break;
  }
 }changed
}
fn compatible_cache(cache:&Cache,input:&Source,frames:usize)->bool{
 cache.input.sample_rate==input.sample_rate && cache.input.channels==input.channels
 && Arc::ptr_eq(&cache.input.samples,&input.samples)
 && cache.source.samples.len()/cache.source.channels==frames
}
/// Audition the last completed render of the same source and extent while an
/// edit prepares. Export still requires an exact current-key match.
pub(super) fn render_source<'a>(state:&'a State,id:&str,source_id:&str,offset:f64)->Result<Option<(&'a Source,f64)>,String>{
 let Some(e)=state.warp.entries.get(id).filter(|e|e.map.enabled)else{return Ok(Some((super::clip_treatment::render_source(state,id,source_id)?,offset)))};
 let(key,input,anchors,frames,pitch)=plan(state,id)?;if identity(&anchors,pitch){return Ok(Some((super::clip_treatment::render_source(state,id,source_id)?,offset)))}Ok(e.cache.as_ref().filter(|c|c.key==key||compatible_cache(c,&input,frames)).map(|c|(&c.source,0.)))
}
pub(super) fn ready_for_export(state:&State)->Result<(),String>{for(id,e)in &state.warp.entries{if e.map.enabled{let(key,_,anchors,_,pitch)=plan(state,id)?;if identity(&anchors,pitch){continue}if !e.cache.as_ref().is_some_and(|c|c.key==key){return Err(format!("Warp audio for {id} is not ready for export."))}}}Ok(())}
pub(super) fn snapshot(state:&State)->Value{json!(state.warp.entries.iter().map(|(id,e)|{
 let plan=plan(state,id);let status=if !e.map.enabled{"disabled"}else if plan.as_ref().is_ok_and(|p|identity(&p.2,p.4)||e.cache.as_ref().is_some_and(|c|c.key==p.0)){"ready"}else if plan.is_err()||plan.as_ref().is_ok_and(|p|e.failed.as_ref().is_some_and(|e|e.0==p.0)){"error"}else{"preparing"};
 let error=plan.err().or_else(||e.failed.as_ref().map(|e|e.1.clone()));
 json!({"id":id,"enabled":e.map.enabled,"status":status,"error":error,"transpose_semitones":e.map.transpose_semitones,"bpm":e.bpm,"clip_local":e.local,"beat_one_source":e.beat_one_source,"bpm_estimated":e.bpm_estimated,"sample_rate":data(state,id).map(|d|d.4.sample_rate).unwrap_or(48000),"source_offset":data(state,id).map(|d|d.2).unwrap_or(0.),"source_frames":e.map.markers().last().unwrap().source-e.map.markers().first().unwrap().source,"markers":e.map.markers().iter().map(|m|{
 let seconds=data(state,id).and_then(|(_,start,offset,_,source)|{let c=entry_clock(state,id,source.sample_rate)?;let base=c.seconds_to_beat(start)?;let origin=e.map.beat_at_source(offset*source.sample_rate as f64);Ok(c.beat_to_seconds(base+m.beat-origin)?-start)}).ok();
 json!({"destination_beat":m.beat,"destination_seconds":seconds,"source_frame":m.source,"manual":m.manual})}).collect::<Vec<_>>()})
}).collect::<Vec<_>>())}

pub(super) fn validate_project(state:&State)->Result<(),String>{
    for (id,e) in &state.warp.entries {
        Map::from_markers(e.map.markers().to_vec())?;
        if !e.bpm.is_finite()||e.bpm<=0.||!e.dry_duration.is_finite()||e.dry_duration<=0.||!e.map.transpose_semitones.is_finite()||(e.local&&(!e.beat_one_source.is_finite()||e.beat_one_source<0.)){return Err("Invalid project warp values".into())}
        let (source,_,_,_,_)=data(state,id)?;if source!=e.source_id{return Err("Project warp source mismatch".into())}
        plan(state,id)?;
    }
    Ok(())
}

// Clip-edge edits retain the map and its original source anchors.
pub(super) fn validate_resize(state:&State,id:&str,removed:f64,length:f64)->Result<f64,String>{
 let(_,start,offset,_,source)=data(state,id)?;let entry=state.warp.entries.get(id).ok_or("missing warp map")?;let c=entry_clock(state,id,source.sample_rate)?;
 let first=map_local(c.as_ref(),&entry.map,start,offset,source.sample_rate,removed)?;let end=map_local(c.as_ref(),&entry.map,start,offset,source.sample_rate,removed+length)?;
 let limit=(source.samples.len()/source.channels)as f64;if first<0.||end>limit+1e-6||end-first<1.{return Err("warped edge exceeds recording; use stretch to change its speed".into())}Ok(first/source.sample_rate as f64)
}
pub(super) fn shift_source(state:&mut State,id:&str,delta:f64)->Result<(),String>{
 let(_,_,_,_,source)=data(state,id)?;let shift=delta*source.sample_rate as f64;let limit=(source.samples.len()/source.channels)as f64;
 let mut e=state.warp.entries.get(id).ok_or("missing warp map")?.clone();let mut markers=e.map.markers().to_vec();for m in &mut markers{m.source+=shift;if m.source<0.||m.source>limit{return Err("source start moves warp anchors outside recording".into())}}
 e.map.replace(markers)?;e.beat_one_source+=shift;e.cache=None;e.failed=None;state.warp.entries.insert(id.into(),e);Ok(())
}
pub(super) fn stretch(state:&mut State,id:&str,duration:f64)->Result<(),String>{
 let clip=state.clips.get(id).ok_or("unknown audio clip")?.clone();let factor=duration/clip.duration();let mut e=state.warp.entries.get(id).cloned().map(Ok).unwrap_or_else(||initial(state,id))?;
 let(_,start,offset,raw_duration,source)=data(state,id)?;let rate=source.sample_rate as f64;let c=if e.local{Arc::new(LocalClock)as Arc<dyn Clock>}else{clock(state,source.sample_rate)?};let base=c.seconds_to_beat(start)?;let origin=e.map.beat_at_source(offset*rate);
 let mut markers=e.map.markers().to_vec();for m in &mut markers{m.beat=(c.beat_to_seconds(base+m.beat-origin)?-start)*factor;}
 let values=(raw_duration*factor*rate*2.).ceil();if !values.is_finite()||values>MAX_VALUES as f64{return Err("stretched audio exceeds warp render capacity".into())}
 let pitch=2f64.powf(e.map.transpose_semitones/12.);for p in markers.windows(2){let ratio=(p[1].source-p[0].source)/((p[1].beat-p[0].beat)*rate)/pitch;if !(0.25..=4.).contains(&ratio){return Err("stretch exceeds supported 1:4 to 4:1 range".into())}}
 e.map.replace(markers)?;e.map.enabled=true;e.local=true;e.cache=None;e.failed=None;
 let mut next=clip;if let super::document::Content::Audio{duration,..}=&mut next.content{*duration=raw_duration*factor;}if let Some(w)=&mut next.window{w.offset*=factor;w.duration=duration;}if let Some(r)=&mut next.loop_range{r[0]*=factor;r[1]*=factor;}
 state.warp.entries.insert(id.into(),e);state.clips.insert(id.into(),next);Ok(())
}
