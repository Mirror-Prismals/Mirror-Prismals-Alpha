//! Prism Attention. Four explicit softmax heads read a causal RGB history.
use super::stereo_state::{fold, hz, rgb, soft, Stereo};
use super::{Action, Patch, View};
use std::f64::consts::{PI, TAU};
const HOP: usize = 32;
const PICKS: usize = 32;
const DEFAULT: [f64; 20] = [
    110., 0.65, 0.55, 0.62, 0.58, 0.38, 0.24, 0.8, 8., 0.17, 0.55, -18., 1., 1., 1., 1., 0., 1.,
    1., 0.,
];
pub struct Instrument {
    sr: f64,
    p: [f64; 20],
    want: [f64; 20],
    patch_pitch: f64,
    memory: Box<[[[f64; 7]; 256]; 2]>,
    position: usize,
    phase: [f64; 2],
    last_phase: [f64; 2],
    latent: [[f64; 3]; 2],
    recall: [[f64; 3]; 2],
    ramp: [[f64; 3]; 2],
    weights: [f32; 256],
    stereo: Stereo,
    clock: f64,
    tick: u64,
    count: u64,
    seed: u32,
    gain: f64,
    envelope: f64,
    energy: f64,
    reset_pending: bool,
    gain_a: f64,
    env_a: f64,
    context: usize,
    temperature: f64,
    env_decay: f64,
    target_gain: f64,
    increment: [f64; 2],
    hue: [f64; 2],
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let mut s = Self {
            sr,
            p: DEFAULT,
            want: DEFAULT,
            patch_pitch: 110.,
            memory: Box::new([[[0.; 7]; 256]; 2]),
            position: 0,
            phase: [0.; 2],
            last_phase: [0.; 2],
            latent: [[0.; 3]; 2],
            recall: [[0.; 3]; 2],
            ramp: [[0.; 3]; 2],
            weights: [0.; 256],
            stereo: Stereo::new(sr, 0.36),
            clock: 0.,
            tick: 0,
            count: 0,
            seed: 17,
            gain: 0.,
            envelope: 0.,
            energy: 1.,
            reset_pending: false,
            gain_a: 1. - (-1. / (sr * 0.006)).exp(),
            env_a: 1. - (-1. / (sr * 0.002)).exp(),
            context: 0,
            temperature: 0.,
            env_decay: 0.,
            target_gain: 0.,
            increment: [0.; 2],
            hue: [0.; 2],
        };
        s.controls(true);
        s.seed_memory();
        s
    }
    pub(super) fn graph_pitch(&self) -> (f64, f64) {
        (self.want[0], self.patch_pitch)
    }
    pub(super) fn detach_pitch(&mut self, played: f64, nominal: f64) {
        self.want[0] = played;
        self.patch_pitch = nominal;
    }
    pub fn configure(&mut self, p: Patch) {
        if self.patch_pitch != p.values[0] {
            self.want[0] = p.values[0];
            self.patch_pitch = p.values[0];
        }
        self.want[1..].copy_from_slice(&p.values[1..20]);
    }
    pub fn action(&mut self, a: Action, _p: Patch) {
        match a {
            Action::Note(n, true, _) => {
                self.want[0] = hz(n).clamp(25., 2000.);
                self.energy = 1.
            }
            Action::Clear | Action::Reset => self.reset_pending = true,
            Action::NewSeed => {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                self.reset_pending = true;
            }
            Action::Trigger(_) => self.energy = 1.,
            Action::Hold(on) => self.want[16] = on as i32 as f64,
            _ => {}
        }
    }
    fn token(ph: f64, [r, g, b]: [f64; 3]) -> [f64; 7] {
        [
            ph.cos(),
            ph.sin(),
            r,
            g,
            b,
            (2. * ph).cos(),
            (2. * ph).sin(),
        ]
    }
    fn seed_memory(&mut self) {
        let offset = if self.seed == 17 {
            0.
        } else {
            (self.seed % 997) as f64 * TAU / 997.
        };
        for ch in 0..2 {
            for j in 0..256 {
                let ph = self.phase[ch]
                    + TAU * (j as f64 - 256.) * HOP as f64 * 2. * self.p[0] / self.sr
                    + if ch == 0 {
                        0.
                    } else {
                        TAU * self.p[9] * self.p[7]
                    };
                self.memory[ch][j] = Self::token(
                    ph,
                    [
                        (ph + offset).sin(),
                        (2. * ph + offset * 0.7).sin(),
                        (3. * ph - offset * 0.4).sin(),
                    ],
                );
            }
        }
        self.position = 0;
        self.recall = [[0.; 3]; 2];
        self.ramp = [[0.; 3]; 2];
        self.latent = [[0.; 3]; 2];
        self.weights.fill(0.);
        self.energy = 1.;
    }
    fn controls(&mut self, initial: bool) {
        let dt = HOP as f64 / self.sr;
        for i in 0..20 {
            if (12..=17).contains(&i) || i == 19 {
                self.p[i] = self.want[i];
                continue;
            }
            let a = if initial {
                1.
            } else {
                1. - (-dt / if i == 0 { 0.025 } else { 0.065 }).exp()
            };
            if i == 0 {
                self.p[i] *= (self.want[i] / self.p[i]).powf(a)
            } else {
                self.p[i] += (self.want[i] - self.p[i]) * a;
            }
        }
        let p = self.p;
        if p[17] != 0. {
            self.clock += dt * (0.03 + 1.8 * p[6] * p[6]);
        }
        self.context = (8. * 32.0f64.powf(p[1])).round().clamp(8., 256.) as usize;
        self.temperature = 0.55 * 30.0f64.powf(p[2]);
        let t60 = 0.035 * 300.0f64.powf(p[10]);
        self.env_decay = (-1000f64.ln() / (t60 * self.sr)).exp();
        self.target_gain = 10.0f64.powf(p[11] / 20.);
        self.increment =
            [-1., 1.].map(|s| TAU * p[0] * 2.0f64.powf(s * p[8] * p[7] / 2400.) / (2. * self.sr));
        let hue = TAU * p[5] + 0.8 * p[6] * (TAU * self.clock * 0.37).sin();
        self.hue = [hue.cos(), hue.sin() / 3.0f64.sqrt()];
    }
    fn attend(&mut self) {
        let p = self.p;
        let n = PICKS.min(self.context);
        let mut indices = [0; PICKS];
        for (j, i) in indices[..n].iter_mut().enumerate() {
            let age = (j as f64 * (self.context - 1) as f64 / (n - 1) as f64).round() as usize;
            *i = (self.position + 511 - age) & 255;
        }
        self.weights.fill(0.);
        for ch in 0..2 {
            let ph = self.phase[ch] + if ch == 0 { 0. } else { TAU * p[9] * p[7] };
            let drift = p[6] * (TAU * self.clock + ch as f64 * p[7]).sin();
            let [a, b, c] = std::array::from_fn(|i| {
                0.7 * self.latent[ch][i] + 0.3 * (ph * (i as f64 + 1.)).sin()
            });
            let mut target = [0.; 3];
            let mut total_heads = 0.;
            for head in 0..4 {
                let enabled = p[12 + head];
                if enabled < 0.001 {
                    continue;
                }
                total_heads += enabled;
                let [q0, q1, q2, q3] = match head {
                    0 => [
                        (ph + drift * 0.2).cos(),
                        (ph + drift * 0.2).sin(),
                        0.3 * a,
                        0.3 * b,
                    ],
                    1 => [1.5 * a, 1.5 * b, 1.5 * c, 0.4 * (ph + drift).sin()],
                    2 => [
                        (2. * ph + drift).cos(),
                        (2. * ph + drift).sin(),
                        0.6 * (ph + 0.4).cos(),
                        0.6 * (ph + 0.4).sin(),
                    ],
                    _ => [b - c, c - a, a - b, 0.5 * (ph + PI + drift).cos()],
                };
                let mut scores = [0.; PICKS];
                let mut highest = f64::NEG_INFINITY;
                for j in 0..n {
                    let [co, si, r, g, bl, co2, si2] = self.memory[ch][indices[j]];
                    let age = j as f64 / (n - 1) as f64;
                    let (dot, bias) = match head {
                        0 => (q0 * co + q1 * si + q2 * r + q3 * g, -2.4 * age),
                        1 => (q0 * r + q1 * g + q2 * bl + q3 * si, -0.5 * age),
                        2 => (
                            q0 * co2 + q1 * si2 + q2 * co + q3 * si,
                            -8. * (age - 0.8) * (age - 0.8),
                        ),
                        _ => (
                            -q0 * (g - bl) - q1 * (bl - r) - q2 * (r - g) + q3 * co,
                            -age,
                        ),
                    };
                    scores[j] = 0.5 * dot * self.temperature + bias;
                    highest = highest.max(scores[j]);
                }
                let mut sum = 0.;
                let mut out = [0.; 3];
                let weights = &mut self.weights[(ch * 4 + head) * PICKS..][..n];
                for j in 0..n {
                    let w = (scores[j] - highest).exp();
                    sum += w;
                    weights[j] = w as f32;
                    for k in 0..3 {
                        out[k] += w * self.memory[ch][indices[j]][2 + k];
                    }
                }
                for w in weights {
                    *w = (f64::from(*w) / sum) as f32;
                }
                let [r, g, bl] = out.map(|v| v / sum);
                let projection = match head {
                    1 => [(1.5 * g).sin(), (1.5 * bl).sin(), (1.5 * r).sin()],
                    2 => [0.8 * r + 0.2 * bl, 0.8 * g - 0.2 * r, 0.8 * bl + 0.2 * g],
                    3 => {
                        let s = 0.65 + p[5];
                        [fold((r - g) * s), fold((g - bl) * s), fold((bl - r) * s)]
                    }
                    _ => [r, g, bl],
                };
                for k in 0..3 {
                    target[k] += enabled * projection[k];
                }
            }
            for k in 0..3 {
                if total_heads != 0. {
                    target[k] /= total_heads;
                }
                self.ramp[ch][k] = (target[k] - self.recall[ch][k]) / (2 * HOP) as f64;
            }
        }
        if p[16] == 0. && self.tick & 1 == 0 {
            let fb = 0.96 * p[4];
            for ch in 0..2 {
                let ph = self.last_phase[ch];
                let v = std::array::from_fn(|i| {
                    (1. - fb) * (ph * (i + 1) as f64).sin() + fb * self.latent[ch][i]
                });
                self.memory[ch][self.position] = Self::token(ph, v);
            }
            self.position = (self.position + 1) & 255;
        }
        self.tick += 1;
    }
    fn readout(&mut self, ch: usize) -> f64 {
        let p = self.p;
        let ph = self.phase[ch] + if ch == 0 { 0. } else { TAU * p[9] * p[7] };
        let [a, b, c] = self.recall[ch];
        let carrier = (ph + p[3] * (2.6 * a + 1.1 * c)).sin();
        let dry = 0.76 * carrier + 0.34 * p[3] * a;
        let r = soft(0.9 * carrier + 0.65 * p[3] * a);
        let g = soft(0.75 * (2. * ph + 2.1 * p[3] * b).sin() + 0.55 * p[3] * b);
        let bl = soft(0.65 * (3. * ph - 1.6 * p[3] * c).sin() + 0.55 * p[3] * c);
        let mean = (r + g + bl) / 3.;
        let [co, si] = self.hue;
        let si = if ch == 0 { si } else { -si };
        let rr = mean + co * (r - mean) + si * (bl - g);
        let gg = mean + co * (g - mean) + si * (r - bl);
        let bb = mean + co * (bl - mean) + si * (g - r);
        let color = p[5];
        let [r, g, bl] = match p[19] as usize {
            1 => [
                fold(rr * (1. + 3. * color)),
                fold(gg * (1. + 2. * color)),
                fold(bb * (1. + 4. * color)),
            ],
            2 => [
                fold(rr + 2. * color * gg * bb),
                fold(gg - 2. * color * bb * rr),
                fold(bb + 2. * color * rr * gg),
            ],
            3 => [
                (rr + 3. * color * (gg * gg - bb * bb)).sin(),
                (gg + 4. * color * rr * bb).sin(),
                (bb - 4. * color * rr * gg).sin(),
            ],
            _ => [fold(rr), fold(gg), fold(bb)],
        };
        let out = dry * (1. - 0.85 * color) + rgb(r, g, bl) * 0.85 * color;
        self.latent[ch] = [soft(out * 1.3), g, bl];
        self.last_phase[ch] = ph;
        out
    }
    pub fn sample(&mut self, _p: Patch) -> [f64; 2] {
        if self.count & (HOP as u64 - 1) == 0 {
            self.controls(false);
            self.attend();
        }
        let target = if self.reset_pending {
            0.
        } else {
            self.target_gain
        };
        self.gain += (target - self.gain) * self.gain_a;
        if self.reset_pending && self.gain < 0.00001 {
            self.seed_memory();
            self.reset_pending = false;
        }
        self.energy *= self.env_decay;
        self.envelope += (self.p[18].max(self.energy) - self.envelope) * self.env_a;
        let mut last = [0.; 2];
        for _ in 0..2 {
            for ch in 0..2 {
                for i in 0..3 {
                    self.recall[ch][i] += self.ramp[ch][i];
                }
            }
            let x = [self.readout(0), self.readout(1)];
            for ch in 0..2 {
                self.phase[ch] = (self.phase[ch] + self.increment[ch]) % TAU;
            }
            last = self.stereo.filter(x);
        }
        self.count += 1;
        self.stereo
            .output(last, self.p[7], 1., self.gain, self.envelope)
    }
    pub(super) fn phase_focus(&self) -> f64 {
        self.weights[..32].iter().copied().fold(0., f32::max) as f64
    }
    pub fn view(&self) -> View {
        let ms = (self.context * HOP * 2000) as f64 / self.sr;
        View {
            a: self.weights.iter().map(|&w| f64::from(w)).collect(),
            b: vec![
                self.stereo.words[0] as f64,
                self.stereo.words[1] as f64,
                self.p[0],
                self.context as f64,
                ms,
            ],
            lines: self.stereo.lines(),
            info: format!(
                "{:.1} Hz · {} tokens · {:.0} ms",
                self.p[0], self.context, ms
            ),
            ..View::default()
        }
    }
}
