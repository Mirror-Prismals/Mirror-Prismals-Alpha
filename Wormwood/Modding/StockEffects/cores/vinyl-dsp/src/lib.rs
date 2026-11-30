//! Vinyl Sim 0.3.10 DSP, ported from the C++ prototype.
//! Own this engine on the audio thread. File loading is a control-thread operation;
//! publish predecoded [`Sample`]s between processing calls. No locks or allocation in process.
#![allow(non_snake_case)]
#[cfg(target_os = "macos")]
mod coreaudio;
pub mod free_scratch;
pub mod gestures;
mod observer;
mod resampler;
mod state;
mod wav;
use observer::Observer;
pub use state::{SavedState, StateError};
use std::f64::consts::PI;
pub const PARAMETER_COUNT: usize = 8;
pub const PARAMETER_NAMES: [&str; 8] = [
    "Crossfader",
    "Fader step",
    "Swing speed",
    "Output",
    "Motor",
    "Scratch sensitivity",
    "Deck A motor speed",
    "Deck B motor speed",
];
pub const DEFAULT_RPM: f32 = (25.0 / 92.0) as f32;
pub const DEFAULTS: [f32; 8] = [0.5, 0.6, 0., 0.7, 1., 0.5, DEFAULT_RPM, DEFAULT_RPM];
pub const MINIMUM_RPM: f64 = 50.0 / 3.0;
pub const REFERENCE_RPM: f64 = 100.0 / 3.0;
pub const MAXIMUM_RPM: f64 = 78.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TouchMode {
    #[default]
    Released,
    Scratch,
    Light,
}
#[derive(Clone, Debug)]
pub struct Sample {
    pub(crate) rate: f64,
    pub(crate) left: Vec<f32>,
    pub(crate) right: Vec<f32>,
    pub(crate) path: String,
    peaks: Vec<f32>,
}
impl Sample {
    pub fn new(rate: f64, left: Vec<f32>, right: Vec<f32>, path: String) -> Result<Self, String> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err("Unsupported sample rate".into());
        }
        if left.len() != right.len()
            || left.len() < 2
            || left.len() > 32_000_000
            || left.len() as f64 > rate * 600.0
        {
            return Err(
                "Audio must have 2 to 32 million equal-channel frames and be at most 10 minutes"
                    .into(),
            );
        }
        let mut s = Self {
            rate,
            left,
            right,
            path,
            peaks: vec![0.; 2048],
        };
        for i in 0..s.left.len() {
            s.left[i] = if s.left[i].is_finite() {
                s.left[i].clamp(-1., 1.)
            } else {
                0.
            };
            s.right[i] = if s.right[i].is_finite() {
                s.right[i].clamp(-1., 1.)
            } else {
                0.
            };
            let bin = i * 2048 / s.left.len();
            s.peaks[bin] = s.peaks[bin].max(s.left[i].abs().max(s.right[i].abs()));
        }
        Ok(s)
    }
    pub fn load_wav(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        wav::load(path.as_ref())
    }
    /// Decode WAV on all platforms; macOS also supports the system audio codecs.
    pub fn load_audio(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("wav") || s.eq_ignore_ascii_case("wave"))
        {
            return Self::load_wav(path);
        }
        #[cfg(target_os = "macos")]
        {
            coreaudio::load(path)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err("This platform decoder supports WAV only".into())
        }
    }
    pub fn sample_rate(&self) -> f64 {
        self.rate
    }
    pub fn frames(&self) -> usize {
        self.left.len()
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn waveform(&self) -> &[f32] {
        &self.peaks
    }
}
struct Deck {
    sample: Option<Sample>,
    touch: TouchMode,
    playing: bool,
    reset: bool,
    epoch: u64,
    o: Observer,
    pos: f64,
    currentSpeed: f64,
    rotation: f64,
    lightTorque: f64,
    wasGrabbed: bool,
    wasLightRunning: bool,
    discontinuity: bool,
    pickupStarted: bool,
    lastL: f64,
    lastR: f64,
    correctionL: f64,
    correctionR: f64,
    dcInputL: f64,
    dcInputR: f64,
    dcOutputL: f64,
    dcOutputR: f64,
    cachedRawL: f64,
    cachedRawR: f64,
    cachedRawValid: bool,
    position: f64,
    velocity: f64,
    displayRotation: f64,
    meter: f32,
}
impl Default for Deck {
    fn default() -> Self {
        Self {
            sample: None,
            touch: TouchMode::Released,
            playing: false,
            reset: false,
            epoch: 1,
            o: Observer::default(),
            pos: 0.,
            currentSpeed: 0.,
            rotation: 0.,
            lightTorque: 0.,
            wasGrabbed: false,
            wasLightRunning: false,
            discontinuity: true,
            pickupStarted: false,
            lastL: 0.,
            lastR: 0.,
            correctionL: 0.,
            correctionR: 0.,
            dcInputL: 0.,
            dcInputR: 0.,
            dcOutputL: 0.,
            dcOutputR: 0.,
            cachedRawL: 0.,
            cachedRawR: 0.,
            cachedRawValid: false,
            position: 0.,
            velocity: 0.,
            displayRotation: 0.,
            meter: 0.,
        }
    }
}
impl Deck {
    fn reset_pickup(&mut self) {
        self.pickupStarted = false;
        self.dcInputL = 0.;
        self.dcInputR = 0.;
        self.dcOutputL = 0.;
        self.dcOutputR = 0.;
        self.cachedRawValid = false;
    }
}
pub struct Engine {
    pub(crate) parameters: [f32; 8],
    decks: [Deck; 2],
    sampleRate: f64,
    faderSmooth: f64,
    volumeSmooth: f64,
    pub(crate) library: Vec<String>,
}
impl Default for Engine {
    fn default() -> Self {
        Self::new(48000.)
    }
}
impl Engine {
    pub fn new(rate: f64) -> Self {
        let _ = resampler::kernels();
        let mut s = Self {
            parameters: DEFAULTS,
            decks: std::array::from_fn(|_| Deck::default()),
            sampleRate: 48000.,
            faderSmooth: 0.5,
            volumeSmooth: 0.7,
            library: Vec::new(),
        };
        s.prepare(rate);
        s
    }
    pub fn prepare(&mut self, rate: f64) {
        if rate.is_finite() && (8000.0..=384000.0).contains(&rate) {
            self.sampleRate = rate;
        }
    }
    pub fn set_parameter(&mut self, id: usize, value: f32) {
        if id < 8 && value.is_finite() {
            self.parameters[id] = value.clamp(0., 1.);
        }
    }
    pub fn parameter(&self, id: usize) -> f32 {
        self.parameters.get(id).copied().unwrap_or(0.)
    }
    pub fn step_fraction(value: f32) -> f64 {
        [1. / 3., 1. / 4., 1. / 6., 1. / 8., 1. / 12., 1. / 16.]
            [(value * 5.).round().clamp(0., 5.) as usize]
    }
    pub fn rpm_from_normalized(value: f64) -> f64 {
        if !value.is_finite() || value == DEFAULT_RPM as f64 {
            REFERENCE_RPM
        } else {
            MINIMUM_RPM + value.clamp(0., 1.) * (MAXIMUM_RPM - MINIMUM_RPM)
        }
    }
    pub fn normalized_from_rpm(value: f64) -> f32 {
        if !value.is_finite() {
            DEFAULT_RPM
        } else {
            ((value.clamp(MINIMUM_RPM, MAXIMUM_RPM) - MINIMUM_RPM) / (MAXIMUM_RPM - MINIMUM_RPM))
                as f32
        }
    }
    pub fn deck_rpm(&self, d: usize) -> f64 {
        if d < 2 {
            Self::rpm_from_normalized(self.parameters[6 + d] as f64)
        } else {
            REFERENCE_RPM
        }
    }
    /// Must run off the audio callback. Returns the previous sample for off-thread disposal.
    pub fn publish(&mut self, d: usize, sample: Option<Sample>) -> Option<Sample> {
        let deck = self.decks.get_mut(d)?;
        deck.playing = false;
        deck.epoch += 1;
        deck.touch = TouchMode::Released;
        deck.position = 0.;
        deck.velocity = 0.;
        deck.displayRotation = 0.;
        deck.meter = 0.;
        deck.reset = true;
        std::mem::replace(&mut deck.sample, sample)
    }
    pub fn load_wav(&mut self, d: usize, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        if d >= 2 {
            return Err("Unknown deck".into());
        }
        let sample = Sample::load_wav(path)?;
        self.publish(d, Some(sample));
        Ok(())
    }
    pub fn clear_deck(&mut self, d: usize) {
        self.publish(d, None);
    }
    pub fn has_audio(&self, d: usize) -> bool {
        self.decks.get(d).is_some_and(|x| x.sample.is_some())
    }
    pub fn set_touch_mode(&mut self, d: usize, mode: TouchMode) {
        let has = self.has_audio(d);
        if let Some(deck) = self.decks.get_mut(d) {
            let mode = if has { mode } else { TouchMode::Released };
            if deck.touch != mode {
                deck.epoch += 1;
                deck.touch = mode;
            }
        }
    }
    pub fn touch_mode(&self, d: usize) -> TouchMode {
        self.decks.get(d).map_or(TouchMode::Released, |x| x.touch)
    }
    pub fn set_scratch(&mut self, d: usize, grabbed: bool) {
        self.set_touch_mode(
            d,
            if grabbed {
                TouchMode::Scratch
            } else {
                TouchMode::Released
            },
        );
    }
    pub fn move_scratch(&mut self, d: usize, delta: f64, interval: f64) {
        if !delta.is_finite() || !interval.is_finite() {
            return;
        }
        if let Some(deck) = self.decks.get_mut(d) {
            if deck.sample.is_none() || deck.touch == TouchMode::Released {
                return;
            }
            let delta = delta.clamp(-5., 5.);
            deck.o.observe(
                deck.epoch,
                delta,
                interval.max(0.0001).max(delta.abs() / 16.),
            );
        }
    }
    pub fn move_scratch_auto(&mut self, d: usize, delta: f64) {
        self.move_scratch(d, delta, (delta.abs() / 4.).clamp(1. / 120., 0.2));
    }
    pub fn reset_deck(&mut self, d: usize) {
        if let Some(deck) = self.decks.get_mut(d) {
            deck.reset = true;
        }
    }
    pub fn set_deck_playing(&mut self, d: usize, playing: bool) {
        if let Some(deck) = self.decks.get_mut(d) {
            deck.playing = playing && deck.sample.is_some();
        }
    }
    pub fn is_deck_playing(&self, d: usize) -> bool {
        self.decks
            .get(d)
            .is_some_and(|x| x.playing && x.sample.is_some())
    }
    pub fn position_seconds(&self, d: usize) -> f64 {
        self.decks.get(d).map_or(0., |x| x.position)
    }
    pub fn rotation_radians(&self, d: usize) -> f64 {
        self.decks.get(d).map_or(0., |x| x.displayRotation)
    }
    pub fn speed(&self, d: usize) -> f64 {
        self.decks.get(d).map_or(0., |x| x.velocity)
    }
    pub fn level(&self, d: usize) -> f32 {
        self.decks.get(d).map_or(0., |x| x.meter)
    }
    pub fn duration_seconds(&self, d: usize) -> f64 {
        self.decks
            .get(d)
            .and_then(|x| x.sample.as_ref())
            .map_or(0., |s| s.left.len() as f64 / s.rate)
    }
    pub fn waveform(&self, d: usize) -> &[f32] {
        self.decks
            .get(d)
            .and_then(|x| x.sample.as_ref())
            .map_or(&[], |s| &s.peaks)
    }
    pub fn file_path(&self, d: usize) -> &str {
        self.decks
            .get(d)
            .and_then(|x| x.sample.as_ref())
            .map_or("", |s| &s.path)
    }
    pub fn track_list(&self) -> &[String] {
        &self.library
    }
    pub fn set_track_list(&mut self, paths: impl IntoIterator<Item = String>) {
        self.library = paths
            .into_iter()
            .filter(|x| !x.is_empty() && x.len() <= 32768)
            .take(10000)
            .collect();
    }
    pub fn latency(&self) -> usize {
        0
    }
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        assert_eq!(left.len(), right.len());
        if left.is_empty() {
            return;
        }
        let kernels = resampler::kernels();
        let motorRates = [
            self.deck_rpm(0) / REFERENCE_RPM,
            self.deck_rpm(1) / REFERENCE_RPM,
        ];
        let dt = 1. / self.sampleRate;
        let mut grabbed = [false; 2];
        let mut light = [false; 2];
        let mut running = [false; 2];
        for d in 0..2 {
            let deck = &mut self.decks[d];
            running[d] = deck.sample.is_some() && deck.playing && self.parameters[4] > 0.5;
            if std::mem::take(&mut deck.reset) {
                deck.pos = 0.;
                deck.rotation = 0.;
                deck.currentSpeed = 0.;
                deck.discontinuity = true;
                deck.reset_pickup();
                deck.o.reset(0.);
                deck.lightTorque = 0.;
            }
            grabbed[d] = deck.sample.is_some() && deck.touch == TouchMode::Scratch;
            light[d] = deck.sample.is_some() && deck.touch == TouchMode::Light;
            if light[d] && running[d] != deck.wasLightRunning {
                deck.discontinuity = true;
            }
            deck.wasLightRunning = light[d] && running[d];
            if deck.sample.is_none() {
                deck.pos = 0.;
                deck.rotation = 0.;
                deck.currentSpeed = 0.;
                deck.lastL = 0.;
                deck.lastR = 0.;
                deck.correctionL = 0.;
                deck.correctionR = 0.;
                deck.wasGrabbed = false;
                deck.o.reset(0.);
                deck.lightTorque = 0.;
                continue;
            }
            if deck.epoch != deck.o.audioEpoch {
                deck.o.audioEpoch = deck.epoch;
                deck.o.reset(deck.pos / deck.sample.as_ref().unwrap().rate);
                deck.lightTorque = 0.;
            }
            if grabbed[d] != deck.wasGrabbed {
                deck.discontinuity = true;
            }
            deck.wasGrabbed = grabbed[d];
            if grabbed[d] || light[d] {
                deck.o.read(light[d]);
            }
        }
        let fTarget = self.parameters[0] as f64;
        let vTarget = self.parameters[3] as f64;
        let gainCoeff = 1. - (-dt / 0.003).exp();
        let faderCoeff = 1. - (-dt / 0.001).exp();
        let motorCoeff = 1. - (-dt / 0.055).exp();
        let lightTorqueCoeff = 1. - (-dt / 0.035).exp();
        let correctionDecay = (-dt / 0.003).exp();
        let dcPole = (-2. * PI * 3. * dt).exp();
        let stopPole = (-dt / 0.008).exp();
        let mut peaks = [0.0f32; 2];
        for i in 0..left.len() {
            self.faderSmooth += (fTarget - self.faderSmooth) * faderCoeff;
            self.volumeSmooth += (vTarget - self.volumeSmooth) * gainCoeff;
            let gains = [
                (self.faderSmooth * PI / 2.).cos(),
                (self.faderSmooth * PI / 2.).sin(),
            ];
            let (mut l, mut r) = (0., 0.);
            for d in 0..2 {
                let deck = &mut self.decks[d];
                let Some(sample) = deck.sample.as_ref() else {
                    continue;
                };
                let rate = sample.rate;
                let desired = if running[d] { motorRates[d] } else { 0. };
                let mut reference = 0.;
                let mut atEndpoint = false;
                if light[d] {
                    let age = deck.o.handClock - deck.o.clockOffset - deck.o.latestSourceTime;
                    let movingHand = deck.o.haveObservation
                        && !deck.o.handStationary
                        && age < 0.075f64.max(deck.o.timingLookback + 0.025);
                    let handSpeed = if movingHand && deck.o.handVelocity.abs() >= 0.005 {
                        deck.o.handVelocity
                    } else {
                        0.
                    };
                    let targetTorque = if running[d] {
                        (0.65 * handSpeed).clamp(-0.90, 1.50)
                    } else {
                        0.
                    };
                    deck.lightTorque += (targetTorque - deck.lightTorque) * lightTorqueCoeff;
                    if running[d] {
                        let motorTarget = motorRates[d] * (1. + deck.lightTorque).clamp(0.10, 2.50);
                        deck.currentSpeed += (motorTarget - deck.currentSpeed) * motorCoeff;
                        deck.currentSpeed = deck.currentSpeed.max(0.);
                    } else {
                        if deck.pickupStarted {
                            deck.discontinuity = true;
                        }
                        deck.currentSpeed = 0.;
                        deck.pickupStarted = false;
                        deck.dcInputL = 0.;
                        deck.dcInputR = 0.;
                        deck.dcOutputL = 0.;
                        deck.dcOutputR = 0.;
                        deck.cachedRawValid = false;
                    }
                    deck.o.handClock += dt;
                } else if grabbed[d] {
                    let o = &mut deck.o;
                    if o.timingLookback > o.desiredLookback {
                        if o.handVelocity.abs() < 0.03 && deck.currentSpeed.abs() < 0.03 {
                            o.timingLookback = o.desiredLookback;
                        } else {
                            o.timingLookback = o.desiredLookback.max(o.timingLookback - dt * 0.002);
                        }
                    }
                    let noMoreObservations = o.haveObservation
                        && o.handClock - o.clockOffset - o.latestSourceTime
                            > 0.120f64.max(o.timingLookback + 0.020);
                    if o.handStationary || noMoreObservations {
                        let target = o.handOrigin + o.handPosition;
                        let error = target - deck.pos / rate;
                        let uncertainty = (2. * o.handNoise).min(0.003);
                        let approachLimit = (1.25 * o.handVelocity.abs()).max(0.1);
                        let desiredStopSpeed = if error.abs() > uncertainty + 1e-9 {
                            (30. * error).clamp(-approachLimit, approachLimit)
                        } else {
                            0.
                        };
                        deck.currentSpeed +=
                            (desiredStopSpeed - deck.currentSpeed) * (1. - stopPole);
                        if deck.currentSpeed.abs() < 1e-5
                            && error.abs() <= uncertainty + 1e-9
                            && !o.stationaryAnchored
                        {
                            o.handOrigin = deck.pos / rate - o.handPosition;
                            deck.currentSpeed = 0.;
                            o.smoothReference = deck.pos / rate;
                            o.smoothReferenceVelocity = 0.;
                            o.meanReferenceVelocity = 0.;
                            deck.pickupStarted = false;
                            deck.dcInputL = 0.;
                            deck.dcInputR = 0.;
                            deck.dcOutputL = 0.;
                            deck.dcOutputR = 0.;
                            deck.cachedRawValid = false;
                            deck.discontinuity = true;
                            o.stationaryAnchored = true;
                        }
                        if o.stationaryAnchored {
                            deck.currentSpeed = 0.;
                        }
                        reference = deck.pos / rate;
                    } else {
                        let (rawReference, rawVelocity, endpoint) = o.reference();
                        atEndpoint = endpoint;
                        let fastIntent = o.handClock < o.fastUntilClock;
                        let mut tau = if fastIntent {
                            0.005
                        } else if o.handVelocity.abs() > 0.6 {
                            0.012
                        } else if o.handVelocity.abs() > 0.2 {
                            0.035
                        } else {
                            0.050
                        };
                        let meanTau = if fastIntent { 0.006 } else { 0.080 };
                        o.meanReferenceVelocity +=
                            (rawVelocity - o.meanReferenceVelocity) * dt / (meanTau + dt);
                        let mut predictedTarget = rawReference + 2. * tau * o.meanReferenceVelocity;
                        if atEndpoint {
                            predictedTarget = rawReference;
                            let distance = (rawReference - o.smoothReference).abs();
                            tau = tau.min(
                                (distance / (2. * o.smoothReferenceVelocity.abs() + 0.001))
                                    .clamp(0.004, tau),
                            );
                        }
                        let omega = 1. / tau;
                        let acceleration = (omega * omega * (predictedTarget - o.smoothReference)
                            - 2. * omega * o.smoothReferenceVelocity)
                            .clamp(-600., 600.);
                        o.smoothReferenceVelocity =
                            (o.smoothReferenceVelocity + acceleration * dt).clamp(-16., 16.);
                        o.smoothReference += o.smoothReferenceVelocity * dt;
                        if atEndpoint
                            && (rawReference - o.smoothReference).abs() < 1e-8
                            && o.smoothReferenceVelocity.abs() < 1e-5
                        {
                            o.smoothReference = rawReference;
                            o.smoothReferenceVelocity = 0.;
                            o.meanReferenceVelocity = 0.;
                        }
                        reference = o.smoothReference;
                        let error = reference - deck.pos / rate;
                        let acceleration = 200. * 200. * error
                            + 2. * 200. * (o.smoothReferenceVelocity - deck.currentSpeed);
                        deck.currentSpeed =
                            (deck.currentSpeed + acceleration * dt).clamp(-16., 16.);
                        if error.abs() < 1e-11 && deck.currentSpeed.abs() < 1e-9 {
                            deck.currentSpeed = 0.;
                        }
                    }
                    o.handClock += dt;
                } else {
                    deck.currentSpeed += (desired - deck.currentSpeed) * motorCoeff;
                    if desired == 0. && deck.currentSpeed.abs() < 1e-10 {
                        deck.currentSpeed = 0.;
                    }
                }
                let mut increment = deck.currentSpeed * rate / self.sampleRate;
                let (mut sl, mut sr) = (0., 0.);
                let mut reachedObservedBound = false;
                if grabbed[d] && deck.o.haveObservation && !deck.o.stationaryAnchored {
                    let uncertainty = (2. * deck.o.handNoise).min(0.003);
                    let endpoint = deck.o.handOrigin
                        + deck.o.handPosition
                        + if deck.currentSpeed >= 0. {
                            uncertainty
                        } else {
                            -uncertainty
                        };
                    let distance = endpoint - deck.pos / rate;
                    if distance.abs() < 1e-10 {
                        increment = 0.;
                        deck.currentSpeed = 0.;
                        reachedObservedBound = true;
                    } else if distance * deck.currentSpeed > 0. {
                        let limit = (400. * distance.abs()).sqrt();
                        if deck.currentSpeed.abs() > limit {
                            deck.currentSpeed = limit.copysign(deck.currentSpeed);
                        }
                        increment = deck.currentSpeed * rate / self.sampleRate;
                        let remaining = distance * rate;
                        if increment.abs() >= remaining.abs() {
                            increment = remaining;
                            deck.currentSpeed = increment * self.sampleRate / rate;
                            reachedObservedBound = true;
                        }
                    }
                }
                let mut endpointSnapped = false;
                if grabbed[d]
                    && atEndpoint
                    && (reference - deck.pos / rate).abs() < 1e-8
                    && deck.currentSpeed.abs() < 1e-5
                {
                    increment = reference * rate - deck.pos;
                    deck.currentSpeed = increment * self.sampleRate / rate;
                    endpointSnapped = true;
                }
                if deck.currentSpeed.abs() > 1e-10 {
                    deck.pickupStarted = true;
                }
                if deck.pickupStarted {
                    if deck.currentSpeed != 0. || !deck.cachedRawValid {
                        let p = wrap(deck.pos, sample.left.len() as f64);
                        (deck.cachedRawL, deck.cachedRawR) =
                            resampler::read(kernels, &sample.left, &sample.right, p, increment);
                        deck.cachedRawValid = true;
                    }
                    sl = deck.cachedRawL;
                    sr = deck.cachedRawR;
                    let highL = sl - deck.dcInputL + dcPole * deck.dcOutputL;
                    let highR = sr - deck.dcInputR + dcPole * deck.dcOutputR;
                    deck.dcInputL = sl;
                    deck.dcInputR = sr;
                    deck.dcOutputL = highL;
                    deck.dcOutputR = highR;
                    sl = highL;
                    sr = highR;
                }
                if deck.discontinuity {
                    deck.correctionL = deck.lastL - sl;
                    deck.correctionR = deck.lastR - sr;
                    deck.discontinuity = false;
                }
                sl += deck.correctionL;
                sr += deck.correctionR;
                deck.correctionL *= correctionDecay;
                deck.correctionR *= correctionDecay;
                deck.lastL = sl;
                deck.lastR = sr;
                l += sl * gains[d];
                r += sr * gains[d];
                peaks[d] = peaks[d].max(sl.abs().max(sr.abs()) as f32);
                deck.pos += increment;
                deck.rotation += deck.currentSpeed * dt * (2. * PI / 1.8);
                if endpointSnapped || reachedObservedBound {
                    deck.currentSpeed = 0.;
                }
                if !grabbed[d] && deck.pos.abs() > rate * 3600. {
                    deck.pos = wrap(deck.pos, sample.left.len() as f64);
                }
            }
            left[i] = (l * self.volumeSmooth).clamp(-1., 1.) as f32;
            right[i] = (r * self.volumeSmooth).clamp(-1., 1.) as f32;
        }
        if (self.faderSmooth - fTarget).abs() < 1e-15 {
            self.faderSmooth = fTarget;
        }
        if (self.volumeSmooth - vTarget).abs() < 1e-15 {
            self.volumeSmooth = vTarget;
        }
        for d in 0..2 {
            let deck = &mut self.decks[d];
            for tail in [
                &mut deck.dcOutputL,
                &mut deck.dcOutputR,
                &mut deck.correctionL,
                &mut deck.correctionR,
            ] {
                if tail.abs() < 1e-20 {
                    *tail = 0.;
                }
            }
            if let Some(s) = &deck.sample {
                deck.position = wrap(deck.pos, s.left.len() as f64) / s.rate;
                deck.velocity = deck.currentSpeed;
                deck.displayRotation = deck.rotation;
                deck.meter = peaks[d].max(deck.meter * 0.90);
            } else {
                deck.position = 0.;
                deck.velocity = 0.;
                deck.displayRotation = 0.;
                deck.meter = 0.;
            }
        }
    }
}
fn wrap(p: f64, n: f64) -> f64 {
    let x = p % n;
    if x < 0. {
        x + n
    } else {
        x
    }
}
