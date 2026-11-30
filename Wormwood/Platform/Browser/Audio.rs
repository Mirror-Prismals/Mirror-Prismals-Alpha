//! Web Audio consumes prepared PCM; the callback never executes game or VM work.
use serde_json::{Value,json};
#[link(wasm_import_module="mirror_browser")]
unsafe extern "C" {fn audio_request(op:u32,ptr:*const u8,len:usize)->f64;fn audio_write(left:*const f32,right:*const f32,frames:usize)->i32;}
fn request(op:u32)->f64{unsafe{audio_request(op,std::ptr::null(),0)}}
pub(crate) fn preparation_frames()->usize{if request(3)==1024. {1024} else {128}}
pub(crate) fn needs_catch_up()->bool{request(1)>4096.}
#[derive(Default)]
pub(crate) struct State {entity:Option<u64>,output:Option<crate::audio::chuck::Output>,active:bool,frames:u64,rate:u32,diagnostics:bool}
pub(crate) fn report_status(state:&State,status:&Value){
 if state.diagnostics {
  let fields=["playing","recording","sample_rate","position_frame","generation","queued_frames","underruns","processing_quantum_frames","browser_lookahead_frames","audio_complete","capture_dropped_frames","capture_recovery_discarded_frames","midi_instrument_connected","error"];
  let value=fields.into_iter().filter_map(|k|status.get(k).map(|v|(k.to_owned(),v.clone()))).collect::<serde_json::Map<String,Value>>();
  if let Ok(bytes)=serde_json::to_vec(&value){unsafe{audio_request(5,bytes.as_ptr(),bytes.len());}}
 }
}
impl State {
 pub(crate) fn prepared_entity(&self)->Option<u64>{self.entity}
 pub(crate) fn attach_output(&mut self,entity:u64,output:&mut Option<crate::audio::chuck::Output>)->Result<(),String>{
  if self.entity!=Some(entity)||self.output.is_some(){return Err("browser audio ownership mismatch".into());}
  self.output=Some(output.take().ok_or("ChucK output missing")?);Ok(())
 }
}
pub(crate) fn service(host:&mut crate::host::Host,limit:usize)->Result<usize,String>{
 if !host.audio.active{return Ok(0);}
 // Consume at most the block the application can prepare before the next
 // pass. Filling the entire device queue here overruns capture timestamps.
 let wanted=(request(1).max(0.).min(16384.)as usize).min(limit.min(1024));
 if wanted==0{return Ok(0);}
 let mut left=vec![0.;wanted];let mut right=vec![0.;wanted];
 for start in (0..wanted).step_by(128) {
  host.chuck.browser_fill()?;
  let end=(start+128).min(wanted);
  host.audio.output.as_mut().ok_or("browser audio output missing")?.render(&mut left[start..end],&mut right[start..end]);
 }
 if unsafe{audio_write(left.as_ptr(),right.as_ptr(),wanted)}<0{return Err("browser PCM queue rejected audio".into());}
 host.audio.frames+=wanted as u64;
 Ok(wanted)
}
pub(crate) fn check_connection()->Result<Value,String>{Ok(json!({"mode":"browser_audio_diagnostic","backend":"Web Audio","prepared":false,"audio_activated":false,"audio_produced":false}))}
pub(crate) fn dispatch(host:&mut crate::host::Host,hook:&str,input:&Value)->Result<Value,String>{
 match hook {
  "Prepare"=>{if host.audio.entity.is_some(){return Err("browser audio already prepared".into());}let rate=request(0);if !(8000. ..=192000.).contains(&rate){return Err("Web Audio context unavailable; press Start Mirror".into());}host.audio.rate=rate as u32;host.audio.diagnostics=request(4)==1.;host.audio.entity=input["id"].as_u64();Ok(Value::Null)},
  "Info"=>Ok(json!({"sample_rate_hz":host.audio.rate,"buffer_frames":128,"preparation_frames":preparation_frames(),"physical_input_ports":[],"backend":"Web Audio"})),
  "Attach"=>host.invoke("ChuckConnectionSystem.AttachOutput",json!({"entity":input["entity"],"backend":"jack"})),
  "Start"=>{if host.audio.output.is_none(){return Err("browser audio requires prepared output".into());}host.audio.active=true;service(host,128)?;Ok(Value::Null)},
  "RouteChanged"=>Ok(json!(false)),
  "Complete"=>Ok(json!(false)),
  "Stop"=>{host.audio.active=false;request(2);Ok(json!({"samples_produced":host.audio.frames,"backend":"Web Audio","completed":true}))},
  "Release"=>{host.audio=State::default();Ok(Value::Null)},
  _=>Err(format!("unsupported browser audio hook {hook}"))
 }
}
