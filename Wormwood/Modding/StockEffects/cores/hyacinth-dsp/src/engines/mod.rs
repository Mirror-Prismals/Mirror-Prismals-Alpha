//! Ports of the supplied Pythonista instruments. Model clocks and equations are
//! deliberately independent of the host rate; only their original reconstruction
//! stages convert to host audio. See PARITY.md for platform boundaries.
mod air;
mod midi_gate;
mod pitch;
mod polyphony;
mod chain;
mod contact;
mod egress;
mod ember;
mod field;
mod garden;
mod kick;
mod learning;
mod loom;
mod percolation;
mod ubiquitin;
mod omni;
mod piano;
mod prism;
mod snow;
pub mod specs;
mod stereo_state;
mod table_bank;
use crate::Renderer;
pub use specs::{Engine, Spec, SPECS};
pub const ENGINE_COUNT: usize = SPECS.len();
pub const PARAMS: usize = 24;
pub fn ubiquitin_preview(patch:Patch)->View{let mut e=ubiquitin::Instrument::new(48000.);e.configure(patch);e.view()}
/// The same initial fixed forest used by the original idle preview.
pub fn percolation_preview(patch: Patch)->View {let mut engine=percolation::Instrument::new(48000.);engine.configure(patch);engine.view()}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub values: [f64; PARAMS],
    pub seed: [u32; 4],
}
impl Patch {
    pub fn new(engine: Engine) -> Self {
        let mut values = [0.; PARAMS];
        for (i, s) in SPECS[engine as usize].iter().enumerate() {
            values[i] = s.default;
        }
        Self {
            values,
            seed: if engine==Engine::Percolation {[9,0,0,0]} else {[0xc1a17e26, 0x839105ac, 0x195327ae, 0x89abcdef]},
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Reset,
    TransportReset,
    Cold,
    Trigger(f64),
    Quiet,
    Reverse,
    Clear,
    Measure(usize),
    NewSeed,
    Note(u8, bool, f64),
    Hold(bool),
    MidiPedal(bool),
    Pattern(usize),
}
#[derive(Clone)]
pub struct View {
    pub a: Vec<f64>,
    pub b: Vec<f64>,
    pub lines: Vec<[f64; 4]>,
    pub info: String,
    pub scope: Vec<f32>,
    pub fault: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            a: vec![],
            b: vec![],
            lines: vec![],
            info: String::new(),
            scope: vec![],
            fault: false,
        }
    }
}
pub struct Rack {
    midi: midi_gate::MidiGate,
    poly: Option<Box<polyphony::Bank>>,
    manual_patches: [Patch;ENGINE_COUNT],
    pub engine: Engine,
    pub patches: [Patch; ENGINE_COUNT],
    pub running: bool,
    pub sr: f64,
    pub material: Renderer,
    fields: [Option<Box<field::Field>>; 3],
    kick: Option<Box<kick::Kick>>,
    chain: Option<Box<chain::Chain>>,
    air: Option<Box<air::Air>>,
    egress: Option<Box<egress::Egress>>,
    snow: Option<Box<snow::Snow>>,
    omni_realtime: bool,
    omni: Option<Box<omni::Instrument>>,
    piano: Option<Box<piano::Instrument>>,
    ember: Option<Box<ember::Instrument>>,
    learning: Option<Box<learning::Instrument>>,
    contact: Option<Box<contact::Instrument>>,
    garden: Option<Box<garden::Instrument>>,
    prism: Option<Box<prism::Instrument>>,
    loom: Option<Box<loom::Instrument>>,
    percolation: Option<Box<percolation::Instrument>>,
    ubiquitin: Option<Box<ubiquitin::Instrument>>,
    pub fault: bool,
    scope: Vec<f32>,
    scope_pos: usize,
}
impl Rack {
    pub fn new(sr: f64) -> Self {
        Self {
            midi: Default::default(),
            poly: None,
            manual_patches: std::array::from_fn(|i|Patch::new(Engine::from_index(i))),
            engine: Engine::Memory,
            patches: std::array::from_fn(|i| Patch::new(Engine::from_index(i))),
            running: false,
            sr,
            material: Renderer::new(sr),
            fields: std::array::from_fn(|_| None),
            kick: None,
            chain: None,
            air: None,
            egress: None,
            snow: None,
            fault: false,
            omni_realtime: false,
            omni: None,
            piano: None,
            ember: None,
            learning: None,
            contact: None,
            garden: None,
            prism: None,
            loom: None,
            percolation: None,
            ubiquitin: None,
            scope: vec![0.; 256],
            scope_pos: 0,
        }
    }
    pub fn set_omni_realtime(&mut self, realtime: bool) {
        if self.omni_realtime != realtime {
            self.omni_realtime = realtime;
            if let Some(instrument) = self.omni.as_mut() {
                instrument.set_realtime(realtime);
            }
        }
    }
    fn field(&mut self, e: Engine) -> &mut field::Field {
        let index = e as usize - Engine::Tube as usize;
        self.fields[index].get_or_insert_with(|| Box::new(field::Field::new(index, self.sr)))
    }
    fn kick(&mut self) -> &mut kick::Kick {
        self.kick
            .get_or_insert_with(|| Box::new(kick::Kick::new(self.sr)))
    }
    fn chain(&mut self) -> &mut chain::Chain {
        self.chain
            .get_or_insert_with(|| Box::new(chain::Chain::new(self.sr)))
    }
    fn air(&mut self) -> &mut air::Air {
        self.air
            .get_or_insert_with(|| Box::new(air::Air::new(self.sr)))
    }
    fn egress(&mut self) -> &mut egress::Egress {
        self.egress
            .get_or_insert_with(|| Box::new(egress::Egress::new(self.sr)))
    }
    fn snow(&mut self) -> &mut snow::Snow {
        self.snow
            .get_or_insert_with(|| Box::new(snow::Snow::new(self.sr)))
    }
    fn omni(&mut self) -> &mut omni::Instrument {
        self.omni.get_or_insert_with(|| {
            let mut instrument = omni::Instrument::new(self.sr);
            instrument.set_realtime(self.omni_realtime);
            Box::new(instrument)
        })
    }
    fn percolation(&mut self)->&mut percolation::Instrument {
        self.percolation.get_or_insert_with(||Box::new(percolation::Instrument::new(self.sr)))
    }
    fn ubiquitin(&mut self)->&mut ubiquitin::Instrument{self.ubiquitin.get_or_insert_with(||Box::new(ubiquitin::Instrument::new(self.sr)))}
    fn release_midi_notes(&mut self){
        let selected=self.engine;let counts=self.midi.counts();
        for (i,notes) in counts.iter().enumerate(){if notes.iter().any(|n|*n>0){self.engine=Engine::from_index(i);for (n,count) in notes.iter().enumerate(){for _ in 0..*count{self.action(Action::Note(n as u8,false,0.));}}}}
        self.engine=selected;self.midi.clear();
    }
    pub fn set_midi_mode(&mut self,on:bool) {if self.midi.enabled!=on{if let Some(b)=&mut self.poly{b.clear();}self.release_midi_notes();self.midi.set_enabled(on);}}

    pub fn voice_limit(&self)->usize {self.poly.as_ref().map_or(0,|b|b.limit())}
    pub fn polyphonic(&self)->bool {self.poly.is_some() && self.midi.enabled && !matches!(self.engine,Engine::Percolation|Engine::Ubiquitin)}
    pub fn set_voice_limit(&mut self, limit: usize) {
        if limit==0 { self.poly=None; }
        else if let Some(bank)=self.poly.as_mut() { bank.set_limit(limit); }
        else { self.release_midi_notes(); self.poly=Some(Box::new(polyphony::Bank::new(limit))); }
    }
    pub fn memory_snapshot(&mut self)->crate::Snapshot {
        if self.midi.enabled { if let Some(rack)=self.poly.as_mut().and_then(|b|b.latest(self.engine)) {return rack.material.snapshot();} }
        self.material.snapshot()
    }
    pub fn configure(&mut self, e: Engine, p: Patch, running: bool) {
        self.manual_patches[e as usize]=p;
        let midi_hz=self.midi.pitch_hz(e);
        match e {
            Engine::Airtrace=>self.air().set_midi_pitch(midi_hz),
            Engine::Learning=>self.learning.get_or_insert_with(||Box::new(learning::Instrument::new(self.sr))).set_midi_pitch(midi_hz),
            Engine::Tube|Engine::Excitable|Engine::Soliton=>self.field(e).set_midi_pitch(midi_hz,p),
            _=>{}
        }
        let p=self.midi.patch(e,p);
        let changed = self.patches[e as usize] != p;
        self.patches[e as usize] = p;
        if running
            && !self.running
            && matches!(e, Engine::Tube | Engine::Excitable | Engine::Soliton)
        {
            self.field(e).resume();
        }
        self.engine = e;
        self.running = running;
        if e==Engine::Percolation {let limit=self.voice_limit();self.percolation().set_limit(limit);}
        if e==Engine::Ubiquitin {let limit=self.voice_limit();self.ubiquitin().set_limit(limit);}
        if changed || e as usize >= Engine::Omni as usize {
            match e {
                Engine::Ubiquitin => self.ubiquitin().configure(p),
                Engine::Percolation => self.percolation().configure(p),
                Engine::Omni => self.omni().configure(p),
                Engine::Piano => self
                    .piano
                    .get_or_insert_with(|| Box::new(piano::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Ember => self
                    .ember
                    .get_or_insert_with(|| Box::new(ember::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Learning => self
                    .learning
                    .get_or_insert_with(|| Box::new(learning::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Contact => self
                    .contact
                    .get_or_insert_with(|| Box::new(contact::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Garden => self
                    .garden
                    .get_or_insert_with(|| Box::new(garden::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Prism => self
                    .prism
                    .get_or_insert_with(|| Box::new(prism::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Loom => self
                    .loom
                    .get_or_insert_with(|| Box::new(loom::Instrument::new(self.sr)))
                    .configure(p),
                Engine::Kick => self.kick().configure(p),
                Engine::Chain => self.chain().configure(p),
                Engine::Snow => self.snow().configure(p),
                Engine::Airtrace => self.air().configure(p),
                _ => {}
            }
        }
    }
    pub fn set_rhythm(&mut self, pattern: [u8; 16]) {
        if let Some(bank)=self.poly.as_mut(){bank.rhythm=pattern;}
        self.kick().set_rhythm(pattern);
    }
    pub fn action(&mut self, a: Action) {
        if self.midi.enabled && self.poly.is_some() && !matches!(self.engine,Engine::Percolation|Engine::Ubiquitin) {
            self.fault=false;let mut bank=self.poly.take().unwrap();bank.action(self,a);self.poly=Some(bank);return;
        }
        let p = self.patches[self.engine as usize];
        self.fault = false;
        if matches!(a, Action::TransportReset) {
            self.release_midi_notes();
            self.material.clear_filters();
            if let Some(engine)=self.percolation.as_mut(){engine.action(Action::TransportReset);}
            if let Some(engine)=self.ubiquitin.as_mut(){engine.action(Action::TransportReset);}
            return;
        }
        if let Action::MidiPedal(on)=a {
            self.midi.pedal(self.engine,on);
            if self.engine==Engine::Piano{self.action(Action::Hold(on));}
            return;
        }
        let mut a=a;
        if self.midi.enabled {
            match a {
                Action::Note(n,on,v) if n<128 => {
                    self.midi.note(self.engine,n,on,v);
                    let manual=self.manual_patches[self.engine as usize];
                    self.configure(self.engine,manual,self.running);
                    if matches!(self.engine,Engine::Memory|Engine::Airtrace|Engine::Egress|Engine::Tube|Engine::Excitable|Engine::Soliton) {
                        if !on{return;}
                        a=Action::Trigger(if matches!(self.engine,Engine::Excitable|Engine::Soliton){-1.}else{1.});
                    }
                }
                Action::Hold(on)=>self.midi.pedal(self.engine,on),
                Action::Reset=>self.midi.clear(),
                _=>{}
            }
        }
        match self.engine {
            Engine::Memory => match a {
                Action::Reset => self.material.reset(),
                Action::Quiet => self.material.quiet(),
                Action::Trigger(v) => self.material.strike((v as usize).min(5)),
                _ => {}
            },
            Engine::Tube | Engine::Excitable | Engine::Soliton => {
                self.field(self.engine).action(a, p)
            }
            Engine::Ubiquitin => self.ubiquitin().action(a),
            Engine::Percolation => self.percolation().action(a),
            Engine::Omni => self.omni().action(a, p),
            Engine::Piano => self
                .piano
                .get_or_insert_with(|| Box::new(piano::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Ember => self
                .ember
                .get_or_insert_with(|| Box::new(ember::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Learning => self
                .learning
                .get_or_insert_with(|| Box::new(learning::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Contact => self
                .contact
                .get_or_insert_with(|| Box::new(contact::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Garden => self
                .garden
                .get_or_insert_with(|| Box::new(garden::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Prism => self
                .prism
                .get_or_insert_with(|| Box::new(prism::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Loom => self
                .loom
                .get_or_insert_with(|| Box::new(loom::Instrument::new(self.sr)))
                .action(a, p),
            Engine::Kick => self.kick().action(a, p),
            Engine::Chain => self.chain().action(a, p),
            Engine::Airtrace => self.air().action(a),
            Engine::Egress => self.egress().action(a),
            Engine::Snow => self.snow().action(a, p),
        }
    }
    pub(crate) fn played_graph_pitch(&self) -> Option<(usize, f64)> {
        if self.polyphonic(){return None;}
        let (index, (live, nominal)) = match self.engine {
            Engine::Garden => self.garden.as_ref().map(|v| (0, v.graph_pitch())),
            Engine::Prism => self.prism.as_ref().map(|v| (0, v.graph_pitch())),
            Engine::Learning => self.learning.as_ref().map(|v| (0, v.graph_pitch())),
            Engine::Loom => self.loom.as_ref().map(|v| (0, v.graph_pitch())),
            Engine::Ember => self.ember.as_ref().map(|v| (15, v.graph_pitch())),
            _ => None,
        }?;
        (live != nominal).then_some((index, live))
    }
    pub(crate) fn detach_graph_pitch(&mut self, index: usize, played: f64, nominal: f64) {
        match self.engine {
            Engine::Garden => {
                if let Some(v) = &mut self.garden {
                    v.detach_pitch(played, nominal)
                }
            }
            Engine::Prism => {
                if let Some(v) = &mut self.prism {
                    v.detach_pitch(played, nominal)
                }
            }
            Engine::Learning => {
                if let Some(v) = &mut self.learning {
                    v.detach_pitch(played, nominal)
                }
            }
            Engine::Loom => {
                if let Some(v) = &mut self.loom {
                    v.detach_pitch(played, nominal)
                }
            }
            Engine::Ember => {
                if let Some(v) = &mut self.ember {
                    v.detach_pitch(played, nominal)
                }
            }
            _ => return,
        }
        self.patches[self.engine as usize].values[index] = nominal;
    }
    pub(crate) fn graph_excite(&mut self, input: usize, x: [f64; 2]) {
        if self.midi.enabled {if let Some(bank)=self.poly.as_mut(){bank.excite(self.engine,input,x);return;}}
        // The source sample is a continuous external force. Integrate in
        // seconds so the coupling strength is independent of the device rate.
        match self.engine {
            Engine::Memory => {
                self.material.material.v[input] += (x[0] + x[1]) * 0.5 * 180. / self.sr;
            }
            Engine::Garden => {
                if let Some(garden) = &mut self.garden {
                    garden.excite(input, x);
                }
            }
            _ => {}
        }
    }
    pub(crate) fn graph_tap(&self, signal: crate::graph::Signal) -> f64 {
        if self.midi.enabled {if let Some(bank)=self.poly.as_ref(){return bank.tap(self.engine,signal);}}
        use crate::graph::Signal;
        match signal {
            Signal::Displacement => self.material.material.x[0],
            Signal::Strain => self.material.material.x[0] - self.material.material.rest[0],
            Signal::Heat => self.ember.as_ref().map_or(0., |engine| engine.mean_heat()),
            Signal::State => self
                .garden
                .as_ref()
                .map_or(0., |engine| engine.first_state()),
            Signal::Attention => self
                .prism
                .as_ref()
                .map_or(0., |engine| engine.phase_focus()),
            _ => 0.,
        }
    }
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        if matches!(self.engine,Engine::Percolation|Engine::Ubiquitin) {
            if self.running {if self.engine==Engine::Percolation{self.percolation().render(out);}else{self.ubiquitin().render(out);}}else{out.fill([0.;2]);}
            for x in out {self.scope[self.scope_pos]=x[0];self.scope_pos=(self.scope_pos+1)%256;}
            return;
        }
        if self.midi.enabled && self.poly.is_some() && !matches!(self.engine,Engine::Percolation|Engine::Ubiquitin) {
            let mut bank=self.poly.take().unwrap();bank.render(self,out);self.poly=Some(bank);return;
        }
        let p = self.patches[self.engine as usize];
        if let Some(rate)=self.midi.material_rate(){self.material.p.rate=rate;self.material.p.running=true;}
        for dst in out {
            let gate=if self.engine==Engine::Percolation {1.} else {self.midi.gain(self.engine,self.sr)};
            if gate==0. {*dst=[0.;2];continue;}
            let x = if !self.running {
                [0.; 2]
            } else {
                match self.engine {
                    Engine::Memory => self.material.step(),
                    Engine::Tube | Engine::Excitable | Engine::Soliton => {
                        self.field(self.engine).sample(p)
                    }
                    Engine::Ubiquitin => [0.;2],
                    Engine::Percolation => self.percolation().sample(),
                    Engine::Omni => self.omni().sample(p),
                    Engine::Piano => self
                        .piano
                        .get_or_insert_with(|| Box::new(piano::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Ember => self
                        .ember
                        .get_or_insert_with(|| Box::new(ember::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Learning => self
                        .learning
                        .get_or_insert_with(|| Box::new(learning::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Contact => self
                        .contact
                        .get_or_insert_with(|| Box::new(contact::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Garden => self
                        .garden
                        .get_or_insert_with(|| Box::new(garden::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Prism => self
                        .prism
                        .get_or_insert_with(|| Box::new(prism::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Loom => self
                        .loom
                        .get_or_insert_with(|| Box::new(loom::Instrument::new(self.sr)))
                        .sample(p),
                    Engine::Kick => self.kick().sample(p),
                    Engine::Chain => self.chain().sample(p),
                    Engine::Airtrace => self.air().sample(p),
                    Engine::Egress => self.egress().sample(p),
                    Engine::Snow => self.snow().sample(p),
                }
            };
            if x.iter().any(|x| !x.is_finite()) {
                self.fault = true;
            }
            *dst = if self.fault {
                [0.; 2]
            } else {
                [(x[0]*gate) as f32, (x[1]*gate) as f32]
            };
            self.scope[self.scope_pos] = (dst[0] + dst[1]) * 0.5;
            self.scope_pos = (self.scope_pos + 1) % 256;
        }
    }
    pub fn view(&mut self) -> View {
        if self.midi.enabled && !matches!(self.engine,Engine::Percolation|Engine::Ubiquitin) {if let Some(rack)=self.poly.as_mut().and_then(|b|b.latest(self.engine)){let mut v=rack.view();v.scope=self.scope.clone();return v;}}

        let mut v = match self.engine {
            Engine::Memory => View::default(),
            Engine::Tube | Engine::Excitable | Engine::Soliton => self.field(self.engine).view(),
            Engine::Ubiquitin => self.ubiquitin().view(),
            Engine::Percolation => self.percolation().view(),
            Engine::Omni => self.omni().view(),
            Engine::Piano => self
                .piano
                .get_or_insert_with(|| Box::new(piano::Instrument::new(self.sr)))
                .view(),
            Engine::Ember => self
                .ember
                .get_or_insert_with(|| Box::new(ember::Instrument::new(self.sr)))
                .view(),
            Engine::Learning => self
                .learning
                .get_or_insert_with(|| Box::new(learning::Instrument::new(self.sr)))
                .view(),
            Engine::Contact => self
                .contact
                .get_or_insert_with(|| Box::new(contact::Instrument::new(self.sr)))
                .view(),
            Engine::Garden => self
                .garden
                .get_or_insert_with(|| Box::new(garden::Instrument::new(self.sr)))
                .view(),
            Engine::Prism => self
                .prism
                .get_or_insert_with(|| Box::new(prism::Instrument::new(self.sr)))
                .view(),
            Engine::Loom => self
                .loom
                .get_or_insert_with(|| Box::new(loom::Instrument::new(self.sr)))
                .view(),
            Engine::Kick => self.kick().view(),
            Engine::Chain => self.chain().view(),
            Engine::Airtrace => self.air().view(),
            Engine::Egress => self.egress().view(),
            Engine::Snow => self.snow().view(),
        };
        if self.engine!=Engine::Ubiquitin {v.scope = (0..256)
            .map(|i| self.scope[(self.scope_pos + i) % 256])
            .collect();}
        v.fault |= self.fault;
        v
    }
}
pub(crate) fn dc(x: f64, old: &mut f64, hp: &mut f64, pole: f64) -> f64 {
    *hp = x - *old + pole * *hp;
    *old = x;
    *hp
}
pub(crate) fn protect(mut x: [f64; 2]) -> [f64; 2] {
    let peak = x[0].abs().max(x[1].abs());
    if peak > 0.85 {
        x[0] *= 0.85 / peak;
        x[1] *= 0.85 / peak;
    }
    x
}
#[derive(Clone)]
pub(crate) struct Rng(pub u32);
impl Rng {
    pub fn next(&mut self) -> f64 {
        let mut x = self.0;
        if x == 0 {
            x = 0x6d2b79f5;
        }
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x as f64 / 4294967296.
    }
}
pub(crate) fn dft(x: &[f64], h: usize) -> Vec<[f64; 2]> {
    let n = x.len() as f64;
    (0..=h)
        .map(|k| {
            let mut z = [0.; 2];
            for (i, x) in x.iter().enumerate() {
                let t = std::f64::consts::TAU * k as f64 * i as f64 / n;
                z[0] += x * t.cos();
                z[1] += x * t.sin();
            }
            z
        })
        .collect()
}
// NumPy RandomState's MT19937 and double/interval transforms. Fixed seeds reproduce
// the Python prototypes, including Egress's seed 19 initial room arrangement.
#[derive(Clone)]
pub(crate) struct Mt {
    s: [u32; 624],
    i: usize,
}
impl Mt {
    pub fn new(seed: u32) -> Self {
        let mut s = [0; 624];
        s[0] = seed;
        for i in 1..624 {
            s[i] = 1812433253u32
                .wrapping_mul(s[i - 1] ^ (s[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { s, i: 624 }
    }
    fn word(&mut self) -> u32 {
        if self.i >= 624 {
            for j in 0..624 {
                let y = (self.s[j] & 0x80000000) | (self.s[(j + 1) % 624] & 0x7fffffff);
                self.s[j] =
                    self.s[(j + 397) % 624] ^ (y >> 1) ^ if y & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.i = 0;
        }
        let mut y = self.s[self.i];
        self.i += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        y
    }
    pub fn next(&mut self) -> f64 {
        let a = self.word() >> 5;
        let b = self.word() >> 6;
        (a as f64 * 67108864. + b as f64) / 9007199254740992.
    }
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    pub fn index(&mut self, n: usize) -> usize {
        let max = n as u32 - 1;
        let mut mask = max;
        mask |= mask >> 1;
        mask |= mask >> 2;
        mask |= mask >> 4;
        mask |= mask >> 8;
        mask |= mask >> 16;
        loop {
            let r = self.word() & mask;
            if r <= max {
                return r as usize;
            }
        }
    }
}
#[derive(Clone)]
pub(crate) struct FourierOsc {
    pub co: Vec<f64>,
    pub si: Vec<f64>,
    pub phase: f64,
    pub hz: f64,
}
impl FourierOsc {
    pub fn new(h: usize, hz: f64) -> Self {
        Self {
            co: vec![1.; h + 1],
            si: vec![0.; h + 1],
            phase: 0.,
            hz,
        }
    }
    pub fn sample(&mut self, coeff: &[[f64; 2]], hz: f64, sr: f64) -> f64 {
        let w = std::f64::consts::TAU * hz / sr;
        let (c, s) = (w.cos(), w.sin());
        let (mut rc, mut rs) = (1., 0.);
        let mut y = 0.;
        for k in 1..coeff.len() {
            let old = rc;
            rc = old * c - rs * s;
            rs = old * s + rs * c;
            if k as f64 * hz < sr * 0.5 {
                y += coeff[k][0] * self.co[k] + coeff[k][1] * self.si[k];
            }
            let a = self.co[k];
            self.co[k] = a * rc - self.si[k] * rs;
            self.si[k] = a * rs + self.si[k] * rc;
        }
        self.phase = (self.phase + w) % std::f64::consts::TAU;
        self.hz = hz;
        y
    }
}
#[derive(Clone)]
pub(crate) struct Lowpass {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Lowpass {
    pub fn new(cut: f64, q: f64, sr: f64) -> Self {
        let w = std::f64::consts::TAU * cut / sr;
        let c = w.cos();
        let a = w.sin() / (2. * q);
        Self {
            b: [
                (1. - c) / 2. / (1. + a),
                (1. - c) / (1. + a),
                (1. - c) / 2. / (1. + a),
            ],
            a: [-2. * c / (1. + a), (1. - a) / (1. + a)],
            z: [0.; 2],
        }
    }
    pub fn sample(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
pub(crate) struct Echo {
    data: Vec<[f64; 2]>,
    pos: usize,
    filter: [Lowpass; 2],
    feedback: f64,
}
impl Echo {
    pub fn new(sr: f64, seconds: f64, cut: f64, q: f64, feedback: f64) -> Self {
        Self {
            data: vec![[0.; 2]; (sr * seconds).ceil() as usize + 1],
            pos: 0,
            filter: std::array::from_fn(|_| Lowpass::new(cut, q, sr)),
            feedback,
        }
    }
    pub fn sample(&mut self, x: [f64; 2], filtered: bool) -> [f64; 2] {
        let delayed = self.data[self.pos];
        let mut output = [0.; 2];
        for ch in 0..2 {
            let y = self.filter[ch].sample(delayed[ch]);
            self.data[self.pos][ch] = x[ch] + y * self.feedback;
            output[ch] = if filtered { y } else { delayed[ch] };
        }
        self.pos = (self.pos + 1) % self.data.len();
        output
    }
}
impl Lowpass {
    pub fn highpass(cut: f64, q: f64, sr: f64) -> Self {
        let w = std::f64::consts::TAU * cut / sr;
        let c = w.cos();
        let a = w.sin() / (2. * q);
        Self {
            b: [
                (1. + c) / 2. / (1. + a),
                -(1. + c) / (1. + a),
                (1. + c) / 2. / (1. + a),
            ],
            a: [-2. * c / (1. + a), (1. - a) / (1. + a)],
            z: [0.; 2],
        }
    }
}

#[cfg(test)]
mod parity;
/// Host-rate adapter, outside the original fixed-rate DSP. A polyphase windowed
/// sinc avoids nearest-neighbor conversion of the 44.1/48 kHz Python engines.
pub(crate) struct RateConverter {
    ratio: f64,
    pos: f64,
    written: i64,
    history: [[f64; 2]; 128],
    kernel: Vec<[f64; 64]>,
}
impl RateConverter {
    pub fn new(source: f64, host: f64) -> Self {
        let cutoff = (host / source).min(1.) * 0.94;
        let kernel = (0..1024)
            .map(|phase| {
                let mut h = [0.; 64];
                let mut sum = 0.;
                for (k, v) in h.iter_mut().enumerate() {
                    let x = k as f64 - 31. - phase as f64 / 1024.;
                    let sinc = if x.abs() < 1e-12 {
                        cutoff
                    } else {
                        (std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
                    };
                    let w = 0.42 - 0.5 * (std::f64::consts::TAU * k as f64 / 63.).cos()
                        + 0.08 * (2. * std::f64::consts::TAU * k as f64 / 63.).cos();
                    *v = sinc * w;
                    sum += *v;
                }
                for v in &mut h {
                    *v /= sum;
                }
                h
            })
            .collect();
        Self {
            ratio: source / host,
            pos: 0.,
            written: -1,
            history: [[0.; 2]; 128],
            kernel,
        }
    }
    pub fn needs(&self) -> bool {
        self.written < (self.pos.floor() as i64 + 32)
    }
    pub fn push(&mut self, x: [f64; 2]) {
        self.written += 1;
        self.history[self.written as usize % 128] = x;
    }
    pub fn output(&mut self) -> [f64; 2] {
        let base = self.pos.floor() as i64;
        let phase = (self.pos.fract() * 1024.).floor() as usize;
        let mut out = [0.; 2];
        for k in 0..64 {
            let i = base + k as i64 - 31;
            if i >= 0 {
                let x = self.history[i as usize % 128];
                out[0] += x[0] * self.kernel[phase][k];
                out[1] += x[1] * self.kernel[phase][k];
            }
        }
        self.pos += self.ratio;
        out
    }
}
/// Native counterpart of the prototypes' Web Audio output guard. This is an
/// adapter stage, not part of the physical model; no global guard is added.
pub(crate) struct Compressor {
    threshold: f64,
    ratio: f64,
    knee: f64,
    attack: f64,
    release: f64,
    gain_db: f64,
}
impl Compressor {
    pub fn new(sr: f64, threshold: f64, ratio: f64, knee: f64, attack: f64, release: f64) -> Self {
        Self {
            threshold,
            ratio,
            knee,
            attack: (-1. / (sr * attack)).exp(),
            release: (-1. / (sr * release)).exp(),
            gain_db: 0.,
        }
    }
    pub fn sample(&mut self, x: f64) -> f64 {
        let db = 20. * x.abs().max(1e-12).log10();
        let over = db - self.threshold;
        let reduction = if self.knee > 0. && over.abs() < self.knee / 2. {
            (1. / self.ratio - 1.) * (over + self.knee / 2.).powi(2) / (2. * self.knee)
        } else if over > 0. {
            (1. / self.ratio - 1.) * over
        } else {
            0.
        };
        let a = if reduction < self.gain_db {
            self.attack
        } else {
            self.release
        };
        self.gain_db = a * self.gain_db + (1. - a) * reduction;
        x * 10f64.powf(self.gain_db / 20.)
    }
}

#[cfg(test)]
mod midi_trigger_tests {
 use super::*;
 #[test]
 fn every_engine_accepts_midi_and_releases() {
  for index in 0..ENGINE_COUNT {
   let engine=Engine::from_index(index);let mut rack=Rack::new(48000.);
   rack.set_midi_mode(true);rack.configure(engine,Patch::new(engine),true);
   rack.material.configure(crate::Params{running:true,..Default::default()});
   let mut block=[[0f32;2];512];rack.render(&mut block);
   assert!(block.iter().flatten().all(|x|*x==0.),"idle {}",engine.name());
   rack.action(Action::Note(60,true,0.8));let mut energy=0.;
   for _ in 0..120 {rack.render(&mut block);for x in block.iter().flatten(){assert!(x.is_finite(),"finite {}",engine.name());energy+=f64::from(*x).powi(2);}}
   assert!(energy>1e-10,"no MIDI audio from {}",engine.name());
   rack.action(Action::Note(60,false,0.));for _ in 0..4{rack.render(&mut block);}
   if matches!(engine,Engine::Percolation|Engine::Ubiquitin) {for _ in 0..150 {rack.render(&mut block);}assert!(block.iter().flatten().all(|x|x.abs()<1e-8));}else{assert!(block.iter().flatten().all(|x|*x==0.),"release {}",engine.name());}
  }
 }
}
