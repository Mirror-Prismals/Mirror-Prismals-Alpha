//! OS capture boundary; used only by the preparation worker, never an audio callback.
//! Capture excludes this process. Unsupported adapters return an explicit error.
#[derive(Default)]
pub(crate) struct Capture { enabled:bool, rate:u32 }
#[cfg(target_os="macos")]
unsafe extern "C" {
 fn mirror_desktop_audio_enable(rate:u32,enabled:i32);
 fn mirror_desktop_audio_read(output:*mut f32,frames:u32)->i32;
}
impl Capture {
 pub fn read(&mut self,enabled:bool,rate:u32,frames:usize)->Result<Option<[Vec<f32>;2]>,String>{
  #[cfg(target_os="macos")]
  {
   if enabled!=self.enabled || (enabled&&rate!=self.rate) {
    if self.enabled {unsafe{mirror_desktop_audio_enable(self.rate,0);}}
    if enabled {unsafe{mirror_desktop_audio_enable(rate,1);}}
    self.enabled=enabled;self.rate=rate;
   }
   if !enabled{return Ok(None);}
   let mut pcm=vec![0f32;frames*2];
   let state=unsafe{mirror_desktop_audio_read(pcm.as_mut_ptr(),frames as u32)};
   if state==-2{return Err("Desktop Audio interrupted: capture buffer overflow. Select another input and Desktop Audio again.".into());}
   if state<0{return Err("Desktop Audio unavailable: allow Mirror in macOS Screen & System Audio Recording settings, then select another input and Desktop Audio again.".into());}
   if state!=2{return Ok(None);}
   Ok(Some([pcm.iter().step_by(2).copied().collect(),pcm.iter().skip(1).step_by(2).copied().collect()]))
  }
  #[cfg(not(target_os="macos"))]
  {let _=(rate,frames);if enabled {Err("Desktop Audio capture is not implemented on this platform yet".into())}else{Ok(None)}}
 }
}
impl Drop for Capture {fn drop(&mut self){#[cfg(target_os="macos")]if self.enabled{unsafe{mirror_desktop_audio_enable(self.rate,0);}}}}
