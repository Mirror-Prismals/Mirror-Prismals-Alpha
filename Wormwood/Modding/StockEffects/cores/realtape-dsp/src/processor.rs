use crate::Tape;
pub const PARAMETER_COUNT: usize = 21;
pub const WRITABLE_IDS: [u32; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 20];
pub const MINIMUM: [f64; 21] = [
    -10., -10., 0., 0., 0.5, 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.,
];
pub const MAXIMUM: [f64; 21] = [
    10., 10., 100., 4., 1.42, 1., 400., 100., 1., 100., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1.,
];
pub const DEFAULTS: [f64; 21] = [
    0., 0., 35., 3., 1., 0., 293.15, 100., 1., 35., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.,
];
pub const NAMES: [&str; 21] = [
    "Input Trim",
    "Output Trim",
    "Drive",
    "Tape Speed",
    "Bias",
    "Material Quality",
    "Temperature",
    "Mix",
    "Auto Gain",
    "Color",
    "Bypass",
    "Delta",
    "Input Peak",
    "Output Peak",
    "Level Difference",
    "Match Ready",
    "Input RMS",
    "Output RMS",
    "Transport Running",
    "Transport Tick",
    "I/O Link",
];
#[derive(Clone, Copy, Debug)]
pub struct ParameterInfo {
    pub id: u32,
    pub name: &'static str,
    pub minimum: f64,
    pub maximum: f64,
    pub default: f64,
    pub continuous: bool,
    pub writable: bool,
}
pub fn parameter_info(id: u32) -> Option<ParameterInfo> {
    let i = id as usize;
    if i >= 21 {
        return None;
    }
    Some(ParameterInfo {
        id,
        name: NAMES[i],
        minimum: MINIMUM[i],
        maximum: MAXIMUM[i],
        default: DEFAULTS[i],
        continuous: matches!(id, 0 | 1 | 2 | 4 | 6 | 7 | 9),
        writable: matches!(id, 0..=11 | 20),
    })
}
pub fn normalize(id: u32, plain: f64) -> f64 {
    let i = id as usize;
    (plain - MINIMUM[i]) / (MAXIMUM[i] - MINIMUM[i])
}
pub fn plain(id: u32, normalized: f64) -> f64 {
    let i = id as usize;
    MINIMUM[i] + normalized.clamp(0., 1.) * (MAXIMUM[i] - MINIMUM[i])
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidSampleRate,
    ChannelLength,
    InvalidState,
}
#[derive(Clone, Copy, Debug)]
pub struct AutomationPoint {
    pub offset: usize,
    pub value: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct AutomationLane<'a> {
    pub id: u32,
    pub points: &'a [AutomationPoint],
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Meters {
    pub input_peak: f64,
    pub output_peak: f64,
    pub input_power: f64,
    pub output_power: f64,
    pub vu_input_power: f64,
    pub vu_output_power: f64,
    pub ready: bool,
    pub transport_running: bool,
    pub transport_tick: f64,
}
#[derive(Clone, Copy)]
struct Curve<'a> {
    points: &'a [AutomationPoint],
    cursor: usize,
    previous_offset: isize,
    next_offset: usize,
    previous: f64,
    next: f64,
    available: bool,
    continuous: bool,
}
impl Default for Curve<'_> {
    fn default() -> Self {
        Self {
            points: &[],
            cursor: 0,
            previous_offset: -1,
            next_offset: 0,
            previous: 0.,
            next: 0.,
            available: false,
            continuous: false,
        }
    }
}
impl Curve<'_> {
    fn advance(&mut self, samples: usize) {
        self.available = false;
        while self.cursor < self.points.len() {
            let p = self.points[self.cursor];
            self.cursor += 1;
            if !p.value.is_finite()
                || p.offset >= samples
                || (p.offset as isize) < self.previous_offset
            {
                continue;
            }
            self.next_offset = p.offset;
            self.next = p.value.clamp(0., 1.);
            self.available = true;
            break;
        }
    }
    fn at(&mut self, n: usize, samples: usize) -> f64 {
        while self.available && self.next_offset <= n {
            self.previous_offset = self.next_offset as isize;
            self.previous = self.next;
            self.advance(samples);
        }
        if self.continuous && self.available && (self.next_offset as isize) > self.previous_offset {
            self.previous
                + (self.next - self.previous) * (n as isize - self.previous_offset) as f64
                    / (self.next_offset as isize - self.previous_offset) as f64
        } else {
            self.previous
        }
    }
}
/// Host-independent mono/stereo processor. Automation and state addresses match
/// the original 0.14 VST3. Call `activate` off the audio thread after setup.
pub struct Processor {
    pub(crate) engines: [Tape; 2],
    values: [f64; 21],
    bypass_delay: [Vec<f64>; 2],
    bypass_position: usize,
    sample_rate: f64,
    input_gain: f64,
    target_input_gain: f64,
    target_output_gain: f64,
    previous_input_trim: f64,
    previous_output_trim: f64,
    output_gain: f64,
    trim_smoothing: f64,
    bypass_amount: f64,
    delta_amount: f64,
    bypass_step: f64,
    meter_decay: f64,
    rms_coefficient: f64,
    vu_coefficient: f64,
    meters: Meters,
    valid_signal_samples: u64,
    speed_index: usize,
    activity_hold: f64,
    trim_feedback: u8,
}
impl Processor {
    pub fn new(sample_rate: f64) -> Result<Self, Error> {
        if !sample_rate.is_finite() || !(32000.0..=192000.0).contains(&sample_rate) {
            return Err(Error::InvalidSampleRate);
        }
        let mut engines = [Tape::new(sample_rate), Tape::new(sample_rate)];
        for e in &mut engines {
            e.enable_silence_sleep(true);
            e.set_seed(0x123456789);
            e.configure(3);
            e.set_color(0.35);
            e.set_quality(false);
        }
        let delay = engines[0].latency();
        let mut s = Self {
            engines,
            values: DEFAULTS,
            bypass_delay: [vec![0.; delay], vec![0.; delay]],
            bypass_position: 0,
            sample_rate,
            input_gain: 1.,
            target_input_gain: 1.,
            target_output_gain: 1.,
            previous_input_trim: 0.,
            previous_output_trim: 0.,
            output_gain: 1.,
            trim_smoothing: 1. - (-1. / (sample_rate * 0.01)).exp(),
            bypass_amount: 0.,
            delta_amount: 0.,
            bypass_step: 1. / (sample_rate * 0.01),
            meter_decay: (-1. / (sample_rate * 0.6)).exp(),
            rms_coefficient: 1. - (-1. / (sample_rate * 0.4)).exp(),
            vu_coefficient: 1. - (-1. / (sample_rate * 0.3)).exp(),
            meters: Meters::default(),
            valid_signal_samples: 0,
            speed_index: 3,
            activity_hold: 0.,
            trim_feedback: 0,
        };
        s.activate();
        Ok(s)
    }
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
    pub fn latency(&self) -> usize {
        self.engines[0].latency()
    }
    pub fn tail_samples(&self) -> usize {
        (self.sample_rate * 3.) as usize + self.latency()
    }
    pub fn activate(&mut self) {
        self.speed_index = (self.values[3].round() as usize).min(4);
        for e in &mut self.engines {
            e.configure(self.speed_index);
            e.set_color(self.values[9] / 100.);
            e.set_quality(self.values[5] >= 0.5);
            e.reset(
                0.05 + 1.2 * self.values[2] / 100.,
                self.values[4],
                self.values[6],
                self.values[7] / 100.,
                self.values[8] >= 0.5,
            );
        }
        for d in &mut self.bypass_delay {
            d.fill(0.);
        }
        self.bypass_position = 0;
        self.input_gain = 10f64.powf(self.values[0] / 20.);
        self.output_gain = 10f64.powf(self.values[1] / 20.);
        self.target_input_gain = self.input_gain;
        self.target_output_gain = self.output_gain;
        self.previous_input_trim = self.values[0];
        self.previous_output_trim = self.values[1];
        self.bypass_amount = self.values[10];
        self.delta_amount = self.values[11];
        self.meters = Meters::default();
        self.valid_signal_samples = 0;
        self.activity_hold = 0.;
    }
    pub fn parameter(&self, id: u32) -> Option<f64> {
        parameter_info(id).map(|_| {
            if (12..=19).contains(&id) {
                self.telemetry(id)
            } else {
                normalize(id, self.values[id as usize])
            }
        })
    }
    pub fn plain_parameter(&self, id: u32) -> Option<f64> {
        if (12..=19).contains(&id) {
            Some(self.telemetry(id))
        } else {
            self.values.get(id as usize).copied()
        }
    }
    pub fn set_parameter(&mut self, id: u32, normalized: f64) -> bool {
        self.update(id, normalized, true)
    }
    /// Apply one host automation batch. Explicit automation of both trims takes precedence over I/O Link.
    pub fn set_parameters(&mut self, parameters: &[(u32, f64)]) {
        let both = parameters.iter().any(|p| p.0 == 0) && parameters.iter().any(|p| p.0 == 1);
        for &(id, v) in parameters {
            if id == 20 {
                self.update(id, v, false);
            }
        }
        for &(id, v) in parameters {
            if id != 20 {
                self.update(id, v, !both);
            }
        }
    }
    fn update(&mut self, id: u32, n: f64, couple: bool) -> bool {
        if !matches!(id, 0..=11 | 20) || !n.is_finite() {
            return false;
        }
        let i = id as usize;
        let value = plain(id, n);
        if value == self.values[i] {
            return false;
        }
        if i <= 1 && self.values[20] >= 0.5 && couple {
            let pair = linked_trims(self.values[0], self.values[1], i, value);
            if pair == [self.values[0], self.values[1]] {
                self.trim_feedback |= 3;
                return false;
            }
            self.values[0] = pair[0];
            self.values[1] = pair[1];
            self.trim_feedback |= 3;
        } else {
            self.values[i] = value;
        }
        self.valid_signal_samples = 0;
        true
    }
    /// Returns a mask of trims changed by I/O Link so wrappers can notify the host.
    pub fn take_trim_feedback(&mut self) -> u8 {
        std::mem::take(&mut self.trim_feedback)
    }
    pub fn meters(&self) -> Meters {
        self.meters
    }
    fn telemetry(&self, id: u32) -> f64 {
        let peak = |v: f64| ((20. * v.max(1e-12).log10() + 90.) / 102.).clamp(0., 1.);
        let m = self.meters;
        match id {
            12 => peak(m.input_peak),
            13 => peak(m.output_peak),
            14 => {
                let diff = if m.input_power > 1e-12 && m.output_power > 1e-12 {
                    10. * (m.output_power / m.input_power).log10()
                } else {
                    0.
                };
                ((diff + 24.) / 48.).clamp(0., 1.)
            }
            15 => {
                if m.ready {
                    1.
                } else {
                    0.
                }
            }
            16 => peak(m.vu_input_power.sqrt()),
            17 => peak(m.vu_output_power.sqrt()),
            18 => {
                if m.transport_running {
                    1.
                } else {
                    0.
                }
            }
            19 => m.transport_tick,
            _ => 0.,
        }
    }
    fn transport(&mut self, samples: usize, playing: Option<bool>, active: bool) {
        if let Some(p) = playing {
            self.meters.transport_running = p;
            self.activity_hold = 0.;
        } else {
            if active {
                self.activity_hold = self.sample_rate * 0.18;
            } else {
                self.activity_hold = (self.activity_hold - samples as f64).max(0.);
            }
            self.meters.transport_running = self.activity_hold > 0.;
        }
        if self.meters.transport_running && samples > 0 {
            self.meters.transport_tick =
                (self.meters.transport_tick + samples as f64 / (self.sample_rate * 16.)) % 1.;
        }
    }
    fn render_sample(&mut self, input: [f64; 2], channels: usize) -> ([f64; 2], bool) {
        let speed = (self.values[3].round() as usize).min(4);
        if speed != self.speed_index {
            for e in &mut self.engines {
                e.configure(speed);
            }
            self.speed_index = speed;
        }
        for e in &mut self.engines {
            e.set_quality(self.values[5] >= 0.5);
            e.set_color(self.values[9] / 100.);
        }
        if self.values[0] != self.previous_input_trim {
            self.previous_input_trim = self.values[0];
            self.target_input_gain = 10f64.powf(self.previous_input_trim / 20.);
        }
        if self.values[1] != self.previous_output_trim {
            self.previous_output_trim = self.values[1];
            self.target_output_gain = 10f64.powf(self.previous_output_trim / 20.);
        }
        self.input_gain += self.trim_smoothing * (self.target_input_gain - self.input_gain);
        self.output_gain += self.trim_smoothing * (self.target_output_gain - self.output_gain);
        self.bypass_amount += (if self.values[10] >= 0.5 { 1. } else { 0. } - self.bypass_amount)
            .clamp(-self.bypass_step, self.bypass_step);
        self.delta_amount += (if self.values[11] >= 0.5 { 1. } else { 0. } - self.delta_amount)
            .clamp(-self.bypass_step, self.bypass_step);
        let mut source = [0.; 2];
        let mut driven = [0.; 2];
        let mut detector = 0f64;
        for ch in 0..channels {
            source[ch] = safe_input(input[ch]);
            driven[ch] = safe_input(source[ch] * self.input_gain);
            detector = detector.max(driven[ch].abs());
        }
        let mut out = [0.; 2];
        let (mut ip, mut op) = (0., 0.);
        self.meters.input_peak *= self.meter_decay;
        self.meters.output_peak *= self.meter_decay;
        for ch in 0..channels {
            let clean = self.bypass_delay[ch][self.bypass_position];
            self.bypass_delay[ch][self.bypass_position] = source[ch];
            let processed = safe_sample(
                self.engines[ch].process(
                    driven[ch],
                    0.05 + 1.2 * self.values[2] / 100.,
                    self.values[4],
                    self.values[6],
                    self.values[7] / 100.,
                    self.values[8] >= 0.5,
                    detector,
                ) * self.output_gain,
            );
            let audition = processed - clean * self.delta_amount;
            out[ch] = safe_sample(if self.bypass_amount >= 1. {
                clean
            } else if self.bypass_amount <= 0. {
                audition
            } else {
                audition + (clean - audition) * self.bypass_amount
            });
            self.meters.input_peak = self.meters.input_peak.max(clean.abs());
            self.meters.output_peak = self.meters.output_peak.max(processed.abs());
            ip += clean * clean;
            op += processed * processed;
        }
        let m = &mut self.meters;
        m.input_power += self.rms_coefficient * (ip / channels as f64 - m.input_power);
        m.output_power += self.rms_coefficient * (op / channels as f64 - m.output_power);
        m.vu_input_power += self.vu_coefficient * (ip / channels as f64 - m.vu_input_power);
        m.vu_output_power += self.vu_coefficient * (op / channels as f64 - m.vu_output_power);
        if m.input_power > 1e-6 && m.output_power > 1e-6 {
            self.valid_signal_samples += 1;
        } else {
            self.valid_signal_samples = 0;
        }
        m.ready = self.valid_signal_samples >= (self.sample_rate * 3.) as u64;
        self.bypass_position = (self.bypass_position + 1) % self.bypass_delay[0].len();
        (out, detector > 0.000316227766)
    }
    /// Render one mono/stereo frame without advancing block telemetry transport.
    pub fn process_frame(&mut self, input: [f64; 2], channels: usize) -> ([f64; 2], bool) {
        assert!((1..=2).contains(&channels));
        self.render_sample(input, channels)
    }
    pub fn finish_block(&mut self, samples: usize, playing: Option<bool>, active_audio: bool) {
        self.transport(samples, playing, active_audio);
    }
    pub fn process_sample(&mut self, input: [f64; 2]) -> [f64; 2] {
        let (out, active) = self.render_sample(input, 2);
        self.transport(1, None, active);
        out
    }
    pub fn process_mono_sample(&mut self, input: f64) -> f64 {
        let (out, active) = self.render_sample([input, 0.], 1);
        self.transport(1, None, active);
        out[0]
    }
    pub fn process_stereo(
        &mut self,
        left: &[f32],
        right: &[f32],
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) -> Result<(), Error> {
        self.process_stereo_automated(left, right, out_left, out_right, &[], None)
    }
    pub fn process_stereo_automated(
        &mut self,
        left: &[f32],
        right: &[f32],
        out_left: &mut [f32],
        out_right: &mut [f32],
        lanes: &[AutomationLane<'_>],
        playing: Option<bool>,
    ) -> Result<(), Error> {
        self.process_block(left, right, out_left, out_right, lanes, playing)
    }
    pub fn process_stereo_f64(
        &mut self,
        left: &[f64],
        right: &[f64],
        out_left: &mut [f64],
        out_right: &mut [f64],
    ) -> Result<(), Error> {
        self.process_block(left, right, out_left, out_right, &[], None)
    }
    pub fn process_stereo_f64_automated(
        &mut self,
        left: &[f64],
        right: &[f64],
        out_left: &mut [f64],
        out_right: &mut [f64],
        lanes: &[AutomationLane<'_>],
        playing: Option<bool>,
    ) -> Result<(), Error> {
        self.process_block(left, right, out_left, out_right, lanes, playing)
    }
    fn process_block<T: AudioSample>(
        &mut self,
        left: &[T],
        right: &[T],
        out_left: &mut [T],
        out_right: &mut [T],
        lanes: &[AutomationLane<'_>],
        playing: Option<bool>,
    ) -> Result<(), Error> {
        let frames = left.len();
        if right.len() != frames || out_left.len() != frames || out_right.len() != frames {
            return Err(Error::ChannelLength);
        }
        let mut curves = [Curve::default(); 21];
        let mut present = [false; 21];
        for l in lanes {
            if parameter_info(l.id).is_some_and(|p| p.writable) {
                let i = l.id as usize;
                curves[i].points = l.points;
                present[i] = true;
            }
        }
        for id in WRITABLE_IDS {
            let i = id as usize;
            curves[i].previous = normalize(id, self.values[i]);
            curves[i].continuous = parameter_info(id).unwrap().continuous;
            curves[i].advance(frames);
        }
        if frames == 0 {
            if present[20] {
                if let Some(p) = curves[20].points.last() {
                    self.update(20, p.value, false);
                }
            }
            for id in WRITABLE_IDS {
                let i = id as usize;
                if i != 20 && present[i] {
                    if let Some(p) = curves[i].points.last() {
                        self.update(id, p.value, !(present[0] && present[1]));
                    }
                }
            }
            self.transport(0, playing, false);
            return Ok(());
        }
        let mut active = false;
        for n in 0..frames {
            if present[20] {
                self.update(20, curves[20].at(n, frames), false);
            }
            for id in WRITABLE_IDS {
                let i = id as usize;
                if i != 20 && present[i] {
                    self.update(id, curves[i].at(n, frames), !(present[0] && present[1]));
                }
            }
            let (out, a) = self.render_sample([left[n].to_f64(), right[n].to_f64()], 2);
            active |= a;
            out_left[n] = T::from_f64(out[0]);
            out_right[n] = T::from_f64(out[1]);
        }
        self.transport(frames, playing, active);
        Ok(())
    }
    /// 56-byte little-endian state, including the retired optimized-engine field.
    pub fn save_state(&self) -> Vec<u8> {
        encode_parameter_state(&self.values)
    }

    /// Apply already-decoded physical state without resetting audio history.
    pub fn apply_state(&mut self, values: [f64; 21]) -> Result<(), Error> {
        if values.iter().any(|v| !v.is_finite()) {
            return Err(Error::InvalidState);
        }
        self.values = values;
        self.trim_feedback = 0;
        self.valid_signal_samples = 0;
        Ok(())
    }
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let next = decode_parameter_state(bytes)?;
        self.apply_state(next)
    }
}
/// Decode the original complete 36/44/48/52/56-byte little-endian state.
pub fn decode_parameter_state(bytes: &[u8]) -> Result<[f64; 21], Error> {
    if ![36, 44, 48, 52, 56].contains(&bytes.len()) {
        return Err(Error::InvalidState);
    }
    let mut next = DEFAULTS;
    next[9] = 100.;
    for (i, b) in bytes.chunks_exact(4).enumerate() {
        let v = f32::from_le_bytes(b.try_into().unwrap()) as f64;
        if !v.is_finite() {
            return Err(Error::InvalidState);
        }
        if i < WRITABLE_IDS.len() {
            let id = WRITABLE_IDS[i] as usize;
            next[id] = v.clamp(MINIMUM[id], MAXIMUM[id]);
        }
    }
    Ok(next)
}
pub fn encode_parameter_state(values: &[f64; 21]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(56);
    for id in WRITABLE_IDS {
        bytes.extend_from_slice(&(values[id as usize] as f32).to_le_bytes());
    }
    bytes.extend_from_slice(&1f32.to_le_bytes());
    bytes
}

pub fn linked_trims(input: f64, output: f64, edited: usize, requested: f64) -> [f64; 2] {
    let mut pair = [input, output];
    if edited > 1 || !requested.is_finite() {
        return pair;
    }
    let other = 1 - edited;
    let delta = (requested - pair[edited]).clamp(
        (-10. - pair[edited]).max(pair[other] - 10.),
        (10. - pair[edited]).min(pair[other] + 10.),
    );
    pair[edited] = (pair[edited] + delta).clamp(-10., 10.);
    pair[other] = (pair[other] - delta).clamp(-10., 10.);
    pair
}
fn safe_input(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(-8., 8.)
    } else {
        0.
    }
}
fn safe_sample(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(-64., 64.)
    } else {
        0.
    }
}

trait AudioSample: Copy {
    fn to_f64(self) -> f64;
    fn from_f64(value: f64) -> Self;
}
impl AudioSample for f64 {
    fn to_f64(self) -> f64 {
        self
    }
    fn from_f64(value: f64) -> Self {
        value
    }
}
impl AudioSample for f32 {
    fn to_f64(self) -> f64 {
        self as f64
    }
    fn from_f64(value: f64) -> Self {
        value as f32
    }
}
