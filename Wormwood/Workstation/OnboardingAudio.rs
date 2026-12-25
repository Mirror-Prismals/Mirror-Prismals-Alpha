//! Onboarding output is independent of DAW routing and transport startup.
//! Original ChucK cues render on a bounded worker; no microphone is opened.
use std::{path::PathBuf,sync::{OnceLock,mpsc,atomic::{AtomicU64,Ordering}}};
static GENERATION:AtomicU64=AtomicU64::new(0);
struct Cue{root:PathBuf,script:String,gain:f64,generation:u64}
pub(crate) fn native()->bool{crate::native_services::independent_ui_audio()}
pub(crate) fn presentation(root:&std::path::Path,open:bool,music:bool){
 // Changing the song must not cancel an already requested button cue.
 if !open{GENERATION.fetch_add(1,Ordering::Relaxed);}
 else{for name in ["button_hover","button_click"]{cue(root,format!("Procedures/chuck/daw/{name}.ck"),0.);}}
 let song=(open&&music).then(||root.join("Procedures/soundtrack/onboarding/Mornings-chill.wav"));
 let result=crate::native_services::native_ui_audio(&serde_json::json!({"onboarding":open,"song":&song}));
 super::background::onboarding_source(if result.is_ok(){song}else{None});
 if let Err(e)=result{eprintln!("Onboarding audio: {e}");}
}
pub(crate) fn cue(root:&std::path::Path,script:String,gain:f64){
 if gain<0.||!gain.is_finite(){return;}
 static SENDER:OnceLock<mpsc::SyncSender<Cue>>=OnceLock::new();
 let tx=SENDER.get_or_init(||{let(tx,rx)=mpsc::sync_channel::<Cue>(64);std::thread::Builder::new().name("onboarding-cues".into()).spawn(move||{
  let mut cache=std::collections::BTreeMap::<(PathBuf,String,Option<std::time::SystemTime>),Vec<f32>>::new();
  while let Ok(c)=rx.recv(){if c.generation!=GENERATION.load(Ordering::Relaxed){continue;}
   let stamp=std::fs::metadata(c.root.join(&c.script)).ok().and_then(|m|m.modified().ok());
   let key=(c.root.clone(),c.script.clone(),stamp);
   if !cache.contains_key(&key){match render(&c.root,&c.script){Ok(pcm)=>{if cache.len()>=16{cache.clear();}cache.insert(key.clone(),pcm);},Err(e)=>{eprintln!("Onboarding cue: {e}");continue;}}}
   if c.gain>0.&&c.generation==GENERATION.load(Ordering::Relaxed){let pcm=&cache[&key];if let Err(e)=crate::native_services::native_ui_audio(&serde_json::json!({"pcm":pcm,"gain":c.gain})){eprintln!("Onboarding cue output: {e}");}}
  }
 }).expect("onboarding sound worker");tx});
 let _=tx.try_send(Cue{root:root.into(),script,gain,generation:GENERATION.load(Ordering::Relaxed)});
}
fn render(root:&std::path::Path,script:&str)->Result<Vec<f32>,String>{
 crate::audio::chuck::render_ui_feedback(&root.join(script),48000).map(|pcm|pcm.into_iter().flatten().collect())
}

#[cfg(test)]mod tests{
 #[test]fn onboarding_feedback_renders_without_a_daw_device(){let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));for cue in ["button_hover","button_click"]{let pcm=super::render(root,&format!("Procedures/chuck/daw/{cue}.ck")).unwrap();assert!(pcm.iter().any(|v|v.abs()>0.001));}}
}
