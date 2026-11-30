//! Independent model instances for explicit MIDI polyphony. All work is on the
//! existing render worker; no voice allocation occurs in the host callback.
use super::{Action, Engine, Rack, ENGINE_COUNT};
struct Voice { rack: Rack, note: u8, age: u64, held: bool }
pub(super) struct Bank {
    voices: Vec<Voice>,
    idle: Vec<Rack>,
    limit: usize,
    age: u64,
    pedal: [bool; ENGINE_COUNT],
    pub rhythm: [u8; 16],
    gain: f64,
}
impl Bank {
    pub fn new(limit: usize) -> Self { Self { voices: Vec::with_capacity(16), idle: Vec::with_capacity(16), limit: limit.clamp(1,16), age:0, pedal:[false;ENGINE_COUNT], rhythm:[0;16], gain:1. } }
    pub fn limit(&self)->usize {self.limit}
    pub fn set_limit(&mut self, limit: usize) {
        self.limit=limit.clamp(1,16);
        while self.voices.len()>self.limit {
            let index=self.voices.iter().enumerate().min_by_key(|(_,v)|(v.held,v.age)).unwrap().0;
            self.idle.push(self.voices.remove(index).rack);
        }
    }
    pub fn clear(&mut self) { self.idle.extend(self.voices.drain(..).map(|v|v.rack));self.pedal.fill(false);self.gain=1.; }
    pub fn action(&mut self, owner: &Rack, action: Action) {
        let engine=owner.engine;
        match action {
            Action::Note(note,true,velocity) if note<128 && velocity>0. => {
                self.age=self.age.wrapping_add(1);
                let mut rack=if self.voices.len()<self.limit {
                    if let Some(index)=self.idle.iter().position(|r|r.engine==engine) {self.idle.swap_remove(index)}
                    else {self.idle.pop().unwrap_or_else(||Rack::new(owner.sr))}
                } else {
                    let index=self.voices.iter().enumerate().min_by_key(|(_,v)|(v.held,v.age)).unwrap().0;
                    self.voices.remove(index).rack
                };
                // Reset the recycled model without changing its DSP algorithm.
                rack.engine=engine;
                rack.action(Action::TransportReset);
                rack.set_midi_mode(true);
                rack.set_omni_realtime(owner.omni_realtime);
                rack.configure(engine,owner.manual_patches[engine as usize],true);
                rack.material.configure(owner.material.p);
                rack.set_rhythm(self.rhythm);
                rack.action(Action::Reset);
                rack.action(Action::MidiPedal(self.pedal[engine as usize]));
                rack.action(Action::Note(note,true,velocity));
                self.voices.push(Voice {rack,note,age:self.age,held:true});
            }
            Action::Note(note,_,_) => for voice in &mut self.voices {
                if voice.rack.engine==engine && voice.note==note {voice.held=false;voice.rack.action(Action::Note(note,false,0.));}
            },
            Action::MidiPedal(on)|Action::Hold(on) => {
                self.pedal[engine as usize]=on;
                for voice in &mut self.voices {if voice.rack.engine==engine {voice.rack.action(Action::MidiPedal(on));}}
            }
            Action::TransportReset|Action::Reset => {self.voices.retain(|v|v.rack.engine!=engine);self.pedal[engine as usize]=false;}
            _ => for voice in &mut self.voices {if voice.rack.engine==engine {voice.rack.action(action);}},
        }
    }
    pub fn latest(&mut self, engine: Engine) -> Option<&mut Rack> {
        self.voices.iter_mut().filter(|v|v.rack.engine==engine).max_by_key(|v|v.age).map(|v|&mut v.rack)
    }
    pub fn excite(&mut self, engine: Engine,input:usize,x:[f64;2]) {
        for v in &mut self.voices {if v.rack.engine==engine {v.rack.graph_excite(input,x);}}
    }
    pub fn tap(&self, engine: Engine,signal:crate::graph::Signal)->f64 {
        let mut sum=0.;let mut count=0.;
        for v in &self.voices {if v.rack.engine==engine {sum+=v.rack.graph_tap(signal);count+=1.;}}
        if count>0. {sum/count}else{0.}
    }
    pub fn render(&mut self, owner:&mut Rack, out:&mut [[f32;2]]) {
        out.fill([0.;2]);
        let count=self.voices.iter().filter(|v|v.rack.engine==owner.engine).count().max(1);
        let target=1./(count as f64).sqrt();
        for chunk in out.chunks_mut(128) {
            let mut temp=[[0f32;2];128];
            for v in &mut self.voices {
                if v.rack.engine!=owner.engine {continue;}
                v.rack.configure(owner.engine,owner.manual_patches[owner.engine as usize],owner.running);
                v.rack.material.configure(owner.material.p);
                v.rack.render(&mut temp[..chunk.len()]);
                owner.fault |= v.rack.fault;
                for (dst,src) in chunk.iter_mut().zip(&temp) {dst[0]+=src[0];dst[1]+=src[1];}
            }
            for dst in chunk {
                self.gain+=(target-self.gain).clamp(-1./(0.02*owner.sr),1./(0.02*owner.sr));
                dst[0]*=self.gain as f32;dst[1]*=self.gain as f32;
                owner.scope[owner.scope_pos]=(dst[0]+dst[1])*0.5;
                owner.scope_pos=(owner.scope_pos+1)%256;
            }
        }
        let mut index=0;
        while index<self.voices.len() {
            if !self.voices[index].held && self.voices[index].rack.midi.silent(self.voices[index].rack.engine) {
                self.idle.push(self.voices.remove(index).rack);
            } else {index+=1;}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::Patch;
    fn setup(engine:Engine,limit:usize)->Rack {
        let mut r=Rack::new(48000.);r.set_midi_mode(true);r.set_voice_limit(limit);
        r.configure(engine,Patch::new(engine),true);r.set_rhythm([0;16]);r
    }
    #[test]
    fn every_engine_plays_independent_chords_and_releases() {
        for index in 0..ENGINE_COUNT {
            let engine=Engine::from_index(index);if matches!(engine,Engine::Percolation|Engine::Ubiquitin) {continue;}let mut r=setup(engine,3);
            for note in [48,55,60,64] {r.action(Action::Note(note,true,0.8));}
            let voices=&r.poly.as_ref().unwrap().voices;
            assert_eq!(voices.len(),3);assert!(!voices.iter().any(|v|v.note==48));
            let mut out=[[0.;2];512];let mut energy=0.;
            for _ in 0..120 {r.render(&mut out);for x in out {assert!(x.iter().all(|v|v.is_finite()));energy+=(x[0] as f64).powi(2)+(x[1] as f64).powi(2);}}
            assert!(energy>1e-12,"silent chord in {}",engine.name());
            r.set_voice_limit(2);assert_eq!(r.poly.as_ref().unwrap().voices.len(),2);
            for note in [48,55,60,64] {r.action(Action::Note(note,false,0.));}
            for _ in 0..6 {r.render(&mut out);}
            assert!(out.iter().flatten().all(|x|*x==0.),"stuck chord in {}",engine.name());
            assert!(r.poly.as_ref().unwrap().voices.is_empty());
        }
    }
    #[test]
    fn single_voice_retains_the_engine_sound() {
        for index in 0..ENGINE_COUNT {
            let engine=Engine::from_index(index);let mut original=setup(engine,0);let mut poly=setup(engine,1);
            original.action(Action::Reset);original.action(Action::Note(60,true,0.8));poly.action(Action::Note(60,true,0.8));
            let mut a=[[0.;2];128];let mut b=a;
            for _ in 0..30 {original.render(&mut a);poly.render(&mut b);
                for (x,y) in a.iter().flatten().zip(b.iter().flatten()) {assert!((x-y).abs()<1e-6,"single voice changed {}: {} {}",engine.name(),x,y);}
            }
        }
    }
    #[test]
    fn sustain_and_panic_cover_all_polyphonic_notes() {
        let mut r=setup(Engine::Memory,4);r.action(Action::MidiPedal(true));
        for note in [48,55,60] {r.action(Action::Note(note,true,1.));r.action(Action::Note(note,false,0.));}
        let mut out=[[0.;2];512];for _ in 0..6 {r.render(&mut out);}
        assert_eq!(r.poly.as_ref().unwrap().voices.len(),3);
        r.action(Action::MidiPedal(false));for _ in 0..6 {r.render(&mut out);}
        assert!(r.poly.as_ref().unwrap().voices.is_empty());
        r.action(Action::Note(60,true,1.));r.action(Action::TransportReset);r.render(&mut out);
        assert!(out.iter().flatten().all(|x|*x==0.));
    }
}
