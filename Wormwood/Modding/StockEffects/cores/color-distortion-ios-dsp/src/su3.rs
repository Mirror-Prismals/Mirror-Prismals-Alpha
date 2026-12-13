//! Port of the supplied SU(3) Color Lab core. No changes to the original IFS DSP.
//! Three complex amplitudes, eight generator directions, packed stereo readout.
use ifs_dsp::{ColorEncoding, Snapshot, Source};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub rate: f64,
    pub mix: f64,
    pub twist: f64,
    pub feedback: f64,
    pub drive: f64,
    pub wet: f64,
    pub level: f64,
    pub source: Source,
}
impl Default for Params {
    fn default() -> Self {
        Self {
            rate: 160.0,
            mix: 0.62,
            twist: 0.22,
            feedback: 0.42,
            drive: 0.28,
            wet: 1.0,
            level: 0.08,
            source: Source::Mid,
        }
    }
}

#[derive(Clone)]
pub struct Qutrit {
    pub q: [f64; 6],
    pub colors: [f64; 6],
    stage: usize,
    progress: f64,
    count: u64,
}
impl Qutrit {
    pub fn new() -> Self {
        let mut e = Self {
            q: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            colors: [0.0; 6],
            stage: 0,
            progress: 0.0,
            count: 0,
        };
        e.read();
        e
    }
    fn pair(&mut self, i: usize, j: usize, x: bool, angle: f64) {
        let c = (angle / 2.0).cos();
        let s = (angle / 2.0).sin();
        let [ar, ai, br, bi] = [self.q[i], self.q[i + 1], self.q[j], self.q[j + 1]];
        if x {
            self.q[i] = c * ar + s * bi;
            self.q[i + 1] = c * ai - s * br;
            self.q[j] = c * br + s * ai;
            self.q[j + 1] = c * bi - s * ar;
        } else {
            self.q[i] = c * ar - s * br;
            self.q[i + 1] = c * ai - s * bi;
            self.q[j] = s * ar + c * br;
            self.q[j + 1] = s * ai + c * bi;
        }
    }
    fn diagonal(&mut self, a: f64, b: f64) {
        let sq3 = 3.0_f64.sqrt();
        for k in 0..3 {
            let angle = match k {
                0 => (a + b / sq3) / 2.0,
                1 => (-a + b / sq3) / 2.0,
                _ => -b / sq3,
            };
            let c = angle.cos();
            let s = angle.sin();
            let re = self.q[2 * k];
            let im = self.q[2 * k + 1];
            self.q[2 * k] = c * re + s * im;
            self.q[2 * k + 1] = c * im - s * re;
        }
    }
    pub fn norm(&self) -> f64 {
        self.q.iter().map(|x| x * x).sum()
    }
    fn read(&mut self) {
        for k in 0..3 {
            let i = 2 * k;
            let j = 2 * ((k + 1) % 3);
            let [re, im, br, bi] = [self.q[i], self.q[i + 1], self.q[j], self.q[j + 1]];
            self.colors[k] = 0.5 * ((re + br).powi(2) + (im + bi).powi(2));
            self.colors[k + 3] = 0.5 * ((re - bi).powi(2) + (im + br).powi(2));
        }
        for k in [0, 3] {
            let m = self.colors[k]
                .max(self.colors[k + 1])
                .max(self.colors[k + 2]);
            for j in k..k + 3 {
                self.colors[j] = if m > 1e-12 {
                    (self.colors[j] / m).clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
        }
    }
    pub fn step(&mut self, code: u32, p: &Params, sr: f64) {
        self.step_with_encoding(code, p, sr, ColorEncoding::Rgb, None);
    }
    fn step_with_encoding(
        &mut self,
        code: u32,
        p: &Params,
        sr: f64,
        encoding: ColorEncoding,
        feedback_override: Option<[f64; 3]>,
    ) {
        // Keep the RGB arithmetic order unchanged for the reference fixtures.
        // Icosik folds the encoded input and feedback readouts; the state
        // vector itself remains a normalized qutrit.
        let native_feedback = feedback_override.is_none();
        let feedback =
            feedback_override.unwrap_or([self.colors[3], self.colors[4], self.colors[5]]);
        let [r, g, b] = match encoding {
            ColorEncoding::Rgb => [
                p.drive * (2.0 * ((code >> 16) & 255) as f64 / 255.0 - 1.0)
                    + 1.35 * p.feedback * (2.0 * feedback[0] - 1.0),
                p.drive * (2.0 * ((code >> 8) & 255) as f64 / 255.0 - 1.0)
                    + 1.35 * p.feedback * (2.0 * feedback[1] - 1.0),
                p.drive * (2.0 * (code & 255) as f64 / 255.0 - 1.0)
                    + 1.35 * p.feedback * (2.0 * feedback[2] - 1.0),
            ],
            ColorEncoding::Icosik => std::array::from_fn(|i| {
                let byte = ((code >> (16 - i * 8)) & 255) as u8;
                p.drive * (2.0 * encoding.input_channel(byte) - 1.0)
                    + 1.35
                        * p.feedback
                        * (2.0
                            * if native_feedback {
                                encoding.readout_channel(feedback[i])
                            } else {
                                feedback[i]
                            }
                            - 1.0)
            }),
        };
        let mut rem = 4.0 * p.rate / sr;
        while rem > 1e-12 {
            let t = rem.min(1.0 - self.progress);
            let w = TAU * t;
            let m = p.mix;
            let z = p.twist;
            match self.stage {
                0 => {
                    self.pair(0, 2, true, w * (0.12 + 0.70 * m + 0.17 * r));
                    self.pair(0, 2, false, w * (0.04 + 0.35 * z + 0.23 * g));
                }
                1 => {
                    self.pair(2, 4, true, w * (0.19 + 0.63 * m + 0.21 * g));
                    self.pair(2, 4, false, w * (-0.08 - 0.32 * z + 0.21 * b));
                }
                2 => {
                    self.pair(0, 4, true, w * (0.07 + 0.53 * m + 0.19 * b));
                    self.pair(0, 4, false, w * (0.12 + 0.29 * z + 0.21 * r));
                }
                _ => self.diagonal(
                    w * (0.20 + 0.63 * z + 0.16 * (r - g)),
                    w * (0.11 - 0.37 * z + 0.17 * (b - r)),
                ),
            }
            self.progress += t;
            rem -= t;
            if self.progress >= 1.0 - 1e-10 {
                self.progress = 0.0;
                self.stage = (self.stage + 1) % 4;
            }
        }
        self.count = self.count.wrapping_add(1);
        if self.count & 2047 == 0 {
            let n = self.norm();
            if !n.is_finite() || n < 1e-12 {
                *self = Self::new();
                return;
            }
            let inv = 1.0 / n.sqrt();
            for v in &mut self.q {
                *v *= inv;
            }
        }
        self.read();
    }
}

#[derive(Clone)]
pub struct Processor {
    pub engine: Qutrit,
    encoding: ColorEncoding,
    subhex: bool,
    subhex_mix: f64,
    dyn_output: ifs_dsp::color_output::ColorOutput,
    firmware: ifs_dsp::firmware::Firmware,
    sr: f64,
    cur: Params,
    smooth: f64,
    dc: f64,
    prev: [f64; 2],
    dc_out: [f64; 2],
    env: f64,
    code: u32,
    frames: u64,
}
fn valid(x: f64, prev: f64, lo: f64, hi: f64) -> f64 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        prev
    }
}
pub fn sample_code(x: f64) -> u32 {
    ((x.clamp(-1.0, 1.0) * 8388608.0 + 0.5)
        .floor()
        .clamp(-8388608.0, 8388607.0)
        + 8388608.0) as u32
}
fn packed(c: &[f64; 6], k: usize) -> f64 {
    let r = (c[k].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
    let g = (c[k + 1].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
    let b = (c[k + 2].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
    (r * 65536.0 + g * 256.0 + b - 8388608.0) / 8388608.0
}
impl Processor {
    pub fn new(sr: f64, p: Params) -> Self {
        let sr = if sr.is_finite() && sr >= 8000.0 {
            sr
        } else {
            48000.0
        };
        let mut s = Self {
            engine: Qutrit::new(),
            encoding: ColorEncoding::Rgb,
            subhex: false,
            subhex_mix: 0.0,
            dyn_output: ifs_dsp::color_output::ColorOutput::default(),
            firmware: ifs_dsp::firmware::Firmware::default(),
            sr,
            cur: Params::default(),
            smooth: 1.0 - (-1.0 / (0.012 * sr)).exp(),
            dc: (-TAU * 18.0 / sr).exp(),
            prev: [0.0; 2],
            dc_out: [0.0; 2],
            env: 0.0,
            code: 8388608,
            frames: 0,
        };
        s.cur = s.sanitized(p);
        s
    }
    fn sanitized(&self, p: Params) -> Params {
        Params {
            rate: valid(p.rate, self.cur.rate, 2.0, 2000.0),
            mix: valid(p.mix, self.cur.mix, 0.0, 1.0),
            twist: valid(p.twist, self.cur.twist, -1.0, 1.0),
            feedback: valid(p.feedback, self.cur.feedback, 0.0, 1.0),
            drive: valid(p.drive, self.cur.drive, 0.0, 1.0),
            wet: valid(p.wet, self.cur.wet, 0.0, 1.0),
            level: valid(p.level, self.cur.level, 0.0, 0.30),
            source: p.source,
        }
    }
    pub fn reset(&mut self, p: Params) {
        let encoding = self.encoding;
        let subhex = self.subhex;
        let subhex_mix = self.subhex_mix;
        let mut dyn_output = self.dyn_output.clone();
        dyn_output.reset();
        let mut firmware = self.firmware.clone();
        firmware.reset();
        *self = Self::new(self.sr, p);
        self.encoding = encoding;
        self.subhex = subhex;
        self.subhex_mix = subhex_mix;
        self.dyn_output = dyn_output;
        self.firmware = firmware;
    }
    /// Changes the color mapping without discarding circuit or filter history.
    pub fn set_color_encoding(&mut self, encoding: ColorEncoding) {
        self.encoding = encoding;
    }
    pub fn set_subhex(&mut self, enabled: bool) {
        self.subhex = enabled;
    }
    pub fn set_dyn_mode(&mut self, mode: u8) {
        self.dyn_output.set_dyn_mode(mode);
    }
    pub fn set_lab_mode(&mut self, mode: u8) {
        self.dyn_output.set_lab_mode(mode);
    }
    pub fn set_firmware(&mut self, config: ifs_dsp::firmware::FirmwareConfig) {
        self.firmware.set_config(config);
    }
    pub fn frame(&mut self, left: f32, right: f32, p: Params) -> [f32; 2] {
        let p = self.sanitized(p);
        for (cur, target) in [
            (&mut self.cur.rate, p.rate),
            (&mut self.cur.mix, p.mix),
            (&mut self.cur.twist, p.twist),
            (&mut self.cur.feedback, p.feedback),
            (&mut self.cur.drive, p.drive),
            (&mut self.cur.wet, p.wet),
            (&mut self.cur.level, p.level),
        ] {
            *cur += (target - *cur) * self.smooth;
        }
        let l = if left.is_finite() { left as f64 } else { 0.0 };
        let r = if right.is_finite() { right as f64 } else { 0.0 };
        let input = match p.source {
            Source::Mid => (l + r) * 0.5,
            Source::Left => l,
            Source::Right => r,
            Source::Side => (l - r) * 0.5,
        };
        self.code = sample_code(input);
        if self.dyn_output.needs_source_frame() {
            self.engine.step_with_encoding(
                self.code,
                &self.cur,
                self.sr,
                self.encoding,
                self.firmware.feedback_color(),
            );
        }
        self.env += (1.0 - self.env) * (1.0 - (-1.0 / (0.008 * self.sr)).exp());
        self.frames = self.frames.wrapping_add(1);
        self.subhex_mix += ((if self.subhex { 1.0 } else { 0.0 }) - self.subhex_mix)
            .clamp(-1.0 / (0.02 * self.sr), 1.0 / (0.02 * self.sr));
        let ordinary = std::array::from_fn(|i| {
            if self.subhex_mix != 0.0 {
                self.encoding
                    .output_sample(&self.engine.colors, i * 3, self.subhex_mix)
            } else {
                match self.encoding {
                    ColorEncoding::Rgb => packed(&self.engine.colors, i * 3),
                    ColorEncoding::Icosik => self.encoding.color_sample(&self.engine.colors, i * 3),
                }
            }
        });
        let colors = self
            .encoding
            .fading_output_colors(self.engine.colors, self.subhex_mix);
        let output = self.dyn_output.process(colors, ordinary, self.sr);
        let routed = self
            .firmware
            .process(self.dyn_output.colors(colors), [left, right]);
        let output = if self.firmware.output_is_direct() {
            output
        } else {
            [
                ColorEncoding::Rgb.color_sample(&routed, 0),
                ColorEncoding::Rgb.color_sample(&routed, 3),
            ]
        };
        std::array::from_fn(|i| {
            let v = output[i];
            self.dc_out[i] = v - self.prev[i] + self.dc * self.dc_out[i];
            self.prev[i] = v;
            let dry = if i == 0 { l } else { r };
            (((1.0 - self.cur.wet) * dry + self.cur.wet * self.dc_out[i])
                * self.cur.level
                * self.env)
                .clamp(-0.85, 0.85) as f32
        })
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut amplitudes = [0.0; 8];
        amplitudes[..6].copy_from_slice(&self.engine.q);
        Snapshot {
            palette21: false,
            colors: self.firmware.colors(
                self.dyn_output
                    .colors(self.encoding.output_colors(self.engine.colors, self.subhex)),
            ),
            amplitudes,
            concurrence: 0.0,
            peak: 0.0,
            input_code: self.code,
            frames: self.frames,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_routes_audio_feedback_and_preserves_direct_transform_path() {
        use ifs_dsp::firmware::FirmwareConfig;
        let p = Params::default();
        let mut original = Processor::new(48000.0, p);
        let mut swapped = original.clone();
        let mut config = FirmwareConfig::default();
        config.outputs = [1, 0];
        swapped.set_firmware(config);
        for _ in 0..2048 {
            let a = original.frame(0.0, 0.0, p);
            let b = swapped.frame(0.0, 0.0, p);
            assert_eq!(b, [a[1], a[0]]);
        }
        let a = original.snapshot().colors;
        let b = swapped.snapshot().colors;
        assert_eq!(b, [a[3], a[4], a[5], a[0], a[1], a[2]]);
        original.set_color_encoding(ColorEncoding::Icosik);
        original.set_subhex(true);
        original.set_dyn_mode(3);
        original.set_lab_mode(11);
        let mut mapped = original.clone();
        config = FirmwareConfig::default();
        config.knobs.swap(0, 6);
        mapped.set_firmware(config);
        for _ in 0..1200 {
            assert_eq!(original.frame(0.2, -0.1, p), mapped.frame(0.2, -0.1, p));
        }
        let p = Params {
            feedback: 1.0,
            drive: 0.0,
            ..p
        };
        let mut left = Processor::new(48000.0, p);
        config = FirmwareConfig::default();
        config.feedback = 1;
        left.set_firmware(config);
        let mut right = left.clone();
        left.frame(0.5, 0.0, p);
        right.frame(-0.5, 0.0, p);
        assert_eq!(left.engine.q, right.engine.q);
        left.frame(0.0, 0.0, p);
        right.frame(0.0, 0.0, p);
        assert_ne!(left.engine.q, right.engine.q);
        left.reset(p);
        assert_eq!(left.firmware.config(), config);
        let mut rgb = Qutrit::new();
        let mut ico = rgb.clone();
        let feedback = Some([100.0 / 255.0, 120.0 / 255.0, 80.0 / 255.0]);
        rgb.step_with_encoding(0, &p, 48000.0, ColorEncoding::Rgb, feedback);
        ico.step_with_encoding(0, &p, 48000.0, ColorEncoding::Icosik, feedback);
        assert_eq!(rgb.q, ico.q);
    }

    #[test]
    fn icosik_changes_feedback_evolution_without_input() {
        let p = Params {
            feedback: 1.0,
            drive: 0.0,
            ..Params::default()
        };
        let mut rgb = Processor::new(48000.0, p);
        let mut ico = Processor::new(48000.0, p);
        ico.set_color_encoding(ColorEncoding::Icosik);
        let mut differing_audio = false;
        for _ in 0..8192 {
            let a = rgb.frame(0.0, 0.0, p);
            let b = ico.frame(0.0, 0.0, p);
            differing_audio |= a != b;
        }
        assert!(differing_audio);
        // Different state evolution demonstrates feedback involvement, not
        // merely a different packing of an otherwise unchanged waveform.
        assert!(rgb
            .engine
            .q
            .iter()
            .zip(ico.engine.q)
            .any(|(a, b)| (a - b).abs() > 1e-6));
        assert_eq!(
            ico.snapshot().colors,
            ColorEncoding::Icosik.readout_colors(ico.engine.colors)
        );
    }

    #[test]
    fn icosik_is_bounded_deterministic_and_survives_reset() {
        for sr in [8000.0, 44100.0, 96000.0] {
            let p = Params {
                rate: 2000.0,
                feedback: 1.0,
                drive: 1.0,
                mix: 1.0,
                twist: -1.0,
                level: 0.3,
                ..Params::default()
            };
            let mut a = Processor::new(sr, p);
            let mut b = Processor::new(sr, p);
            a.set_color_encoding(ColorEncoding::Icosik);
            b.set_color_encoding(ColorEncoding::Icosik);
            let mut nonzero = false;
            for i in 0..30000 {
                let input = if i % 2 == 0 { 1.0 } else { -1.0 };
                let out = a.frame(input, input, p);
                assert_eq!(out, b.frame(input, input, p));
                assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.85));
                assert!((a.engine.norm() - 1.0).abs() < 1e-11);
                nonzero |= out.iter().any(|v| v.abs() > 0.001);
            }
            assert!(nonzero);
            a.reset(p);
            let mut fresh = Processor::new(sr, p);
            fresh.set_color_encoding(ColorEncoding::Icosik);
            assert_eq!(a.encoding, ColorEncoding::Icosik);
            for _ in 0..1024 {
                assert_eq!(a.frame(0.2, -0.3, p), fresh.frame(0.2, -0.3, p));
            }
            let bad = Params {
                rate: f64::NAN,
                twist: f64::INFINITY,
                ..p
            };
            assert!(a
                .frame(f32::NAN, f32::INFINITY, bad)
                .iter()
                .all(|x| x.is_finite()));
        }
    }

    #[test]
    fn encoding_switch_preserves_state_and_rgb_ignores_prior_mapping_selection() {
        let p = Params::default();
        let mut a = Processor::new(48000.0, p);
        let mut b = Processor::new(48000.0, p);
        for _ in 0..1024 {
            assert_eq!(a.frame(0.2, -0.1, p), b.frame(0.2, -0.1, p));
        }
        let q = a.engine.q;
        let progress = a.engine.progress;
        let prev = a.prev;
        let dc_out = a.dc_out;
        a.set_color_encoding(ColorEncoding::Icosik);
        assert_eq!(a.engine.q, q);
        assert_eq!(a.engine.progress, progress);
        assert_eq!(a.prev, prev);
        assert_eq!(a.dc_out, dc_out);
        a.set_color_encoding(ColorEncoding::Rgb);
        for _ in 0..1024 {
            assert_eq!(a.frame(0.2, -0.1, p), b.frame(0.2, -0.1, p));
        }
    }

    #[test]
    fn matches_supplied_javascript_state_readouts_and_audio() {
        // Rebase to JS state at distributed checkpoints to avoid exponential
        // amplification of platform libm rounding in this nonlinear feedback map.
        // This checks each transition, including stage splits, smoothing, norm
        // correction, DC filtering and output, against independent JS arithmetic.
        for line in include_str!("../tests/su3-golden.csv").lines() {
            let row: Vec<f64> = line.split(',').map(|x| x.parse().unwrap()).collect();
            let sr = row[0];
            let scenario = row[1] as usize;
            let i = row[2] as usize;
            let initial = Params {
                rate: if scenario == 1 { 2000.0 } else { 160.0 },
                ..Params::default()
            };
            let mut processor = Processor::new(sr, initial);
            processor.engine.q.copy_from_slice(&row[3..9]);
            processor.engine.colors.copy_from_slice(&row[9..15]);
            processor.engine.stage = row[15] as usize;
            processor.engine.progress = row[16];
            processor.engine.count = row[17] as u64;
            processor.cur = Params {
                rate: row[18],
                mix: row[19],
                twist: row[20],
                feedback: row[21],
                drive: row[22],
                wet: row[23],
                level: row[24],
                source: Source::Mid,
            };
            processor.prev.copy_from_slice(&row[25..27]);
            processor.dc_out.copy_from_slice(&row[27..29]);
            processor.env = row[29];
            let p = if i < 777 {
                initial
            } else {
                Params {
                    rate: 72.0,
                    mix: 0.88,
                    twist: -0.64,
                    feedback: 0.89,
                    drive: 0.16,
                    wet: 0.37,
                    level: 0.14,
                    ..initial
                }
            };
            let l = ((i * 73 % 1024) as f32 - 512.0) / 512.0;
            let r = ((i * 31 % 1024) as f32 - 512.0) / 1024.0;
            let audio = processor.frame(l, r, p);
            for (j, actual) in processor
                .engine
                .q
                .iter()
                .chain(processor.engine.colors.iter())
                .enumerate()
            {
                assert!(
                    (actual - row[30 + j]).abs() < 2e-12,
                    "sr={sr} case={scenario} frame={i} field={j}"
                );
            }
            for j in 0..2 {
                assert!(
                    (audio[j] as f64 - row[42 + j]).abs() < 1e-8,
                    "PCM sr={sr} case={scenario} frame={i}"
                );
            }
        }
    }
    #[test]
    fn bounded_normalized_and_deterministic_with_extreme_parameters() {
        for sr in [8000.0, 44100.0, 96000.0] {
            let p = Params {
                rate: 2000.0,
                feedback: 1.0,
                drive: 1.0,
                mix: 1.0,
                twist: -1.0,
                level: 0.3,
                ..Params::default()
            };
            let mut a = Processor::new(sr, p);
            let mut b = Processor::new(sr, p);
            for i in 0..100000 {
                let input = if i % 2 == 0 { 1.0 } else { -1.0 };
                let out = a.frame(input, -input, p);
                assert_eq!(out, b.frame(input, -input, p));
                assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.85));
                assert!((a.engine.norm() - 1.0).abs() < 1e-11);
            }
            a.reset(p);
            b.reset(p);
            assert_eq!(a.frame(0.0, 0.0, p), b.frame(0.0, 0.0, p));
            let bad = Params {
                rate: f64::NAN,
                mix: f64::INFINITY,
                twist: f64::NEG_INFINITY,
                ..p
            };
            assert!(a
                .frame(f32::NAN, f32::INFINITY, bad)
                .iter()
                .all(|v| v.is_finite()));
        }
    }
}
