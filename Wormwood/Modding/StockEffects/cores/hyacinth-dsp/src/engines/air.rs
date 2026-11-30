use super::{dft, Action, Mt, Patch, RateConverter, View};
use std::f64::consts::{FRAC_PI_2, TAU};
const RATE: f64 = 44100.;
const FRAMES: usize = 512;
fn bell(x: f64, p: f64, w: f64) -> f64 {
    (-0.5 * ((x - p) / w).powi(2)).exp()
}
pub struct Air {
    sr: f64,
    seed: u32,
    rng: Mt,
    x: [f64; 96],
    towers: [[f64; 96]; 3],
    wifi: [[f64; 96]; 3],
    env: [f64; 3],
    hop: f64,
    hop_env: f64,
    next_packet: f64,
    clock: f64,
    cursor: f64,
    pub trace: [f64; 96],
    phrase: f64,
    groups: [[f64; 96]; 16],
    ratios: [f64; 16],
    pan: [[f64; 16]; 2],
    bank_phase: [f64; 16],
    amp: [f64; 16],
    phase: f64,
    table: Vec<f64>,
    freq: f64,
    midi_pitch: Option<f64>,
    gain: f64,
    dc: [f64; 2],
    mode: usize,
    block: [[f64; 2]; 512],
    pos: f64,
    converter: RateConverter,
}
impl Air {
    pub fn new(sr: f64) -> Self {
        Self::seeded(sr, 0xc1a17e26)
    }
    pub fn seeded(sr: f64, seed: u32) -> Self {
        let mut rng = Mt::new(seed);
        let x = std::array::from_fn(|i| (i as f64 + 0.5) / 96.);
        let towers = std::array::from_fn(|j| {
            std::array::from_fn(|i| bell(x[i], [0.09, 0.21, 0.33][j], [0.013, 0.009, 0.015][j]))
        });
        let wifi = std::array::from_fn(|j| {
            std::array::from_fn(|i| bell(x[i], [0.57, 0.76, 0.89][j], [0.036, 0.048, 0.029][j]))
        });
        let mut groups =
            std::array::from_fn(|j| std::array::from_fn(|i| bell(x[i], j as f64 / 15., 0.029)));
        for g in &mut groups {
            let sum: f64 = g.iter().sum();
            for x in g {
                *x /= sum;
            }
        }
        Self {
            sr,
            seed,
            rng: rng.clone(),
            x,
            towers,
            wifi,
            env: [0.; 3],
            hop: 0.72,
            hop_env: 0.,
            next_packet: 0.,
            clock: 0.,
            cursor: 0.,
            trace: [0.; 96],
            phrase: -10.,
            groups,
            ratios: std::array::from_fn(|k| {
                2f64.powf((12 * (k / 5) + [0, 2, 4, 7, 9][k % 5]) as f64 / 12.)
            }),
            pan: std::array::from_fn(|ch| {
                std::array::from_fn(|k| {
                    let a = (0.18 + 0.64 * k as f64 / 15.) * FRAC_PI_2;
                    if ch == 0 {
                        a.cos()
                    } else {
                        a.sin()
                    }
                })
            }),
            bank_phase: std::array::from_fn(|_| rng.uniform(0., TAU)),
            amp: [0.; 16],
            phase: 0.,
            table: vec![0.; 1024],
            freq: 110.,
            midi_pitch: None,
            gain: 0.,
            dc: [0.; 2],
            mode: 0,
            block: [[0.; 2]; 512],
            pos: 512.,
            converter: RateConverter::new(44100., sr),
        }
        .finish_rng(rng)
    }
    fn finish_rng(mut self, rng: Mt) -> Self {
        self.rng = rng;
        self
    }
    pub(super) fn set_midi_pitch(&mut self,hz:Option<f64>) {
        if self.midi_pitch!=hz {if let Some(hz)=hz {self.freq=hz;if self.midi_pitch.is_none(){self.pos=512.;self.converter=RateConverter::new(RATE,self.sr);}}}
        self.midi_pitch=hz;
    }
    pub fn configure(&mut self, p: Patch) {
        if self.seed != p.seed[0] {
            let hz=self.midi_pitch;*self = Self::seeded(self.sr, p.seed[0]);self.set_midi_pitch(hz);
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Trigger(_) => {
                self.phrase = self.clock + 512. / RATE;
                self.next_packet = self.phrase;
            }
            Action::Reset => *self = Self::new(self.sr),
            _ => {}
        }
    }
    fn scan(&mut self, p: Patch) {
        let q = p.values;
        let dt = FRAMES as f64 / RATE;
        self.clock += dt;
        let age = self.clock - self.phrase;
        let sending = age < 2.;
        let accent = if sending {
            [1., 0.16, 0.55, 0.22, 0.86, 0.23, 0.62, 0.35][((age * 8.) as usize) % 8]
        } else {
            0.
        };
        let activity = q[5];
        for e in &mut self.env {
            *e *= (-dt / (0.055 + 0.10 * activity)).exp();
        }
        self.hop_env *= (-dt / (0.024 + 0.028 * activity)).exp();
        if self.clock >= self.next_packet {
            self.hop = self.rng.index(40) as f64 / 39. * 0.47 + 0.50;
            self.hop_env = self.rng.uniform(0.45, 0.9) + accent * 0.9;
            self.next_packet = self.clock
                + self.rng.uniform(0.6, 1.4) / (1.1 + 23. * activity.powf(1.7) + 30. * accent);
        }
        if self.rng.next() < 1. - (-dt * (1.1 + 14. * activity + 38. * accent)).exp() {
            let j = self.rng.index(3);
            self.env[j] = self.rng.uniform(0.4, 0.95) + accent;
        }
        let amps = [0.70, 0.48 + 0.12 * (self.clock * 3.1).sin(), 0.44];
        let stop = self.cursor + dt * 96. * 1.5 * 20f64.powf(q[3]);
        let decay = (-dt / (0.045 * 45f64.powf(q[4]))).exp();
        for v in &mut self.trace {
            *v *= decay;
        }
        for k in self.cursor as usize..stop as usize {
            let i = k % 96;
            let towers = (0..3).map(|j| self.towers[j][i] * amps[j]).sum::<f64>();
            let packets = (0..3).map(|j| self.wifi[j][i] * self.env[j]).sum::<f64>() * 0.70
                + bell(self.x[i], self.hop, 0.010) * self.hop_env;
            let field = towers * (0.18 + 0.22 * q[1]) + packets * (0.045 + 1.5 * q[1].powf(1.7));
            let window = 0.08 + 0.92 * bell(self.x[i], q[0], 0.155);
            let incoming = 1. - (-1.8 * field * window).exp();
            self.trace[i] = self.trace[i].max(incoming);
        }
        self.cursor = stop % 96.;
    }
    pub fn render_block(&mut self, p: Patch) {
        self.scan(p);
        let q = p.values;
        let target = self.midi_pitch.unwrap_or_else(||440. * 2f64.powf((36. + (28. * q[2]).round() - 69.) / 12.));
        let end = self.freq + 0.55 * (target - self.freq);
        let dt = 512. / RATE;
        let advance = dt * 0.5 * (end + self.freq);
        let mode = q[7].round() as usize;
        let needed = [
            mode == 0 || self.mode == 0,
            mode == 1 || self.mode == 1,
            mode == 2 || self.mode == 2,
        ];
        let mut tables = vec![];
        if needed[0] {
            let mut sp = dft(&self.trace, 48);
            sp[0] = [0.; 2];
            sp[48][0] *= 0.5;
            sp[48][1] *= 0.5;
            let max = (0.46 * RATE / self.freq.max(end)) as usize;
            for (k, z) in sp.iter_mut().enumerate() {
                if k > max {
                    *z = [0.; 2];
                }
            }
            tables = (0..1024)
                .map(|i| {
                    let mut y = 0.;
                    for (k, z) in sp.iter().enumerate().skip(1) {
                        let a = TAU * k as f64 * i as f64 / 1024.;
                        y += 2. * (z[0] * a.cos() + z[1] * a.sin()) / 96.;
                    }
                    y
                })
                .collect();
        }
        let mut new_amp = [0.; 16];
        if needed[1] || needed[2] {
            for (k, dst) in new_amp.iter_mut().enumerate() {
                *dst = (0..96)
                    .map(|i| self.groups[k][i] * self.trace[i].powi(2))
                    .sum::<f64>()
                    .sqrt();
            }
        }
        let gain = q[6].powf(1.25) * 0.78;
        let pole = (-TAU * 9. / RATE).exp();
        for i in 0..512 {
            let t = i as f64 / RATE;
            let ramp = (i + 1) as f64 / 512.;
            let cycles = t * (self.freq + 0.5 * (end - self.freq) * t / dt);
            let mut voices = [[0.; 2]; 3];
            if needed[0] {
                let pos = ((self.phase + cycles) % 1.) * 1024.;
                let ix = pos as usize;
                let fr = pos.fract();
                let old = self.table[ix] * (1. - fr) + self.table[(ix + 1) % 1024] * fr;
                let new = tables[ix] * (1. - fr) + tables[(ix + 1) % 1024] * fr;
                voices[0] = [(old + (new - old) * ramp) * 2.9; 2];
            }
            if needed[1] || needed[2] {
                for ch in 0..2 {
                    let (mut re, mut im, mut power) = (0., 0., 0.);
                    for k in 0..16 {
                        let angle = self.bank_phase[k] + TAU * self.ratios[k] * cycles;
                        let amp = self.amp[k] + (new_amp[k] - self.amp[k]) * ramp;
                        let a = amp * self.pan[ch][k];
                        re += angle.cos() * a;
                        im += angle.sin() * a;
                        power += a * a;
                    }
                    voices[1][ch] = 1.10 * re;
                    voices[2][ch] = 2.25 * (re * re + im * im - power);
                }
            }
            for ch in 0..2 {
                let mut x = voices[mode][ch];
                if mode != self.mode {
                    x = voices[self.mode][ch] * (1. - ramp) + x * ramp;
                }
                let limited = x.tanh();
                self.dc[ch] = pole * self.dc[ch] + (1. - pole) * limited;
                self.block[i][ch] = ((limited - self.dc[ch])
                    * (self.gain + (gain - self.gain) * ramp))
                    .clamp(-0.97, 0.97) as f32 as f64;
            }
        }
        if needed[0] {
            self.table = tables;
        }
        if needed[1] || needed[2] {
            self.amp = new_amp;
        }
        self.phase = (self.phase + advance) % 1.;
        for k in 0..16 {
            self.bank_phase[k] = (self.bank_phase[k] + TAU * self.ratios[k] * advance) % TAU;
        }
        self.freq = end;
        self.mode = mode;
        self.gain = gain;
    }
    fn native_sample(&mut self, p: Patch) -> [f64; 2] {
        if self.pos >= 512. {
            self.pos -= 512.;
            self.render_block(p);
        }
        let x = self.block[(self.pos as usize).min(511)];
        self.pos += 1.;
        x
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        if self.sr == 44100. {
            return self.native_sample(p);
        }
        while self.converter.needs() {
            let x = self.native_sample(p);
            self.converter.push(x);
        }
        self.converter.output()
    }
    pub fn view(&self) -> View {
        View {
            a: self.trace.to_vec(),
            b: vec![self.cursor / 96., self.phrase, self.clock],
            info: format!(
                "96 detector bins · {:.1} Hz sweep · {}",
                1.5 * 20f64.powf(0.56),
                if self.clock - self.phrase < 2. {
                    "Transmitting"
                } else {
                    "Receiving"
                }
            ),
            ..View::default()
        }
    }
}
