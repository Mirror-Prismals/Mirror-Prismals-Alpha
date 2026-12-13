//! Allocation-free DSP port of the MCRG WAV sample renderer.
//!
//! A frame advances a simulated two-qubit state, then decodes its two color
//! readouts into stereo PCM. Silence continues to advance the circuit. The host
//! controls transport by choosing whether to call [`Processor::process_sample`].

use std::f64::consts::PI;

pub mod color_encoding;
pub mod midi;
pub mod subhex;
pub mod dyn_color;
pub mod dyn_output;
pub mod lab_color;
pub mod lab_output;
pub mod color_output;
pub mod firmware;
pub use color_encoding::ColorEncoding;

const TAU: f64 = 2.0 * PI;
const DEFAULT_SAMPLE_RATE: f64 = 48_000.0;
const PCM_SCALE: f64 = 8_388_608.0;
const SILENCE_CODE: u32 = 8_388_608;

/// Which input signal supplies the circuit's encoded sample.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Source {
    #[default]
    Mid,
    Left,
    Right,
    Side,
}

/// Target parameters. Finite values are clamped when processing a sample.
/// Nonfinite values leave that parameter at its previous valid setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub feedback: f64,
    pub rate: f64,
    pub wet: f64,
    pub gain: f64,
    pub cnot: bool,
    pub source: Source,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            feedback: 0.65,
            rate: 220.0,
            wet: 0.5,
            gain: 0.12,
            cnot: true,
            source: Source::Mid,
        }
    }
}

/// A copy of the circuit and output-meter state, suitable for a UI handoff.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub palette21: bool,
    /// Readouts A, then B, mapped and normalized for the selected encoding.
    pub colors: [f64; 6],
    /// Real and imaginary parts in |00>, |01>, |10>, |11> order.
    pub amplitudes: [f64; 8],
    pub concurrence: f64,
    /// Maximum absolute output since the preceding snapshot or reset.
    pub peak: f64,
    pub input_code: u32,
    /// Frames processed since the last reset.
    pub frames: u64,
}

/// The persistent four-complex-amplitude color circuit.
#[derive(Clone, Debug)]
pub struct Engine {
    q: [f64; 8],
    colors: [f64; 6],
    stage: u8,
    progress: f64,
    count: u64,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        let mut engine = Self {
            q: [0.0; 8],
            colors: [0.0; 6],
            stage: 0,
            progress: 0.0,
            count: 0,
        };
        engine.reset();
        engine
    }

    pub fn reset(&mut self) {
        self.q = [0.0; 8];
        self.q[4] = 1.0;
        self.stage = 0;
        self.progress = 0.0;
        self.count = 0;
        self.read_colors();
    }

    pub fn amplitudes(&self) -> &[f64; 8] {
        &self.q
    }

    pub fn colors(&self) -> &[f64; 6] {
        &self.colors
    }

    pub fn concurrence(&self) -> f64 {
        let q = &self.q;
        let re = q[0] * q[6] - q[1] * q[7] - q[2] * q[4] + q[3] * q[5];
        let im = q[0] * q[7] + q[1] * q[6] - q[2] * q[5] - q[3] * q[4];
        (2.0 * re.hypot(im)).clamp(0.0, 1.0)
    }

    fn pair(&mut self, i: usize, j: usize, axis: Axis, c: f64, s: f64) {
        let [ar, ai, br, bi] = [self.q[i], self.q[i + 1], self.q[j], self.q[j + 1]];
        match axis {
            Axis::X => {
                self.q[i] = c * ar + s * bi;
                self.q[i + 1] = c * ai - s * br;
                self.q[j] = c * br + s * ai;
                self.q[j + 1] = c * bi - s * ar;
            }
            Axis::Y => {
                self.q[i] = c * ar - s * br;
                self.q[i + 1] = c * ai - s * bi;
                self.q[j] = s * ar + c * br;
                self.q[j + 1] = s * ai + c * bi;
            }
            Axis::Z => {
                self.q[i] = c * ar + s * ai;
                self.q[i + 1] = c * ai - s * ar;
                self.q[j] = c * br - s * bi;
                self.q[j + 1] = c * bi + s * br;
            }
        }
    }

    fn rotate(&mut self, qubit: u8, axis: Axis, angle: f64) {
        // Separate calls mirror the source's Math.cos/Math.sin arithmetic.
        let c = (angle / 2.0).cos();
        let s = (angle / 2.0).sin();
        if qubit == 0 {
            self.pair(0, 4, axis, c, s);
            self.pair(2, 6, axis, c, s);
        } else {
            self.pair(0, 2, axis, c, s);
            self.pair(4, 6, axis, c, s);
        }
    }

    fn cnot(&mut self, fraction: f64) {
        let sr = self.q[4] + self.q[6];
        let si = self.q[5] + self.q[7];
        let dr = self.q[4] - self.q[6];
        let di = self.q[5] - self.q[7];
        let c = (PI * fraction).cos();
        let s = (PI * fraction).sin();
        let rr = c * dr + s * di;
        let ri = c * di - s * dr;
        self.q[4] = (sr + rr) / 2.0;
        self.q[5] = (si + ri) / 2.0;
        self.q[6] = (sr - rr) / 2.0;
        self.q[7] = (si - ri) / 2.0;
    }

    fn read_colors(&mut self) {
        let [a, ai, b, bi, d, di, e, ei] = self.q;
        self.colors = [
            square(a + d) + square(ai + di),
            square(b + e) + square(bi + ei),
            square(a + b) + square(ai + bi),
            square(a - ei) + square(ai + e),
            square(b + d) + square(bi + di),
            square(b - ei) + square(bi + e),
        ];
        for start in [0, 3] {
            let peak = self.colors[start]
                .max(self.colors[start + 1])
                .max(self.colors[start + 2]);
            for channel in &mut self.colors[start..start + 3] {
                *channel = if peak > 1e-12 {
                    (*channel / peak).clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
        }
    }

    // Called only with validated parameters and a sample rate >= 16 Hz.
    fn step(&mut self, code: u32, p: &Params, sample_rate: f64, encoding: ColorEncoding,
        feedback_override: Option<[f64; 3]>) {
        let f = p.feedback;
        let native_feedback = feedback_override.is_none();
        let feedback = feedback_override.unwrap_or([self.colors[3], self.colors[4], self.colors[5]]);
        let (r, g, b) = match encoding {
            // Preserve the original operation order for existing sessions.
            ColorEncoding::Rgb => (
                (1.0 - f) * f64::from((code >> 16) & 255) / 255.0 + f * feedback[0],
                (1.0 - f) * f64::from((code >> 8) & 255) / 255.0 + f * feedback[1],
                (1.0 - f) * f64::from(code & 255) / 255.0 + f * feedback[2],
            ),
            ColorEncoding::Icosik => (
                (1.0 - f) * encoding.input_channel((code >> 16) as u8)
                    + f * if native_feedback { encoding.readout_channel(feedback[0]) } else { feedback[0] },
                (1.0 - f) * encoding.input_channel((code >> 8) as u8)
                    + f * if native_feedback { encoding.readout_channel(feedback[1]) } else { feedback[1] },
                (1.0 - f) * encoding.input_channel(code as u8)
                    + f * if native_feedback { encoding.readout_channel(feedback[2]) } else { feedback[2] },
            ),
        };
        let mut remaining = 4.0 * p.rate / sample_rate;

        // rate <= sample_rate / 8 guarantees remaining <= 1/2. A frame
        // therefore touches at most two stages, including a split at a boundary.
        for _ in 0..2 {
            if remaining <= 1e-12 {
                break;
            }
            let fraction = remaining.min(1.0 - self.progress);
            match self.stage {
                0 => self.rotate(0, Axis::Y, TAU * (0.18 + 0.63 * r + 0.17 * b) * fraction),
                1 => {
                    self.rotate(0, Axis::Z, TAU * (0.07 + 0.53 * b + 0.19 * g) * fraction);
                    self.rotate(1, Axis::Y, TAU * (0.11 + 0.57 * g + 0.21 * r) * fraction);
                }
                2 => {
                    if p.cnot {
                        self.cnot(fraction);
                    }
                }
                _ => {
                    self.rotate(0, Axis::X, TAU * (0.13 + 0.33 * b - 0.19 * g) * fraction);
                    self.rotate(1, Axis::Z, TAU * (0.23 + 0.47 * r + 0.29 * b) * fraction);
                }
            }
            self.progress += fraction;
            remaining -= fraction;
            if self.progress >= 1.0 - 1e-10 {
                self.progress = 0.0;
                self.stage = (self.stage + 1) % 4;
            }
        }

        self.count = self.count.wrapping_add(1);
        if self.count & 1023 == 0 {
            let mut norm = 0.0;
            for amplitude in self.q {
                norm += amplitude * amplitude;
            }
            norm = norm.sqrt();
            for amplitude in &mut self.q {
                *amplitude /= norm;
            }
        }
        self.read_colors();
    }
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

/// Streaming stereo renderer. Construction and processing allocate no memory.
#[derive(Clone, Debug)]
pub struct Processor {
    sample_rate: f64,
    engine: Engine,
    params: Params,
    color_encoding: ColorEncoding,
    subhex: bool,
    subhex_mix: f64,
    dyn_output: color_output::ColorOutput,
    firmware: firmware::Firmware,
    wet: f64,
    gain: f64,
    smooth: f64,
    dc: f64,
    previous_input: [f64; 2],
    previous_output: [f64; 2],
    fade: f64,
    input_code: u32,
    peak: f64,
    frames: u64,
}

impl Processor {
    pub fn new(sample_rate: f64) -> Self {
        let sample_rate = valid_sample_rate(sample_rate);
        let mut params = Params::default();
        params.rate = params.rate.clamp(2.0, maximum_rate(sample_rate));
        Self {
            sample_rate,
            engine: Engine::new(),
            params,
            color_encoding: ColorEncoding::Rgb,
            subhex: false,
            subhex_mix: 0.0,
            dyn_output: color_output::ColorOutput::default(),
            firmware: firmware::Firmware::default(),
            wet: params.wet,
            gain: params.gain,
            smooth: 1.0 - (-1.0 / (0.015 * sample_rate)).exp(),
            dc: (-TAU * 18.0 / sample_rate).exp(),
            previous_input: [0.0; 2],
            previous_output: [0.0; 2],
            fade: 0.0,
            input_code: SILENCE_CODE,
            peak: 0.0,
            frames: 0,
        }
    }

    /// Starts with validated control values, including the wet/gain smoothers.
    /// Subsequent control changes retain the normal smoothing behavior.
    pub fn new_with_params(sample_rate: f64, params: &Params) -> Self {
        let mut processor = Self::new(sample_rate);
        processor.configure(params);
        processor.wet = processor.params.wet;
        processor.gain = processor.params.gain;
        processor
    }

    /// Select the input, feedback and output color mapping without resetting
    /// the circuit history or filter state. The host can crossfade instances.
    pub fn set_color_encoding(&mut self, encoding: ColorEncoding) {
        self.color_encoding = encoding;
    }

    /// Only changes the output readout, leaving the input and feedback intact.
    pub fn set_subhex(&mut self, enabled: bool) {
        self.subhex = enabled;
    }

    pub fn set_dyn_mode(&mut self, mode: u8) {
        self.dyn_output.set_dyn_mode(mode);
    }

    pub fn set_lab_mode(&mut self, mode: u8) {
        self.dyn_output.set_lab_mode(mode);
    }

    /// Repatches fixed-size colour modules without discarding circuit history.
    pub fn set_firmware(&mut self, config: firmware::FirmwareConfig) {
        self.firmware.set_config(config);
    }

    /// Resets circuit, DC filter, startup fade, and meters. Like the original
    /// renderer, this preserves the current smoothed wet/gain values and targets.
    pub fn reset(&mut self) {
        self.engine.reset();
        self.dyn_output.reset();
        self.firmware.reset();
        self.previous_input = [0.0; 2];
        self.previous_output = [0.0; 2];
        self.fade = 0.0;
        self.input_code = SILENCE_CODE;
        self.peak = 0.0;
        self.frames = 0;
    }

    /// Restarts the original 20 ms playback fade without losing circuit history.
    pub fn resume(&mut self) {
        self.fade = 0.0;
    }

    /// Changes timing coefficients without discarding circuit or filter state.
    /// Nonfinite rates and rates below 16 Hz use 48 kHz; the minimum ensures
    /// the 2-cycles/s lower limit and sample_rate/8 upper limit are consistent.
    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sample_rate = valid_sample_rate(sample_rate);
        self.smooth = 1.0 - (-1.0 / (0.015 * self.sample_rate)).exp();
        self.dc = (-TAU * 18.0 / self.sample_rate).exp();
        self.params.rate = self.params.rate.clamp(2.0, maximum_rate(self.sample_rate));
    }

    /// Processes one stereo frame, including the original 15 ms wet/gain
    /// smoothing, 20 ms startup fade, 18 Hz DC removal, and +/-0.98 limiter.
    /// Changing CNOT resets the state before processing the current frame.
    pub fn process_sample(&mut self, l: f32, r: f32, params: &Params) -> [f32; 2] {
        self.configure(params);
        let l = finite_input(l);
        let r = finite_input(r);
        let source = match self.params.source {
            Source::Mid => (l + r) / 2.0,
            Source::Left => l,
            Source::Right => r,
            Source::Side => (l - r) / 2.0,
        };
        self.input_code = sample_code(source);
        if self.dyn_output.needs_source_frame() {
            self.engine
                .step(self.input_code, &self.params, self.sample_rate, self.color_encoding,
                    self.firmware.feedback_color());
        }
        self.subhex_mix += ((if self.subhex { 1.0 } else { 0.0 }) - self.subhex_mix)
            .clamp(-1.0 / (0.02 * self.sample_rate), 1.0 / (0.02 * self.sample_rate));
        let a = self.color_encoding.output_sample(&self.engine.colors, 0, self.subhex_mix);
        let b = self.color_encoding.output_sample(&self.engine.colors, 3, self.subhex_mix);
        let colors = self.color_encoding.fading_output_colors(self.engine.colors, self.subhex_mix);
        let output = self.dyn_output.process(colors, [a, b], self.sample_rate);
        let routed = self.firmware.process(self.dyn_output.colors(colors), [l as f32, r as f32]);
        // Keep the original PCM and transition arithmetic bit-for-bit on direct
        // outputs; only patched colour outputs require a new byte packing pass.
        let output = if self.firmware.output_is_direct() { output } else {
            [ColorEncoding::Rgb.color_sample(&routed, 0), ColorEncoding::Rgb.color_sample(&routed, 3)]
        };
        for (channel, value) in output.into_iter().enumerate() {
            self.previous_output[channel] =
                value - self.previous_input[channel] + self.dc * self.previous_output[channel];
            self.previous_input[channel] = value;
        }
        self.wet += (self.params.wet - self.wet) * self.smooth;
        self.gain += (self.params.gain - self.gain) * self.smooth;
        self.fade = (self.fade + 1.0 / (0.02 * self.sample_rate)).min(1.0);
        let left =
            (((1.0 - self.wet) * l + self.wet * self.previous_output[0]) * self.gain * self.fade)
                .clamp(-0.98, 0.98);
        let right =
            (((1.0 - self.wet) * r + self.wet * self.previous_output[1]) * self.gain * self.fade)
                .clamp(-0.98, 0.98);
        // Web Audio stores the samples in Float32 channel buffers before the
        // source renderer reads them back for its meter. Meter those same
        // rounded values, rather than the intermediate f64 calculation.
        let output = [left as f32, right as f32];
        self.peak = self
            .peak
            .max(f64::from(output[0]).abs())
            .max(f64::from(output[1]).abs());
        self.frames = self.frames.wrapping_add(1);
        output
    }

    /// Returns a snapshot and clears the peak accumulator, as in the JS renderer.
    pub fn snapshot(&mut self) -> Snapshot {
        let snapshot = Snapshot {
            palette21: false,
            colors: self.firmware.colors(self.dyn_output.colors(self.color_encoding.output_colors(self.engine.colors, self.subhex))),
            amplitudes: self.engine.q,
            concurrence: self.engine.concurrence(),
            peak: self.peak,
            input_code: self.input_code,
            frames: self.frames,
        };
        self.peak = 0.0;
        snapshot
    }

    fn configure(&mut self, input: &Params) {
        self.params.feedback = finite_clamp(input.feedback, self.params.feedback, 0.0, 1.0);
        self.params.rate = finite_clamp(
            input.rate,
            self.params.rate,
            2.0,
            maximum_rate(self.sample_rate),
        );
        self.params.wet = finite_clamp(input.wet, self.params.wet, 0.0, 1.0);
        self.params.gain = finite_clamp(input.gain, self.params.gain, 0.0, 0.35);
        self.params.source = input.source;
        if self.params.cnot != input.cnot {
            self.params.cnot = input.cnot;
            self.reset();
        }
    }
}

fn square(value: f64) -> f64 {
    value * value
}

fn valid_sample_rate(sample_rate: f64) -> f64 {
    if sample_rate.is_finite() && sample_rate >= 16.0 {
        sample_rate
    } else {
        DEFAULT_SAMPLE_RATE
    }
}

fn maximum_rate(sample_rate: f64) -> f64 {
    4000.0_f64.min(sample_rate / 8.0)
}

fn finite_clamp(value: f64, previous: f64, low: f64, high: f64) -> f64 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        previous
    }
}

fn finite_input(value: f32) -> f64 {
    if value.is_finite() {
        f64::from(value)
    } else {
        0.0
    }
}

fn sample_code(value: f64) -> u32 {
    // JS Math.round resolves exact negative ties toward +infinity. Rust's
    // round() uses away-from-zero ties, so the explicit floor is intentional.
    let signed = (value.clamp(-1.0, 1.0) * PCM_SCALE + 0.5)
        .floor()
        .clamp(-PCM_SCALE, PCM_SCALE - 1.0);
    (signed + PCM_SCALE) as u32
}

#[cfg(test)]
mod firmware_tests {
    use super::*;
    use firmware::FirmwareConfig;

    #[test]
    fn direct_outputs_preserve_every_transform_and_knob_only_patch_exactly() {
        let params = Params { wet: 1.0, ..Params::default() };
        for encoding in [ColorEncoding::Rgb, ColorEncoding::Icosik] {
            for (dyn_mode, lab_mode) in [(0, 0), (3, 11), (7, 8)] {
                let mut original = Processor::new_with_params(48000.0, &params);
                original.set_color_encoding(encoding);
                original.set_subhex(true);
                original.set_dyn_mode(dyn_mode);
                original.set_lab_mode(lab_mode);
                let mut remapped = original.clone();
                let mut config = FirmwareConfig::default();
                config.knobs.swap(0, 6);
                remapped.set_firmware(config);
                for i in 0..1500 {
                    let x = ((i * 31 % 1000) as f32 - 500.0) / 500.0;
                    assert_eq!(original.process_sample(x, -x, &params), remapped.process_sample(x, -x, &params));
                }
            }
        }
    }

    #[test]
    fn output_routes_swap_audio_and_visible_colors() {
        let params = Params { wet: 1.0, ..Params::default() };
        let mut original = Processor::new_with_params(48000.0, &params);
        let mut swapped = original.clone();
        let mut config = FirmwareConfig::default();
        config.outputs = [1, 0];
        swapped.set_firmware(config);
        for _ in 0..2048 {
            let a = original.process_sample(0.2, -0.1, &params);
            let b = swapped.process_sample(0.2, -0.1, &params);
            assert_eq!(b, [a[1], a[0]]);
        }
        let a = original.snapshot().colors;
        let b = swapped.snapshot().colors;
        assert_eq!(b, [a[3], a[4], a[5], a[0], a[1], a[2]]);
    }

    #[test]
    fn patched_feedback_changes_future_circuit_state_and_is_not_folded_twice() {
        let params = Params { feedback: 1.0, ..Params::default() };
        let mut config = FirmwareConfig::default();
        config.feedback = 1;
        let mut a = Processor::new_with_params(48000.0, &params);
        a.set_firmware(config);
        let mut b = a.clone();
        a.process_sample(0.4, 0.0, &params);
        b.process_sample(-0.4, 0.0, &params);
        assert_eq!(a.engine.q, b.engine.q, "input feedback must have one-frame delay");
        a.process_sample(0.0, 0.0, &params);
        b.process_sample(0.0, 0.0, &params);
        assert_ne!(a.engine.q, b.engine.q, "patch must affect evolution, not only output");
        a.reset();
        assert_eq!(a.firmware.config(), config);
        let mut rgb = Engine::new();
        let mut ico = rgb.clone();
        let feedback = Some([100.0 / 255.0, 120.0 / 255.0, 80.0 / 255.0]);
        rgb.step(0, &params, 48000.0, ColorEncoding::Rgb, feedback);
        ico.step(0, &params, 48000.0, ColorEncoding::Icosik, feedback);
        assert_eq!(rgb.q, ico.q);
    }
}

