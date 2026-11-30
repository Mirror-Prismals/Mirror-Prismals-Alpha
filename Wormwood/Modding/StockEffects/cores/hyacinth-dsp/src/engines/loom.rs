//! Color Loom. Each reconstruction preserves all three RGB features at every scale.
use super::table_bank::{band, byte, fold, make_bank, mix, pack, rgb, sine, unpack, Player, N};
use super::{Action, Patch, View};
use std::f64::consts::TAU;

const DEFAULT: [f64; 19] = [
    110., 4., 0.65, 0.38, 0.64, 0.68, 0.8, 0.65, 0.7, 0.22, 0.2, 0.8, 8., 0.13, 0.6, -18., 0., 0.,
    1.,
];
type Field = [Vec<f64>; 3];

fn field(n: usize) -> Field {
    std::array::from_fn(|_| vec![0.; n])
}
fn downsample(a: &Field) -> Field {
    let n = a[0].len();
    let mask = n - 1;
    std::array::from_fn(|ch| {
        (0..n / 2)
            .map(|i| {
                let j = i * 2;
                let x = &a[ch];
                (x[(j + n - 2) & mask]
                    + 4. * x[(j + n - 1) & mask]
                    + 6. * x[j]
                    + 4. * x[(j + 1) & mask]
                    + x[(j + 2) & mask])
                    / 16.
            })
            .collect()
    })
}
// Circular linear interpolation exactly matches the original decoder.
fn upsample(a: &Field) -> Field {
    std::array::from_fn(|ch| {
        let x = &a[ch];
        let mut b = vec![0.; x.len() * 2];
        for i in 0..x.len() {
            b[i * 2] = x[i];
            b[i * 2 + 1] = (x[i] + x[(i + 1) % x.len()]) * 0.5;
        }
        b
    })
}
fn normalize(a: &mut Field) {
    let mut peak = 0f64;
    for x in a.iter_mut() {
        let mean = x.iter().sum::<f64>() / x.len() as f64;
        for v in x {
            *v -= mean;
            peak = peak.max(v.abs());
        }
    }
    if peak > 0.88 {
        for v in a.iter_mut().flatten() {
            *v *= 0.88 / peak;
        }
    }
}
fn rotate([r, g, b]: [f64; 3], co: f64, si: f64) -> [f64; 3] {
    let mean = (r + g + b) / 3.;
    [
        mean + co * (r - mean) + si * (b - g),
        mean + co * (g - mean) + si * (r - b),
        mean + co * (b - mean) + si * (g - r),
    ]
}

struct Core {
    seed: u32,
    clock: f64,
    rounds: u64,
    depth: usize,
    fields: [Field; 2],
    enc: Vec<Field>,
    dec: Vec<Field>,
    skips: Vec<f64>,
}
impl Core {
    fn new() -> Self {
        let mut core = Self {
            seed: 17,
            clock: 0.,
            rounds: 0,
            depth: 4,
            fields: [field(N), field(N)],
            enc: Vec::new(),
            dec: Vec::new(),
            skips: Vec::new(),
        };
        core.reset(&DEFAULT, false);
        core
    }
    fn seed_field(&self, ch: usize, p: &[f64; 19]) -> Field {
        let side = if ch == 0 { -p[11] } else { p[11] };
        let h1 = (2 + self.seed % 5) as f64;
        let h2 = (7 + (self.seed >> 3) % 9) as f64;
        std::array::from_fn(|c| {
            let ph = (self.seed % 997) as f64 * 0.013 + c as f64 * 1.7 + side * 0.24;
            let drift = p[10] * 0.65 * (self.clock * 0.51 + c as f64 + side).sin();
            (0..N)
                .map(|i| {
                    let t = TAU * i as f64 / N as f64 + c as f64 * TAU / 3.;
                    0.7 * t.sin()
                        + p[9]
                            * (0.21 * (h1 * t + ph + drift).sin()
                                + 0.11 * (h2 * t - ph * 0.6 - drift * 0.7).sin())
                })
                .collect()
        })
    }
    fn reset(&mut self, p: &[f64; 19], new_seed: bool) {
        if new_seed {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        }
        self.clock = 0.;
        self.rounds = 0;
        self.fields = [self.seed_field(0, p), self.seed_field(1, p)];
    }
    fn layer(&self, a: &Field, level: usize, ch: usize, decoder: bool, p: &[f64; 19]) -> Field {
        let n = a[0].len();
        let side = if ch == 0 { -p[11] } else { p[11] };
        let level = level as f64;
        let color = p[3];
        let amount = color * if decoder { 0.28 } else { 0.22 } * (1. + level * 0.12);
        let angle = color * (0.31 + level * 0.27) * if decoder { -1. } else { 1. }
            + side * color * 0.22
            + p[10] * 0.24 * (self.clock * 0.43 + level * 0.9).sin();
        let (si, co) = angle.sin_cos();
        let si = si / 3f64.sqrt();
        let edge = p[9] * 0.16 * (level + side * 0.7).sin();
        let wet = (color * 1.4).min(1.);
        let mut out = field(n);
        for i in 0..n {
            let prev = (i + n - 1) % n;
            let next = (i + 1) % n;
            let features = std::array::from_fn(|c| {
                0.6 * a[c][i]
                    + 0.2 * (a[c][prev] + a[c][next])
                    + edge * (a[(c + 1) % 3][next] - a[(c + 1) % 3][prev])
            });
            let [x, y, z] = rotate(features, co, si);
            let nonlinear = match p[16].round() as u8 {
                1 => [
                    fold(x * (1. + 4. * amount)),
                    fold(y * (1. + 3. * amount)),
                    fold(z * (1. + 5. * amount)),
                ],
                2 => [
                    fold(x + 3. * amount * y * z),
                    fold(y - 3. * amount * z * x),
                    fold(z + 3. * amount * x * y),
                ],
                3 => [
                    (x + 4. * amount * (y * y - z * z)).sin(),
                    (y + 5. * amount * x * z).sin(),
                    (z - 5. * amount * x * y).sin(),
                ],
                _ => [
                    ((1. + 2. * amount) * x).sin(),
                    ((1. + 2.3 * amount) * y).sin(),
                    ((1. + 1.7 * amount) * z).sin(),
                ],
            };
            for (c, v) in [x, y, z].into_iter().enumerate() {
                out[c][i] = mix(v, nonlinear[c], wet).clamp(-1.5, 1.5);
            }
        }
        out
    }
    fn reconstruct(&mut self, input: Field, ch: usize, p: &[f64; 19]) -> Field {
        self.depth = p[1].round().clamp(3., 6.) as usize;
        self.skips = (0..self.depth)
            .map(|i| {
                let t = i as f64 / (self.depth - 1) as f64;
                p[2] * if t < 0.34 {
                    p[6]
                } else if t < 0.67 {
                    p[7]
                } else {
                    p[8]
                }
            })
            .collect();
        let mut enc = Vec::with_capacity(self.depth + 1);
        let mut a = input;
        for level in 0..self.depth {
            let layer = self.layer(&a, level, ch, false, p);
            a = downsample(&layer);
            enc.push(layer);
        }
        enc.push(self.layer(&a, self.depth, ch, false, p));
        a = self.layer(&enc[self.depth], self.depth, ch, true, p);
        normalize(&mut a);
        let mut dec = Vec::new();
        if ch == 0 {
            dec.push(a.clone());
        }
        for level in (0..self.depth).rev() {
            let mut up = upsample(&a);
            let skip = &enc[level];
            let s = 1.6 * self.skips[level];
            let angle = p[3] * (level + 1) as f64 * 0.38
                + if ch == 0 { -1. } else { 1. } * p[11] * p[3] * 0.15;
            let (si, co) = angle.sin_cos();
            let si = si / 3f64.sqrt();
            for i in 0..up[0].len() {
                let tint = rotate([skip[0][i], skip[1][i], skip[2][i]], co, si);
                for c in 0..3 {
                    up[c][i] = (up[c][i] + s * tint[c]) / (1. + s);
                }
            }
            a = self.layer(&up, level, ch, true, p);
            if ch == 0 {
                dec.push(a.clone());
            }
        }
        normalize(&mut a);
        if ch == 0 {
            dec.reverse();
            dec[0] = a.clone();
            self.enc = enc;
            self.dec = dec;
        }
        a
    }
    fn step(&mut self, dt: f64, p: &[f64; 19]) -> [Vec<f32>; 2] {
        self.clock += dt.clamp(0., 2.) * (1. + p[10]);
        let raw = std::array::from_fn(|ch| {
            let mut input = self.seed_field(ch, p);
            let fb = 0.94 * p[4];
            for c in 0..3 {
                for i in 0..N {
                    input[c][i] = mix(input[c][i], self.fields[ch][c][i], fb);
                }
            }
            let a = self.reconstruct(input, ch, p);
            let mut mean = 0.;
            let mut table: Vec<f32> = (0..N)
                .map(|i| {
                    let dry = 0.8 * a[0][i] + 0.14 * a[1][i] + 0.06 * a[2][i];
                    let w = rgb(a[0][i], a[1][i], a[2][i]);
                    let sample = (mix(dry, unpack(w), 0.55 * p[3])
                        + 0.12 * (TAU * i as f64 / N as f64).sin())
                        as f32;
                    mean += sample as f64;
                    sample
                })
                .collect();
            mean /= N as f64;
            let mut peak = 0f64;
            for v in &mut table {
                *v = (*v as f64 - mean) as f32;
                peak = peak.max((*v as f64).abs());
            }
            let gain = if peak > 1e-8 { 0.84 / peak } else { 0. };
            for v in &mut table {
                *v = (*v as f64 * gain) as f32;
            }
            self.fields[ch] = a;
            table
        });
        self.rounds += 1;
        raw
    }
}
pub struct Instrument {
    sr: f64,
    p: [f64; 19],
    previous_patch: [f64; 19],
    actual: [f64; 19],
    core: Core,
    player: Player,
    timer_clock: f64,
    elapsed: f64,
    credit: f64,
    dirty: bool,
    frames: u64,
    phase: [f64; 2],
    hz: [f64; 2],
    level: (usize, usize, f64),
    target_gain: f64,
    gain: f64,
    gain_a: f64,
    energy: f64,
    env: f64,
    env_a: f64,
    decay: f64,
    dc: [f64; 2],
    prev: [f64; 2],
    dc_r: f64,
    words: [u32; 2],
    scope: [[f32; 256]; 2],
    at: usize,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let initial = vec![sine(); 7];
        let mut result = Self {
            sr,
            p: DEFAULT,
            previous_patch: DEFAULT,
            actual: DEFAULT,
            core: Core::new(),
            player: Player::new([initial.clone(), initial]),
            timer_clock: 0.,
            elapsed: 0.,
            credit: 0.,
            dirty: true,
            frames: 0,
            phase: [0.; 2],
            hz: [110.; 2],
            level: (0, 1, 0.),
            target_gain: 0.,
            gain: 0.,
            gain_a: 1. - (-1. / (sr * 0.006)).exp(),
            energy: 1.,
            env: 0.,
            env_a: 1. - (-1. / (sr * 0.002)).exp(),
            decay: 1.,
            dc: [0.; 2],
            prev: [0.; 2],
            dc_r: (-TAU * 6. / sr).exp(),
            words: [8388608; 2],
            scope: [[0.; 256]; 2],
            at: 0,
        };
        result.controls();
        result
    }
    pub(super) fn graph_pitch(&self) -> (f64, f64) {
        (self.p[0], self.previous_patch[0])
    }
    pub(super) fn detach_pitch(&mut self, played: f64, nominal: f64) {
        self.p[0] = played;
        self.previous_patch[0] = nominal;
    }
    pub fn configure(&mut self, patch: Patch) {
        for i in 0..19 {
            if patch.values[i] != self.previous_patch[i] {
                self.p[i] = patch.values[i];
                if (1..=11).contains(&i) || i == 16 {
                    self.dirty = true;
                }
                if i == 17 {
                    self.credit = 0.;
                    self.elapsed = 0.;
                }
            }
        }
        self.previous_patch.copy_from_slice(&patch.values[..19]);
    }
    fn period(&self) -> f64 {
        1. / (0.5 * 60f64.powf(self.p[5]))
    }
    fn rebuild(&mut self, dt: f64) {
        let raw = self.core.step(dt, &self.p);
        let banks = [make_bank(&raw[0]), make_bank(&raw[1])];
        self.player
            .replace(banks, self.sr * (self.period() * 0.85).clamp(0.018, 0.16));
        self.dirty = false;
        self.elapsed = 0.;
    }
    pub fn action(&mut self, action: Action, _: Patch) {
        match action {
            Action::Note(n, true, _) => {
                self.p[0] = (440. * 2f64.powf((n as f64 - 69.) / 12.)).clamp(25., 2000.);
                self.energy = 1.;
            }
            Action::Trigger(_) => self.energy = 1.,
            Action::Measure(0) => {
                self.p[17] = 1.;
                self.credit = 0.;
                self.rebuild(self.period());
                self.energy = 1.;
            }
            Action::Reset | Action::NewSeed => {
                self.core.reset(&self.p, matches!(action, Action::NewSeed));
                self.rebuild(0.);
                self.energy = 1.;
            }
            _ => {}
        }
    }
    fn controls(&mut self) {
        for i in [0, 11, 12, 13, 15, 14, 18] {
            let a = 1. - (-16. / (self.sr * if i == 0 { 0.02 } else { 0.045 })).exp();
            if i == 0 {
                self.actual[i] *= (self.p[i] / self.actual[i]).powf(a);
            } else {
                self.actual[i] += (self.p[i] - self.actual[i]) * a;
            }
            if (self.actual[i] - self.p[i]).abs() < 1e-7 {
                self.actual[i] = self.p[i];
            }
        }
        let width = self.actual[11];
        let spread = 2f64.powf(self.actual[12] * width / 2400.);
        self.hz = [self.actual[0] / spread, self.actual[0] * spread];
        self.level = band(self.sr, self.hz[0].max(self.hz[1]));
        self.target_gain = 10f64.powf(self.actual[15] / 20.);
        self.decay = (-1000f64.ln() / (0.035 * 300f64.powf(self.actual[14]) * self.sr)).exp();
    }
    fn voice_sample(&mut self) -> [f64; 2] {
        if self.frames % 16 == 0 {
            self.controls();
        }
        self.gain += (self.target_gain - self.gain) * self.gain_a;
        self.energy *= self.decay;
        self.env += (self.actual[18].max(self.energy) - self.env) * self.env_a;
        for ch in 0..2 {
            let off = if ch == 0 {
                0.
            } else {
                self.actual[13] * self.actual[11]
            };
            let x = self.player.sample(ch, self.phase[ch] + off, self.level);
            self.dc[ch] = x - self.prev[ch] + self.dc_r * self.dc[ch];
            self.prev[ch] = x;
            self.phase[ch] = (self.phase[ch] + self.hz[ch] / self.sr) % 1.;
        }
        let mid = (self.dc[0] + self.dc[1]) * 0.5;
        let side = (self.dc[0] - self.dc[1]) * 0.5 * self.actual[11];
        self.words = [mid + side, mid - side].map(|v| pack(0.85 * v * self.gain * self.env));
        let out = self.words.map(unpack);
        for ch in 0..2 {
            self.scope[ch][self.at] = out[ch] as f32;
        }
        self.at = (self.at + 1) % 256;
        self.player.advance();
        self.frames += 1;
        out
    }
    pub fn sample(&mut self, _: Patch) -> [f64; 2] {
        if self.frames == 0 {
            self.rebuild(0.);
        }
        // The source checks reconstruction credit on a 20 ms timer. A native
        // worker derives that timer from the host sample clock for offline use.
        self.timer_clock += 50.;
        if self.timer_clock >= self.sr {
            self.timer_clock -= self.sr;
            if self.p[17] < 0.5 {
                self.credit += 0.02;
                self.elapsed += 0.02;
                let period = self.period();
                if self.dirty || self.credit >= period {
                    self.rebuild(self.elapsed);
                    self.credit %= period;
                }
            }
        }
        self.voice_sample()
    }
    pub fn view(&self) -> View {
        let c = &self.core;
        let mut a = vec![
            self.words[0] as f64,
            self.words[1] as f64,
            self.actual[0],
            c.rounds as f64,
            c.depth as f64,
        ];
        for level in 0..c.enc.len() {
            let enc = &c.enc[level];
            a.push(c.skips.get(level).copied().unwrap_or(0.));
            for x in enc {
                a.push(byte(x[(x.len() as f64 * 0.19) as usize]) as f64);
            }
            for x in [&enc[0], &c.dec[level][0]] {
                a.extend((0..32).map(|i| x[i * x.len() / 32]));
            }
        }
        let mut b = Vec::with_capacity(512);
        for x in &self.scope {
            b.extend((0..256).map(|i| x[(self.at + i) % 256] as f64));
        }
        View {
            a,
            b,
            info: format!(
                "{:.1} Hz · pass {} · {} points",
                self.actual[0],
                c.rounds,
                N >> c.depth
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Golden states and PCM samples obtained by running four successive full passes
    // of the supplied JavaScript at 48 kHz, with a new bank partway through each fade.
    #[test]
    fn matches_original_across_color_modes_and_overlapping_fades() {
        let expected = [
            [
                0.8115954399108887,
                -0.5163010954856873,
                0.9761044789877238,
                -0.04531409854772989,
                -0.05689668655395508,
                0.05334639549255371,
            ],
            [
                0.4511309564113617,
                0.27022862434387207,
                0.9669081624798599,
                -0.1082139214035358,
                -0.07512104511260986,
                0.017365694046020508,
            ],
            [
                0.16258838772773743,
                0.38563185930252075,
                0.8221522493932394,
                -0.16991185746836113,
                -0.061693549156188965,
                0.03674495220184326,
            ],
            [
                0.053022366017103195,
                0.034813620150089264,
                0.47938744420962043,
                0.36845349081309137,
                0.00945901870727539,
                -0.0007753372192382812,
            ],
        ];
        let mut engine = Instrument::new(48000.);

        engine.p[0] = 183.;
        engine.p[11] = 0.83;
        engine.p[3] = 0.78;
        engine.p[2] = 0.7;
        engine.p[7] = 0.5;
        engine.p[4] = 0.84;
        engine.p[13] = 0.19;
        engine.p[12] = 11.;
        for (mode, expected) in expected.into_iter().enumerate() {
            engine.p[16] = mode as f64;
            engine.p[1] = mode as f64 + 3.;
            let raw = engine.core.step(0.107, &engine.p);
            engine.player.replace(
                [make_bank(&raw[0]), make_bank(&raw[1])],
                engine.sr * (engine.period() * 0.85).clamp(0.018, 0.16),
            );
            let first = raw[0][57] as f64;
            let second = raw[1][399] as f64;
            let third = engine.core.enc[2][1][3];
            let fourth = engine.core.dec[1][0][6];
            let mut l = 0.;
            let mut r = 0.;
            for i in 0..1379 {
                let s = engine.voice_sample();
                if i == 1024 {
                    l = s[0];
                }
                r = s[1];
            }
            let got = [first, second, third, fourth, l, r];
            for (i, (actual, want)) in got.into_iter().zip(expected).enumerate() {
                assert!(
                    (actual - want).abs() < 1e-7,
                    "mode {mode} item {i}: {actual} vs {want}"
                );
            }
        }
    }
}
