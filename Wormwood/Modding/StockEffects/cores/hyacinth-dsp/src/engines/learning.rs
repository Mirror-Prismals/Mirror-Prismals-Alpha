//! Learning Oscillator. The mechanical trajectory is rebuilt on the rack worker.
use super::table_bank::{band, fold, make_bank, mix, pack, rgb, sine, unpack, Player, N};
use super::{Action, Patch, View};
use std::f64::consts::TAU;

const DEFAULT: [f64; 16] = [
    440., 0.45, 0.35, 0., 0., 0., 1., 5., 0., 0., 0., 0., -18., 1., 0., 0.,
];

fn transform(sample: f64, a: f64, b: f64, amount: f64, mode: u8, angle: f64) -> f64 {
    if amount < 0.00001 {
        return sample;
    }
    let word = pack(sample.clamp(-0.9999, 0.9999));
    let [r, g, blue] = [16, 8, 0].map(|shift| ((word >> shift) & 255u32) as f64 / 127.5 - 1.);
    let [r, g, blue] = match mode {
        0 | 1 => {
            let theta = amount * 2.65
                + angle
                + if mode == 1 {
                    1.8 * amount * (a - b)
                } else {
                    0.
                };
            let co = theta.cos();
            let si = theta.sin() / 3f64.sqrt();
            let m = (r + g + blue) / 3.;
            [
                fold(m + co * (r - m) + si * (blue - g)),
                fold(m + co * (g - m) + si * (r - blue)),
                fold(m + co * (blue - m) + si * (g - r)),
            ]
        }
        2 => [
            ((1. + amount * 5.) * r + amount * 2. * a).sin(),
            ((1. + amount * 4.) * g - amount * 2. * b).sin(),
            ((1. + amount * 3.) * blue + amount * (a + b)).sin(),
        ],
        _ => [
            fold(g + amount * a * blue),
            fold(blue - amount * b * r),
            fold(r + amount * a * b),
        ],
    };
    mix(sample, unpack(rgb(r, g, blue)), amount * 0.88)
}

fn condition(trace: &mut [f32]) {
    let seam = (trace[N - 1] as f64) - (trace[0] as f64);
    let mut mean = 0.;
    for (i, v) in trace.iter_mut().enumerate() {
        *v = (*v as f64 - seam * i as f64 / (N - 1) as f64) as f32;
        mean += *v as f64;
    }
    mean /= N as f64;
    let mut peak = 0f64;
    for v in trace.iter_mut() {
        *v = (*v as f64 - mean) as f32;
        peak = peak.max((*v as f64).abs());
    }
    let gain = if peak > 1e-5 { 0.82 / peak } else { 0. };
    for v in trace {
        *v = (*v as f64 * gain) as f32;
    }
}
pub struct Instrument {
    sr: f64,
    p: [f64; 16],
    previous_patch: [f64; 16],
    actual: [f64; 6],
    strength: [f64; 6],
    clock: f64,
    seed: u32,
    tau: f64,
    error: f64,
    rounds: usize,
    raw: [Vec<f32>; 2],
    phase: [f64; 2],
    pitch: f64,
    midi_pitch: Option<f64>,
    detune: f64,
    offset: f64,
    gain: f64,
    smooth: f64,
    words: [u32; 2],
    player: Player,
    control_clock: f64,
    build_clock: f64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let raw = [sine(), sine()];
        Self {
            sr,
            p: DEFAULT,
            previous_patch: DEFAULT,
            actual: DEFAULT[..6].try_into().unwrap(),
            strength: [0.; 6],
            clock: 0.,
            seed: 1,
            tau: 5.,
            error: 0.,
            rounds: 0,
            player: Player::new([make_bank(&raw[0]), make_bank(&raw[1])]),
            raw,
            pitch: 440.,
            midi_pitch: None,
            detune: 0.,
            offset: 0.,
            gain: 0.,
            smooth: 1. - (-1. / (sr * 0.008)).exp(),
            phase: [0.; 2],
            words: [8388608; 2],
            control_clock: 0.,
            build_clock: 0.,
        }
    }
    pub(super) fn set_midi_pitch(&mut self,hz:Option<f64>) {
        if hz.is_some() && self.midi_pitch.is_none() {self.pitch=hz.unwrap();}
        if hz.is_none() && self.midi_pitch.is_some() {self.p[0]=self.previous_patch[0];}
        self.midi_pitch=hz;
    }
    pub(super) fn graph_pitch(&self) -> (f64, f64) {
        (self.p[0], self.previous_patch[0])
    }
    pub(super) fn detach_pitch(&mut self, played: f64, nominal: f64) {
        self.p[0] = played;
        self.previous_patch[0] = nominal;
    }
    pub fn configure(&mut self, patch: Patch) {
        // Preserve MIDI pitch and action changes until that AU parameter changes.
        for i in 0..16 {
            if patch.values[i] != self.previous_patch[i] {
                self.p[i] = patch.values[i];
            }
        }
        self.previous_patch.copy_from_slice(&patch.values[..16]);
    }
    fn advance(&mut self, dt: f64) {
        let frozen = self.p[15] >= 0.5;
        let mut total = 0.;
        for i in 0..6 {
            let mut a = self.actual[i];
            let mut t = self.p[i];
            if i == 0 {
                a = a.log2();
                t = t.log2();
            }
            let err = (t - a).abs() / if i == 0 { 2. } else { 1. };
            total += err;
            if !frozen && self.p[13] >= 0.5 {
                let evidence = (err * 4.).clamp(0., 1.);
                self.strength[i] +=
                    (1. - self.strength[i]) * (1. - (-dt * self.p[6] * evidence * 0.5).exp());
            }
            let tau = 0.025 + self.p[7] * (1. - self.strength[i]).powi(2);
            if i == 0 {
                self.tau = if frozen { 0.025 } else { tau };
            }
            if !frozen || i == 0 {
                a = mix(a, t, 1. - (-dt / if frozen { 0.025 } else { tau }).exp());
                self.actual[i] = if i == 0 { 2f64.powf(a) } else { a };
            }
        }
        self.error = total / 6.;
        if !frozen && self.p[14] >= 0.5 {
            self.clock += dt * self.p[6] * 0.34;
        }
    }
    fn trace(&self, ch: usize) -> Vec<f32> {
        let side = if ch == 0 { -self.p[9] } else { self.p[9] };
        let [_, tension, mass, curiosity, color, feedback] = self.actual;
        let k = (0.008 + 0.23 * tension * tension) * (1. + side * 0.045);
        let momentum = 0.18 + 0.785 * mass;
        let h1 = (2 + self.seed % 5) as f64;
        let h2 = (3 + (self.seed * 3) % 7) as f64;
        let seed_phase = self.seed as f64 * 0.731;
        let mut pos = [0.; 3];
        let mut velocity = [0.; 3];
        let mut trace = vec![0.; N];
        for step in 0..4 * N {
            let i = step % N;
            let phase = TAU * i as f64 / N as f64;
            for j in 0..3 {
                let ph = phase + j as f64 * TAU / 3.;
                let goal = ph.sin()
                    + curiosity
                        * (0.38 * (ph * h1 + seed_phase + self.clock + side * 0.8).sin()
                            + 0.25 * (ph * h2 - seed_phase * 0.7 - self.clock * 0.63).sin()
                            + 0.28 * ((ph * 2. + side).sin() * (1. + curiosity * 10.)).tanh());
                let old = self.raw[ch][(i + j * 79) % N] as f64;
                let other = self.raw[1 - ch][(i + j * 53 + 41) % N] as f64;
                let prediction = goal + feedback * (0.72 * old + 0.28 * self.p[9] * other);
                let neighbor = pos[(j + 1) % 3] - pos[(j + 2) % 3];
                let force = prediction - pos[j] + color * 0.18 * neighbor;
                velocity[j] = (momentum * velocity[j] + k * force
                    - k * curiosity * 0.12 * pos[j] * pos[j] * pos[j])
                    .clamp(-0.6, 0.6);
                pos[j] = (pos[j] + velocity[j]).clamp(-2.5, 2.5);
            }
            if step >= N * 3 {
                trace[i] = transform(
                    (pos[0] * 0.68).clamp(-0.999, 0.999),
                    pos[1],
                    pos[2],
                    color,
                    self.p[8].round() as u8,
                    side * color * 0.48,
                ) as f32;
            }
        }
        condition(&mut trace);
        trace
    }
    fn build(&mut self) {
        if self.p[15] >= 0.5 {
            return;
        }
        self.raw = if self.actual[3] + self.actual[4] + self.actual[5] < 1e-6 {
            [sine(), sine()]
        } else {
            [self.trace(0), self.trace(1)]
        };
        self.rounds += 1;
        self.player.replace(
            [make_bank(&self.raw[0]), make_bank(&self.raw[1])],
            self.sr * 0.065,
        );
    }
    pub fn action(&mut self, action: Action, _: Patch) {
        match action {
            Action::Note(n, true, _) => {
                self.p[0] = (440. * 2f64.powf((n as f64 - 69.) / 12.)).clamp(25., 4000.)
            }
            Action::NewSeed => {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223) % 997;
                self.p[15] = 0.;
                if self.p[3] < 0.12 {
                    self.p[3] = 0.55;
                }
            }
            Action::Reset => {
                let level = self.p[12];
                self.p = DEFAULT;
                self.p[12] = level;
                self.actual.copy_from_slice(&DEFAULT[..6]);
                self.strength.fill(0.);
                self.clock = 0.;
                self.seed = 1;
                self.tau = 5.;
                self.error = 0.;
                self.rounds = 0;
                self.raw = [sine(), sine()];
                self.player.replace(
                    [make_bank(&self.raw[0]), make_bank(&self.raw[1])],
                    self.sr * 0.065,
                );
            }
            _ => {}
        }
    }
    fn voice_sample(&mut self) -> [f64; 2] {
        self.pitch += (self.midi_pitch.unwrap_or(self.actual[0]) - self.pitch) * self.smooth;
        self.detune += (self.p[10] - self.detune) * self.smooth;
        self.offset += (self.p[11] - self.offset) * self.smooth;
        self.gain += (10f64.powf(self.p[12] / 20.).min(0.5) - self.gain) * self.smooth;
        let spread = 2f64.powf(self.detune / 2400.);
        let hz = [self.pitch / spread, self.pitch * spread];
        let level = band(self.sr, hz[0].max(hz[1]));
        for ch in 0..2 {
            let ph = self.phase[ch] + if ch == 1 { self.offset } else { 0. };
            self.words[ch] = pack(self.player.sample(ch, ph, level) * self.gain);
            self.phase[ch] = (self.phase[ch] + hz[ch] / self.sr) % 1.;
        }
        self.player.advance();
        self.words.map(unpack)
    }
    pub fn sample(&mut self, _: Patch) -> [f64; 2] {
        // UI animation frames and 100 ms rebuilding are driven by rendered time on native hosts.
        self.control_clock += 60.;
        self.build_clock += 10.;
        if self.control_clock >= self.sr {
            self.control_clock -= self.sr;
            self.advance(1. / 60.);
        }
        if self.build_clock >= self.sr {
            self.build_clock -= self.sr;
            self.build();
        }
        self.voice_sample()
    }
    pub fn view(&self) -> View {
        let mut a = vec![
            self.words[0] as f64,
            self.words[1] as f64,
            self.actual[0],
            self.tau,
            self.error,
            self.p[11],
        ];
        a.extend(self.strength);
        a.extend(self.actual);
        for trace in &self.raw {
            a.extend(trace.iter().map(|x| *x as f64));
        }
        View {
            a,
            info: format!(
                "{:.1} Hz · response {:.2} s · mismatch {:.3}",
                self.midi_pitch.unwrap_or(self.actual[0]), self.tau, self.error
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
                0.5551908612251282,
                -0.8136462569236755,
                0.1351939354328423,
                380.3652741939374,
                -0.01947808265686035,
                -0.0846627950668335,
            ],
            [
                0.6125122904777527,
                -0.754463255405426,
                0.2521104706878651,
                327.8132895881715,
                -0.08694148063659668,
                -0.036626458168029785,
            ],
            [
                0.547829806804657,
                -0.763644278049469,
                0.35322059942458867,
                285.0075539882438,
                -0.034265756607055664,
                0.07948386669158936,
            ],
            [
                0.7576091289520264,
                -0.6755572557449341,
                0.43320524835237195,
                253.5980625890762,
                0.08630526065826416,
                -0.0709676742553711,
            ],
        ];
        let mut engine = Instrument::new(48000.);

        engine.p[..6].copy_from_slice(&[208., 0.78, 0.89, 0.89, 0.77, 0.72]);
        engine.p[6] = 3.5;
        engine.p[7] = 0.48;
        engine.p[9] = 0.83;
        engine.p[10] = 17.;
        engine.p[11] = 0.26;
        engine.p[14] = 1.;
        for (mode, expected) in expected.into_iter().enumerate() {
            engine.p[8] = mode as f64;
            engine.advance(0.083);
            engine.build();
            let first = engine.raw[0][57] as f64;
            let second = engine.raw[1][399] as f64;
            let third = engine.strength[0];
            let fourth = engine.actual[0];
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
