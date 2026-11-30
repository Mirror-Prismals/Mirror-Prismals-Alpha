//! Literal ports of Thermoacoustic Tube, Excitable Ring and Soliton Racetrack.
use super::{dc, protect, Action, Patch, View};
use std::f64::consts::{PI, TAU};
#[derive(Clone)]
pub struct Tube {
    pub p: [f64; 6],
    pub v: [f64; 6],
    c: [f64; 6],
    s: [f64; 6],
    damp: [f64; 6],
    hs: [f64; 6],
    hc: [f64; 6],
    left: [f64; 6],
    right: [f64; 6],
    q: [f64; 8],
    omega: f64,
    thermal: f64,
    mean_alpha: f64,
    temp_alpha: f64,
    meter_alpha: f64,
    pub temp: f64,
    flow: f64,
    pub work: f64,
    pub release: f64,
    lag1: f64,
    lag2: f64,
    mean: f64,
    pub energy: f64,
}
impl Tube {
    fn new() -> Self {
        let mut x = Self {
            p: [0.; 6],
            v: [0.; 6],
            c: [0.; 6],
            s: [0.; 6],
            damp: [0.; 6],
            hs: [0.; 6],
            hc: [0.; 6],
            left: [0.; 6],
            right: [0.; 6],
            q: [140., 0.8, 0.24, 0.1, 1.4, 0.018, 0.12, 1.],
            omega: 0.,
            thermal: 0.,
            mean_alpha: 0.,
            temp_alpha: 0.,
            meter_alpha: 0.,
            temp: 0.,
            flow: 0.,
            work: 0.,
            release: 0.,
            lag1: 0.,
            lag2: 0.,
            mean: 0.,
            energy: 0.,
        };
        x.reset(false);
        x
    }
    fn update(&mut self) {
        self.omega = TAU * self.q[0];
        for j in 0..6 {
            let n = (j + 1) as f64;
            let h = self.omega * n / (2. * 24000.);
            self.c[j] = h.cos();
            self.s[j] = h.sin();
            self.damp[j] = (-self.omega * self.q[5] * (0.7 + 0.32 * n * n) / (2. * 24000.)).exp();
            self.hs[j] = (PI * n * self.q[2]).sin() * (-0.008 * n * n).exp();
            self.hc[j] = (PI * n * self.q[2]).cos();
            self.left[j] = (PI * n * 0.29).sin();
            self.right[j] = (PI * n * 0.72).sin();
        }
        self.thermal = 1. - (-self.q[0] / (self.q[3] * 24000.)).exp();
        self.mean_alpha = 1. - (-self.omega * 0.012 / 24000.).exp();
        self.temp_alpha = 1. - (-1. / (self.q[4] * 24000.)).exp();
        self.meter_alpha = 1. - (-1. / (0.08f64 * 24000.)).exp();
    }
    fn reset(&mut self, cold: bool) {
        self.p.fill(0.);
        self.v.fill(0.);
        self.p[0] = 0.001;
        self.v[1] = 0.0003;
        self.temp = if cold { 0. } else { self.q[1] };
        self.flow = 0.;
        self.work = 0.;
        self.release = 0.;
        self.energy = 0.;
        self.lag1 = self.temp * 1.04f64.powf(0.25);
        self.lag2 = self.lag1;
        self.mean = self.lag1;
        self.update();
    }
    fn follow(&mut self, p: Patch) {
        let a = 1. - (-32. / (24000. * 0.025f64)).exp();
        for i in 0..6 {
            self.q[i] += (p.values[i] - self.q[i]) * a;
        }
        self.q[7] = p.values[7];
        self.update();
    }
    pub fn tick(&mut self) -> [f64; 2] {
        let mut e = 0.;
        for j in 0..6 {
            e += 0.5 * (self.p[j].powi(2) + self.v[j].powi(2));
        }
        let nl = (-self.omega * 0.003 * e / (2. * 24000.)).exp();
        let mut velocity = 0.;
        for j in 0..6 {
            let a = self.p[j];
            let b = self.v[j];
            let d = self.damp[j] * nl;
            self.p[j] = (self.c[j] * a + self.s[j] * b) * d;
            self.v[j] = (-self.s[j] * a + self.c[j] * b) * d;
            velocity += self.v[j] * self.hc[j];
        }
        self.flow += self.meter_alpha * (velocity * velocity - self.flow);
        let power = if self.q[7] > 0.5 { self.q[1] } else { 0. };
        self.temp += self.temp_alpha * (power - self.temp * (1. + 0.07 * self.flow));
        self.temp = self.temp.max(0.);
        let desired = self.temp * (0.04 + (1. + velocity).powi(2)).powf(0.25);
        self.lag1 += self.thermal * (desired - self.lag1);
        self.lag2 += self.thermal * (self.lag1 - self.lag2);
        self.mean += self.mean_alpha * (self.lag2 - self.mean);
        self.release = self.lag2 - self.mean;
        let kick = self.omega * 1.8 * self.release / 24000.;
        let mut injected = 0.;
        let mut out = [0.; 2];
        self.energy = 0.;
        for j in 0..6 {
            let dq = kick * self.hs[j];
            injected += self.p[j] * dq + 0.5 * dq * dq;
            self.p[j] += dq;
            let a = self.p[j];
            let b = self.v[j];
            let d = self.damp[j] * nl;
            self.p[j] = (self.c[j] * a + self.s[j] * b) * d;
            self.v[j] = (-self.s[j] * a + self.c[j] * b) * d;
            out[0] += self.p[j] * self.left[j];
            out[1] += self.p[j] * self.right[j];
            self.energy += 0.5 * (self.p[j].powi(2) + self.v[j].powi(2));
        }
        self.work += self.meter_alpha * (injected * 24000. - self.work);
        out
    }
}
#[derive(Clone)]
pub struct Excitable {
    pub u: [f64; 32],
    pub v: [f64; 32],
    pub steps: usize,
}
impl Excitable {
    fn new() -> Self {
        Self {
            u: [0.; 32],
            v: [0.; 32],
            steps: 0,
        }
    }
    fn clear(&mut self) {
        self.u.fill(0.);
        self.v.fill(0.);
        self.steps = 0;
    }
    fn launch(&mut self, at: usize, dir: isize) {
        for k in 0..3 {
            let j = (at as isize + dir * k).rem_euclid(32) as usize;
            self.u[j] = 0.98;
            self.v[j] = 0.;
        }
        for k in 1..=8 {
            let j = (at as isize - dir * k).rem_euclid(32) as usize;
            self.u[j] = 0.;
            self.v[j] = 0.8;
        }
    }
    fn reset(&mut self, p: Patch) {
        self.clear();
        if p.values[7].round() == 1. {
            self.u[0] = 0.03;
            self.u[1] = 0.03;
        } else {
            self.launch(2, 1);
            if p.values[7].round() == 2. {
                self.launch(18, -1);
            }
        }
    }
    pub fn tick(&mut self, p: Patch) {
        let q = p.values;
        let total = q[0] / 12000.;
        let count = (total / 0.016).ceil().max(1.) as usize;
        self.steps = count;
        let h = total / count as f64;
        let mut du = [0.; 32];
        let mut dv = [0.; 32];
        let mut tu = [0.; 32];
        let mut tv = [0.; 32];
        for _ in 0..count {
            for j in 0..32 {
                let x = self.u[j];
                let y = self.v[j];
                let b = q[1] - if j < 2 { 0.24 * q[4] } else { 0. };
                du[j] = 25. * x * (1. - x) * (x - (y + b) / 0.75)
                    + q[3] * (self.u[(j + 31) % 32] + self.u[(j + 1) % 32] - 2. * x);
                dv[j] = q[2] * (x - y);
                tu[j] = x + h * du[j];
                tv[j] = y + h * dv[j];
            }
            for j in 0..32 {
                let x = tu[j];
                let y = tv[j];
                let b = q[1] - if j < 2 { 0.24 * q[4] } else { 0. };
                let f = 25. * x * (1. - x) * (x - (y + b) / 0.75)
                    + q[3] * (tu[(j + 31) % 32] + tu[(j + 1) % 32] - 2. * x);
                self.u[j] += 0.5 * h * (du[j] + f);
                self.v[j] += 0.5 * h * (dv[j] + q[2] * (x - y));
            }
        }
        for j in 0..32 {
            if self.u[j] < 1e-24 {
                self.u[j] = 0.;
            }
            if self.v[j] < 1e-24 {
                self.v[j] = 0.;
            }
        }
    }
    fn read(&self, j: usize, mode: f64) -> f64 {
        match mode.round() as usize {
            1 => self.v[j],
            2 => self.u[j] - self.v[j],
            _ => self.u[j],
        }
    }
}
#[derive(Clone)]
pub struct Toda {
    pub r: [f64; 24],
    pub v: [f64; 24],
    f: [f64; 24],
    pub substeps: usize,
    dirty: bool,
    last_rate: f64,
    last_beta: f64,
}
impl Toda {
    fn new() -> Self {
        Self {
            r: [0.; 24],
            v: [0.; 24],
            f: [0.; 24],
            substeps: 0,
            dirty: true,
            last_rate: -1.,
            last_beta: -1.,
        }
    }
    fn clear(&mut self) {
        self.r.fill(0.);
        self.v.fill(0.);
        self.dirty = true;
    }
    fn pulse(&mut self, k: f64, center: f64, dir: f64, beta: f64) {
        let mut r = [0.; 24];
        let mut v = [0.; 24];
        let b = if beta < 1e-5 { 1. } else { beta.max(0.25) };
        let s = k.sinh();
        let mut mr = 0.;
        let mut mv = 0.;
        for j in 0..24 {
            for image in -1..=1 {
                let z = k * (j as f64 - center + image as f64 * 24.);
                let sech = 1. / z.cosh();
                r[j] -= (s * s * sech * sech).ln_1p();
                v[j] += dir * s * (z.tanh() - (z - k).tanh());
            }
            mr += r[j] / 24.;
            mv += v[j] / 24.;
        }
        self.dirty = true;
        let speed = (mr / 2.).exp();
        for j in 0..24 {
            self.r[j] += (r[j] - mr) / b;
            self.v[j] += (v[j] - mv) * speed / b;
        }
    }
    fn reset(&mut self, p: Patch) {
        self.clear();
        self.pulse(p.values[1], 3., 1., p.values[2]);
        if p.values[6].round() != 0. {
            self.pulse(
                p.values[1] * 0.62,
                14.,
                if p.values[6].round() == 2. { -1. } else { 1. },
                p.values[2],
            );
        }
    }
    pub fn energy(&self, b: f64) -> f64 {
        let mut e = 0.;
        for j in 0..24 {
            let r = self.r[j];
            let pot = if b < 1e-5 {
                0.5 * r * r
            } else {
                ((-b * r).exp_m1() + b * r) / (b * b)
            };
            e += 0.5 * self.v[j].powi(2) + pot;
        }
        e
    }
    pub fn tick(&mut self, p: Patch) -> bool {
        let q = p.values;
        let b = q[2];
        let total = 24. * q[0] / 12000.;
        if self.dirty || q[0] != self.last_rate || b != self.last_beta {
            let bound = if b < 1e-5 {
                1.
            } else {
                (2. * (1. + b * b * self.energy(b))).sqrt()
            };
            self.substeps = (total * bound / 0.14).ceil().max(1.) as usize;
            self.last_rate = q[0];
            self.last_beta = b;
            self.dirty = false;
        }
        if self.substeps > 64 {
            return false;
        }
        for j in 0..24 {
            self.f[j] = if b < 1e-5 {
                -self.r[j]
            } else {
                (-b * self.r[j]).exp_m1() / b
            };
        }
        let h = total / self.substeps as f64;
        let damp = (-q[3] / (2. * 12000. * self.substeps as f64)).exp();
        for _ in 0..self.substeps {
            for j in 0..24 {
                self.v[j] = self.v[j] * damp + 0.5 * h * (self.f[(j + 23) % 24] - self.f[j]);
            }
            for j in 0..24 {
                self.r[j] += h * (self.v[(j + 1) % 24] - self.v[j]);
            }
            for j in 0..24 {
                self.f[j] = if b < 1e-5 {
                    -self.r[j]
                } else {
                    (-b * self.r[j]).exp_m1() / b
                };
            }
            for j in 0..24 {
                self.v[j] = (self.v[j] + 0.5 * h * (self.f[(j + 23) % 24] - self.f[j])) * damp;
            }
        }
        true
    }
    fn read(&self, j: usize, p: Patch) -> f64 {
        match p.values[7].round() as usize {
            1 => self.v[j],
            2 => {
                if p.values[2] < 1e-5 {
                    -self.r[j]
                } else {
                    (-p.values[2] * self.r[j]).exp_m1() / p.values[2]
                }
            }
            _ => -self.r[j],
        }
    }
}
pub struct Field {
    pub kind: usize,
    pub tube: Tube,
    pub ring: Excitable,
    pub toda: Toda,
    sr: f64,
    fraction: f64,
    a: [f64; 2],
    b: [f64; 2],
    old: [f64; 2],
    hp: [f64; 2],
    fade: f64,
    gain: f64,
    pub ticks: u64,
    pub error: bool,
    old_drive: f64,
    old_pickup: f64,
    midi_speed: Option<f64>,
    midi_reference: Option<([u64;24],f64)>,
}
impl Field {
    pub fn new(kind: usize, sr: f64) -> Self {
        let mut x = Self {
            kind,
            tube: Tube::new(),
            ring: Excitable::new(),
            toda: Toda::new(),
            sr,
            fraction: 0.,
            a: [0.; 2],
            b: [0.; 2],
            old: [0.; 2],
            hp: [0.; 2],
            fade: 0.,
            gain: [0.12, 0.16, 0.14][kind],
            ticks: 0,
            error: false,
            old_drive: 0.,
            old_pickup: 0.,
            midi_speed: None,
            midi_reference: None,
        };
        let p = Patch::new(super::Engine::from_index(kind + 6));
        x.action(Action::Reset, p);
        x
    }
    pub(super) fn set_midi_pitch(&mut self,hz:Option<f64>,patch:Patch) {
        let Some(hz)=hz else {self.midi_speed=None;return;};
        let gain=if self.kind==0{6}else if self.kind==1{5}else{4};
        let speed=if self.kind==0{8}else if self.kind==1{6}else{5};
        let mut key=patch.values.map(f64::to_bits);key[gain]=0;key[speed]=0;
        let reference=if let Some((old,frequency))=self.midi_reference.filter(|(k,_)|*k==key) {let _=old;frequency}else{
            let f=calibrated_pitch(self.kind,patch,key);self.midi_reference=Some((key,f));f
        };
        self.midi_speed=Some(hz/reference);
    }
    fn read(&self, p: Patch) -> [f64; 2] {
        match self.kind {
            0 => {
                let mut x = [0.; 2];
                for j in 0..6 {
                    x[0] += self.tube.p[j] * self.tube.left[j];
                    x[1] += self.tube.p[j] * self.tube.right[j];
                }
                x
            }
            1 => [
                self.ring.read(8, p.values[8]),
                self.ring.read(21, p.values[8]),
            ],
            _ => [self.toda.read(2, p), self.toda.read(9, p)],
        }
    }
    fn sync(&mut self, p: Patch) {
        self.b = self.read(p);
        self.a = self.b;
        self.old = if self.kind == 2 { [0.; 2] } else { self.b };
        self.hp = [0.; 2];
        self.fade = 0.;
        self.fraction = 0.;
    }
    pub fn resume(&mut self) {
        self.fade = 0.;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Reset | Action::Cold => {
                match self.kind {
                    0 => {
                        self.tube.q.copy_from_slice(&p.values[..8]);
                        self.tube.reset(matches!(a, Action::Cold));
                    }
                    1 => self.ring.reset(p),
                    _ => self.toda.reset(p),
                }
                self.error = false;
                self.ticks = 0;
                self.sync(p);
            }
            Action::Clear | Action::Quiet => {
                if self.kind == 1 {
                    self.ring.clear();
                } else if self.kind == 2 {
                    self.toda.clear();
                }
                self.error = false;
                self.sync(p);
            }
            Action::Reverse => {
                for v in &mut self.toda.v {
                    *v *= -1.;
                }
                self.sync(p);
            }
            Action::Trigger(at) => {
                if self.error {
                    return;
                }
                match self.kind {
                    0 => {
                        for j in 0..6 {
                            self.tube.p[j] +=
                                0.16 * (PI * (j + 1) as f64 * 0.16).sin() / (j + 1) as f64;
                        }
                    }
                    1 => {
                        if at < 0. {
                            self.ring.launch(2, 1);
                        } else {
                            for k in 0..3 {
                                self.ring.u[(at.round() as usize + k) % 32] = 0.98;
                            }
                        }
                    }
                    _ => {
                        self.toda
                            .pulse(p.values[1], if at < 0. { 3. } else { at }, 1., p.values[2])
                    }
                }
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        if self.error {
            return [0.; 2];
        }
        let q = p.values;
        if self.kind == 1 {
            if q[4] > 0. && self.old_drive == 0. && self.ring.u[0] < 1e-8 {
                self.ring.u[0] = 0.001;
                self.ring.u[1] = 0.001;
            }
            self.old_drive = q[4];
            if q[8] != self.old_pickup {
                self.sync(p);
                self.old_pickup = q[8];
            }
        }
        let base = if self.kind == 0 { 24000. } else { 12000. };
        let speed = q[if self.kind == 0 {
            8
        } else if self.kind == 1 {
            6
        } else {
            5
        }];
        self.fraction += base * self.midi_speed.unwrap_or(speed) / self.sr;
        while self.fraction >= 1. {
            self.fraction -= 1.;
            self.a = self.b;
            match self.kind {
                0 => {
                    if self.ticks & 31 == 0 {
                        self.tube.follow(p);
                    }
                    self.b = self.tube.tick();
                    self.error = !self.tube.energy.is_finite()
                        || self.tube.energy > 200.
                        || self.tube.temp > 4.;
                }
                1 => {
                    self.ring.tick(p);
                    self.b = self.read(p);
                    self.error = self
                        .ring
                        .u
                        .iter()
                        .chain(self.ring.v.iter())
                        .any(|v| !v.is_finite() || *v < -0.001 || *v > 1.001);
                }
                _ => {
                    self.error = !self.toda.tick(p)
                        || self.toda.r.iter().any(|v| !v.is_finite() || v.abs() > 12.)
                        || self.toda.v.iter().any(|v| !v.is_finite() || v.abs() > 40.);
                    self.b = self.read(p);
                }
            }
            self.ticks += 1;
        }
        if self.error {
            return [0.; 2];
        }
        let gain = q[if self.kind == 0 {
            6
        } else if self.kind == 1 {
            5
        } else {
            4
        }];
        self.gain += (gain - self.gain) * (1. - (-1. / (0.02 * self.sr)).exp());
        self.fade = (self.fade + 1. / (0.025 * self.sr)).min(1.);
        let pole = (-TAU * 12. / self.sr).exp();
        let mut out = [0.; 2];
        for ch in 0..2 {
            let x = self.a[ch] + (self.b[ch] - self.a[ch]) * self.fraction;
            out[ch] = dc(x, &mut self.old[ch], &mut self.hp[ch], pole)
                * self.gain
                * self.fade
                * if self.kind == 0 { 0.42 } else { 2. };
        }
        protect(out)
    }
    pub fn view(&self) -> View {
        match self.kind {
            0 => View {
                a: self.tube.p.to_vec(),
                b: self.tube.v.to_vec(),
                info: format!(
                    "Thermal store {:.3} · energy {:.4} · heat work {:+.3}",
                    self.tube.temp, self.tube.energy, self.tube.work
                ),
                fault: self.error,
                ..View::default()
            },
            1 => View {
                a: self.ring.u.to_vec(),
                b: self.ring.v.to_vec(),
                info: format!(
                    "{} firing · {} recovering · {} steps / tick",
                    self.ring.u.iter().filter(|x| **x > 0.5).count(),
                    self.ring.v.iter().filter(|x| **x > 0.15).count(),
                    self.ring.steps
                ),
                fault: self.error,
                ..View::default()
            },
            _ => View {
                a: self.toda.r.iter().map(|r| -r).collect(),
                b: self.toda.v.to_vec(),
                info: format!(
                    "Field energy {:.6} · {} steps / tick",
                    self.toda.energy(self.toda.last_beta.max(0.)),
                    self.toda.substeps
                ),
                fault: self.error,
                ..View::default()
            },
        }
    }
}


// Cache measurement of the original free-running model on the render worker.
// MIDI changes only its playback clock; the physical equations and knobs stay intact.
thread_local! {static PITCH_CACHE: std::cell::RefCell<Vec<(usize,[u64;24],f64)>>=const{std::cell::RefCell::new(Vec::new())};}
fn calibrated_pitch(kind:usize,mut p:Patch,key:[u64;24])->f64 {
    if let Some(f)=PITCH_CACHE.with(|c|c.borrow().iter().find(|(k,v,_)|*k==kind&&*v==key).map(|x|x.2)){return f;}
    p.values[if kind==0{8}else if kind==1{6}else{5}]=1.;
    p.values[if kind==0{6}else if kind==1{5}else{4}]=[0.12,0.16,0.14][kind];
    let mut pilot=Field::new(kind,12000.);pilot.action(Action::Reset,p);pilot.action(Action::Trigger(if kind==0{1.}else{-1.}),p);
    for _ in 0..12000{pilot.sample(p);}
    let audio:Vec<f64>=(0..12000).map(|_|pilot.sample(p)[0]).collect();
    let fallback=p.values[0];
    let f=super::pitch::fundamental(&audio,12000.).unwrap_or(fallback).max(1.);
    PITCH_CACHE.with(|c|{let mut c=c.borrow_mut();if c.len()>=32{c.remove(0);}c.push((kind,key,f));});f
}
