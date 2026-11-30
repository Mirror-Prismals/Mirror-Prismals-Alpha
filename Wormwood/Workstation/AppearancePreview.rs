//! Actual soundtrack PCM, production palette analyzers and baked clip artwork.
//! One bounded worker prepares immutable preview data; no audio graph edits.
use serde_json::{json,Value};
#[derive(Default)]
pub(crate) struct Preview {started:bool, pending:Option<std::sync::mpsc::Receiver<Result<[Value;3],String>>>, rows:Option<[Value;3]>, pub error:Option<String>}
impl Preview {
    pub fn pump(&mut self)->bool{
        if !self.started{
            self.started=true;let(tx,rx)=std::sync::mpsc::channel();
            let path=super::cardinal_theme::root().join("Procedures/soundtrack/onboarding/Mornings-chill.wav");
            match std::thread::Builder::new().name("appearance-waveforms".into()).spawn(move||{let _=tx.send(analyze(&path));}){
                Ok(_)=>self.pending=Some(rx),Err(e)=>self.error=Some(e.to_string()),
            }
        }
        let Some(rx)=&self.pending else{return false;};
        match rx.try_recv(){
            Ok(result)=>{self.pending=None;match result{Ok(rows)=>self.rows=Some(rows),Err(e)=>self.error=Some(e)}true},
            Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.pending=None;self.error=Some("Waveform preview worker stopped".into());true},
            _=>false,
        }
    }
    pub fn card(&self,rect:[f64;4],finish:&str,palette:&str,color:u32)->Value{
        let index=match palette{"pcm24-rgb"=>0,"rainbow"=>1,_=>2};
        json!({"rect":rect,"preview":"tape","clip_finish":finish,"ink_waveform":palette=="liquid-ink","liquid_ink_color":color,"waveform_rows":self.rows.as_ref().map(|r|&r[index])})
    }
    pub fn ready(&self)->bool{self.rows.is_some()}
}
fn analyze(path:&std::path::Path)->Result<[Value;3],String>{
    let source=super::drum_sample::read_timeline(path)?;
    let frames=(source.samples.len()/source.channels).min(source.sample_rate as usize*8);
    if frames==0{return Err("The preview recording is empty".into());}
    let source=super::playback::Source{sample_rate:source.sample_rate,channels:source.channels,samples:source.samples[..frames*source.channels].to_vec().into()};
    let pcm=super::amplitude_rgb::analyze(&source,0,frames,256);
    let rainbow=super::fft_waveform::analyze(&source,0,frames,256);
    let cardinal=super::fft_waveform::analyze_cardinal(&source,0,frames,256).0;
    Ok(std::array::from_fn(|index|{
        let wave=[&pcm,&rainbow,&cardinal][index];
        json!(wave.as_array().unwrap().iter().map(|row|{
            let mut v=[0.;10];for c in 0..4{v[c]=row[c].as_f64().unwrap_or(0.);}
            for channel in 0..2{
                let rgb=if index==0{let code=row[4+channel].as_f64().unwrap_or(0.)as u32;[(code>>16&255)as f64/255.,(code>>8&255)as f64/255.,(code&255)as f64/255.]}
                    else if index==1{super::fft_waveform::rainbow_color(row[8].as_f64().unwrap_or(0.)as f32).map(|v|v as f64)}
                    else{std::array::from_fn(|c|row[4+c].as_f64().unwrap_or(0.))};
                for c in 0..3{v[4+channel*3+c]=rgb[c];}
            }v
        }).collect::<Vec<_>>())
    }))
}
