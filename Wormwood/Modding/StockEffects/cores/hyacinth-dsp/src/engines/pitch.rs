//! Pitch measurement used only when connecting MIDI to a physical model's clock.
//! The free-running model and its equations are not retuned or resynthesized.
use rustfft::{num_complex::Complex,FftPlanner};
pub(super) fn fundamental(samples:&[f64],sr:f64)->Option<f64>{
    let n=samples.len();if n<64{return None;}let size=(n*4).next_power_of_two();let mean=samples.iter().sum::<f64>()/n as f64;
    let mut x=vec![Complex::new(0.,0.);size];for (i,&v) in samples.iter().enumerate(){x[i].re=(v-mean)*(0.5-0.5*(std::f64::consts::TAU*i as f64/(n-1) as f64).cos());}
    FftPlanner::<f64>::new().plan_fft_forward(size).process(&mut x);
    let lo=(3.*size as f64/sr).ceil() as usize;let hi=((sr*0.45).min(3000.)*size as f64/sr) as usize;
    let peak=(lo.max(1)..hi.min(size/2-1)).max_by(|a,b|x[*a].norm_sqr().total_cmp(&x[*b].norm_sqr()))?;
    if x[peak].norm_sqr()<1e-18{return None;}
    let [a,b,c]=[peak-1,peak,peak+1].map(|i|x[i].norm_sqr().max(1e-300).ln());let offset=(0.5*(a-c)/(a-2.*b+c)).clamp(-0.5,0.5);
    Some((peak as f64+offset)*sr/size as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::{Action,Engine,Patch,Rack};
    fn render(engine:Engine,note:u8,voices:usize,sr:f64,manual_speed:Option<f64>)->Vec<f64>{
        let mut rack=Rack::new(sr);rack.set_midi_mode(true);rack.set_voice_limit(voices);let mut p=Patch::new(engine);
        if let Some(speed)=manual_speed{p.values[if engine==Engine::Tube{8}else if engine==Engine::Excitable{6}else{5}]=speed;}
        rack.configure(engine,p,true);rack.action(Action::Note(note,true,0.8));
        assert_eq!(rack.patches[engine as usize],p,"MIDI must not replace the physical/manual parameter bank");
        let mut block=[[0.;2];128];for _ in 0..(sr*0.25/128.) as usize{rack.render(&mut block);}
        let mut samples=Vec::new();for _ in 0..(sr*1.0/128.) as usize{rack.render(&mut block);samples.extend(block.iter().map(|x|x[0] as f64));}samples
    }
    #[test]
    fn rendered_notes_track_pitch_in_native_and_polyphonic_paths(){
        for e in [Engine::Tube,Engine::Airtrace,Engine::Learning,Engine::Excitable,Engine::Soliton]{
            for voices in [0,4]{for note in [36,48,60,69,72,84]{let samples=render(e,note,voices,48000.,None);let actual=fundamental(&samples,48000.).unwrap();let target=440.*2f64.powf((note as f64-69.)/12.);let cents=1200.*(actual/target).log2();assert!(cents.abs()<5.,"{} note {note}, voices {voices}: {actual} Hz, expected {target}, {cents} cents",e.name());}}
        }
    }
    #[test]
    fn output_sample_rate_does_not_change_note_tuning(){
        for e in [Engine::Tube,Engine::Airtrace,Engine::Learning]{let samples=render(e,72,4,44100.,None);let actual=fundamental(&samples,44100.).unwrap();let target=440.*2f64.powf(3./12.);assert!((1200.*(actual/target).log2()).abs()<5.,"{} {actual}",e.name());}
    }
    #[test]
    fn manual_slow_motion_does_not_detune_midi(){
        for e in [Engine::Tube,Engine::Excitable,Engine::Soliton]{let a=render(e,60,4,48000.,Some(1.));let b=render(e,60,4,48000.,Some(1./128.));assert_eq!(a,b,"{} playback knob leaked into MIDI tuning",e.name());}
    }
}
