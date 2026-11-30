//! Modal strings, finite hammer impulses, a common soundboard and a pedal-
//! controlled sympathetic bank. Control-rate updates use 128 output frames,
//! the AudioWorklet render quantum used by the original instrument.
use super::{Action, Patch, View};
use std::f64::consts::{PI, TAU};

const BODY_HZ: [f64; 14] = [
    73., 109., 147., 196., 263., 349., 466., 622., 829., 1109., 1481., 1979., 2647., 3541.,
];
fn frequency(note: u8) -> f64 {
    440. * 2f64.powf((note as f64 - 69.) / 12.)
}
#[derive(Clone, Default)]
struct Mode {
    x: f64,
    y: f64,
    a: f64,
    b: f64,
}
impl Mode {
    fn energy(&self) -> f64 {
        self.x * self.x + self.y * self.y
    }
    fn rotate(&mut self, damp: f64, drive: f64) {
        let x = (self.a * self.x - self.b * self.y) * damp + drive;
        self.y = (self.b * self.x + self.a * self.y) * damp;
        self.x = x;
    }
    fn exchange(&mut self, body: &mut Mode, c: f64, s: f64) {
        let bx = body.x;
        let by = body.y;
        body.x = c * bx - s * self.y;
        body.y = c * by + s * self.x;
        self.x = c * self.x - s * by;
        self.y = c * self.y + s * bx;
    }
    fn resonator(f: f64, seconds: f64, sr: f64) -> Self {
        let r = (-3. / (seconds * sr) * (1. + 0.12 * f / 1000.)).exp();
        let (sin, cos) = (TAU * f / sr).sin_cos();
        Self {
            x: 0.,
            y: 0.,
            a: r * cos,
            b: r * sin,
        }
    }
}
fn nearest(hz: f64) -> usize {
    (0..BODY_HZ.len())
        .min_by(|&a, &b| {
            (hz / BODY_HZ[a])
                .ln()
                .abs()
                .total_cmp(&(hz / BODY_HZ[b]).ln().abs())
        })
        .unwrap()
}
struct Partial {
    mode: Mode,
    k: f64,
    det: f64,
    drive: f64,
    hz: f64,
    link: Option<usize>,
    cos: f64,
    sin: f64,
}
struct Voice {
    note: u8,
    f0: f64,
    partials: Vec<Partial>,
    pitch: f64,
    damper: f64,
    energy: f64,
    reference: f64,
    last: f64,
    age: f64,
    pulse: Vec<f64>,
    index: usize,
    pan: [f64; 2],
}
impl Voice {
    fn new(note: u8, sr: f64) -> Self {
        let f0 = frequency(note);
        let mut partials = vec![];
        let strings = if note < 40 {
            1
        } else if note < 58 {
            2
        } else {
            3
        };
        for k in 1..=if note < 45 { 36 } else { 28 } {
            let harmonic = k as f64;
            if harmonic * f0 * ((1. + 0.0035 * harmonic.powi(2)) / 1.0035).sqrt() * 1.2 > sr * 0.44
            {
                break;
            }
            for s in 0..if k <= 9 { strings } else { 1 } {
                partials.push(Partial {
                    mode: Mode::default(),
                    k: harmonic,
                    det: [0., -1., 1.][s],
                    drive: 0.,
                    hz: 0.,
                    link: None,
                    cos: 0.,
                    sin: 0.,
                });
            }
        }
        let pan = ((note as f64 - 64.) / 90.).clamp(-0.42, 0.42);
        Self {
            note,
            f0,
            partials,
            pitch: 1.,
            damper: 1.,
            energy: 0.,
            reference: 0.01,
            last: 0.,
            age: 0.,
            pulse: vec![],
            index: 0,
            pan: [((1. - pan) / 2.).sqrt(), ((1. + pan) / 2.).sqrt()],
        }
    }
    fn strike(&mut self, velocity: f64, history: f64, p: Patch, sr: f64) {
        let hard = (p.values[0] + 0.24 * velocity + 0.20 * history).clamp(0., 1.);
        let stiffness = (0.000025 + 0.0012 * p.values[1].powi(2))
            * (1. + 0.4 * (self.note as f64 - 60.).abs() / 48.)
            * (1. + 0.25 * history);
        let mut weight = 0.;
        for m in &mut self.partials {
            let k = m.k;
            m.hz = k
                * self.f0
                * ((1. + stiffness * k * k) / (1. + stiffness)).sqrt()
                * 2f64.powf(m.det * (0.7 + 1.5 * p.values[2]) / 1200.);
            m.drive = (PI * k * 0.137).sin() * (-k / (8. + 24. * hard)).exp() / k.powf(0.65);
            weight += m.drive * m.drive;
            m.link = if m.det == 0. && k <= 4. {
                Some(nearest(m.hz))
            } else {
                None
            };
        }
        let weight = if weight == 0. { 1. } else { weight.sqrt() };
        for m in &mut self.partials {
            m.drive /= weight;
        }
        let duration = (0.62 / self.f0).min((0.0045 - 0.0036 * hard) * (220. / self.f0).powf(0.12));
        let count = ((duration * sr).round() as usize).max(8);
        self.pulse.clear();
        self.index = 0;
        for i in 0..count {
            let u = (i as f64 + 0.5) / count as f64;
            self.pulse
                .push((PI * u).sin().powf(1.5 + hard) * (1. - (0.18 + 0.18 * history) * u));
        }
        let strength = 0.68 * velocity.powf(1.55);
        let norm = strength / self.pulse.iter().sum::<f64>();
        for f in &mut self.pulse {
            *f *= norm;
        }
        self.age = 0.;
        self.reference = self.reference.max(strength * strength * 0.55);
        self.coefficients(p, sr);
    }
    fn coefficients(&mut self, p: Patch, sr: f64) {
        for m in &mut self.partials {
            let t60 = (2. + 11. * p.values[3]) * (220. / self.f0).powf(0.23)
                / (1. + 0.035 * m.k.powf(1.55));
            let r = (-6.9078 / (t60.max(0.12) * sr)).exp();
            let (s, c) = (TAU * m.hz * self.pitch / sr).sin_cos();
            m.mode.a = r * c;
            m.mode.b = r * s;
            (m.sin, m.cos) = (TAU * p.values[2] * (1.5 + 0.65 * m.k) / sr).sin_cos();
        }
    }
    fn energy(&self) -> f64 {
        self.partials.iter().map(|m| m.mode.energy()).sum()
    }
}
pub struct Instrument {
    sr: f64,
    voices: Vec<Voice>,
    held: [u16; 128],
    strain: [f64; 128],
    pedal: bool,
    dirty: bool,
    last_controls: Option<[f64; 8]>,
    frame: u64,
    body: [Mode; 14],
    sym: [Mode; 48],
    map: [usize; 48],
    delays: [Vec<f64>; 4],
    indices: [usize; 4],
    lp: [f64; 4],
    prev: [f64; 2],
    dc: [f64; 2],
    tail: [f64; 2],
    tail_r: f64,
    dc_r: f64,
    limit_r: f64,
    limit: f64,
    master: f64,
    master_step: f64,
    sym_c: f64,
    sym_s: f64,
    sym_d: f64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        Self {
            sr,
            voices: vec![],
            held: [0; 128],
            strain: [0.; 128],
            pedal: false,
            dirty: true,
            last_controls: None,
            frame: 0,
            body: BODY_HZ.map(|hz| Mode::resonator(hz, 0.65, sr)),
            sym: std::array::from_fn(|i| Mode::resonator(frequency(36 + i as u8), 4., sr)),
            map: std::array::from_fn(|i| nearest(frequency(36 + i as u8))),
            delays: [0.0311, 0.0397, 0.0479, 0.0593].map(|s| vec![0.; (s * sr).round() as usize]),
            indices: [0; 4],
            lp: [0.; 4],
            prev: [0.; 2],
            dc: [0.; 2],
            tail: [0.; 2],
            tail_r: (-1. / (0.008 * sr)).exp(),
            dc_r: (-TAU * 18. / sr).exp(),
            limit_r: (-1. / (0.12 * sr)).exp(),
            limit: 0.,
            master: 0.,
            master_step: 1. - (-1. / (0.015 * sr)).exp(),
            sym_c: 1.,
            sym_s: 0.,
            sym_d: 1.,
        }
    }
    pub fn configure(&mut self, p: Patch) {
        let values = std::array::from_fn(|i| p.values[i]);
        self.dirty |= self.last_controls != Some(values);
        self.last_controls = Some(values);
    }
    fn panic(&mut self) {
        self.voices.clear();
        self.held.fill(0);
        self.strain.fill(0.);
        for m in self.body.iter_mut().chain(&mut self.sym) {
            m.x = 0.;
            m.y = 0.;
        }
        for d in &mut self.delays {
            d.fill(0.);
        }
        self.lp.fill(0.);
        self.prev.fill(0.);
        self.dc.fill(0.);
        self.tail.fill(0.);
        self.limit = 0.;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Note(note, true, v) => {
                let note = note.clamp(21, 108);
                let velocity = if v == 0. { 0.65 } else { v.clamp(0.04, 1.) };
                self.held[note as usize] = self.held[note as usize].saturating_add(1);
                let i = if let Some(i) = self.voices.iter().position(|v| v.note == note) {
                    i
                } else {
                    if self.voices.len() >= 12 {
                        let score = |v: &Voice| {
                            if self.held[v.note as usize] != 0 {
                                10. + v.energy
                            } else {
                                v.energy
                            }
                        };
                        let victim = self
                            .voices
                            .iter()
                            .enumerate()
                            .min_by(|(_, a), (_, b)| score(a).total_cmp(&score(b)))
                            .unwrap()
                            .0;
                        let old = self.voices.remove(victim);
                        for ch in 0..2 {
                            self.tail[ch] += old.last * old.pan[ch];
                        }
                    }
                    self.voices.push(Voice::new(note, self.sr));
                    self.voices.len() - 1
                };
                let history = self.strain[note as usize] * p.values[4];
                self.voices[i].strike(velocity, history, p, self.sr);
                self.strain[note as usize] =
                    (self.strain[note as usize] + 0.32 * velocity * velocity).min(1.);
            }
            Action::Note(note, false, _) => {
                let n = note.clamp(21, 108) as usize;
                self.held[n] = self.held[n].saturating_sub(1);
            }
            Action::Hold(on) => self.pedal = on,
            Action::Quiet | Action::Clear | Action::Reset => self.panic(),
            _ => {}
        }
    }
    fn quantum(&mut self, p: Patch) {
        let dt = 128. / self.sr;
        let recovery = (-dt / (1.5 + 12. * p.values[4])).exp();
        for n in &mut self.strain[21..=108] {
            *n *= recovery;
        }
        self.voices.retain_mut(|v| {
            v.energy = v.energy();
            v.age += dt;
            if v.age > 1. && v.energy < 1e-11 && self.held[v.note as usize] == 0 {
                return false;
            }
            let open = self.held[v.note as usize] != 0 || self.pedal || v.note >= 89;
            let target = if open {
                1.
            } else {
                (-1. / (0.045 * self.sr)).exp()
            };
            v.damper += (target - v.damper) * (1. - (-dt / 0.012).exp());
            let level = (8. * (v.energy / v.reference).sqrt().clamp(0., 1.)).floor() / 8.;
            let target = 2f64.powf(2.5 * p.values[5] * level / 12.);
            let pitch = v.pitch + (target - v.pitch) * (1. - (-dt / 0.018).exp());
            if self.dirty || (pitch - v.pitch).abs() > 1e-7 {
                v.pitch = pitch;
                v.coefficients(p, self.sr);
            }
            true
        });
        self.dirty = false;
        (self.sym_s, self.sym_c) =
            (TAU * p.values[2] * if self.pedal { 1.7 } else { 0.08 } / self.sr).sin_cos();
        self.sym_d = if self.pedal {
            1.
        } else {
            (-1. / (0.055 * self.sr)).exp()
        };
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        if self.frame % 128 == 0 {
            self.quantum(p);
        }
        self.frame += 1;
        let mut out = [0.; 2];
        for v in &mut self.voices {
            let force = if v.index < v.pulse.len() {
                v.index += 1;
                v.pulse[v.index - 1]
            } else {
                0.
            };
            let mut sum = 0.;
            for part in &mut v.partials {
                part.mode.rotate(v.damper, force * part.drive);
                if let Some(b) = part.link {
                    part.mode.exchange(&mut self.body[b], part.cos, part.sin);
                }
                sum += part.mode.x;
            }
            v.last = sum;
            for ch in 0..2 {
                out[ch] += sum * v.pan[ch];
            }
        }
        let mut sympathetic = 0.;
        for (i, mode) in self.sym.iter_mut().enumerate() {
            mode.rotate(self.sym_d, 0.);
            mode.exchange(&mut self.body[self.map[i]], self.sym_c, self.sym_s);
            sympathetic += mode.x;
        }
        for (i, m) in self.body.iter_mut().enumerate() {
            m.rotate(1., 0.);
            for ch in 0..2 {
                out[ch] += m.x * if i % 2 == ch { 0.34 } else { 0.24 };
            }
        }
        for ch in 0..2 {
            out[ch] += sympathetic * 0.18 + self.tail[ch];
            self.tail[ch] *= self.tail_r;
        }
        for i in 0..4 {
            self.lp[i] += 0.35 * (self.delays[i][self.indices[i]] - self.lp[i]);
        }
        let [a, b, c, d] = self.lp;
        let input = (out[0] + out[1]) * 0.12;
        for (i, val) in [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d]
            .into_iter()
            .enumerate()
        {
            self.delays[i][self.indices[i]] = input + val * 0.40;
            self.indices[i] = (self.indices[i] + 1) % self.delays[i].len();
        }
        out[0] += (a + c) * p.values[6];
        out[1] += (b + d) * p.values[6];
        self.master += (0.72 * p.values[7] * p.values[7] - self.master) * self.master_step;
        for ch in 0..2 {
            self.dc[ch] = out[ch] - self.prev[ch] + self.dc_r * self.dc[ch];
            self.prev[ch] = out[ch];
            out[ch] = self.dc[ch] * self.master;
        }
        if out.iter().any(|v| !v.is_finite()) {
            self.panic();
            return [0.; 2];
        }
        self.limit = out[0]
            .abs()
            .max(out[1].abs())
            .max(self.limit * self.limit_r);
        if self.limit > 0.88 {
            let g = 0.88 / self.limit;
            out[0] *= g;
            out[1] *= g;
        }
        out
    }
    pub fn view(&self) -> View {
        let mut energies = vec![0.; 88];
        for v in &self.voices {
            energies[(v.note - 21) as usize] = v.energy().sqrt();
        }
        let energy = |m: &[Mode]| m.iter().map(Mode::energy).sum::<f64>().sqrt() * 100.;
        View {
            a: energies,
            b: self.strain[21..=108].to_vec(),
            info: format!(
                "Body {:.0} · Sympathetic {:.0} · {} voices",
                energy(&self.body),
                energy(&self.sym),
                self.voices.len()
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::Engine;
    // AudioWorklet oracle. The sequence exercises pedal, repeated strikes
    // on a still-ringing string, the energy ladder and the stereo room.
    #[test]
    fn matches_worklet_restrike_and_damper() {
        let mut p = Patch::new(Engine::Piano);
        p.values[5] = 0.85;
        let mut piano = Instrument::new(48000.);
        piano.configure(p);
        piano.action(Action::Note(48, true, 0.83), p);
        piano.action(Action::Note(65, true, 0.44), p);
        for block in 0..200 {
            match block {
                10 => piano.action(Action::Hold(true), p),
                15 | 41 => piano.action(Action::Note(48, false, 0.), p),
                24 => piano.action(Action::Note(48, true, 0.67), p),
                46 => piano.action(Action::Hold(false), p),
                _ => {}
            }
            for frame in 0..128 {
                let out = piano.sample(p);
                if frame != 91 {
                    continue;
                }
                let expected = match block {
                    0 => [-0.004376075696, -0.004057541024],
                    11 => [-0.030308486894, -0.018995579332],
                    25 => [-0.061732918024, -0.055759299546],
                    47 => [-0.100218921900, -0.087739422917],
                    112 => [0.007666491438, 0.004021810833],
                    199 => [-0.001231077011, -0.004898119252],
                    _ => continue,
                };
                for ch in 0..2 {
                    assert!(
                        (out[ch] - expected[ch]).abs() < 2e-7,
                        "block {block} ch {ch}: {out:?} != {expected:?}"
                    );
                }
            }
        }
        let v = piano.view();
        assert!((v.a[27] - 0.0012939219222377375).abs() < 1e-8);
        assert!((v.b[44] - 0.056732718534713476).abs() < 1e-8);
    }
}
