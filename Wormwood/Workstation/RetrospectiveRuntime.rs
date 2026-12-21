//! One global preparation-worker consumer of accepted native capture blocks.
//! EnvironmentAudioSystem owns Service for the audio lifetime, including while
//! the DAW is closed. UI owns only its existing bounded display mirror.
use super::{retrospective_buffer::Buffer,loopback_history::{History,Source,Copy as AudioCopy}};
use crate::host::Host;
use super::capture_listeners::{Source as ListenerSource, Copy as ListenerCopy};
use serde_json::{Value,json};
// Temporary release switch. Keep saved page IDs and listener preferences intact.
// Ordinary armed recording uses CaptureInput independently of this service.
pub(crate) const ENABLED: bool = false;

struct RecallJob {copy:ListenerCopy,upload:Value,revision:Value,output_frames:u64,output_at:u64,rate:u32}
#[derive(Default)]pub(crate) struct Service{pub buffer:Buffer, listeners:super::capture_listeners::Listeners, pub inputs:Vec<String>, job:Option<RecallJob>, completion:Option<Value>, error:Option<String>, settings_path:Option<std::path::PathBuf>, capture_head:u64, legacy_requested:bool }
impl Service{
 pub(crate) fn prepare(&mut self,rate:u32){
  if let Err(error)=self.listeners.configure(rate,300,&[],0){self.error=Some(error);return;}
  self.settings_path=super::settings::preferences_path().and_then(|p|p.parent().map(|p|p.join("capture-history.json")));
  let Some(path)=self.settings_path.as_ref()else{return;};
  let run=(||->Result<(),String>{
   let bytes=match std::fs::read(path){Ok(b)=>b,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(()),Err(e)=>return Err(e.to_string())};
   if bytes.len()>16384{return Err("Capture settings are too large".into());}
   let settings:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
   let sources=settings["sources"].as_array().filter(|a|a.len()<=36).ok_or("Invalid capture source settings")?.iter().map(|s|ListenerSource::parse(s.as_str().ok_or("Invalid capture source")?)).collect::<Result<Vec<_>,String>>()?;
   let seconds=settings["seconds"].as_u64().and_then(|n|u32::try_from(n).ok()).ok_or("Invalid history duration")?;
   self.listeners.configure(rate,seconds,&sources,0)
  })();
  if let Err(error)=run{self.error=Some(format!("Capture settings could not be restored: {error}"));}
 }
 fn save_settings(&self)->Result<(),String>{
  use std::io::Write;
  let Some(path)=self.settings_path.as_ref()else{return Ok(());};let parent=path.parent().ok_or("Capture settings folder unavailable")?;
  std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;
  let temporary=path.with_extension("json.tmp");
  let mut file=std::fs::File::create(&temporary).map_err(|e|e.to_string())?;
  file.write_all(&serde_json::to_vec(&json!({"version":1,"seconds":self.listeners.seconds(),"sources":self.listeners.sources().iter().map(|s|s.key()).collect::<Vec<_>>()})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
  file.sync_all().map_err(|e|e.to_string())?;drop(file);
  std::fs::rename(temporary,path).map_err(|e|e.to_string())?;crate::platform_runtime::sync_parent_directory(parent).map_err(|e|e.to_string())
 }

 pub(crate) fn observe(&mut self,block:&Value)->Result<(),String>{
  if self.legacy_requested{self.buffer.ingest(&json!({"blocks":[block]}))?;}
  let first=block["capture_start_frame"].as_u64().ok_or("capture clock required")?;
  self.capture_head=first.checked_add(block["frames"].as_u64().ok_or("capture length required")?).ok_or("capture clock overflow")?;
  self.listeners.begin_block(block["sample_rate"].as_u64().unwrap_or(0)as u32,block["capture_epoch"].as_u64(),first);
  for (key,matrix) in [("physical",false),("matrix_audio",true)] {
   let channels=if matrix {&block[key]}else{&block["live_inputs"][key]};
   for (index,channel) in channels.as_array().into_iter().flatten().enumerate() {
    let source=if matrix {super::capture_listeners::Source::Matrix(index)}else{super::capture_listeners::Source::Input(index)};
    if !self.listeners.enabled(source) {continue;}
    let samples=channel.as_array().ok_or("capture channel required")?.iter().map(|v|v.as_f64().map(|n|n as f32).ok_or("invalid capture sample")).collect::<Result<Vec<_>,_>>()?;
    self.listeners.push(source,first,&samples)?;
   }
  }
  Ok(())
 }
 fn pump_recall(&mut self,host:&mut Host,recording:bool){
  let Some(mut job)=self.job.take()else{return;};
  let run=(||->Result<Option<Value>,String>{
   if recording{return Err("History recall cancelled because recording started".into());}
   // Bounded conversion/upload per UI frame. The immutable copy survives ring wrap.
   let count=(job.output_frames-job.output_at).min(32768)as usize;
   let source_pos=|i:u64|job.copy.first as f64+i as f64*job.copy.rate as f64/job.rate as f64;
   let first=(source_pos(job.output_at).floor()as u64).min(job.copy.end-1);
   let end=((source_pos(job.output_at+count as u64).ceil()as u64)+1).min(job.copy.end);
   let samples=job.copy.read(first,(end-first)as usize)?;
   let mut output=Vec::with_capacity(count);
   for i in 0..count{let p=source_pos(job.output_at+i as u64).min((job.copy.end-1)as f64)-first as f64;let a=(p.floor()as usize).min(samples.len()-1);let b=(a+1).min(samples.len()-1);output.push(samples[a]+(samples[b]-samples[a])*(p-a as f64)as f32);}
   host.invoke("WorkstationDataSystem.AppendRetrospectiveAudio",json!({"upload":job.upload,"samples":output}))?;
   job.output_at+=count as u64;
   if job.output_at==job.output_frames {let mut result=host.invoke("WorkstationDataSystem.CommitRetrospectiveAudio",json!({"upload":job.upload,"document_revision":job.revision}))?;result["notice"]=json!("History recalled at the playhead. Undo restores the previous session.");Ok(Some(result))}else{Ok(None)}
  })();
  match run {Ok(Some(result))=>self.completion=Some(result),Ok(None)=>self.job=Some(job),Err(error)=>{let _=host.invoke("WorkstationDataSystem.AbortRetrospectiveAudio",json!({"upload":job.upload}));self.error=Some(error);}}
 }
 pub(crate) fn command(&mut self,host:&mut Host,input:&Value,rate:u32,playhead:u64,recording:bool)->Result<Value,String>{
  self.buffer.set_recording(recording);
  if matches!(input["action"].as_str(),Some("source"|"read"|"recall_audio"|"recall_midi")){self.legacy_requested=true;}
  match input["action"].as_str(){
   Some("listeners")=>{
    self.pump_recall(host,recording);
    let source=ListenerSource::parse(input["selected"].as_str().unwrap_or("matrix:0"))?;
    let mut result=self.listeners.status(source,&self.inputs,input["columns"].as_u64().unwrap_or(240)as usize);
    result["busy"]=json!(self.job.is_some());result["completion"]=self.completion.take().unwrap_or(Value::Null);result["error"]=json!(self.error.take());Ok(result)
   },
   Some("toggle_listener")|Some("toggle_inputs")|Some("toggle_matrix")|Some("listener_memory")=>{
    let mut sources=self.listeners.sources();let mut seconds=self.listeners.seconds();
    match input["action"].as_str().unwrap(){
     "toggle_listener"=>{let source=ListenerSource::parse(input["selected"].as_str().ok_or("Select a source")?)?;if sources.contains(&source){sources.retain(|s|*s!=source);}else{if let ListenerSource::Input(i)=source{if i>=self.inputs.len(){return Err("This physical input is unavailable".into());}}sources.push(source);}},
     "toggle_inputs"|"toggle_matrix"=>{let group:Vec<_>=if input["action"]=="toggle_inputs"{(0..self.inputs.len().min(32)).map(ListenerSource::Input).collect()}else{(0..4).map(ListenerSource::Matrix).collect()};if group.is_empty(){return Err("No input channels are open. Check microphone access in Audio Settings, select the input, then apply the devices.".into());}let all=group.iter().all(|s|sources.contains(s));for source in group{if all{sources.retain(|s|*s!=source);}else if !sources.contains(&source){sources.push(source);}}},
     _=>seconds=match seconds{300=>600,600=>1200,_=>300}
    }
    self.listeners.configure(rate,seconds,&sources,self.capture_head)?;
    let source=ListenerSource::parse(input["selected"].as_str().unwrap_or("matrix:0"))?;
    let mut result=self.listeners.status(source,&self.inputs,240);if let Err(error)=self.save_settings(){result["notice"]=json!(format!("Capture enabled; could not save preferences: {error}"));}Ok(result)
   },
   Some("clear_listener")=>{let source=ListenerSource::parse(input["selected"].as_str().ok_or("Select a source")?)?;self.listeners.clear(source);Ok(self.listeners.status(source,&self.inputs,240))},
   Some("recall_listener")=>{
    if recording{return Err("Stop recording before recalling history".into());}if self.job.is_some(){return Err("A history recall is already in progress".into());}
    let source=ListenerSource::parse(input["selected"].as_str().ok_or("Select a source")?)?;
    let (oldest,head)=self.listeners.bounds(source).ok_or("No history for this source yet")?;
    let first=input["first_frame"].as_u64().unwrap_or(oldest);let end=input["end_frame"].as_u64().unwrap_or(head);
    let copy=self.listeners.snapshot(source,first,end)?;
    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    let track=input["track"].as_str().or_else(||snapshot["tracks"].as_array()?.iter()
        .find(|t|t["kind"]=="audio" && t["frozen"]!=true && !snapshot["clips"].as_array().into_iter().flatten().any(|c|c["track"]==t["id"]))?["id"].as_str())
        .ok_or("Add or select an audio track to receive this history")?;
    let frames=(((end-first)as f64*rate as f64/copy.rate as f64).round()as u64).max(1);
    let upload=host.invoke("WorkstationDataSystem.BeginRetrospectiveAudio",json!({"document_revision":snapshot["revision"],"track":track,"start_frame":playhead,"sample_rate":rate,"channels":1,"frames":frames,"preserve_existing":true}))?;
    self.completion=None;self.error=None;
    self.job=Some(RecallJob{copy,upload:upload["upload"].clone(),revision:snapshot["revision"].clone(),output_frames:frames,output_at:0,rate});
    Ok(json!({"notice":"Recalling selected input history at the playhead..."}))
   },
   Some("configure_listeners")=>{
    let seconds=input["seconds"].as_u64().ok_or("history duration required")?;
    let mut sources=Vec::new();
    for (key,matrix) in [("inputs",false),("matrix",true)] {for id in input[key].as_array().ok_or("capture source list required")? {let index=id.as_u64().ok_or("invalid capture source")? as usize;sources.push(if matrix {super::capture_listeners::Source::Matrix(index)}else{super::capture_listeners::Source::Input(index)});}}
    self.listeners.configure(rate,u32::try_from(seconds).map_err(|_|"invalid history duration")?,&sources,self.capture_head)?;
    self.save_settings()?;Ok(json!({"configured":true,"seconds":seconds,"inputs":input["inputs"],"matrix":input["matrix"]}))
   },
   Some("read_listener")=>{
    let index=input["index"].as_u64().ok_or("capture source index required")? as usize;
    let source=match input["kind"].as_str(){Some("input")=>super::capture_listeners::Source::Input(index),Some("matrix")=>super::capture_listeners::Source::Matrix(index),_=>return Err("invalid capture source kind".into())};
    let first=input["first_frame"].as_u64().ok_or("first frame required")?;let end=input["end_frame"].as_u64().ok_or("end frame required")?;
    if end.saturating_sub(first)>65536{return Err("Capture read exceeds 65536 frames".into())}
    Ok(json!({"first_frame":first,"end_frame":end,"samples":self.listeners.read(source,first,end)?}))
   },
   Some("listener_bounds")=>{
    let index=input["index"].as_u64().ok_or("capture source index required")? as usize;
    let source=match input["kind"].as_str(){Some("input")=>super::capture_listeners::Source::Input(index),Some("matrix")=>super::capture_listeners::Source::Matrix(index),_=>return Err("invalid capture source kind".into())};
    let (first,end)=self.listeners.bounds(source).ok_or("Capture source is disabled")?;
    Ok(json!({"first_frame":first,"end_frame":end,"sample_rate":rate}))
   },
   Some("source")=>{let source=match input["source"].as_str(){Some("MIC")=>Source::Microphone,Some("PLAYER")|Some("PLAYER AUDIO")=>Source::Player,_=>return Err("retrospective source must be MIC or PLAYER".into())};self.buffer.request_source(source);Ok(self.buffer.status())},
   Some("clear")=>{self.buffer.clear();Ok(self.buffer.status())},
   Some("read")=>Ok(self.buffer.read_window(input["from_frame"].as_u64().unwrap_or(0))),
   Some("status")=>Ok(self.buffer.status()),
   Some("recall_audio")=>{let track=input["track"].as_str().ok_or("Select an audio lane, then Recall Audio.")?;let audio=self.buffer.recall_audio(input["seconds"].as_u64().unwrap_or(30).clamp(5,30) as u32,rate,playhead)?;let mut result=upload_audio(host,track,audio.start_frame,rate,audio.channels,&audio.interleaved)?;result["notice"]=json!(if audio.mapped{"Recalled audio at its original timeline position."}else{"Recalled stopped audio at the playhead."});Ok(result)},
   Some("recall_midi")=>{let track=input["track"].as_str().ok_or("Select a MIDI note lane, then Recall MIDI.")?;let(range,notes)=self.buffer.recall_midi(input["seconds"].as_u64().unwrap_or(30).clamp(5,30) as u32,rate,playhead)?;let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;let clip=input["clip_id"].as_str().and_then(|id|snapshot["clips"].as_array()?.iter().find(|c|c["id"]==id&&c["track"]==track&&c["kind"]=="midi"));
    // Same exact elapsed-time encoding used by staged MidiCapture:120/4:4 is a
    // local storage basis when no destination piano roll exists, not a project clock.
    let bpm=clip.and_then(|c|c["bpm"].as_f64()).unwrap_or(120.);let meter=clip.map(|c|c["meter"].clone()).unwrap_or_else(||json!({"numerator":4,"denominator":4}));
    let mut result=host.invoke("WorkstationDataSystem.InsertRetrospectiveMidi",json!({"document_revision":snapshot["revision"],"track":track,"sample_rate":rate,"start_frame":range.start_frame,"frames":range.length,"bpm":bpm,"meter":meter,"notes":notes.iter().map(|n|json!({"pitch":n.pitch,"start_frame":n.start_frame,"length_frames":n.length,"velocity":n.velocity,"tuning_cents":n.tuning_cents})).collect::<Vec<_>>()}))?;
    result["notice"]=json!(if range.mapped{"Recalled MIDI at its original timeline position."}else{"Recalled stopped MIDI at the playhead."});Ok(result)},
   Some("undo")|Some("redo")=>{let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;host.invoke(if input["action"]=="undo"{"WorkstationDataSystem.UndoRetrospective"}else{"WorkstationDataSystem.RedoRetrospective"},json!({"document_revision":snapshot["revision"]}))},
   _=>Err("unknown retrospective action".into())
  }
 }
}
/// Uses bounded upload hooks; only the final Commit can create source/clip data.
fn upload_audio(host:&mut Host,track:&str,start:u64,rate:u32,channels:usize,samples:&[f32])->Result<Value,String>{
 if !(1..=2).contains(&channels)||samples.len()%channels!=0{return Err("incomplete retrospective audio frames".into())}
 let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
 let upload=host.invoke("WorkstationDataSystem.BeginRetrospectiveAudio",json!({"document_revision":snapshot["revision"],"track":track,"start_frame":start,"sample_rate":rate,"channels":channels,"frames":samples.len()/channels}))?;
 let token=upload["upload"].clone();let run=(||{for chunk in samples.chunks(393216){host.invoke("WorkstationDataSystem.AppendRetrospectiveAudio",json!({"upload":token,"samples":chunk}))?;}host.invoke("WorkstationDataSystem.CommitRetrospectiveAudio",json!({"document_revision":snapshot["revision"],"upload":token}))})();
 if run.is_err(){let _=host.invoke("WorkstationDataSystem.AbortRetrospectiveAudio",json!({"upload":token}));}run
}
pub(crate) fn update_display(host:&mut Host,display:&mut History)->Result<Value,String>{
 let data=host.invoke("EnvironmentAudioSystem.Retrospective",json!({"action":"read","from_frame":display.head()}))?;
 let rate=data["sample_rate"].as_u64().unwrap_or(0) as u32;if rate==0{return Ok(data["status"].clone())}
 let source=if data["source"]=="MIC"{Source::Microphone}else{Source::Player};display.configure(source,rate)?;
 let first=data["first_frame"].as_u64().ok_or("retrospective read first frame required")?;let floor=data["floor_frame"].as_u64().ok_or("retrospective read floor required")?;let head=data["head_frame"].as_u64().ok_or("retrospective read head required")?;
 let frames=data["frames"].as_array().ok_or("retrospective read frames required")?;if frames.len()>65536||head-first!=frames.len() as u64{return Err("invalid retrospective read span".into())}
 display.drain(source,floor,head,|at|{let v=frames.get(at.checked_sub(first)? as usize)?;Some([v[0].as_f64()? as f32,v[1].as_f64()? as f32])})?;Ok(data["status"].clone())
}
/// Arrangement owns pointer->audio-lane/start/snapping. A released copy already
/// owns its PCM, so later ring wrap cannot change the requested dropped audio.
pub(crate) fn insert_copy(host:&mut Host,audio:&AudioCopy,track:&str,start:u64,rate:u32)->Result<Value,String>{
 if !(8000..=192000).contains(&rate)||!(8000..=192000).contains(&audio.sample_rate)||!(1..=2).contains(&audio.channels)||audio.interleaved.len()%audio.channels!=0{return Err("invalid loopback copy format".into())}
 if audio.sample_rate==rate{return upload_audio(host,track,start,rate,audio.channels,&audio.interleaved)}
 let count=audio.interleaved.len()/audio.channels;let frames=(count as f64*rate as f64/audio.sample_rate as f64).round() as usize;if count==0||frames==0||frames>30*rate as usize{return Err("loopback copy exceeds bounded duration".into())}
 let mut pcm=Vec::with_capacity(frames*audio.channels);for i in 0..frames{let p=i as f64*count as f64/frames as f64;let a=(p as usize).min(count-1);let b=(a+1).min(count-1);let f=(p-a as f64)as f32;for ch in 0..audio.channels{let x=audio.interleaved[a*audio.channels+ch];let y=audio.interleaved[b*audio.channels+ch];pcm.push(x+(y-x)*f);}}
 upload_audio(host,track,start,rate,audio.channels,&pcm)
}
