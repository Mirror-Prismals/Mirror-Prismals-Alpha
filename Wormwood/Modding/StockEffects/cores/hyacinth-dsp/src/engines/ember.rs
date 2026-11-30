//! 32 interacting fuel cells at 240 Hz. Heat release, vent flow and fracture
//! impulses drive sample-rate turbulence, the tuned body and four room lines.
use super::{Action, Patch, View};
use std::f64::consts::{PI, TAU};
const DEFAULT: [f64; 20] = [
    0.62, 0.6, 0.32, 0.55, 0.55, 0.45, 0.4, 0.72, 0.42, 0.65, 0.3, 0.38, 0.65, 0.22, 0.55, 48., 0.,
    1., 1., 0.,
];
const SMOOTH: [usize; 6] = [7, 8, 9, 10, 13, 14];
const RATIOS: [[f64; 6]; 3] = [
    [1., 1.58, 2.24, 2.92, 3.86, 5.13],
    [1., 2., 3., 4., 5., 6.],
    [1., 2.32, 4.25, 6.63, 9.38, 12.5],
];
fn word(rng: &mut u32) -> u32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *rng = x;
    x
}
fn rand(rng: &mut u32) -> f64 {
    word(rng) as f64 / 4294967296.
}
fn noise(rng: &mut u32) -> f64 {
    word(rng) as f64 / 2147483648. - 1.
}

#[derive(Clone, Copy, Default)]
struct Cell {
    t: f64,
    f: f64,
    w: f64,
    o: f64,
    g: f64,
    charred: f64,
    p: f64,
    stress: f64,
    damage: f64,
    opening: f64,
    grain: f64,
    mix: f64,
    cool: f64,
    hits: u8,
    flash: f64,
    q: f64,
    vent: f64,
    burst: f64,
    pan: [f64; 2],
}
impl Cell {
    fn new(i: usize, t: f64, params: &[f64; 20], rng: &mut u32) -> Self {
        let pan = ((i % 8) as f64 / 7. * 0.86 + 0.07) * PI / 2.;
        Self {
            t,
            f: 0.8 + 0.2 * rand(rng),
            w: params[2] * (0.65 + 0.35 * rand(rng)),
            o: 0.35 + 0.45 * params[1],
            g: 0.025,
            opening: 0.035 + 0.09 * rand(rng),
            grain: 0.7 + 0.65 * rand(rng),
            mix: 1.,
            pan: [pan.cos(), pan.sin()],
            ..Self::default()
        }
    }
}
#[derive(Default, Copy, Clone)]
struct Burst {
    amp: f64,
    age: f64,
    wait: usize,
    decay: f64,
    attack: f64,
    x: f64,
    y: f64,
    c: f64,
    s: f64,
    pan: [f64; 2],
}
#[derive(Default, Copy, Clone)]
struct Mode {
    x: [f64; 2],
    y: [f64; 2],
    cos: f64,
    sin: f64,
    r: f64,
    norm: f64,
    w: f64,
}
pub struct Instrument {
    sr: f64,
    rng: u32,
    seed: u32,
    noise_rng: u32,
    params: [f64; 20],
    cells: [Cell; 32],
    voices: [Burst; 16],
    modes: [Mode; 6],
    delays: [Vec<f32>; 4],
    di: [usize; 4],
    dl: [f64; 4],
    smoothed: [f64; 6],
    q: [f64; 2],
    vent: [f64; 2],
    tq: [f64; 2],
    tv: [f64; 2],
    n: [f64; 2],
    nn: [f64; 2],
    heat: [f64; 2],
    hiss: [f64; 2],
    lp: [f64; 2],
    dc: [f64; 2],
    old: [f64; 2],
    clock: f64,
    count: u64,
    time: f64,
    held: Option<u8>,
    gate: f64,
    peak: f64,
    kick: [f64; 2],
    limit: f64,
    pitch: f64,
    slew: f64,
    dc_r: f64,
    release: f64,
    roar_a: f64,
    hiss_a: f64,
    tone_a: f64,
    bank_note: f64,
    bank_seed: Option<u32>,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        Self::seeded(sr, 0xc1a17e26, DEFAULT)
    }
    fn seeded(sr: f64, seed: u32, params: [f64; 20]) -> Self {
        let mut rng = seed.max(1);
        let cells = std::array::from_fn(|i| {
            let t = 0.62 + 0.4 * rand(&mut rng);
            Cell::new(i, t, &params, &mut rng)
        });
        let mut instrument = Self {
            sr,
            rng,
            seed,
            noise_rng: if seed ^ 0x9e3779b9 == 0 {
                7
            } else {
                seed ^ 0x9e3779b9
            },
            params,
            cells,
            voices: [Burst::default(); 16],
            modes: [Mode::default(); 6],
            delays: [0.0311, 0.0371, 0.0419, 0.0497].map(|t| vec![0.; (t * sr).round() as usize]),
            di: [0; 4],
            dl: [0.; 4],
            smoothed: SMOOTH.map(|i| params[i]),
            q: [0.; 2],
            vent: [0.; 2],
            tq: [0.; 2],
            tv: [0.; 2],
            n: [0.; 2],
            nn: [0.; 2],
            heat: [0.; 2],
            hiss: [0.; 2],
            lp: [0.; 2],
            dc: [0.; 2],
            old: [0.; 2],
            clock: 1.,
            count: 0,
            time: 0.,
            held: None,
            gate: 0.,
            peak: 0.,
            kick: [0.; 2],
            limit: 1.,
            pitch: params[15],
            slew: 1. - (-1. / (sr * 0.012)).exp(),
            dc_r: (-TAU * 18. / sr).exp(),
            release: 1. - (-1. / (sr * 0.16)).exp(),
            roar_a: 0.,
            hiss_a: 0.,
            tone_a: 0.,
            bank_note: params[15],
            bank_seed: None,
        };
        instrument.coefficients();
        instrument
    }
    pub(super) fn graph_pitch(&self) -> (f64, f64) {
        (self.params[15], self.bank_note)
    }
    pub(super) fn detach_pitch(&mut self, played: f64, nominal: f64) {
        self.params[15] = played;
        self.bank_note = nominal;
    }
    pub fn configure(&mut self, p: Patch) {
        if self.bank_seed.is_none() && self.time == 0. {
            let initial = std::array::from_fn(|i| p.values[i]);
            if self.params != initial || self.seed != p.seed[0].max(1) {
                *self = Self::seeded(self.sr, p.seed[0].max(1), initial);
            }
            self.bank_seed = Some(p.seed[0]);
            return;
        }
        let delta = p.values[2] - self.params[2];
        if delta != 0. {
            for c in &mut self.cells {
                c.w = (c.w + delta * 0.8).clamp(0., 1.);
            }
        }
        let old_note = self.params[15];
        self.params.copy_from_slice(&p.values[..20]);
        if p.values[15] == self.bank_note {
            self.params[15] = old_note;
        }
        self.bank_note = p.values[15];
        if self.bank_seed != Some(p.seed[0]) {
            self.bank_seed = Some(p.seed[0]);
            self.fuel(p.seed[0]);
        }
    }
    fn fuel(&mut self, seed: u32) {
        self.rng = seed.max(1);
        self.seed = self.rng;
        for (i, c) in self.cells.iter_mut().enumerate() {
            let t = 0.65 + 0.35 * rand(&mut self.rng);
            *c = Cell::new(i, t, &self.params, &mut self.rng);
        }
        self.count = 0;
    }
    fn stoke(&mut self, index: Option<usize>) {
        for (i, c) in self.cells.iter_mut().enumerate() {
            if index.map_or(true, |j| j == i) && c.f + c.charred > 0.02 {
                c.t = (c.t + 0.45).min(2.4);
                c.o = (c.o + 0.25).min(1.);
            }
        }
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::NewSeed => self.fuel(self.seed.wrapping_mul(1664525).wrapping_add(1013904223)),
            Action::Reset | Action::Clear => self.fuel(p.seed[0]),
            Action::Trigger(v) => self.stoke(if v.is_finite() && (0.0..32.0).contains(&v) {
                Some(v as usize)
            } else {
                None
            }),
            Action::Note(note, true, _) => {
                self.params[15] = note as f64;
                self.held = Some(note);
                self.kick[0] += 0.3;
                self.kick[1] += 0.3;
                self.stoke(Some(note as usize * 7 % 32));
            }
            Action::Note(note, false, _) if self.held == Some(note) => self.held = None,
            Action::Quiet => self.held = None,
            _ => {}
        }
    }
    fn fracture(&mut self, i: usize) {
        let c = &mut self.cells[i];
        let energy = ((c.p + 0.6 * c.stress) * (0.5 + 0.5 * c.f)).clamp(0.08, 1.7);
        let index = self
            .voices
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.amp.total_cmp(&b.amp))
            .unwrap()
            .0;
        let hz = 170. + 1700. * rand(&mut self.rng) * rand(&mut self.rng);
        let (s, cos) = (TAU * hz / self.sr).sin_cos();
        self.voices[index] = Burst {
            amp: 0.24 * energy,
            age: 0.,
            wait: (rand(&mut self.rng) * self.sr / 240.) as usize,
            decay: (-1. / (self.sr * (0.003 + 0.017 * energy))).exp(),
            attack: (self.sr * 0.00025).max(3.),
            x: 0.,
            y: 1.,
            c: cos,
            s,
            pan: c.pan,
        };
        for ch in 0..2 {
            self.kick[ch] += energy * c.pan[ch] * 0.11;
        }
        c.burst += c.p * 0.88;
        c.p *= 0.12;
        c.stress *= 0.25;
        c.opening = (c.opening + 0.14 + 0.16 * energy).min(1.);
        c.damage = (c.damage + 0.09).min(0.98);
        c.cool = 0.25 + 0.35 * rand(&mut self.rng);
        c.hits += 1;
        c.flash = 1.;
        self.count += 1;
    }
    fn step(&mut self, dt: f64) {
        let p = &self.params;
        let temps = self.cells.map(|c| c.t);
        let mut heat = [0.; 2];
        let mut vent = [0.; 2];
        let p = *p;
        for i in 0..32 {
            let mut sum = 0.;
            let mut n = 0.;
            if i % 8 > 0 {
                sum += temps[i - 1];
                n += 1.;
            }
            if i % 8 < 7 {
                sum += temps[i + 1];
                n += 1.;
            }
            if i >= 8 {
                sum += temps[i - 8];
                n += 1.;
            }
            if i < 24 {
                sum += temps[i + 8];
                n += 1.;
            }
            let neighbor = sum / n;
            let c = &mut self.cells[i];
            if p[17] >= 0.5 && c.f < 0.055 && c.g < 0.02 {
                *c = Cell::new(i, (neighbor * 0.8).max(0.55), &p, &mut self.rng);
            }
            c.mix += (0.55 + rand(&mut self.rng) * 0.9 - c.mix) * (1. - (-dt * 7.).exp());
            let oxygen = (p[1] * (0.3 + 0.7 * c.opening) * c.mix).clamp(0., 1.);
            c.o = (c.o + dt * ((oxygen - c.o) * 3.5)).clamp(0., 1.);
            let active = (c.t - 0.32).max(0.);
            let evap = (c.w / dt).min(c.w * active * (0.18 + 0.42 * p[0]));
            let pyro = (c.f / dt).min(c.f * active * (0.025 + 0.055 * p[0]) * (0.65 + 0.7 * p[3]));
            let burn = (c.g / dt).min(c.g * c.o * (1. + 3. * c.opening) * active * 2.2);
            let ember = (c.charred / dt).min(c.charred * c.o * active * 0.14);
            let gas_leak = c.g * (0.08 + 1.1 * c.opening);
            c.w = (c.w - evap * dt).max(0.);
            c.f = (c.f - pyro * dt).max(0.);
            c.g = (c.g + dt * (pyro * (0.8 + 1.2 * p[3]) - burn - gas_leak)).max(0.);
            c.charred = (c.charred + dt * (pyro * 0.28 - ember)).clamp(0., 1.);
            c.o = (c.o - dt * (burn * 0.8 + ember * 0.3)).max(0.);
            c.q = burn * 4.6 + ember * 2.5;
            let leak = c.p * (0.065 + 3.5 * c.opening);
            c.vent = leak * 0.16 + gas_leak * 0.4 + evap * 0.25 + c.burst * 0.6;
            c.burst *= (-dt * 7.).exp();
            c.p = (c.p + dt * (evap * 3.4 + pyro * (3. + 5. * p[3]) - leak)).clamp(0., 3.);
            c.stress =
                (c.stress + dt * (0.08 * active + 0.3 * evap - 0.18 * c.stress)).clamp(0., 1.5);
            c.damage = (c.damage + dt * (pyro * 0.35 + 0.012 * active)).clamp(0., 0.98);
            let heater = p[0] * p[0] * 0.65 * (0.25 + c.f);
            c.t = (c.t
                + dt * (heater + c.q * 0.9 - evap * 1.25 - (0.19 + 0.08 * p[1]) * c.t
                    + (0.1 + 1.3 * p[5]) * (neighbor - c.t)))
                .clamp(0., 2.4);
            c.cool = (c.cool - dt).max(0.);
            c.flash *= (-dt * 8.).exp();
            let threshold = (0.32 + 1.05 * p[4]) * c.grain * (1. - 0.62 * c.damage);
            if c.p + c.stress > threshold && c.cool == 0. && c.hits < 6 && c.f > 0.06 {
                self.fracture(i);
            }
            let c = &self.cells[i];
            for ch in 0..2 {
                heat[ch] += c.q * c.pan[ch];
                vent[ch] += c.vent * c.pan[ch];
            }
        }
        self.tq = heat.map(|v| v / 8.);
        self.tv = vent.map(|v| v / 8.);
        self.time += dt;
    }
    fn coefficients(&mut self) {
        let p = &self.params;
        self.pitch += (p[15] - self.pitch) * 0.22;
        let root = 440. * 2f64.powf((self.pitch - 69.) / 12.);
        for (i, m) in self.modes.iter_mut().enumerate() {
            let ratio = RATIOS[(p[16].round() as usize).min(2)][i];
            let f = (root * ratio).min(self.sr * 0.43);
            (m.sin, m.cos) = (TAU * f / self.sr).sin_cos();
            let decay = (0.045 + p[11] * p[11] * 3.8) / ratio.sqrt();
            m.r = (-1. / (self.sr * decay)).exp();
            m.norm = (1. - m.r * m.r).sqrt();
            m.w = 1. / (1. + 0.5 * i as f64);
        }
        self.roar_a = 1. - (-TAU * (180. + 1500. * p[1]) / self.sr).exp();
        self.hiss_a = 1. - (-TAU * 1300. / self.sr).exp();
        self.tone_a = 1. - (-TAU * (450. * 2f64.powf(p[12] * 4.7)) / self.sr).exp();
    }
    pub fn sample(&mut self, _p: Patch) -> [f64; 2] {
        self.clock += 240. / self.sr;
        if self.clock >= 1. {
            self.clock -= 1.;
            self.coefficients();
            if self.params[19] < 0.5 {
                let dt = 0.25 * 2f64.powf(self.params[6] * 5.) / 240.;
                let steps = (dt / 0.01).ceil() as usize;
                for _ in 0..steps {
                    self.step(dt / steps as f64);
                }
            }
        }
        for (j, &k) in SMOOTH.iter().enumerate() {
            self.smoothed[j] += self.slew * (self.params[k] - self.smoothed[j]);
        }
        let [crackle, hiss_mix, roar_mix, body_mix, space, level] = self.smoothed;
        let mut hiss = [0.; 2];
        let mut roar = [0.; 2];
        let mut excitation = [0.; 2];
        for ch in 0..2 {
            self.q[ch] += self.slew * (self.tq[ch] - self.q[ch]);
            self.vent[ch] += self.slew * (self.tv[ch] - self.vent[ch]);
            let random = noise(&mut self.noise_rng);
            self.n[ch] += self.roar_a * (random - self.n[ch]);
            self.nn[ch] += self.roar_a * (self.n[ch] - self.nn[ch]);
            let heat = self.q[ch] * (1. + 0.8 * self.nn[ch]);
            roar[ch] = (heat - self.heat[ch]) * self.sr / 1700.;
            self.heat[ch] = heat;
            self.hiss[ch] += self.hiss_a * (random - self.hiss[ch]);
            hiss[ch] = (random - self.hiss[ch]) * self.vent[ch].sqrt() * 0.2;
            excitation[ch] = roar[ch] * 0.4 + hiss[ch] * 0.25 + random * self.q[ch].sqrt() * 0.065;
        }
        let mut pop = [0.; 2];
        let mut body = [0.; 2];
        for v in &mut self.voices {
            if v.amp <= 0.00003 {
                continue;
            }
            if v.wait > 0 {
                v.wait -= 1;
                continue;
            }
            let x = v.x;
            v.x = v.c * x - v.s * v.y;
            v.y = v.s * x + v.c * v.y;
            v.age += 1.;
            let burst =
                v.amp * (v.age / v.attack).min(1.) * (0.6 * noise(&mut self.noise_rng) + 0.4 * v.x);
            v.amp *= v.decay;
            for ch in 0..2 {
                pop[ch] += burst * v.pan[ch];
            }
        }
        for m in &mut self.modes {
            for ch in 0..2 {
                let x = m.x[ch];
                m.x[ch] = m.r * (m.cos * x - m.sin * m.y[ch])
                    + (excitation[ch] * m.norm + self.kick[ch]) * m.w;
                m.y[ch] = m.r * (m.sin * x + m.cos * m.y[ch]);
                body[ch] += m.y[ch];
            }
        }
        self.kick.fill(0.);
        let mut out = [0.; 2];
        for ch in 0..2 {
            let x = (pop[ch] * crackle * 2.5 + hiss[ch] * hiss_mix + roar[ch] * roar_mix * 1.9)
                * (1. - 0.8 * body_mix)
                + body[ch] * body_mix * 0.6;
            self.lp[ch] += self.tone_a * (x - self.lp[ch]);
            out[ch] = self.lp[ch];
        }
        for i in 0..4 {
            self.dl[i] += 0.3 * (self.delays[i][self.di[i]] as f64 - self.dl[i]);
        }
        let [u, v, w, z] = self.dl;
        for (i, val) in [u + v + w + z, u - v + w - z, u + v - w - z, u - v - w + z]
            .into_iter()
            .enumerate()
        {
            self.delays[i][self.di[i]] = (out[i % 2] * 0.23 + 0.36 * val) as f32;
            self.di[i] = (self.di[i] + 1) % self.delays[i].len();
        }
        out[0] += (u + w) * space;
        out[1] += (v + z) * space;
        let gate = if self.params[18] >= 0.5 || self.held.is_some() {
            1.
        } else {
            0.
        };
        self.gate += self.slew * (gate - self.gate);
        let gain = level * level * 1.8 * self.gate;
        for ch in 0..2 {
            self.dc[ch] = out[ch] - self.old[ch] + self.dc_r * self.dc[ch];
            self.old[ch] = out[ch];
            out[ch] = self.dc[ch] * gain;
        }
        let peak = out[0].abs().max(out[1].abs());
        let target = if peak > 0.88 { 0.88 / peak } else { 1. };
        self.limit = if target < self.limit {
            target
        } else {
            self.limit + self.release * (target - self.limit)
        };
        for x in &mut out {
            *x *= self.limit;
            if !x.is_finite() {
                *x = 0.;
            }
            self.peak = self.peak.max(x.abs());
        }
        out
    }
    pub(super) fn mean_heat(&self) -> f64 {
        self.cells.iter().map(|c| c.t).sum::<f64>() / (32. * 2.4)
    }
    pub fn view(&mut self) -> View {
        let cells = self
            .cells
            .iter()
            .flat_map(|c| [c.t, c.f, c.w, c.p, c.damage, c.q, c.flash])
            .collect();
        let avg = |f: fn(&Cell) -> f64| self.cells.iter().map(f).sum::<f64>() / 32. * 100.;
        let info = format!(
            "Heat {:.0}% · Fuel {:.0}% · Water {:.0}% · {} fractures",
            avg(|c| c.t / 2.4),
            avg(|c| c.f),
            avg(|c| c.w),
            self.count
        );
        let peak = std::mem::take(&mut self.peak);
        View {
            a: cells,
            b: vec![self.count as f64, self.seed as f64, self.time, peak],
            info,
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::Engine;
    #[test]
    fn matches_seeded_worklet_fractures_and_stereo_output() {
        let mut p = Patch::new(Engine::Ember);
        let mut ember = Instrument::new(48000.);
        ember.configure(p);
        for b in 0..800 {
            match b {
                3 => {
                    p.values[2] = 0.9;
                    p.values[6] = 1.;
                    p.values[4] = 0.2;
                    ember.configure(p);
                }
                8 => ember.action(Action::Trigger(-1.), p),
                48 => ember.action(Action::Note(64, true, 1.), p),
                60 => ember.action(Action::Note(64, false, 0.), p),
                100 | 155 => {
                    p.values[19] = if b == 100 { 1. } else { 0. };
                    ember.configure(p);
                }
                _ => {}
            }
            for i in 0..128 {
                let out = ember.sample(p);
                if i != 91 {
                    continue;
                }
                let expect = match b {
                    0 => [0.000707047293, 0.001062189229],
                    5 => [-0.010672478937, 0.009648452513],
                    16 => [0.002895604586, 0.006377307232],
                    80 => [-0.029871491715, 0.109057284892],
                    112 => [0.066432900727, 0.117276154459],
                    350 => [-0.231896802783, 0.095089428127],
                    799 => [0.090231157839, 0.036162637174],
                    _ => continue,
                };
                for ch in 0..2 {
                    assert!(
                        (out[ch] - expect[ch]).abs() < 3e-7,
                        "block {b}: {out:?} != {expect:?}"
                    );
                }
            }
        }
        assert_eq!(ember.count, 181);
        assert!((ember.cells[2].t - 1.3058082271941134).abs() < 1e-9);
    }
}
