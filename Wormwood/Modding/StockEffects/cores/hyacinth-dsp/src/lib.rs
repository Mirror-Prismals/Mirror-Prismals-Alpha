//! Literal f64 port of the supplied Memory Material generator.
//! There is deliberately no audio input and no MIDI or keyboard oscillator.
use std::f64::consts::TAU;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub running: bool,
    pub sustain: bool,
    pub rate: f64,
    pub drive: f64,
    pub yield_resistance: f64,
    pub coupling: f64,
    pub recovery: f64,
    pub loss: f64,
    pub level: f64,
}
impl Default for Params {
    fn default() -> Self {
        Self {
            running: false,
            sustain: true,
            rate: 180.,
            drive: 0.46,
            yield_resistance: 0.42,
            coupling: 0.58,
            recovery: 0.,
            loss: 0.018,
            level: 0.18,
        }
    }
}
impl Params {
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let safe = |x: f64, default: f64, lo: f64, hi: f64| {
            if x.is_finite() {
                x.clamp(lo, hi)
            } else {
                default
            }
        };
        Self {
            rate: safe(self.rate, d.rate, 20., 1200.),
            drive: safe(self.drive, d.drive, 0., 1.),
            yield_resistance: safe(self.yield_resistance, d.yield_resistance, 0., 1.),
            coupling: safe(self.coupling, d.coupling, 0., 1.),
            recovery: safe(self.recovery, d.recovery, 0., 1.),
            loss: safe(self.loss, d.loss, 0.004, 0.12),
            level: safe(self.level, d.level, 0., 0.4),
            ..self
        }
    }
}
const BASE: [f64; 7] = [1., 0.81, 1.12, 0.92, 1.18, 0.86, 1.06];
const MASS: [f64; 6] = [1., 1.08, 0.93, 1.13, 0.96, 1.03];
const ETA: f64 = 1.4;
#[derive(Clone, Debug)]
pub struct Material {
    pub x: [f64; 6],
    pub v: [f64; 6],
    f: [f64; 6],
    pub rest: [f64; 7],
    pub hard: [f64; 7],
    pub k: [f64; 7],
    pub shape: [f64; 6],
    pub plastic_loss: f64,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            x: [0.; 6],
            v: [0.; 6],
            f: [0.; 6],
            rest: [0.; 7],
            hard: [0.; 7],
            k: [0.; 7],
            shape: [0.; 6],
            plastic_loss: 0.,
        }
    }
}
impl Material {
    pub fn reset(&mut self) {
        self.x.fill(0.);
        self.v.fill(0.);
        self.rest.fill(0.);
        self.hard.fill(0.);
        self.shape.fill(0.);
        self.plastic_loss = 0.;
    }
    pub fn stiffness(&mut self, c: f64) {
        for j in 0..7 {
            let connection = if j == 0 || j == 6 {
                1.
            } else {
                0.25 + 1.75 * c
            };
            self.k[j] = BASE[j] * connection * (1. + 2.5 * self.hard[j]);
        }
    }
    pub fn energy(&self) -> f64 {
        let mut e = 0.;
        for i in 0..6 {
            e += 0.5 * MASS[i] * self.v[i] * self.v[i];
        }
        for j in 0..7 {
            let strain = (if j == 6 { 0. } else { self.x[j] })
                - (if j == 0 { 0. } else { self.x[j - 1] })
                - self.rest[j];
            e += self.k[j]
                * (0.5 * strain * strain + 0.25 * ETA * strain * strain * strain * strain);
        }
        e
    }
    pub fn equilibrium(&mut self, c: f64) {
        self.stiffness(c);
        let z = (3. * ETA).sqrt();
        let strain = |y: f64| 2. / z * ((1.5 * z * y).asinh() / 3.).sinh();
        let mut lo = -100.;
        let mut hi = 100.;
        for _ in 0..48 {
            let tension = (lo + hi) / 2.;
            let mut total = 0.;
            for j in 0..7 {
                total += self.rest[j] + strain(tension / self.k[j]);
            }
            if total > 0. {
                hi = tension;
            } else {
                lo = tension;
            }
        }
        let mut position = 0.;
        let tension = (lo + hi) / 2.;
        for j in 0..6 {
            position += self.rest[j] + strain(tension / self.k[j]);
            self.shape[j] = position;
        }
    }
    pub fn quiet(&mut self, c: f64) {
        self.equilibrium(c);
        self.x = self.shape;
        self.v.fill(0.);
    }
    pub fn strike(&mut self, strength: f64, at: usize) {
        let at = at.min(5);
        self.v[at] += 0.12 + 1.6 * strength;
        if at < 5 {
            self.v[at + 1] -= 0.07 + 0.48 * strength;
        }
    }
    pub fn step(&mut self, h: f64, seconds: f64, p: &Params) {
        let recover = (-3. * p.recovery * p.recovery * seconds).exp();
        let threshold = 0.018 + 0.65 * p.yield_resistance * p.yield_resistance;
        self.f.fill(0.);
        for j in 0..7 {
            self.rest[j] *= recover;
            self.hard[j] *= recover;
            let connection = if j == 0 || j == 6 {
                1.
            } else {
                0.25 + 1.75 * p.coupling
            };
            let base = BASE[j] * connection;
            let mut k = base * (1. + 2.5 * self.hard[j]);
            let mut e = (if j == 6 { 0. } else { self.x[j] })
                - (if j == 0 { 0. } else { self.x[j - 1] })
                - self.rest[j];
            let limit = threshold * (0.90 + 0.035 * j as f64) * (1. + 0.65 * self.hard[j]);
            if e.abs() > limit {
                let shift = e.signum() * (e.abs() - limit) * (1. - (-8. * h).exp());
                let next = (self.rest[j] + shift).clamp(-0.65, 0.65);
                let dp = next - self.rest[j];
                let e2 = e - dp;
                let before = 0.5 * e * e + 0.25 * ETA * e * e * e * e;
                let after = 0.5 * e2 * e2 + 0.25 * ETA * e2 * e2 * e2 * e2;
                let released = (k * (before - after)).max(0.);
                let wanted = 1.8 * dp.abs() * (1. - self.hard[j]);
                let budget = 0.45 * released / (2.5 * base * after + 1e-20);
                let dh = (1. - self.hard[j]).min(wanted).min(budget);
                self.hard[j] += dh;
                self.rest[j] = next;
                e = e2;
                self.plastic_loss += (released - 2.5 * base * dh * after).max(0.);
                k = base * (1. + 2.5 * self.hard[j]);
            }
            self.k[j] = k;
            let force = k * (e + ETA * e * e * e);
            if j > 0 {
                self.f[j - 1] += force;
            }
            if j < 6 {
                self.f[j] -= force;
            }
        }
        if p.sustain && p.drive > 0. {
            let target = 0.025 + 0.72 * p.drive * p.drive;
            let speed = self.v[1];
            let ratio = speed / target;
            self.f[1] +=
                (0.12 + 1.7 * p.drive) * speed * (1. - ratio * ratio) / (1. + ratio * ratio);
        }
        let damp = (-p.loss * h).exp();
        for i in 0..6 {
            self.v[i] = (self.v[i] + h * self.f[i] / MASS[i]) * damp;
            self.x[i] += h * self.v[i];
        }
    }
}
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub x: [f64; 6],
    pub rest: [f64; 7],
    pub hard: [f64; 7],
    pub peak: f64,
    pub energy: f64,
    pub frames: u64,
    pub scope: [f32; 128],
    pub scope_pos: usize,
    pub fault: bool,
    pub running: bool,
    pub coupling: f64,
}
pub struct Renderer {
    pub sr: f64,
    pub p: Params,
    pub s: Params,
    pub material: Material,
    smooth: f64,
    dc: f64,
    old: [f64; 2],
    hp: [f64; 2],
    fade: f64,
    pub frames: u64,
    pub peak: f64,
    pub fault: bool,
    scope: [f32; 128],
    scope_pos: usize,
}
impl Renderer {
    pub fn new(sr: f64) -> Self {
        let p = Params::default();
        let mut material = Material::default();
        material.stiffness(p.coupling);
        Self {
            sr,
            p,
            s: p,
            material,
            smooth: 1. - (-1. / (0.025 * sr)).exp(),
            dc: (-TAU * 12. / sr).exp(),
            old: [0.; 2],
            hp: [0.; 2],
            fade: 0.,
            frames: 0,
            peak: 0.,
            fault: false,
            scope: [0.; 128],
            scope_pos: 0,
        }
    }
    pub fn clear_filters(&mut self) {
        self.old = [0.; 2];
        self.hp = [0.; 2];
        self.fade = 0.;
    }
    pub fn reset(&mut self) {
        self.material.reset();
        self.material.stiffness(self.p.coupling);
        self.clear_filters();
        self.fault = false;
        if self.p.sustain {
            self.material.v[1] = 0.006;
        }
    }
    pub fn quiet(&mut self) {
        self.p.sustain = false;
        self.s.sustain = false;
        self.material.quiet(self.s.coupling);
        self.clear_filters();
    }
    pub fn strike(&mut self, at: usize) {
        self.material.strike(self.p.drive, at);
    }
    pub fn configure(&mut self, p: Params) {
        let was = self.p.running;
        let sustain = self.p.sustain;
        self.p = p.sanitized();
        self.s.sustain = self.p.sustain;
        if !was {
            self.s = self.p;
        }
        if (!sustain && self.p.sustain) || (!was && self.p.running) {
            if self.p.sustain && self.material.v.iter().all(|v| v.abs() < 1e-7) {
                self.material.v[1] = 0.006;
            }
            self.fade = 0.;
        }
    }
    pub fn step(&mut self) -> [f64; 2] {
        if !self.p.running || self.fault {
            return [0.; 2];
        }
        macro_rules! smooth {($($k:ident),*)=>{$(self.s.$k+=(self.p.$k-self.s.$k)*self.smooth;)*}}
        smooth!(
            rate,
            drive,
            yield_resistance,
            coupling,
            recovery,
            loss,
            level
        );
        let total = TAU * self.s.rate / self.sr;
        let count = (total / 0.045).ceil().max(1.) as usize;
        let h = total / count as f64;
        let seconds = 1. / (self.sr * count as f64);
        let mut l = 0.;
        let mut r = 0.;
        for _ in 0..count {
            self.material.step(h, seconds, &self.s);
            let v = &self.material.v;
            l += (0.8 * v[1] + 0.4 * v[3] - 0.2 * v[5]) / count as f64;
            r += (0.7 * v[1] + 0.35 * v[4] - 0.15 * v[0]) / count as f64;
        }
        if !(l + r).is_finite()
            || self.material.x.iter().any(|x| x.abs() > 6.)
            || self.material.v.iter().any(|v| v.abs() > 40.)
        {
            self.fault = true;
            self.p.running = false;
            return [0.; 2];
        }
        let mut out = [l, r];
        self.fade = (self.fade + 1. / (0.025 * self.sr)).min(1.);
        for k in 0..2 {
            self.hp[k] = out[k] - self.old[k] + self.dc * self.hp[k];
            self.old[k] = out[k];
            out[k] = self.hp[k] * self.s.level * 3. * self.fade;
        }
        let peak = out[0].abs().max(out[1].abs());
        let gain = if peak > 0.85 { 0.85 / peak } else { 1. };
        out = out.map(|v| v * gain);
        self.peak = self.peak.max(peak.min(0.85));
        self.scope[self.scope_pos] = ((out[0] + out[1]) * 0.5) as f32;
        self.scope_pos = (self.scope_pos + 1) % 128;
        self.frames += 1;
        out
    }
    pub fn snapshot(&mut self) -> Snapshot {
        let result = Snapshot {
            x: self.material.x,
            rest: self.material.rest,
            hard: self.material.hard,
            peak: self.peak,
            energy: self.material.energy(),
            frames: self.frames,
            scope: self.scope,
            scope_pos: self.scope_pos,
            fault: self.fault,
            running: self.p.running,
            coupling: self.s.coupling,
        };
        self.peak = 0.;
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_freezes_motion_and_memory() {
        let mut e = Renderer::new(48000.);
        e.configure(Params {
            running: true,
            ..Params::default()
        });
        for _ in 0..10000 {
            e.step();
        }
        let x = e.material.x;
        let v = e.material.v;
        let rest = e.material.rest;
        let hard = e.material.hard;
        e.configure(Params {
            running: false,
            ..e.p
        });
        for _ in 0..100 {
            assert_eq!(e.step(), [0.; 2]);
        }
        assert_eq!(x, e.material.x);
        assert_eq!(v, e.material.v);
        assert_eq!(rest, e.material.rest);
        assert_eq!(hard, e.material.hard);
    }
    #[test]
    fn quiet_retains_memory_reset_removes_it() {
        let mut e = Renderer::new(48000.);
        e.configure(Params {
            running: true,
            sustain: false,
            yield_resistance: 0.,
            drive: 1.,
            ..Params::default()
        });
        e.strike(1);
        for _ in 0..20000 {
            e.step();
        }
        let rest = e.material.rest;
        let hard = e.material.hard;
        assert!(hard.iter().sum::<f64>() > 0.);
        e.quiet();
        assert_eq!(rest, e.material.rest);
        assert_eq!(hard, e.material.hard);
        assert_eq!(e.material.v, [0.; 6]);
        for _ in 0..4000 {
            e.step();
        }
        assert!(e.material.v.iter().all(|v| v.abs() < 1e-9));
        e.reset();
        assert_eq!(e.material.rest, [0.; 7]);
        assert_eq!(e.material.hard, [0.; 7]);
    }
    #[test]
    fn generator_runs_without_input_and_peak_is_bounded() {
        for sr in [44100., 48000., 96000.] {
            let mut e = Renderer::new(sr);
            e.configure(Params {
                running: true,
                ..Params::default()
            });
            let mut energy = 0.;
            for _ in 0..sr as usize {
                let y = e.step();
                assert!(y.iter().all(|x| x.is_finite() && x.abs() <= 0.85000001));
                energy += y[0] * y[0] + y[1] * y[1];
            }
            assert!(!e.fault);
            assert!(energy > 0.01);
        }
    }
    #[test]
    fn recovery_zero_holds_rest_and_hardening_when_quiet() {
        let mut m = Material::default();
        m.rest = [0.1, -0.1, 0.05, -0.05, 0.02, -0.02, 0.];
        m.hard = [0.2; 7];
        m.quiet(0.58);
        let rest = m.rest;
        let hard = m.hard;
        let p = Params {
            sustain: false,
            ..Params::default()
        };
        for _ in 0..1000 {
            m.step(0.02, 1. / 48000., &p);
        }
        assert_eq!(rest, m.rest);
        assert_eq!(hard, m.hard);
    }
    #[test]
    fn yielding_hardening_spends_only_released_energy() {
        let mut m = Material::default();
        m.x = [0.7, -0.5, 0.3, -0.2, 0.1, 0.];
        m.stiffness(0.58);
        let before = m.energy();
        m.step(
            0.01,
            1. / 48000.,
            &Params {
                sustain: false,
                drive: 0.,
                yield_resistance: 0.,
                ..Params::default()
            },
        );
        assert!(m.plastic_loss > 0.);
        assert!(m.energy() < before);
        assert!(m.hard.iter().all(|x| *x >= 0. && *x <= 1.));
    }
}

pub mod engines;
pub mod graph;
