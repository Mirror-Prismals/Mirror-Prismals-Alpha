use super::{Action, Compressor, Patch, View};
use std::{
    f64::consts::{PI, TAU},
    sync::Arc,
};
const SR: f64 = 96000.;
const RATIOS: [&[f64]; 5] = [
    &[
        1., 1.5933, 2.1355, 2.2954, 2.6531, 2.9173, 3.1555, 3.5001, 3.5985, 3.6475, 4.0589, 4.2304,
        4.9033, 6.2087, 7.5146, 8.8204, 10.126, 12.739, 17.964, 25.802,
    ],
    &[],
    &[
        1., 1.48, 2.06, 2.71, 3.23, 4.17, 5.36, 6.62, 8.1, 10.2, 12.7, 15.4,
    ],
    &[1., 2.32, 3.73, 5.43, 7.29, 9.64, 12.1, 14.8, 17.9, 21.2],
    &[
        1., 1.43, 1.91, 2.62, 3.48, 4.07, 5.36, 6.79, 8.21, 10.4, 12.6, 15.7,
    ],
];
fn bessel(m: usize, x: f64) -> f64 {
    let mut term = 1.;
    for k in 1..=m {
        term *= x / (2. * k as f64);
    }
    let mut sum = term;
    for k in 1..32 {
        term *= -(x * x / 4.) / (k * (k + m)) as f64;
        sum += term;
        if term.abs() < 1e-13 {
            break;
        }
    }
    sum
}
#[derive(Clone)]
struct Mode {
    f: f64,
    glide: f64,
    r: f64,
    g: f64,
    re: f64,
    im: f64,
    c: f64,
    s: f64,
}
fn f0(q: &[f64; 24]) -> f64 {
    let power = [1., 2., 1.3, 1.5, 1.6][q[0] as usize];
    (55. / q[2].powf(power) * 2f64.powf(q[3] / 12.)).clamp(24., 180.)
}
fn modes(q: &[f64; 24]) -> Vec<Mode> {
    let body = q[0] as usize;
    let rad = q[10];
    let flex = [1., 0.18, 0.65, 0.08, 0.12][body];
    let loss = [0.65, 1.7, 1.1, 0.3, 0.5][body];
    let z = [
        2.404826, 3.831706, 5.135622, 5.520078, 6.380162, 7.015587, 7.588342, 8.417244, 8.653728,
        8.771484, 9.761023, 10.173468, 11.791534, 14.930918, 18.071064, 21.211637, 24.352472,
        30.634606, 43.199792, 62.048469,
    ];
    let orders = [0, 1, 2, 0, 3, 1, 4, 2, 0, 5, 3, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut defs = vec![];
    if body == 1 {
        let aspect = 1.15 + q[6] * 1.25;
        for x in 1..=5 {
            for y in 1..=5 {
                let r = (x * x) as f64 + (y * y) as f64 / (aspect * aspect);
                let a = (x as f64 * PI * (0.5 + 0.43 * rad)).sin()
                    * (y as f64 * PI * (0.5 - 0.29 * rad)).sin();
                defs.push((r / (1. + 1. / (aspect * aspect)), a * a));
            }
        }
        defs.sort_by(|a, b| a.0.total_cmp(&b.0));
        defs.truncate(14);
    } else {
        for (i, r) in RATIOS[body].iter().enumerate() {
            let a = if body == 0 {
                let x = z[i] * rad;
                if x > 16. {
                    (2. / (PI * x)).sqrt() * (x - orders[i] as f64 * PI / 2. - PI / 4.).cos()
                } else {
                    bessel(orders[i], x)
                }
            } else {
                ((i + 1) as f64 * rad * 2.17).cos()
            };
            let ratio = if body == 0 {
                r * ((1. + 0.012 * q[6] * r * r) / (1. + 0.012 * q[6])).sqrt()
            } else {
                1. + (r - 1.) * (0.78 + 0.7 * q[6])
            };
            defs.push((
                ratio,
                a * a * if body == 0 && orders[i] > 0 { 2.3 } else { 1. },
            ));
        }
    }
    defs.iter()
        .enumerate()
        .filter_map(|(i, (r, c))| {
            let glide = flex * if i == 0 { 1. } else { 0.8 };
            let t60 = q[4]
                / (1.
                    + if i == 0 {
                        0.
                    } else {
                        (0.25 + 5. * q[5]) * (r - 1.).powf(0.65) * loss
                    });
            let g = if i == 0 {
                (0.55 + 1.8 * q[7]) * (0.35 + 0.65 * c)
            } else {
                1.8 * (1. - q[7]) * c / r.powf(0.65)
            };
            let f = f0(q) * r;
            if f * 2f64.powf(q[15] * glide / 12.) >= 48000. * 0.43 {
                None
            } else {
                Some(Mode {
                    f,
                    glide,
                    r: (-6.907755 / (0.018f64.max(t60) * SR)).exp(),
                    g,
                    re: 0.,
                    im: 0.,
                    c: 0.,
                    s: 0.,
                })
            }
        })
        .collect()
}
#[derive(Clone)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Filter {
    fn low(cut: f64, sr: f64) -> Self {
        let w = TAU * cut / sr;
        let co = w.cos();
        let a = w.sin() / (2. * 0.70710678);
        Self {
            b: [
                (1. - co) / 2. / (1. + a),
                (1. - co) / (1. + a),
                (1. - co) / 2. / (1. + a),
            ],
            a: [-2. * co / (1. + a), (1. - a) / (1. + a)],
            z: [0.; 2],
        }
    }
    fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
pub fn render(p: Patch) -> Vec<f32> {
    let q = p.values;
    let be = q[1] as usize;
    let ms = [3.4, 1.3, 2.1, 0.42, 7., 4.8][be];
    let power = [1.8, 1.35, 1.2, 0.85, 2.1, 1.5][be];
    let noise_amt = [0.035, 0.055, 0.02, 0.09, 0.12, 0.055][be];
    let color_hz = [1800., 3600., 2600., 8500., 1900., 1200.][be];
    let duration = (q[4] * 1.24 + 0.10).max(0.28);
    let n = (duration * SR).ceil() as usize;
    let mut raw = vec![0f32; n];
    let mut modes = modes(&q);
    let width = (ms
        * 0.001
        * 2f64.powf(1.6 * (0.5 - q[11]))
        * (0.35 + 1.7 * q[12]).sqrt()
        * q[13].powf(-0.18))
    .clamp(0.00015, 0.018);
    let count = (width * SR).ceil().max(8.) as usize;
    let mut force: Vec<f64> = (0..count)
        .map(|i| (PI * (i as f64 + 0.5) / count as f64).sin().powf(power))
        .collect();
    let area: f64 = force.iter().sum();
    for x in &mut force {
        *x /= area;
    }
    let mut tone = Filter::low(180. * 96f64.powf(q[17]), SR);
    let ca = (-6.907755 / (0.06f64.max(q[4] * (0.3 + 0.5 * q[9])) * SR)).exp();
    let cw = TAU * f0(&q) * (0.97 + 0.06 * (1. - q[9])) / SR;
    let cc = ca * cw.cos();
    let cs = ca * cw.sin();
    let (mut cr, mut ci, mut noise, mut old_f, mut hpx, mut hpy) = (0., 0., 0., 0., 0., 0.);
    let mut seed = 0x049f30a1u32;
    let hp = (-TAU * 9. / SR).exp();
    let color = 1. - (-TAU * color_hz / SR).exp();
    let drive = 1. + q[18] * 7.;
    let blend = q[18] * 0.85;
    for (i, dst) in raw.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let f = force.get(i).copied().unwrap_or(0.);
        if i & 15 == 0 {
            let bend = (-t / q[16]).exp();
            for m in &mut modes {
                let beta = 2f64.powf(q[15] * m.glide * (0.65 + 0.35 * q[13]) / 6.) - 1.;
                let w = TAU * m.f * (1. + beta * bend).sqrt() / SR;
                m.c = m.r * w.cos();
                m.s = m.r * w.sin();
            }
        }
        let mut body = 0.;
        for m in &mut modes {
            let re = m.re * m.c - m.im * m.s + f * m.g;
            m.im = m.re * m.s + m.im * m.c;
            m.re = re;
            body += m.im;
        }
        let nr = cr * cc - ci * cs
            + f * 0.4
            + modes.first().map(|m| m.re).unwrap_or(0.) * (1. - ca) * 0.8;
        ci = cr * cs + ci * cc;
        cr = nr;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        noise += color * (seed as f64 / 2147483648. - 1. - noise);
        let contact = if i < count * 3 {
            noise * noise_amt * 2.5 * (-t / (width * 0.65)).exp() * (1. - (-t / 0.00012).exp())
        } else {
            0.
        };
        let knock = (f - old_f) * (count * count) as f64 * 0.065;
        old_f = f;
        let mut x = tone.step(body + ci * q[8] * 0.85 + q[14] * (knock + contact));
        if blend > 0. {
            x = (1. - blend) * x + blend * (x * drive).tanh() / drive.sqrt();
        }
        let dc = x - hpx + hp * hpy;
        hpx = x;
        hpy = dc;
        *dst = dc as f32;
    }
    let mut fir = [0.; 95];
    let mut sum = 0.;
    for (i, h) in fir.iter_mut().enumerate() {
        let x = i as f64 - 47.;
        let sinc = if x == 0. {
            0.4
        } else {
            (TAU * 0.2 * x).sin() / (PI * x)
        };
        *h = sinc
            * (0.42 - 0.5 * (TAU * i as f64 / 94.).cos()
                + 0.08 * (2. * TAU * i as f64 / 94.).cos());
        sum += *h;
    }
    for h in &mut fir {
        *h /= sum;
    }
    let mut out = vec![0f32; n / 2];
    let len = out.len();
    let mut peak = 0f64;
    for (i, dst) in out.iter_mut().enumerate() {
        let mut v = 0.;
        for (k, h) in fir.iter().enumerate() {
            let j = (i * 2 + k) as isize - 47;
            if j >= 0 && (j as usize) < n {
                v += raw[j as usize] as f64 * h;
            }
        }
        v *= (i as f64 / (48000. * 0.00025)).min(1.)
            * ((len - 1 - i) as f64 / (48000. * 0.02)).min(1.);
        *dst = v as f32;
        peak = peak.max(v.abs());
    }
    let gain = if peak > 1e-8 {
        20f64.min(0.88 / peak) * q[13].powf(1.35)
    } else {
        0.
    };
    for v in &mut out {
        *v = (*v as f64 * gain) as f32;
    }
    out
}
struct Voice {
    data: Arc<Vec<f32>>,
    pos: f64,
    gain: f64,
    fade: Option<f64>,
}
pub struct Kick {
    sr: f64,
    patch: Patch,
    pub data: Arc<Vec<f32>>,
    voices: Vec<Voice>,
    pattern: [u8; 16],
    clock: f64,
    step: usize,
    looping: bool,
    compressor: Compressor,
}
impl Kick {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(super::Engine::Kick);
        Self {
            sr,
            patch: p,
            data: Arc::new(render(p)),
            voices: vec![],
            pattern: [2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
            clock: 0.,
            step: 0,
            looping: false,
            compressor: Compressor::new(sr, -1., 20., 0., 0.002, 0.08),
        }
    }
    pub fn set_rhythm(&mut self, p: [u8; 16]) {
        self.pattern = p.map(|v| v.min(2));
    }
    pub fn configure(&mut self, p: Patch) {
        if self.patch.values[..19] != p.values[..19] {
            self.data = Arc::new(render(p));
        }
        self.patch = p;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Trigger(v) | Action::Note(_, true, v) => {
                // An audio-rate graph cable may update the next strike's
                // blueprint hundreds of times between hits. Commit the latest
                // requested blueprint exactly as this strike begins.
                if self.patch != p {
                    self.configure(p);
                }
                if p.values[21] > 0.5 {
                    for v in &mut self.voices {
                        v.fade = Some(0.);
                    }
                }
                if self.voices.len() >= 32 {
                    self.voices.remove(0);
                }
                self.voices.push(Voice {
                    data: self.data.clone(),
                    pos: 0.,
                    gain: v.clamp(0.15, 1.).powf(1.4),
                    fade: None,
                });
            }
            Action::Clear | Action::Reset => self.voices.clear(),
            Action::Pattern(i) => {
                let i = i.min(15);
                self.pattern[i] = (self.pattern[i] + 1) % 3;
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        let looping = p.values[22] > 0.5;
        if looping && !self.looping {
            self.step = 0;
            self.clock = 0.;
        }
        self.looping = looping;
        if looping {
            if self.clock <= 0. {
                let v = self.pattern[self.step];
                if v > 0 {
                    self.action(Action::Trigger(if v == 2 { 1. } else { 0.76 }), p);
                }
                self.step = (self.step + 1) % 16;
                self.clock += 60. / p.values[20] / 4.;
            }
            self.clock -= 1. / self.sr;
        }
        let mut x = 0.;
        for v in &mut self.voices {
            let i = v.pos as usize;
            if i < v.data.len() {
                let a = v.data[i] as f64;
                let b = v.data.get(i + 1).copied().unwrap_or(0.) as f64;
                let fade = if let Some(t) = v.fade.as_mut() {
                    *t += 1. / self.sr;
                    (1. - *t / 0.005).max(0.)
                } else {
                    1.
                };
                x += (a + (b - a) * v.pos.fract()) * v.gain * fade;
                v.pos += 48000. / self.sr;
            }
        }
        self.voices
            .retain(|v| v.pos < (v.data.len() as f64) && v.fade.map(|t| t < 0.006).unwrap_or(true));
        x *= 10f64.powf(p.values[19] / 20.);
        let x = self.compressor.sample(x);
        [x, x]
    }
    pub fn view(&self) -> View {
        View {
            a: self
                .data
                .iter()
                .step_by((self.data.len() / 512).max(1))
                .map(|v| *v as f64)
                .collect(),
            b: self.pattern.iter().map(|v| *v as f64).collect(),
            info: format!(
                "{:.1} Hz · {:.2} s rendered hit · {} active voices",
                f0(&self.patch.values),
                self.data.len() as f64 / 48000.,
                self.voices.len()
            ),
            ..View::default()
        }
    }
}
