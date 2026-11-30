//! CONTACT: two hysteretic pins, charge breakdown and a pair of resonant modes per voice.
use super::{Action, Lowpass, Patch, View};
use std::f64::consts::{PI, TAU};
const DEFAULT: [f64; 12] = [
    0.72, 0.62, 0.28, 0.56, 0.48, 0.08, 0.33, 0.66, 0.34, 0.22, 0.65, 0.,
];
const MATERIALS: [[f64; 4]; 3] = [
    [2.01, 1.0, 0.025, 1.0],
    [2.76, 1.12, 0.09, 1.55],
    [1.5, 0.83, 0.18, 0.62],
];
fn smooth(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn soft(x: f64) -> f64 {
    x / (1. + x.abs())
}
#[derive(Default)]
struct Mode {
    s1: f64,
    s2: f64,
    g: f64,
    k: f64,
    a: f64,
}
impl Mode {
    fn tune(&mut self, f: f64, sr: f64, q: f64) {
        self.g = (PI * f.min(sr * 0.18) / sr).tan();
        self.k = 1. / q;
        self.a = 1. / (1. + self.g * (self.g + self.k));
    }
    fn step(&mut self, x: f64) -> f64 {
        let b = self.a * (self.s1 + self.g * (x - self.s2));
        let l = self.s2 + self.g * b;
        self.s1 = 2. * b - self.s1;
        self.s2 = 2. * l - self.s2;
        self.k * b
    }
}
struct Voice {
    id: u16,
    freq: f64,
    phase: f64,
    env: f64,
    gate: bool,
    steal: bool,
    seed: u32,
    closed: [bool; 2],
    contact: f64,
    target: f64,
    reservoir: f64,
    q: f64,
    arc: f64,
    cool: f64,
    speck: f64,
    modes: [Mode; 2],
    serial: u32,
    pan: f64,
    attack: f64,
    contact_speed: f64,
    arc_rate: f64,
}
impl Voice {
    fn new(id: u16, n: u8, os: f64, serial: u32) -> Self {
        Self {
            id,
            freq: super::stereo_state::hz(n),
            phase: 0.,
            env: 0.,
            gate: true,
            steal: false,
            seed: 0x9e3779b9 ^ (u32::from(n) * 7919) ^ serial.wrapping_mul(104729),
            closed: [false; 2],
            contact: 0.,
            target: 0.,
            reservoir: 0.,
            q: 0.,
            arc: 0.,
            cool: 0.,
            speck: 0.,
            modes: Default::default(),
            serial,
            pan: ((n % 7) as f64 - 3.) * 0.035,
            attack: 1. - (-1. / (os * 0.006)).exp(),
            contact_speed: 1. - (-1. / (os * 0.0007)).exp(),
            arc_rate: 0.,
        }
    }
    fn noise(&mut self) -> f64 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x as f64 / 2147483648. - 1.
    }
}
pub struct Instrument {
    sr: f64,
    os: f64,
    p: [f64; 12],
    target: [f64; 12],
    voices: Vec<Voice>,
    serial: u32,
    tick: u64,
    lfo: f64,
    jitter: f64,
    depth: f64,
    area: f64,
    charge: f64,
    flash: f64,
    mute: f64,
    mute_target: f64,
    clear_count: usize,
    param_speed: f64,
    dc: f64,
    dx: [f64; 2],
    dy: [f64; 2],
    mute_speed: f64,
    spark_decay: f64,
    noise_k: f64,
    echo_k: f64,
    lp: [[Lowpass; 2]; 2],
    delays: [Vec<f32>; 2],
    index: [usize; 2],
    echo: [f64; 2],
    tone: [f64; 2],
    mat: [f64; 4],
    presence: f64,
    seated: f64,
    release: f64,
    fast_release: f64,
    arc_decay: f64,
    tone_k: f64,
    drive: f64,
    threshold: f64,
    drone: bool,
    last_note: u8,
    hold: bool,
    latched: [bool; 128],
}
impl Instrument {
    fn filters(sr: f64) -> [[Lowpass; 2]; 2] {
        std::array::from_fn(|_| [0.541196, 1.306563].map(|q| Lowpass::new(sr * 0.42, q, sr * 2.)))
    }
    pub fn new(sr: f64) -> Self {
        let os = 2. * sr;
        let mut s = Self {
            sr,
            os,
            p: DEFAULT,
            target: DEFAULT,
            voices: Vec::with_capacity(8),
            serial: 0,
            tick: 0,
            lfo: 0.,
            jitter: 0.,
            depth: 0.72,
            area: 0.,
            charge: 0.,
            flash: 0.,
            mute: 1.,
            mute_target: 1.,
            clear_count: 0,
            param_speed: 1. - (-32. / (os * 0.012)).exp(),
            dc: (-TAU * 18. / os).exp(),
            dx: [0.; 2],
            dy: [0.; 2],
            mute_speed: 1. - (-1. / (sr * 0.003)).exp(),
            spark_decay: (-1. / (os * 0.015)).exp(),
            noise_k: 1. - (-TAU * 3000. / os).exp(),
            echo_k: 1. - (-TAU * 1333. / sr).exp(),
            lp: Self::filters(sr),
            delays: [0.229, 0.307].map(|t| vec![0.; (sr * t).ceil() as usize]),
            index: [0; 2],
            echo: [0.; 2],
            tone: [0.; 2],
            mat: MATERIALS[0],
            presence: 0.,
            seated: 0.,
            release: 0.,
            fast_release: (-1. / (os * 0.004)).exp(),
            arc_decay: 0.,
            tone_k: 0.,
            drive: 0.,
            threshold: 0.,
            drone: false,
            last_note: 48,
            hold: false,
            latched: [false; 128],
        };
        s.control(true);
        s
    }
    pub fn configure(&mut self, p: Patch) {
        self.target.copy_from_slice(&p.values[..12]);
        if self.serial == 0 {
            self.p = self.target;
            self.control(false);
        }
        let drone = p.values[12] >= 0.5;
        if self.drone != drone {
            self.drone = drone;
            if drone {
                self.on(128, self.last_note)
            } else {
                self.off(128)
            }
        }
    }
    fn on(&mut self, id: u16, n: u8) {
        for v in &mut self.voices {
            if v.id == id {
                v.gate = false;
                v.steal = true;
            }
        }
        if self.voices.iter().filter(|v| v.gate).count() >= 6 {
            let v = self
                .voices
                .iter_mut()
                .filter(|v| v.gate)
                .min_by(|a, b| a.env.total_cmp(&b.env).then(a.serial.cmp(&b.serial)))
                .unwrap();
            v.gate = false;
            v.steal = true;
        }
        if self.voices.len() >= 8 {
            let i = (0..self.voices.len())
                .min_by(|&a, &b| self.voices[a].env.total_cmp(&self.voices[b].env))
                .unwrap();
            self.voices.remove(i);
        }
        self.serial = self.serial.wrapping_add(1);
        self.voices
            .push(Voice::new(id, n.clamp(24, 96), self.os, self.serial));
        self.control(false);
        self.mute_target = 1.;
        self.clear_count = 0;
    }
    fn off(&mut self, id: u16) {
        for v in &mut self.voices {
            if v.id == id {
                v.gate = false;
            }
        }
    }
    fn stop(&mut self) {
        for v in &mut self.voices {
            v.gate = false;
            v.steal = true;
        }
        self.latched.fill(false);
        self.mute_target = 0.;
        self.clear_count = (self.sr * 0.035).ceil() as usize;
    }
    pub fn action(&mut self, a: Action, _p: Patch) {
        match a {
            Action::Note(n, true, _) if n < 128 => {
                self.last_note = n;
                if self.drone {
                    self.on(128, n);
                }
                if self.hold && self.latched[n as usize] {
                    self.latched[n as usize] = false;
                    self.off(n.into())
                } else {
                    self.latched[n as usize] = self.hold;
                    self.on(n.into(), n);
                }
            }
            Action::Note(n, false, _) if n < 128 => {
                if !self.latched[n as usize] {
                    self.off(n.into());
                }
            }
            Action::Hold(on) => {
                self.hold = on;
                if !on {
                    for n in 0..128 {
                        if self.latched[n] {
                            self.off(n as u16);
                        }
                    }
                    self.latched.fill(false);
                }
            }
            Action::Trigger(_) => self.on(128, self.last_note),
            Action::Quiet | Action::Reset | Action::Clear => self.stop(),
            _ => {}
        }
    }
    fn control(&mut self, advance: bool) {
        if advance {
            for i in 0..12 {
                self.p[i] += self.param_speed * (self.target[i] - self.p[i]);
            }
            self.lfo = (self.lfo + 32. / self.os * (0.08 * 150.0f64.powf(self.p[6]))) % 1.;
            let t = self.tick as f64 / self.os;
            self.jitter +=
                self.param_speed * ((t * 16.608 + (t * 2.976).sin()).sin() - self.jitter);
        }
        let p = self.p;
        self.mat = MATERIALS[(self.target[11].round() as usize).min(2)];
        let d = (p[0]
            + p[5] * 0.26 * ((TAU * self.lfo).sin() + 0.25 * (TAU * self.lfo * 2. + 0.7).sin()))
        .clamp(0., 1.);
        self.depth = d;
        self.presence = smooth(0.045, 0.16, d);
        self.seated = smooth(0.48, 0.92, d);
        self.area = 0.;
        self.release = (-6.907755 / (self.os * (0.035 + 2.8 * p[8] * p[8]))).exp();
        self.arc_decay = (-1. / (self.os * (0.0007 + 0.0045 * p[4]) * self.mat[3])).exp();
        self.tone_k = 1. - (-TAU * (450. * 28.0f64.powf(p[7])) / self.sr).exp();
        self.drive = 0.75 + 5. * p[3];
        self.threshold = (0.86 - 0.58 * d + 0.1 * p[2]) * self.mat[1];
        for v in &mut self.voices {
            let pins: [f64; 2] = std::array::from_fn(|i| {
                let j = i as f64;
                let rough = 0.62 * (d * (83. + j * 14.) + j * 1.9).sin()
                    + 0.27 * (d * (211. - j * 18.) + 2.1).sin();
                let z = d
                    - (0.43 + 0.035 * j - 0.12 * p[1]
                        + 0.11 * p[2] * rough
                        + 0.025 * p[2] * self.jitter);
                let h = 0.007 + 0.023 * p[1];
                if z > h || d > 0.86 {
                    v.closed[i] = true;
                }
                if z < -h || d < 0.07 {
                    v.closed[i] = false;
                }
                if v.closed[i] {
                    0.2 + 0.8 * smooth(-0.04, 0.44, z)
                } else {
                    0.
                }
            });
            v.target = 2. * pins[0] * pins[1] / (pins[0] + pins[1] + 1e-9);
            self.area += v.target;
            v.modes[0].tune(v.freq, self.os, 1.3 + 15. * p[4]);
            v.modes[1].tune(v.freq * self.mat[0], self.os, 1.5 + 22. * p[4]);
            v.arc_rate = v.freq * (0.4 + 2.8 * p[3]) / self.os;
        }
        self.area /= self.voices.len().max(1) as f64;
    }
    fn substep(&mut self) -> [f64; 2] {
        let tick = self.tick;
        self.tick += 1;
        if tick & 31 == 0 {
            self.control(true);
        }
        let p = self.p;
        let os = self.os;
        let mut out = [0.; 2];
        let mut reservoir = 0.;
        for v in &mut self.voices {
            v.env = if v.gate {
                v.env + (1. - v.env) * v.attack
            } else {
                v.env
                    * if v.steal {
                        self.fast_release
                    } else {
                        self.release
                    }
            };
            if v.env < 0.000001 && !v.gate {
                continue;
            }
            v.contact += (v.target - v.contact) * v.contact_speed;
            v.reservoir += (self.presence * (0.18 + 0.82 * v.contact) * (1. - v.reservoir) * 24.
                - (1. - v.contact) * v.reservoir * 8.)
                / os;
            v.reservoir = v.reservoir.clamp(0., 1.);
            reservoir += v.reservoir;
            v.q += v.arc_rate * (1. - v.contact) * (1. - v.q) - v.contact * v.q * 90. / os;
            v.arc *= self.arc_decay;
            v.cool -= 1.;
            if self.presence > 0. && self.depth < 0.84 && v.q > self.threshold && v.cool <= 0. {
                v.q *= 0.16;
                v.arc = (v.arc + 0.6 + 0.4 * p[3]).min(1.);
                v.cool = os / (v.freq * 5. + 80.);
                self.flash = 1.;
            }
            if self.presence == 0. {
                v.q = 0.;
                v.arc = 0.;
            }
            v.phase = (v.phase + v.freq / os) % 1.;
            let ph = TAU * v.phase;
            let carrier = ((ph + 0.5 * (1. - self.seated) * (1. - v.reservoir) * (2. * ph).sin())
                .sin()
                + 0.13 * (2. * ph + self.mat[2]).sin())
                / 1.13;
            let bias = self.mat[2] + p[2] * 0.13 * (1. - self.seated);
            let dr = self.drive * (1. + 0.8 * (1. - self.seated));
            let colored = (soft(dr * (carrier + bias)) - soft(dr * bias)) * (1. + 1. / dr);
            let current = v.contact
                * (0.6 + 0.4 * v.reservoir)
                * ((1. - 0.65 * self.seated) * colored + 0.65 * self.seated * carrier);
            let noise = v.noise();
            v.speck += self.noise_k * (noise - v.speck);
            let arc = v.arc
                * (0.8 * carrier + 0.22 * (noise - v.speck))
                * (0.3 + 0.7 * p[3])
                * (1. - 0.7 * v.contact);
            let ex = (current + arc) * self.presence;
            let a = v.modes[0].step(ex);
            let b = v.modes[1].step(ex);
            let direct = ex * (0.9 - 0.35 * p[4]);
            let ring = p[4] * (a * 1.6 + b * 1.2);
            let body = (direct + ring) * v.env;
            let side = (a - b) * p[4] * 0.25 * v.env;
            out[0] += body * (1. - v.pan) + side;
            out[1] += body * (1. + v.pan) - side;
        }
        self.charge = reservoir / self.voices.len().max(1) as f64;
        self.flash *= self.spark_decay;
        for ch in 0..2 {
            let x = soft(out[ch] * 0.36);
            self.dy[ch] = x - self.dx[ch] + self.dc * self.dy[ch];
            self.dx[ch] = x;
            out[ch] = self.lp[ch].iter_mut().fold(self.dy[ch], |x, f| f.sample(x));
        }
        out
    }
    pub fn sample(&mut self, _p: Patch) -> [f64; 2] {
        self.substep();
        let x = self.substep();
        let mut e = [0.; 2];
        for ch in 0..2 {
            self.tone[ch] += self.tone_k * (x[ch] - self.tone[ch]);
            e[ch] = f64::from(self.delays[ch][self.index[ch]]);
            self.echo[ch] += self.echo_k * (e[ch] - self.echo[ch]);
        }
        self.mute += (self.mute_target - self.mute) * self.mute_speed;
        let gain = self.p[10] * 0.9 * self.mute;
        let out = std::array::from_fn(|ch| {
            self.delays[ch][self.index[ch]] = (self.tone[ch] + self.echo[1 - ch] * 0.32) as f32;
            self.index[ch] = (self.index[ch] + 1) % self.delays[ch].len();
            ((self.tone[ch] + e[ch] * self.p[9] * 0.55) * gain).clamp(-0.94, 0.94)
        });
        if self.clear_count > 0 {
            self.clear_count -= 1;
            if self.clear_count == 0 {
                self.voices.clear();
                for d in &mut self.delays {
                    d.fill(0.);
                }
                self.echo = [0.; 2];
                self.tone = [0.; 2];
                self.dx = [0.; 2];
                self.dy = [0.; 2];
                self.lp = Self::filters(self.sr);
                self.mute = 0.;
                self.flash = 0.;
            }
        }
        // Worklet quantum ends every 128 host frames in the source.
        if self.tick & 255 == 0 {
            self.voices.retain(|v| v.gate || v.env > 0.000001);
        }
        out
    }
    pub fn view(&self) -> View {
        let state = if self.voices.is_empty() {
            "Ready"
        } else if self.depth < 0.06 {
            "Disconnected"
        } else if self.area > 0.65 {
            "Seated"
        } else if self.area > 0.05 {
            "Contact"
        } else {
            "Arc gap"
        };
        View {
            a: vec![
                self.depth,
                self.area,
                self.charge,
                self.flash,
                self.voices.len() as f64,
            ],
            info: format!(
                "{state} · charge {:.0}% · depth {:.0}%",
                100. * self.charge,
                100. * self.depth
            ),
            ..View::default()
        }
    }
}
