//! Port of the supplied v2 protein_web_dsp.js, using its original 1UBQ dataset.
use super::{Action, Patch, View};
use std::{collections::VecDeque, sync::OnceLock};
const TAU: f64 = std::f64::consts::TAU;
const T: f64 = 0.020;
struct Model {
    freq: Vec<f64>,
    dipole: Vec<f64>,
    positions: Vec<f32>,
    modes: Vec<f32>,
    thermal: Vec<f64>,
    activity: Vec<f64>,
}
fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let bytes = include_bytes!("data/ubiquitin.bin");
        let count = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let residues = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let mut at = 8;
        fn f64s(b: &[u8], at: &mut usize, n: usize) -> Vec<f64> {
            let v = b[*at..*at + n * 8]
                .chunks_exact(8)
                .map(|x| f64::from_le_bytes(x.try_into().unwrap()))
                .collect();
            *at += n * 8;
            v
        }
        fn f32s(b: &[u8], at: &mut usize, n: usize) -> Vec<f32> {
            let v = b[*at..*at + n * 4]
                .chunks_exact(4)
                .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
                .collect();
            *at += n * 4;
            v
        }
        let freq = f64s(bytes, &mut at, count);
        let dipole = f64s(bytes, &mut at, count * 3);
        let positions = f32s(bytes, &mut at, residues * 3);
        let modes = f32s(bytes, &mut at, count * residues * 3);
        let thermal = f64s(bytes, &mut at, count * 2);
        assert_eq!(at, bytes.len());
        let activity = dipole
            .chunks_exact(3)
            .map(|v| v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
            .collect();
        Model {
            freq,
            dipole,
            positions,
            modes,
            thermal,
            activity,
        }
    })
}
#[derive(Clone, Copy, PartialEq, Debug)]
struct Params {
    modes: usize,
    band: bool,
    linear: bool,
    low: f64,
    high: f64,
    thermal: bool,
    axis: usize,
    level: f64,
    release: f64,
}
impl Params {
    fn from(p: Patch) -> Self {
        let low = p.values[3].clamp(10., 18000.);
        Self {
            modes: 64usize << p.values[0].round().clamp(0., 3.) as usize,
            band: p.values[1] >= 0.5,
            linear: p.values[2] >= 0.5,
            low,
            high: p.values[4].min(22000.).max(low + 1.),
            thermal: p.values[5] >= 0.5,
            axis: p.values[6].round().clamp(0., 2.) as usize,
            level: p.values[7].clamp(0., 1.),
            release: p.values[8].clamp(0.03, 8.),
        }
    }
    fn sound_eq(&self, b: &Self) -> bool {
        let mut a = *self;
        let mut b = *b;
        a.level = 0.;
        a.release = 0.;
        b.level = 0.;
        b.release = 0.;
        a == b
    }
}
#[derive(Clone)]
struct Item {
    id: usize,
    f: f64,
    c: [f32; 6],
    weight: f32,
}
#[derive(Clone)]
struct Config {
    items: Vec<Item>,
    range: [f64; 2],
    retained: f64,
}
fn config(p: Params, note: u8, sr: f64) -> Config {
    let m = model();
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut minimum = 0;
    for (i, &f) in m.freq.iter().enumerate() {
        if f < m.freq[minimum] {
            minimum = i;
        }
        if !p.band || f <= 5. {
            lo = lo.min(f);
            hi = hi.max(f);
        }
    }
    let fallback = !lo.is_finite();
    if fallback {
        lo = m.freq[minimum];
        hi = lo;
    }
    let transpose = 2f64.powf((note as f64 - 60.) / 12.);
    let mut candidates = Vec::new();
    for (id, &source) in m.freq.iter().enumerate() {
        let f = if hi <= lo {
            p.low
        } else if p.linear {
            p.low + (source - lo) / (hi - lo) * (p.high - p.low)
        } else {
            p.low * ((source / lo).ln() / (hi / lo).ln() * (p.high / p.low).ln()).exp()
        };
        let f = f * transpose;
        let allowed = if fallback {
            id == minimum
        } else {
            !p.band || source <= 5.
        };
        if allowed && f > 0. && f < 0.49 * sr {
            candidates.push((id, f));
        }
    }
    if candidates.iter().any(|(id, _)| m.activity[*id] > 1e-24) {
        candidates.retain(|(id, _)| m.activity[*id] > 1e-24);
    }
    struct Raw {
        id: usize,
        order: usize,
        f: f64,
        c: [f64; 6],
        power: f64,
    }
    let mut raw = Vec::new();
    let mut all = 0.;
    for (order, (id, f)) in candidates.into_iter().enumerate() {
        let edge = ((f / sr - 0.42) / 0.07).clamp(0., 1.);
        let taper = 0.5 + 0.5 * (std::f64::consts::PI * edge).cos();
        let omega = TAU * m.freq[id];
        let (cr, ci) = if p.thermal {
            let t = (0.008314462618f64 * 300.).sqrt();
            (
                t * m.thermal[id * 2] / omega,
                -t * m.thermal[id * 2 + 1] / omega,
            )
        } else {
            (0., -m.dipole[id * 3 + p.axis] / omega)
        };
        let dx = m.dipole[id * 3] * taper;
        let dy = m.dipole[id * 3 + 1] * taper;
        let c = [cr * dx, ci * dx, cr * dy, ci * dy, cr, ci];
        let power = c[..4].iter().map(|x| x * x).sum();
        all += power;
        raw.push(Raw {
            id,
            order,
            f,
            c,
            power,
        });
    }
    raw.sort_by(|a, b| b.power.total_cmp(&a.power).then(b.order.cmp(&a.order)));
    raw.truncate(p.modes);
    raw.sort_by(|a, b| m.freq[a.id].total_cmp(&m.freq[b.id]).then(a.id.cmp(&b.id)));
    let selected: f64 = raw.iter().map(|x| x.power).sum();
    let peak_l: f64 = raw.iter().map(|x| x.c[0].hypot(x.c[1])).sum();
    let peak_r: f64 = raw.iter().map(|x| x.c[2].hypot(x.c[3])).sum();
    let gain = (0.1 / (selected * 0.25).sqrt().max(1e-20)).min(1. / peak_l.max(peak_r).max(1e-20));
    Config {
        items: raw
            .into_iter()
            .map(|x| {
                let mut c = x.c.map(|v| v as f32);
                for i in 0..4 {
                    c[i] = (x.c[i] * gain) as f32;
                }
                Item {
                    id: x.id,
                    f: x.f,
                    c,
                    weight: (x.power.sqrt() * gain) as f32,
                }
            })
            .collect(),
        range: [lo, hi],
        retained: selected / all.max(1e-30),
    }
}
#[derive(Clone)]
struct Mode {
    id: usize,
    f0: f64,
    f1: f64,
    c0: [f32; 6],
    c1: [f32; 6],
    pr: f64,
    pi: f64,
    step: [f64; 2],
}
struct Voice {
    note: u8,
    velocity: f64,
    age: f64,
    env: f64,
    released: bool,
    override_release: Option<f64>,
    progress: f64,
    pending: Option<Params>,
    selected: Config,
    modes: Vec<Mode>,
    cache: VecDeque<(usize, Vec<[f64; 2]>)>,
}
fn rotation(a: f64) -> [f64; 2] {
    [a.cos(), a.sin()]
}
fn area(t: f64) -> f64 {
    if t < T {
        t * t / (2. * T)
    } else {
        t - T / 2.
    }
}
impl Voice {
    fn new(p: Params, note: u8, velocity: f64, sr: f64) -> Self {
        let c = config(p, note, sr);
        let modes = c
            .items
            .iter()
            .map(|x| {
                let coeff = x.c.map(|v| (v as f64 * velocity) as f32);
                Mode {
                    id: x.id,
                    f0: x.f,
                    f1: x.f,
                    c0: coeff,
                    c1: coeff,
                    pr: 1.,
                    pi: 0.,
                    step: rotation(TAU * x.f / sr),
                }
            })
            .collect();
        Self {
            note,
            velocity,
            age: 0.,
            env: 0.,
            released: false,
            override_release: None,
            progress: T,
            pending: None,
            selected: c,
            modes,
            cache: VecDeque::new(),
        }
    }
    fn configure(&mut self, p: Params, sr: f64) {
        if self.progress < T {
            self.pending = Some(p);
            return;
        }
        let c = config(p, self.note, sr);
        let alpha = (self.progress / T).min(1.);
        let mut ids: Vec<_> = self
            .modes
            .iter()
            .map(|x| x.id)
            .chain(c.items.iter().map(|x| x.id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let mut modes = Vec::with_capacity(ids.len());
        for id in ids {
            let old = self.modes.iter().find(|x| x.id == id);
            let new = c.items.iter().find(|x| x.id == id);
            let (f0, c0, pr, pi) = if let Some(old) = old {
                (
                    old.f0 + (old.f1 - old.f0) * alpha,
                    std::array::from_fn(|i| {
                        (old.c0[i] as f64 + (old.c1[i] as f64 - old.c0[i] as f64) * alpha) as f32
                    }),
                    old.pr,
                    old.pi,
                )
            } else {
                let new = new.unwrap();
                let a = TAU * new.f * self.age;
                (new.f, [0.; 6], a.cos(), a.sin())
            };
            let f1 = new.map_or(f0, |x| x.f);
            let c1 = new.map_or([0.; 6], |x| x.c.map(|v| (v as f64 * self.velocity) as f32));
            modes.push(Mode {
                id,
                f0,
                f1,
                c0,
                c1,
                pr,
                pi,
                step: rotation(TAU * f1 / sr),
            });
        }
        self.modes = modes;
        self.selected = c;
        self.progress = 0.;
        self.cache.clear();
    }
    fn settle(&mut self, sr: f64) {
        self.modes
            .retain(|m| self.selected.items.iter().any(|x| x.id == m.id));
        for m in &mut self.modes {
            m.f0 = m.f1;
            m.c0 = m.c1;
            m.step = rotation(TAU * m.f1 / sr);
        }
        self.progress = T;
        self.cache.clear();
    }
    fn render(
        &mut self,
        l: &mut [f64],
        r: &mut [f64],
        power: &mut [f64],
        sr: f64,
        release: f64,
        scratch: &mut [Vec<f64>; 2],
    ) {
        let n = l.len();
        for s in scratch.iter_mut() {
            s.resize(n, 0.);
            s.fill(0.);
        }
        let dt = 1. / sr;
        let duration = n as f64 / sr;
        let transition = self.progress < T;
        let p = self.progress;
        let cache_index = if !transition {
            if let Some(i) = self.cache.iter().position(|x| x.0 == n) {
                i
            } else {
                self.cache.push_back((
                    n,
                    self.modes
                        .iter()
                        .map(|x| rotation(TAU * x.f1 * duration))
                        .collect(),
                ));
                if self.cache.len() > 3 {
                    self.cache.pop_front();
                }
                self.cache.len() - 1
            }
        } else {
            0
        };
        let full = if transition {
            n.min(((T - p) / dt).floor().max(0.) as usize)
        } else {
            0
        };
        let boundary = transition && full < n && p + full as f64 * dt < T;
        for (j, m) in self.modes.iter_mut().enumerate() {
            let start = [m.pr, m.pi];
            let mut pr = m.pr;
            let mut pi = m.pi;
            let mut k = 0;
            if transition {
                let df = m.f1 - m.f0;
                let delta: [f64; 4] = std::array::from_fn(|i| m.c1[i] as f64 - m.c0[i] as f64);
                let first = TAU * (m.f0 * dt + df * ((p * dt + 0.5 * dt * dt) / T));
                let mut step = rotation(first);
                let acc = rotation(TAU * df * dt * dt / T);
                while k < full {
                    let a = (p + k as f64 * dt) / T;
                    scratch[0][k] +=
                        (m.c0[0] as f64 + delta[0] * a) * pr - (m.c0[1] as f64 + delta[1] * a) * pi;
                    scratch[1][k] +=
                        (m.c0[2] as f64 + delta[2] * a) * pr - (m.c0[3] as f64 + delta[3] * a) * pi;
                    let nr = pr * step[0] - pi * step[1];
                    pi = pr * step[1] + pi * step[0];
                    pr = nr;
                    let ns = step[0] * acc[0] - step[1] * acc[1];
                    step[1] = step[0] * acc[1] + step[1] * acc[0];
                    step[0] = ns;
                    k += 1;
                }
                if boundary {
                    let time = p + k as f64 * dt;
                    let a = (time / T).min(1.);
                    scratch[0][k] +=
                        (m.c0[0] as f64 + delta[0] * a) * pr - (m.c0[1] as f64 + delta[1] * a) * pi;
                    scratch[1][k] +=
                        (m.c0[2] as f64 + delta[2] * a) * pr - (m.c0[3] as f64 + delta[3] * a) * pi;
                    let step = rotation(TAU * (m.f0 * dt + df * (area(time + dt) - area(time))));
                    let nr = pr * step[0] - pi * step[1];
                    pi = pr * step[1] + pi * step[0];
                    pr = nr;
                    k += 1;
                }
            }
            while k < n {
                scratch[0][k] += m.c1[0] as f64 * pr - m.c1[1] as f64 * pi;
                scratch[1][k] += m.c1[2] as f64 * pr - m.c1[3] as f64 * pi;
                let nr = pr * m.step[0] - pi * m.step[1];
                pi = pr * m.step[1] + pi * m.step[0];
                pr = nr;
                k += 1;
            }
            let advance = if transition {
                rotation(TAU * (m.f0 * duration + (m.f1 - m.f0) * (area(p + duration) - area(p))))
            } else {
                self.cache[cache_index].1[j]
            };
            pr = start[0] * advance[0] - start[1] * advance[1];
            pi = start[0] * advance[1] + start[1] * advance[0];
            let mag = pr.hypot(pi).max(1e-30);
            m.pr = pr / mag;
            m.pi = pi / mag;
        }
        let target = if self.released { 0. } else { 1. };
        let tau = if self.released {
            (self.override_release.unwrap_or(release) / 1000f64.ln()).max(0.001)
        } else {
            0.006
        };
        let mult = (-dt / tau).exp();
        let mut decay = 1.;
        for k in 0..n {
            let env = target + (self.env - target) * decay;
            l[k] += scratch[0][k] * env;
            r[k] += scratch[1][k] * env;
            power[k] += env * env;
            decay *= mult;
        }
        self.env = target + (self.env - target) * (-duration / tau).exp();
        self.age += duration;
        if transition {
            self.progress += duration;
            if self.progress >= T {
                self.settle(sr);
                if let Some(p) = self.pending.take() {
                    self.configure(p, sr);
                }
            }
        }
    }
}
pub fn quantize24(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    if x <= -1. {
        return -8388608;
    }
    if x >= 1. {
        return 8388607;
    }
    let x = x * 8388608.;
    let floor = x.floor();
    let frac = x - floor;
    let y = if frac < 0.5 {
        floor
    } else if frac > 0.5 {
        floor + 1.
    } else if (floor as i64) % 2 == 0 {
        floor
    } else {
        floor + 1.
    };
    y.clamp(-8388608., 8388607.) as i32
}
fn rgb_sample(value: f64) -> f32 {
    let u = (quantize24(value) + 8388608) as u32;
    let rgb = [(u >> 16) & 255, (u >> 8) & 255, u & 255];
    let signed = ((rgb[0] << 16) | (rgb[1] << 8) | rgb[2]) as i32 - 8388608;
    (signed as f64 / 8388608.) as f32
}
pub struct Instrument {
    sr: f64,
    p: Params,
    voices: Vec<Voice>,
    tails: Vec<Voice>,
    last: Config,
    level: f64,
    limit: usize,
    pedal: bool,
    released: [bool; 128],
    mix: [Vec<f64>; 3],
    scratch: [Vec<f64>; 2],
    wave: Vec<f32>,
    rgb: Vec<f64>,
    peak: f64,
    rms: f64,
    frames: u64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let p = Params::from(Patch::new(super::Engine::Ubiquitin));
        Self {
            sr,
            p,
            voices: Vec::with_capacity(4),
            tails: Vec::with_capacity(4),
            last: config(p, 60, sr),
            level: p.level,
            limit: 4,
            pedal: false,
            released: [false; 128],
            mix: std::array::from_fn(|_| Vec::new()),
            scratch: std::array::from_fn(|_| Vec::new()),
            wave: vec![0.; 256],
            rgb: (0..128).flat_map(|_| [128., 0., 0.]).collect(),
            peak: 0.,
            rms: 0.,
            frames: 0,
        }
    }
    fn tail(&mut self, mut v: Voice) {
        v.released = true;
        v.override_release = Some(0.018);
        v.pending = None;
        self.tails.push(v);
        if self.tails.len() > 4 {
            self.tails.remove(0);
        }
    }
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = if limit == 0 { 4 } else { limit.min(4) };
        while self.voices.len() > self.limit {
            let v = self.voices.remove(0);
            self.tail(v);
        }
    }
    pub fn configure(&mut self, patch: Patch) {
        let p = Params::from(patch);
        if p == self.p {
            return;
        }
        let changed = !p.sound_eq(&self.p);
        self.p = p;
        if changed {
            for v in &mut self.voices {
                v.configure(p, self.sr);
            }
            self.last = config(p, 60, self.sr);
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Note(n, true, velocity) if n < 128 && velocity > 0. => {
                self.released[n as usize] = false;
                let old = if let Some(i) = self.voices.iter().position(|v| v.note == n) {
                    Some(self.voices.remove(i))
                } else if self.voices.len() >= self.limit {
                    let i = self.voices.iter().position(|v| v.released).unwrap_or(0);
                    Some(self.voices.remove(i))
                } else {
                    None
                };
                if let Some(old) = old {
                    self.tail(old);
                }
                self.voices
                    .push(Voice::new(self.p, n, velocity.clamp(0., 1.), self.sr));
            }
            Action::Note(n, _, _) if n < 128 => {
                self.released[n as usize] = true;
                if !self.pedal {
                    for v in &mut self.voices {
                        if v.note == n {
                            v.released = true;
                        }
                    }
                }
            }
            Action::Hold(on) | Action::MidiPedal(on) => {
                self.pedal = on;
                if !on {
                    for v in &mut self.voices {
                        if self.released[v.note as usize] {
                            v.released = true;
                        }
                    }
                }
            }
            Action::Quiet | Action::Clear | Action::TransportReset => {
                self.voices.clear();
                self.tails.clear();
                self.released.fill(false);
                self.pedal = false;
            }
            Action::Reset => {
                for v in &mut self.voices {
                    if !v.released {
                        *v = Voice::new(self.p, v.note, v.velocity, self.sr);
                    }
                }
                self.tails.clear();
            }
            _ => {}
        }
    }
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        let n = out.len();
        self.frames += n as u64;
        if n == 0 {
            return;
        }
        for x in &mut self.mix {
            x.resize(n, 0.);
            x.fill(0.);
        }
        let [l, r, power] = &mut self.mix;
        for v in self.voices.iter_mut().chain(&mut self.tails) {
            v.render(l, r, power, self.sr, self.p.release, &mut self.scratch);
        }
        let multiplier = (-1. / self.sr / 0.015).exp();
        let mut decay = 1.;
        self.peak = 0.;
        let mut square = 0.;
        for i in 0..n {
            let level = self.p.level + (self.level - self.p.level) * decay;
            let gain = level / power[i].max(1.).sqrt();
            out[i] = [rgb_sample(l[i] * gain), rgb_sample(r[i] * gain)];
            self.peak = self
                .peak
                .max(out[i][0].abs() as f64)
                .max(out[i][1].abs() as f64);
            square += out[i][0] as f64 * out[i][0] as f64 + out[i][1] as f64 * out[i][1] as f64;
            decay *= multiplier;
        }
        self.level =
            self.p.level + (self.level - self.p.level) * (-(n as f64) / self.sr / 0.015).exp();
        self.rms = (square / (2 * n) as f64).sqrt();
        self.voices.retain(|v| !v.released || v.env >= 1e-5);
        self.tails.retain(|v| v.env >= 1e-5);
        let nw = n.min(256);
        self.wave = (0..nw)
            .map(|k| out[if nw == 1 { 0 } else { k * (n - 1) / (nw - 1) }][0])
            .collect();
        let nc = n.min(128);
        self.rgb.clear();
        for k in 0..nc {
            let x = out[if nc == 1 { 0 } else { k * (n - 1) / (nc - 1) }][0];
            let u = (x as f64 * 8388608.).round() as i32 + 8388608;
            self.rgb.extend([
                (u >> 16 & 255) as f64,
                (u >> 8 & 255) as f64,
                (u & 255) as f64,
            ]);
        }
    }
    pub fn view(&self) -> View {
        let v = self
            .voices
            .iter()
            .rev()
            .find(|v| !v.released)
            .or_else(|| self.voices.last());
        let c = v.map_or(&self.last, |v| &v.selected);
        let m = model();
        let mut displacement = vec![0.; m.positions.len()];
        if let Some(v) = v {
            let alpha = (v.progress / T).min(1.);
            for mode in &v.modes {
                let cr = mode.c0[4] as f64 + (mode.c1[4] as f64 - mode.c0[4] as f64) * alpha;
                let ci = mode.c0[5] as f64 + (mode.c1[5] as f64 - mode.c0[5] as f64) * alpha;
                let q = (((cr * mode.pr - ci * mode.pi) as f32) as f64 * v.env) as f32;
                for (i, d) in displacement.iter_mut().enumerate() {
                    *d += q as f64 * m.modes[mode.id * m.positions.len() + i] as f64;
                }
            }
        }
        let mut a = vec![
            c.items.len() as f64,
            c.retained,
            self.peak,
            self.rms,
            c.range[0],
            c.range[1],
        ];
        a.extend(m.positions.iter().map(|x| *x as f64));
        a.extend(displacement.iter().map(|x| (*x as f32) as f64));
        a.push(self.frames as f64 / self.sr);
        View {
            a,
            b: self.rgb.clone(),
            scope: self.wave.clone(),
            lines: c
                .items
                .iter()
                .map(|x| [x.id as f64, x.f, x.weight as f64, 0.])
                .collect(),
            info: format!(
                "1UBQ · {} modes · {:.1}% dipole power",
                c.items.len(),
                c.retained * 100.
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn patch(v: &serde_json::Value) -> Patch {
        let mut p = Patch::new(super::super::Engine::Ubiquitin);
        for (i, x) in v.as_array().unwrap().iter().enumerate() {
            p.values[i] = x.as_f64().unwrap();
        }
        p
    }
    #[test]
    fn original_v2_mode_selection_and_coefficients() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/reference/ubiquitin.json")).unwrap();
        assert_eq!(model().freq.len(), 3687);
        assert_eq!(model().positions.len(), 76 * 3);
        for case in fixture["configs"].as_array().unwrap() {
            let c = config(
                Params::from(patch(&case["patch"])),
                case["note"].as_u64().unwrap() as u8,
                48000.,
            );
            let ids: Vec<_> = c.items.iter().map(|x| x.id).collect();
            let expected: Vec<_> = case["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as usize)
                .collect();
            assert_eq!(ids, expected);
            assert!((c.retained - case["retained"].as_f64().unwrap()).abs() < 1e-12);
            for (j, x) in c.items.iter().enumerate() {
                assert!((x.f - case["freq"][j].as_f64().unwrap()).abs() < 1e-8);
                for k in 0..6 {
                    assert!((x.c[k] as f64 - case["coeff"][k][j].as_f64().unwrap()).abs() < 1e-7);
                }
            }
        }
    }
    #[test]
    fn original_v2_pcm_transitions_tails_and_displacement() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/reference/ubiquitin.json")).unwrap();
        for case in fixture["scenarios"].as_array().unwrap() {
            let sr = case["rate"].as_f64().unwrap();
            let mut synth = Instrument::new(sr);
            let mut max_error = 0f64;
            let mut max_motion = 0f64;
            for (block, step) in case["steps"].as_array().unwrap().iter().enumerate() {
                for a in step["actions"].as_array().unwrap() {
                    match a["type"].as_str().unwrap() {
                        "on" => synth.action(Action::Note(
                            a["note"].as_u64().unwrap() as u8,
                            true,
                            a["velocity"].as_f64().unwrap(),
                        )),
                        "off" => {
                            synth.action(Action::Note(a["note"].as_u64().unwrap() as u8, false, 0.))
                        }
                        "params" => synth.configure(patch(&step["patch"])),
                        "alloff" => {
                            if a["immediate"].as_bool().unwrap() {
                                synth.action(Action::TransportReset)
                            } else {
                                for v in &mut synth.voices {
                                    v.released = true;
                                }
                            }
                        }
                        _ => panic!(),
                    }
                }
                let n = step["frames"].as_u64().unwrap() as usize;
                let mut out = vec![[0.; 2]; n];
                synth.render(&mut out);
                for (i, x) in out.iter().enumerate() {
                    for ch in 0..2 {
                        let key = if ch == 0 { "left" } else { "right" };
                        let want = step[key][i].as_f64().unwrap();
                        let error = (x[ch] as f64 - want).abs();
                        max_error = max_error.max(error);
                        assert!(
                            error <= 4. / 8388608.,
                            "{sr} block {block} sample {i} channel {ch}: {} != {want} ({error})",
                            x[ch]
                        );
                        assert_eq!((x[ch] as f64 * 8388608.).fract(), 0.);
                    }
                }
                let view = synth.view();
                assert_eq!(view.a[0], step["snapshot"]["mode_count"].as_f64().unwrap());
                assert!(
                    (view.a[1]
                        - step["snapshot"]["retained_power_fraction"]
                            .as_f64()
                            .unwrap())
                    .abs()
                        < 1e-12
                );
                for (i, x) in step["snapshot"]["ca_displacement"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                {
                    let error = (view.a[234 + i] - x.as_f64().unwrap()).abs();
                    max_motion = max_motion.max(error);
                    assert!(error < 1e-6, "displacement {error}");
                }
            }
            eprintln!(
                "Ubiquitin {sr} Hz: maximum PCM error {max_error:.3e}, motion {max_motion:.3e}"
            );
        }
    }
    #[test]
    fn quantization_native_voice_limits_and_transport() {
        assert_eq!(quantize24(0.), 0);
        assert_eq!(quantize24(-1.), -8388608);
        assert_eq!(quantize24(1.), 8388607);
        assert_eq!(quantize24(0.5 / 8388608.), 0);
        assert_eq!(quantize24(1.5 / 8388608.), 2);
        assert_eq!(quantize24(-1.5 / 8388608.), -2);
        let mut synth = Instrument::new(48000.);
        for n in [48, 52, 55, 60, 64, 67, 72, 76, 80] {
            synth.action(Action::Note(n, true, 0.8));
        }
        assert_eq!(synth.voices.len(), 4);
        assert_eq!(synth.tails.len(), 4);
        synth.action(Action::TransportReset);
        let mut out = [[1.; 2]; 128];
        synth.render(&mut out);
        assert!(out.iter().flatten().all(|x| *x == 0.));
    }
    #[test]
    fn rack_preserves_native_mixing_and_preview() {
        let e = super::super::Engine::Ubiquitin;
        let p = Patch::new(e);
        let mut rack = super::super::Rack::new(48000.);
        rack.set_voice_limit(8);
        rack.set_midi_mode(true);
        rack.configure(e, p, true);
        let mut direct = Instrument::new(48000.);
        for n in [48, 60, 67] {
            let a = Action::Note(n, true, 0.7);
            rack.action(a);
            direct.action(a);
        }
        let mut a = [[0.; 2]; 128];
        let mut b = a;
        rack.render(&mut a);
        direct.render(&mut b);
        assert_eq!(a, b);
        rack.action(Action::TransportReset);
        rack.render(&mut a);
        assert!(a.iter().flatten().all(|x| *x == 0.));
        assert_eq!(synth_mode_count(), 256);
    }
    fn synth_mode_count() -> usize {
        Instrument::new(48000.).last.items.len()
    }
}
