//! Explicit sample-rate recovery. Originals remain untouched; work is off callback.
use serde_json::{Value,json};
use super::panel_layout::Viewport;
#[derive(Default)]pub(crate) struct Dialog {pending:Option<(Value,u32,u32)>, ready:Option<Value>, worker:Option<std::sync::mpsc::Receiver<Result<Value,String>>>, pressed:Option<usize>,down:bool,pub error:Option<String>}
impl Dialog {
 pub fn close(&mut self){self.pending=None;self.ready=None;self.worker=None;self.error=None;self.down=false;self.pressed=None;}
 pub fn open(&mut self,command:Value,source:u32,target:u32){self.pending=Some((command,source,target));self.error=None;self.pressed=None;}
 pub fn poll(&mut self)->Option<Value>{if let Some(rx)=&self.worker {match rx.try_recv(){Ok(Ok(v))=>{self.ready=Some(v);self.worker=None;},Ok(Err(e))=>{self.error=Some(e);self.worker=None;},Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.error=Some("Import worker stopped".into());self.worker=None;},_=>{}}}self.ready.take()}
 pub fn active(&self)->bool{self.pending.is_some()||self.worker.is_some()||self.error.is_some()}
 fn bounds(v:Viewport)->[f64;4]{let w=(700.*v.canvas_scale).min(v.width-16.);let h=(260.*v.canvas_scale).min(v.height-16.);[(v.width-w)*0.5,(v.height-h)*0.5,w,h]}
 fn buttons(v:Viewport)->Vec<[f64;4]>{let[x,y,w,h]=Self::bounds(v);(0..3).map(|i|[x+16.,y+h-126.+i as f64*36.,w-32.,30.]).collect()}
 pub fn input(&mut self,input:&Value,v:Viewport,root:&std::path::Path)->bool{
 if !self.active(){return false;}let down=input["left"]==true;let pointer=serde_json::from_value::<[f64;2]>(input["pointer"].clone()).ok();let hit=pointer.and_then(|p|Self::buttons(v).iter().position(|r|p[0]>=r[0]&&p[0]<r[0]+r[2]&&p[1]>=r[1]&&p[1]<r[1]+r[3]));
 if down&&!self.down{self.pressed=hit;}
 if (input["escape"]==true || input["browser_keys"].as_array().is_some_and(|a|a.iter().any(|e|e[0]==256))) && self.worker.is_none(){self.pending=None;self.error=None;}
 if !down&&self.down&&self.worker.is_none(){if let Some(action)=self.pressed.take().filter(|a|Some(*a)==hit){
 if action==2{self.pending=None;self.error=None;}else if let Some((command,source,target))=self.pending.clone(){
 let root=root.to_owned();let(tx,rx)=std::sync::mpsc::channel();self.worker=Some(rx);self.error=None;
 std::thread::spawn(move||{let result=copy(&command,&root,if action==0{Some(target)}else{None}).map(|path|{let mut c=command;c["path"]=json!(path);c["rate_policy"]=json!(if action==0{"convert"}else{"project"});c["source_rate"]=json!(source);c});let _=tx.send(result);});self.pending=None;
 }}}
 self.down=down;true
 }
 pub fn surface(&self,v:Viewport)->Value{
 if !self.active()&&self.error.is_none(){return Value::Null;}let r=Self::bounds(v);let mut faces=vec![json!({"rect":r,"color":[34,30,40],"alpha":1.,"radius":8.})];let mut labels=vec![];
 let title=if let Some((_,s,t))=&self.pending{format!("Audio is {s} Hz; playback is {t} Hz.")}else if self.worker.is_some(){"Preparing an imported copy…".into()}else{self.error.clone().unwrap_or_default()};
 labels.push(json!({"text":title,"rect":[r[0]+16.,r[1]+16.,r[2]-32.,40.],"size":17.,"color":[245,235,220]}));
 labels.push(json!({"text":"Your original file will not be changed.","rect":[r[0]+16.,r[1]+60.,r[2]-32.,24.],"size":14.,"color":[220,210,195]}));
 if self.pending.is_some()||self.error.is_some(){for (i,b) in Self::buttons(v).iter().enumerate(){faces.push(json!({"rect":b,"color":[75,58,90],"alpha":1.,"radius":4.}));labels.push(json!({"text":if self.error.is_some(){["", "", "Close"][i]}else{["Convert to playback rate and import copy","Use file rate for project and import unconverted copy","Cancel"][i]},"rect":b,"size":14.,"color":[255,245,230]}));}}
 json!({"clip":[0.,0.,v.width,v.height],"browser_faces":faces,"labels":labels})
 }
}
fn copy(command:&Value,root:&std::path::Path,rate:Option<u32>)->Result<String,String>{
 use std::{fs,process::{Command,Stdio},time::{Instant,Duration}};
 let source=std::path::Path::new(command["path"].as_str().ok_or("Audio path missing")?);
 let directory=super::audio_library::user_root(root).join("USER_SAMPLES");fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
 static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
 let stage=directory.join(format!(".rate-import-{}-{}",crate::platform_runtime::process_id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));fs::create_dir(&stage).map_err(|e|e.to_string())?;
 let temp=stage.join("copy.wav");let result=(||{
 if let Some(rate)=rate{let mut child=Command::new("/usr/bin/afconvert").args(["-f","WAVE","-d",&format!("LEF32@{rate}"),"-r","127"]).arg(source).arg(&temp).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;let start=Instant::now();loop{if let Some(status)=child.try_wait().map_err(|e|e.to_string())?{if !status.success(){return Err("Audio conversion failed; original unchanged".into());}break;}if start.elapsed()>Duration::from_secs(120){let _=child.kill();let _=child.wait();return Err("Audio conversion timed out".into());}std::thread::sleep(Duration::from_millis(20));}}
 else{fs::copy(source,&temp).map_err(|e|e.to_string())?;}
 let decoded=super::drum_sample::read_timeline(&temp)?;if rate.is_some_and(|r|r!=decoded.sample_rate){return Err("Converted file rate mismatch".into());}
 let stem=source.file_stem().unwrap_or_default().to_string_lossy();for n in 1..10000{let suffix=rate.map_or("original".into(),|r|format!("{r}Hz"));let path=directory.join(format!("{stem} ({suffix} copy {n}).wav"));match fs::hard_link(&temp,&path){Ok(())=>return Ok(path.to_string_lossy().into()),Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e.to_string())}}
 Err("Too many imported copies".into())})();let _=fs::remove_dir_all(stage);result
}
pub(crate) fn file_rate(path:&str)->Result<u32,String>{use std::io::{Read,Seek,SeekFrom};let mut f=std::fs::File::open(path).map_err(|e|e.to_string())?;let mut h=[0;12];f.read_exact(&mut h).map_err(|e|e.to_string())?;if &h[..4]!=b"RIFF"||&h[8..]!=b"WAVE"{return Err("Invalid WAV".into());}for _ in 0..1024{let mut c=[0;8];f.read_exact(&mut c).map_err(|e|e.to_string())?;let size=u32::from_le_bytes(c[4..].try_into().unwrap());if &c[..4]==b"fmt "&&size>=16{let mut fmt=[0;16];f.read_exact(&mut fmt).map_err(|e|e.to_string())?;let rate=u32::from_le_bytes(fmt[4..8].try_into().unwrap());return if (8000..=192000).contains(&rate){Ok(rate)}else{Err("Unsupported sample rate".into())};}f.seek(SeekFrom::Current(size as i64+(size%2)as i64)).map_err(|e|e.to_string())?;}Err("WAV format missing".into())}

#[cfg(test)]mod tests{
 use super::*;
 fn fixture()->std::path::PathBuf{let p=std::env::temp_dir().join(format!("rate-choice-{}.wav",crate::platform_runtime::process_id()));let mut b=Vec::new();b.extend(b"RIFF");b.extend(2036u32.to_le_bytes());b.extend(b"WAVEfmt ");b.extend(16u32.to_le_bytes());b.extend(1u16.to_le_bytes());b.extend(1u16.to_le_bytes());b.extend(44100u32.to_le_bytes());b.extend(88200u32.to_le_bytes());b.extend(2u16.to_le_bytes());b.extend(16u16.to_le_bytes());b.extend(b"data");b.extend(2000u32.to_le_bytes());for i in 0..1000{b.extend((((i as f64*0.1).sin()*12000.) as i16).to_le_bytes());}std::fs::write(&p,b).unwrap();p}
 #[test]fn rate_header_and_copy_preserve_original(){let p=fixture();let original=std::fs::read(&p).unwrap();assert_eq!(file_rate(p.to_str().unwrap()).unwrap(),44100);let root=std::env::temp_dir().join(format!("rate-copy-{}",crate::platform_runtime::process_id()));let c=copy(&json!({"path":p}),&root,None).unwrap();assert_eq!(std::fs::read(&c).unwrap(),original);let converted=copy(&json!({"path":p}),&root,Some(48000)).unwrap();assert_eq!(file_rate(&converted).unwrap(),48000);assert_eq!(std::fs::read(&p).unwrap(),original);std::fs::remove_file(c).unwrap();std::fs::remove_file(converted).unwrap();std::fs::remove_file(p).unwrap();}
 #[test]fn modal_requires_matching_press_release_and_cancel_preserves_request(){let v=Viewport{width:1000.,height:800.,canvas_scale:1.};let mut d=Dialog::default();d.open(json!({"path":"missing"}),44100,48000);let r=Dialog::buttons(v)[2];let p=[r[0]+1.,r[1]+1.];assert!(d.input(&json!({"left":false,"pointer":p}),v,std::path::Path::new(".")));assert!(d.active());d.input(&json!({"left":true,"pointer":p}),v,std::path::Path::new("."));d.input(&json!({"left":false,"pointer":p}),v,std::path::Path::new("."));assert!(!d.active());assert!(d.poll().is_none());}
}
