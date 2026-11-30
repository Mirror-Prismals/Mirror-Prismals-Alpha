//! State Garden: six rotating complex states per channel, observed at 2x.
use super::stereo_state::{fold, hz, rgb, soft, Stereo};
use super::{Action, Patch, View};
use std::f64::consts::TAU;
const DEFAULT: [f64; 14] = [
    110., 0.42, 0.6, 0.24, 0.25, 0.32, 0.22, 0.7, 9., 0.13, -18., 1., 1., 0.,
];
pub struct Instrument {
    sr: f64,
    want: [f64; 14],
    p: [f64; 14],
    x: [f64; 12],
    y: [f64; 12],
    rotation: [[f64; 2]; 12],
    loss: [f64; 12],
    weights: [f64; 6],
    couple: [[f64; 2]; 6],
    stereo: Stereo,
    clock: f64,
    count: u64,
    gain: f64,
    gain_a: f64,
    seed: u32,
    reset_pending: bool,
    t60: f64,
    norm: f64,
    hue: [f64; 2],
    phase: [f64; 2],
    target_gain: f64,
    patch_pitch: f64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let mut s = Self {
            sr,
            want: DEFAULT,
            p: DEFAULT,
            x: [0.; 12],
            y: [0.; 12],
            rotation: [[0.; 2]; 12],
            loss: [0.; 12],
            weights: [0.; 6],
            couple: [[0.; 2]; 6],
            stereo: Stereo::new(sr, 0.37),
            clock: 0.,
            count: 0,
            gain: 0.,
            gain_a: 1. - (-1. / (sr * 0.006)).exp(),
            seed: 17,
            reset_pending: false,
            t60: 0.,
            norm: 0.,
            hue: [0.; 2],
            phase: [0.; 2],
            target_gain: 0.,
            patch_pitch: 110.,
        };
        s.coefficients(true);
        s.strike(1.);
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
        // Notes retune the live oscillator independently of unrelated knob edits.
        if p.values[0] != self.patch_pitch {
            self.want[0] = p.values[0];
            self.patch_pitch = p.values[0];
        }
        self.want[1..].copy_from_slice(&p.values[1..14]);
    }
    pub fn action(&mut self, a: Action, _p: Patch) {
        match a {
            Action::Note(n, true, _) => {
                self.want[0] = hz(n).clamp(25., 2400.);
                self.strike(1.)
            }
            Action::Trigger(_) => self.strike(1.),
            Action::Clear | Action::Reset => self.reset_pending = true,
            Action::NewSeed => {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                self.strike(0.55)
            }
            _ => {}
        }
    }
    fn strike(&mut self, amount: f64) {
        for i in 0..12 {
            let j = (i % 6) as f64;
            let ph = j * 1.713 + (self.seed as f64 * 0.001 + j).sin() * 1.7 + (i / 6) as f64 * 0.49;
            self.x[i] += 0.46 * amount * ph.cos();
            self.y[i] += 0.46 * amount * ph.sin();
            let r = self.x[i].hypot(self.y[i]);
            if r > 1. {
                self.x[i] /= r;
                self.y[i] /= r;
            }
        }
    }
    fn coefficients(&mut self, initial: bool) {
        let dt = 16. / self.sr;
        for i in 0..14 {
            if i >= 12 || initial {
                self.p[i] = self.want[i]
            } else {
                let a = 1. - (-dt / if i == 0 { 0.025 } else { 0.07 }).exp();
                self.p[i] += (self.want[i] - self.p[i]) * a;
            }
        }
        let p = self.p;
        let rate = self.sr * 2.;
        if p[12] != 0. {
            self.clock += dt * (0.025 + 1.5 * p[6] * p[6]);
        }
        let drift = TAU * self.clock;
        self.t60 = 0.07 * 230.0f64.powf(p[2]);
        let metal = [1., 1.414214, 2.093, 2.756, 3.598, 5.173];
        let mut energy = 0.;
        for j in 0..6 {
            let jf = j as f64;
            self.weights[j] = if j == 0 {
                1.
            } else {
                p[1].sqrt() * 0.85 / (1. + jf * 0.23)
            };
            energy += self.weights[j] * self.weights[j];
            for ch in 0..2 {
                let i = ch * 6 + j;
                let side = if ch == 0 { -1. } else { 1. };
                let drift_ratio = if j == 0 {
                    1.
                } else {
                    2.0f64.powf(p[6] * 0.018 * (drift * 0.61 + jf * 1.2 + side * p[7]).sin())
                };
                let ratio = ((jf + 1.) * (1. - p[1]) + metal[j] * p[1]) * drift_ratio;
                let hz =
                    (p[0] * ratio * 2.0f64.powf(side * p[8] * p[7] / 2400.)).min(self.sr * 0.38);
                let theta = TAU * hz / rate;
                self.rotation[i] = [theta.cos(), theta.sin()];
                self.loss[i] = 1. - (-1000f64.ln() * (1. + jf * 0.12) / (self.t60 * rate)).exp();
            }
            let flow = p[3] * p[3] * (p[0] * 0.65 + 25.) * (1. + 0.28 * p[6] * (drift + jf).sin());
            let a = TAU * flow / rate * if j == 0 { 0.24 } else { 1. };
            self.couple[j] = [a.cos(), a.sin()];
        }
        self.norm = 0.95 / energy.sqrt();
        let a = p[5] * 3.8 + 0.8 * p[6] * (drift * 0.37).sin();
        self.hue = [a.cos(), a.sin() / 3.0f64.sqrt()];
        self.phase = [(TAU * p[9]).cos(), (TAU * p[9]).sin()];
        self.target_gain = 10.0f64.powf(p[10] / 20.);
    }
    fn evolve(&mut self) {
        for i in 0..12 {
            let [c, s] = self.rotation[i];
            let x = c * self.x[i] - s * self.y[i];
            let y = s * self.x[i] + c * self.y[i];
            let gate = 0.5 + 0.5 * soft(2.8 * (x + y));
            let loss = (self.loss[i] * (1. + 4. * self.p[4] * gate)).clamp(0., 0.95);
            let radius = (x * x + y * y + 1e-24).sqrt();
            let target = 0.46 * self.p[11] * (1. - 0.72 * self.p[4] * gate);
            let g = 1. - loss + loss * (target / radius.max(0.04)).min(4.);
            self.x[i] = g * x;
            self.y[i] = g * y;
        }
        for ch in 0..2 {
            for j in 0..6 {
                let a = ch * 6 + j;
                let b = ch * 6 + if j == 5 { 1 } else { j + 1 };
                let [c, s] = self.couple[j];
                let s = if ch == 1 { -s } else { s };
                for v in [&mut self.x, &mut self.y] {
                    let va = v[a];
                    let vb = v[b];
                    v[a] = c * va - s * vb;
                    v[b] = s * va + c * vb;
                }
            }
        }
    }
    fn readout(&self, ch: usize) -> f64 {
        let mut dry = 0.;
        let mut groups = [0.; 3];
        for j in 0..6 {
            let i = ch * 6 + j;
            let v = if ch == 0 {
                self.x[i]
            } else {
                self.phase[0] * self.x[i] - self.phase[1] * self.y[i]
            };
            dry += self.weights[j] * v;
            groups[j % 3] += v;
        }
        dry *= self.norm;
        let color = self.p[5];
        if color < 1e-6 {
            return dry;
        }
        let [a, b, c] = groups.map(|v| soft(v * 1.65));
        let mean = (a + b + c) / 3.;
        let [co, s] = self.hue;
        let s = if ch == 0 { s } else { -s };
        let mut r = mean + co * (a - mean) + s * (c - b);
        let mut g = mean + co * (b - mean) + s * (a - c);
        let mut bl = mean + co * (c - mean) + s * (b - a);
        match self.p[13] as usize {
            1 => {
                r = ((1. + 5. * color) * r + 1.4 * b).sin();
                g = ((1. + 4. * color) * g + 1.4 * c).sin();
                bl = ((1. + 3. * color) * bl + 1.4 * a).sin()
            }
            2 => {
                r = fold(g + 2. * color * a * bl);
                g = fold(bl - 2. * color * b * a);
                bl = fold(a + 2. * color * b * c)
            }
            3 => {
                r = fold((r * r - g * g) * 2.6 + bl);
                g = fold(2. * r * g + a);
                bl = fold(2. * g * bl - b)
            }
            _ => {
                r = fold(r);
                g = fold(g);
                bl = fold(bl)
            }
        }
        dry * (1. - color * 0.85) + rgb(r, g, bl) * color * 0.85
    }
    pub fn sample(&mut self, _p: Patch) -> [f64; 2] {
        if self.count & 15 == 0 {
            self.coefficients(false)
        }
        let target = if self.reset_pending {
            0.
        } else {
            self.target_gain
        };
        self.gain += (target - self.gain) * self.gain_a;
        if self.reset_pending && self.gain < 0.00001 {
            self.x.fill(0.);
            self.y.fill(0.);
            self.strike(1.);
            self.reset_pending = false;
        }
        let mut last = [0.; 2];
        for _ in 0..2 {
            self.evolve();
            last = self.stereo.filter([self.readout(0), self.readout(1)]);
        }
        self.count += 1;
        self.stereo.output(last, self.p[7], 1.45, self.gain, 1.)
    }
    pub(super) fn excite(&mut self, input: usize, x: [f64; 2]) {
        for (ch, signal) in x.iter().enumerate() {
            let i = ch * 6 + input;
            self.x[i] = (self.x[i] + signal * 240. / self.sr).clamp(-2., 2.);
        }
    }
    pub(super) fn first_state(&self) -> f64 {
        self.x[0]
    }
    pub fn view(&self) -> View {
        let mut b = self.y.to_vec();
        b.extend([
            self.stereo.words[0] as f64,
            self.stereo.words[1] as f64,
            self.p[0],
            self.t60,
        ]);
        View {
            a: self.x.to_vec(),
            b,
            lines: self.stereo.lines(),
            info: format!("{:.1} Hz · base T60 {:.2} s", self.p[0], self.t60),
            ..View::default()
        }
    }
}
