//! Per-track browser plug-in exchange on the render worker. The page resolves
//! the request; the device AudioWorklet still only consumes prepared PCM.
use serde_json::{Value,json};
use crate::workstation::render_clock::Sequence;
const MAX_FRAMES:usize=2048;
const MAX_BYTES:usize=256*1024;
#[cfg(target_os="wasi")]
#[link(wasm_import_module="mirror_browser")]
unsafe extern "C" {
 fn plugin_process(ptr:*const u8,len:usize)->i32;
 fn plugin_submit(ptr:*const u8,len:usize)->i32;
 fn plugin_poll(ticket:i32)->i32;
 fn plugin_discard(ticket:i32);
 fn plugin_reply(ptr:*mut u8,len:usize)->i32;
}
pub(crate) fn packet(track:&str,pcm:&[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<Sequence>)->Result<Value,String>{
 if track.is_empty()||track.len()>128||pcm.is_empty()||pcm.len()>MAX_FRAMES||!(8000..=192000).contains(&rate)||pcm.iter().flatten().any(|n|!n.is_finite()||n.abs()>16.)||held.iter().any(|n|!n.is_finite()||!(0. ..=1.).contains(n))||clock.iter().any(|n|!n.is_finite()) {return Err("Invalid remote plug-in block".into());}
 if start>rate as u64*86400||!(1. ..=1000.).contains(&clock[0])||!(0. ..=1440000.).contains(&clock[1])||clock[2..].iter().any(|v|!(1. ..=64.).contains(v)||v.fract()!=0.){return Err("Unsupported remote plug-in clock".into());}
 Ok(json!({"track":track,"sample_rate":rate,"start_frame":start,"clock":clock,"held":held.to_vec(),"sequence":sequence.map(|s|json!({"generation":s.generation,"frame":s.frame})),"audio":pcm}))
}
pub(super) fn apply_reply(pcm:&mut[[f32;2]],reply:&Value)->Result<(),String>{
 // Validate the whole reply before writing any sample. A partial reply may not
 // leave a dry tail or combine old native output with new local audio.
 let rows=reply["audio"].as_array().filter(|r|reply["ok"]==true&&r.len()==pcm.len()).ok_or("Remote plug-in unavailable")?;
 let samples=rows.iter().map(|r|{let pair=r.as_array().filter(|p|p.len()==2).ok_or("Invalid remote plug-in audio")?;let mut out=[0.;2];for i in 0..2{let v=pair[i].as_f64().filter(|v|v.is_finite()&&v.abs()<=f32::MAX as f64).ok_or("Invalid remote plug-in sample")?;out[i]=v as f32;}Ok(out)}).collect::<Result<Vec<_>,&str>>()?;
 pcm.copy_from_slice(&samples);Ok(())
}
#[cfg(target_os="wasi")]
pub(super) fn process(track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<Sequence>)->Result<(),String>{
 let request=serde_json::to_vec(&packet(track,pcm,rate,start,clock,held,sequence)?).map_err(|e|e.to_string())?;
 if request.len()>MAX_BYTES{return Err("Remote plug-in block exceeds limit".into());}
 let length=unsafe{plugin_process(request.as_ptr(),request.len())};
 if length<=0||length as usize>MAX_BYTES{return Err("Remote plug-in is disconnected".into());}
 let mut bytes=vec![0u8;length as usize];
 if unsafe{plugin_reply(bytes.as_mut_ptr(),bytes.len())}!=length{return Err("Remote plug-in reply was interrupted".into());}
 let reply=serde_json::from_slice(&bytes).map_err(|_|"Invalid remote plug-in response")?;
 apply_reply(pcm,&reply)
}
/// Owns a queue slot until the render consumes it or drops the pending range.
#[cfg(target_os = "wasi")]
pub(crate) struct PendingBlock {
    ticket: Option<i32>,
    frames: usize,
}

#[cfg(target_os = "wasi")]
impl PendingBlock {
    pub(crate) fn try_submit(request: &Value) -> Result<Option<Self>, String> {
        let frames = request["audio"].as_array().map_or(0, Vec::len);
        if !(1..=MAX_FRAMES).contains(&frames) {
            return Err("Invalid remote plug-in frame count".into());
        }
        let bytes = serde_json::to_vec(request).map_err(|error| error.to_string())?;
        if bytes.len() > MAX_BYTES {
            return Err("Remote plug-in block exceeds limit".into());
        }
        let ticket = unsafe { plugin_submit(bytes.as_ptr(), bytes.len()) };
        if ticket == 0 {
            return Ok(None);
        }
        if ticket < 0 {
            return Err("Remote plug-in queue unavailable".into());
        }
        Ok(Some(Self { ticket: Some(ticket), frames }))
    }

    pub(crate) fn poll(&mut self, output: &mut [[f32; 2]]) -> Result<bool, String> {
        if output.len() != self.frames {
            return Err("Remote plug-in output frame count mismatch".into());
        }
        let ticket = self.ticket.ok_or("Remote plug-in ticket already consumed")?;
        let length = unsafe { plugin_poll(ticket) };
        if length == 0 {
            return Ok(false);
        }
        self.ticket = None;
        if length < 0 || length as usize > MAX_BYTES {
            return Err("Remote plug-in reply unavailable".into());
        }
        let mut bytes = vec![0; length as usize];
        if unsafe { plugin_reply(bytes.as_mut_ptr(), bytes.len()) } != length {
            return Err("Remote plug-in reply interrupted".into());
        }
        let reply = serde_json::from_slice(&bytes).map_err(|_| "Invalid remote plug-in response")?;
        apply_reply(output, &reply)?;
        Ok(true)
    }
}

#[cfg(target_os = "wasi")]
impl Drop for PendingBlock {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            unsafe { plugin_discard(ticket) };
        }
    }
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]fn browser_plugin_packet_retains_clock_notes_and_sequence(){let mut held=[0.;128];held[64]=0.75;let p=packet("track",&[[0.25,-0.25]],48000,100,[120.,0.5,4.,4.],&held,Some(Sequence{generation:4,frame:128})).unwrap();assert_eq!(p["held"][64],0.75);assert_eq!(p["sequence"]["frame"],128);assert_eq!(p["clock"][1],0.5);assert_eq!(p["audio"][0][1],-0.25);}
 #[test]fn browser_plugin_invalid_response_never_partially_overwrites_input(){let mut pcm=[[0.2,0.3],[0.4,0.5]];let before=pcm;assert!(apply_reply(&mut pcm,&json!({"ok":true,"audio":[[1.,1.],["bad",2.]]})).is_err());assert_eq!(pcm,before);assert!(apply_reply(&mut pcm,&json!({"ok":false})).is_err());assert_eq!(pcm,before);apply_reply(&mut pcm,&json!({"ok":true,"audio":[[1.,2.],[3.,4.]]})).unwrap();assert_eq!(pcm,[[1.,2.],[3.,4.]]);}
 #[test]fn browser_plugin_packet_rejects_invalid_and_oversized_input(){assert!(packet("track",&vec![[0.,0.];2049],48000,0,[120.,0.,4.,4.],&[0.;128],None).is_err());let mut held=[0.;128];held[1]=1.1;assert!(packet("track",&[[0.,0.]],48000,0,[120.,0.,4.,4.],&held,None).is_err());}
}
