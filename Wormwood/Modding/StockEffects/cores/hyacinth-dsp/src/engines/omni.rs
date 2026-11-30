//! OM-27-inspired voicing. The oscillator loop has the original 44.1 kHz,
//! sixteen-cycle length even when the host runs at a different sample rate.
use super::{Action, Patch, View};
use rustfft::{num_complex::Complex64 as Complex, FftPlanner};
use std::{
    collections::VecDeque,
    f64::consts::{PI, TAU},
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};

const RATE: f64 = 44100.0;
const CYCLES: usize = 16;
const FADE: f64 = 0.035;
const DIVISORS: [u16; 12] = [478, 451, 426, 402, 379, 358, 338, 319, 301, 284, 268, 253];

fn frequency(note: u8) -> f64 {
    let pc = note as usize % 12;
    999680.0 / DIVISORS[pc] as f64 / 2f64.powi((96 + pc as i32 - note as i32).div_euclid(12))
}

fn body_response(hz: f64) -> Complex {
    let s = Complex::new(0., TAU * hz);
    let zb = 1. / (s * 22e-9 + 1. / 97000.);
    let za = 1. / (1. / 10000. + 1. / (22000. + zb));
    za / (10000. + 1. / (s * 10e-9) + za) * zb / (22000. + zb) * (50000. / 97000.)
}

#[derive(Clone, Copy, PartialEq)]
struct Tone {
    pulse: f64,
    body: f64,
    cutoff: f64,
    resonance: f64,
    sub: f64,
}
impl Tone {
    fn from_patch(p: Patch) -> Self {
        Self {
            pulse: p.values[0],
            body: p.values[1],
            cutoff: p.values[2],
            resonance: p.values[3],
            sub: p.values[4],
        }
    }
}

struct Wave {
    data: Vec<i16>,
    rate: f64,
    peak: f64,
}
impl Wave {
    fn new(note: u8, tone: Tone) -> Self {
        let stride: usize = if tone.sub > 0. { 2 } else { 1 };
        let fundamental = frequency(note) / stride as f64;
        let frames = (RATE * CYCLES as f64 / fundamental).round_ties_even() as usize;
        // All populated bins are multiples of 16. If the rounded loop length
        // shares a factor with 16, its samples repeat exactly at this period.
        let repeats = 1usize << frames.trailing_zeros().min(CYCLES.trailing_zeros());
        let period = frames / repeats;
        let mut bins = vec![Complex::default(); period];
        let top = (RATE * 0.45 / fundamental) as usize;
        let q = 1. / 2f64.sqrt() + 7. * tone.resonance.powi(2);
        let compensation = if tone.resonance == 0. {
            1.
        } else {
            q / (1. - 1. / (4. * q * q)).sqrt()
        };
        for h in 1..=top {
            let mut coeff = Complex::default();
            if h % stride == 0 {
                let k = (h / stride) as f64;
                coeff = (1. - Complex::from_polar(1., -TAU * k * tone.pulse))
                    / Complex::new(0., PI * k);
            }
            if stride == 2 {
                if h % 2 == 1 {
                    coeff.im -= tone.sub * 2. / (PI * h as f64);
                }
                coeff /= 1. + tone.sub;
            }
            let hz = h as f64 * fundamental;
            coeff *= (1. - tone.body) * 0.18 + tone.body * 3.5 * body_response(hz);
            if tone.cutoff < 16000. || tone.resonance != 0. {
                let x = hz / tone.cutoff;
                coeff /= Complex::new(1. - x * x, x / q) * compensation;
            }
            let bin = h * (CYCLES / repeats);
            if bin < period / 2 + 1 {
                bins[bin] = coeff;
                bins[period - bin] = coeff.conj();
            }
        }
        // rustfft's inverse is unscaled. NumPy's irfft scales by 1/frames,
        // cancelled by the prototype's explicit multiplication by frames.
        FftPlanner::new()
            .plan_fft_inverse(period)
            .process(&mut bins);
        let peak = bins.iter().map(|v| v.re.abs()).fold(0., f64::max);
        let data = bins
            .iter()
            .map(|v| (v.re * 32767.).round_ties_even() as i16)
            .collect();
        Self {
            data,
            peak,
            rate: fundamental * frames as f64 / CYCLES as f64,
        }
    }
}

type BuiltLoop = (u8, Tone, Arc<Wave>);
struct Bank(VecDeque<BuiltLoop>);
impl Bank {
    fn find(&mut self, note: u8, tone: Tone) -> Option<Arc<Wave>> {
        let i = self
            .0
            .iter()
            .position(|(n, t, _)| *n == note && *t == tone)?;
        let entry = self.0.remove(i)?;
        let wave = entry.2.clone();
        self.0.push_back(entry);
        Some(wave)
    }
    fn insert(&mut self, entry: BuiltLoop) {
        if self.0.len() >= 192 {
            self.0.pop_front();
        }
        self.0.push_back(entry);
    }
}

#[derive(Default)]
struct Jobs {
    stop: bool,
    pending: VecDeque<(u8, Tone)>,
    current: Option<(u8, Tone)>,
    ready: VecDeque<BuiltLoop>,
}
struct LoopBuilder {
    shared: Arc<(Mutex<Jobs>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}
impl LoopBuilder {
    fn new() -> Option<Self> {
        let shared = Arc::new((Mutex::new(Jobs::default()), Condvar::new()));
        let owner = shared.clone();
        let worker = thread::Builder::new()
            .name("Omni oscillator loops".into())
            .spawn(move || {
                let (lock, wake) = &*owner;
                loop {
                    let (note, tone) = {
                        let jobs = lock.lock().unwrap();
                        let mut jobs = wake
                            .wait_while(jobs, |j| !j.stop && j.pending.is_empty())
                            .unwrap();
                        if jobs.stop {
                            return;
                        }
                        let job = jobs.pending.pop_front().unwrap();
                        jobs.current = Some(job);
                        job
                    };
                    let wave = Arc::new(Wave::new(note, tone));
                    let mut jobs = lock.lock().unwrap();
                    if jobs.ready.len() == 16 {
                        jobs.ready.pop_front();
                    }
                    jobs.ready.push_back((note, tone, wave));
                    jobs.current = None;
                }
            })
            .ok()?;
        Some(Self {
            shared,
            worker: Some(worker),
        })
    }
    fn request(&self, wanted: VecDeque<(u8, Tone)>) {
        let (lock, wake) = &*self.shared;
        let mut jobs = lock.lock().unwrap();
        jobs.pending = wanted
            .into_iter()
            .filter(|job| {
                Some(*job) != jobs.current && !jobs.ready.iter().any(|(n, t, _)| (*n, *t) == *job)
            })
            .collect();
        wake.notify_one();
    }
    fn collect(&self, bank: &mut Bank) -> bool {
        let Ok(mut jobs) = self.shared.0.try_lock() else {
            return false;
        };
        let changed = !jobs.ready.is_empty();
        for wave in jobs.ready.drain(..) {
            bank.insert(wave);
        }
        changed
    }
}
impl Drop for LoopBuilder {
    fn drop(&mut self) {
        let (lock, wake) = &*self.shared;
        lock.lock().unwrap().stop = true;
        wake.notify_one();
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
struct Envelope {
    start: f64,
    initial: f64,
    attack: f64,
    decay: f64,
    sustain: f64,
    release: Option<(f64, f64, f64)>,
}
impl Envelope {
    fn new(now: f64, initial: f64, p: Patch) -> Self {
        Self {
            start: now,
            initial,
            attack: p.values[5],
            decay: p.values[6],
            sustain: p.values[7],
            release: None,
        }
    }
    fn level(&self, now: f64) -> f64 {
        if let Some((off, v, duration)) = self.release {
            if now >= off {
                return v * (1. - (now - off) / duration).max(0.).powi(2);
            }
        }
        let age = (now - self.start).max(0.);
        if age < self.attack {
            self.initial + (1. - self.initial) * age / self.attack
        } else if age < self.attack + self.decay {
            1. + (self.sustain - 1.) * (age - self.attack) / self.decay
        } else {
            self.sustain
        }
    }
    fn stop(&mut self, now: f64, duration: f64) {
        if self.release.is_none() {
            self.release = Some((now, self.level(now), duration));
        }
    }
}
struct Layer {
    wave: Arc<Wave>,
    start: f64,
    fade_in: bool,
    release: Option<(f64, f64)>,
}
impl Layer {
    fn gain(&self, now: f64) -> f64 {
        if let Some((off, level)) = self.release {
            level * (1. - (now - off) / FADE).max(0.)
        } else if self.fade_in {
            ((now - self.start) / FADE).clamp(0., 1.)
        } else {
            1.
        }
    }
    fn sample(&self, now: f64) -> f64 {
        let wave = &self.wave;
        let phase = ((now - self.start) * wave.rate).rem_euclid(wave.data.len() as f64);
        let at = phase as usize;
        let x = wave.data[at] as f64;
        (x + (wave.data[(at + 1) % wave.data.len()] as f64 - x) * phase.fract()) / 32768.
    }
}
struct Voice {
    note: u8,
    env: Envelope,
    layers: Vec<Layer>,
    tone: Option<Tone>,
}
pub struct Instrument {
    sr: f64,
    frames: u64,
    voices: Vec<Voice>,
    bank: Bank,
    tone: Option<Tone>,
    latch: bool,
    pressed: Vec<u8>,
    latched: Vec<u8>,
    builder: Option<LoopBuilder>,
    pending: bool,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        Self {
            sr,
            frames: 0,
            voices: vec![],
            bank: Bank(VecDeque::new()),
            tone: None,
            latch: false,
            pressed: vec![],
            latched: vec![],
            builder: None,
            pending: false,
        }
    }
    fn now(&self) -> f64 {
        self.frames as f64 / self.sr
    }
    /// Device playback prepares new loops beside the rack's render worker.
    /// Offline render computes them synchronously on the requested sample.
    pub fn set_realtime(&mut self, realtime: bool) {
        if realtime == self.builder.is_some() {
            return;
        }
        self.builder = if realtime { LoopBuilder::new() } else { None };
        self.prepare_voices();
    }
    pub fn configure(&mut self, p: Patch) {
        let tone = Tone::from_patch(p);
        if self.tone != Some(tone) {
            self.tone = Some(tone);
            self.prepare_voices();
        }
    }
    fn prepare_voices(&mut self) {
        let Some(tone) = self.tone else {
            return;
        };
        let now = self.now();
        if let Some(builder) = &self.builder {
            // Commit a chord's timbre at one render frame, matching configure()
            // in the prototype. The previous timbre plays while misses build.
            let wanted: VecDeque<_> = self
                .voices
                .iter()
                .filter(|voice| {
                    voice.tone != Some(tone)
                        && !self
                            .bank
                            .0
                            .iter()
                            .any(|(n, t, _)| *n == voice.note && *t == tone)
                })
                .map(|voice| (voice.note, tone))
                .collect();
            self.pending = !wanted.is_empty();
            builder.request(wanted);
            if self.pending {
                return;
            }
        }
        for voice in &mut self.voices {
            if voice.tone == Some(tone) {
                continue;
            }
            let wave = match self.bank.find(voice.note, tone) {
                Some(wave) => wave,
                None => {
                    let wave = Arc::new(Wave::new(voice.note, tone));
                    self.bank.insert((voice.note, tone, wave.clone()));
                    wave
                }
            };
            let replace = !voice.layers.is_empty();
            if replace {
                let keep = voice
                    .layers
                    .iter()
                    .enumerate()
                    .max_by(|(ai, a), (bi, b)| a.gain(now).total_cmp(&b.gain(now)).then(bi.cmp(ai)))
                    .unwrap()
                    .0;
                let mut old = voice.layers.swap_remove(keep);
                old.release = Some((now, old.gain(now)));
                voice.layers.clear();
                voice.layers.push(old);
            } else {
                // Play a cold loop from its first sample, including the full
                // strike and an already-received short note's original length.
                let delay = now - voice.env.start;
                voice.env.start = now;
                if let Some((ref mut off, _, _)) = voice.env.release {
                    *off += delay;
                }
            }
            voice.layers.push(Layer {
                wave,
                start: now,
                fade_in: replace,
                release: None,
            });
            voice.tone = Some(tone);
        }
        self.pending = false;
    }
    fn update_notes(&mut self, p: Patch) {
        let now = self.now();
        let notes = if self.latch {
            &self.latched
        } else {
            &self.pressed
        };
        let wanted = &notes[notes.len().saturating_sub(8)..];
        for v in &mut self.voices {
            if !wanted.contains(&v.note) {
                v.env.stop(now, p.values[8]);
            }
        }
        let mut added = false;
        for &note in wanted {
            if let Some(v) = self.voices.iter_mut().find(|v| v.note == note) {
                if v.env.release.is_some() {
                    v.env = Envelope::new(now, v.env.level(now), p);
                }
                continue;
            }
            if self.voices.len() == 8 {
                let victim = self
                    .voices
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| !wanted.contains(&v.note))
                    .min_by(|(_, a), (_, b)| a.env.level(now).total_cmp(&b.env.level(now)))
                    .map_or(0, |(i, _)| i);
                self.voices.remove(victim);
            }
            self.voices.push(Voice {
                note,
                env: Envelope::new(now, 0., p),
                layers: Vec::with_capacity(2),
                tone: None,
            });
            added = true;
        }
        if added {
            self.tone = Some(Tone::from_patch(p));
            self.prepare_voices();
        }
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Reset | Action::Quiet | Action::Clear => {
                self.voices.clear();
                self.pressed.clear();
                self.latched.clear();
                self.prepare_voices();
            }
            Action::Hold(enable) => {
                self.latch = enable;
                self.latched.clear();
                if enable {
                    self.latched
                        .extend_from_slice(&self.pressed[self.pressed.len().saturating_sub(8)..]);
                }
                self.update_notes(p);
            }
            Action::Note(note, on, _) if (12..=108).contains(&note) => {
                if on {
                    if !self.pressed.contains(&note) {
                        self.pressed.push(note);
                    }
                    if self.latch {
                        if let Some(i) = self.latched.iter().position(|&n| n == note) {
                            self.latched.remove(i);
                        } else {
                            self.latched.push(note);
                            if self.latched.len() > 8 {
                                self.latched.remove(0);
                            }
                        }
                    }
                } else {
                    self.pressed.retain(|&n| n != note);
                }
                self.update_notes(p);
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        let now = self.now();
        if self.pending && self.frames % 64 == 0 {
            if self
                .builder
                .as_ref()
                .is_some_and(|b| b.collect(&mut self.bank))
            {
                self.prepare_voices();
            }
        }
        self.frames += 1;
        self.voices.retain(|v| {
            v.layers.is_empty()
                || v.env
                    .release
                    .map_or(true, |(off, _, duration)| now < off + duration)
        });
        let mut sum = 0.;
        let mut bound = 0.;
        for v in &mut self.voices {
            let level = v.env.level(now);
            v.layers
                .retain(|l| l.release.map_or(true, |(off, _)| now < off + FADE));
            for l in &v.layers {
                let gain = level * l.gain(now);
                sum += gain * l.sample(now);
                bound += l.wave.peak * gain;
            }
        }
        [sum * p.values[9].min(0.85 / bound.max(1e-12)); 2]
    }
    pub fn view(&self) -> View {
        View {
            a: self.voices.iter().map(|v| v.note as f64).collect(),
            b: self
                .voices
                .iter()
                .map(|v| v.env.level(self.now()))
                .collect(),
            info: format!("{} / 8 voices", self.voices.len()),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::Engine;
    // NumPy make_loop -> int16 WAV -> pitch-corrected cyclic interpolation.
    #[test]
    fn bass_reference_at_48k() {
        let mut p = Patch::new(Engine::Omni);
        p.values[..10].copy_from_slice(&[0.5, 0.2, 850., 0.15, 0.65, 0.008, 0.18, 0.75, 0.12, 0.7]);
        let mut engine = Instrument::new(48000.);
        engine.configure(p);
        engine.action(Action::Note(41, true, 1.), p);
        for frame in 0..7103 {
            if frame == 5760 {
                engine.action(Action::Note(41, false, 0.), p);
            }
            let sample = engine.sample(p)[0];
            let expected = match frame {
                1 => -0.00024450031594875656,
                45 => 0.015917753182642953,
                211 => 0.05229341983795165,
                1666 => 0.011617531836035333,
                3500 => 0.08660786664044415,
                7102 => -0.010028995873751464,
                _ => continue,
            };
            assert!(
                (sample - expected).abs() < 2e-8,
                "frame {frame}: {sample} != {expected}"
            );
        }
    }
    // Python SynthEngine with a fake sample clock, reading the actual
    // signed-16 WAVs its ToneBank produces for eight overlapping notes.
    #[test]
    fn chords_and_rapid_timbre_edits_match_python_voice_manager() {
        let mut engine = Instrument::new(48000.);
        let mut p = Patch::new(Engine::Omni);
        engine.configure(p);
        for n in [48, 52, 55, 59, 62, 65, 69, 72] {
            engine.action(Action::Note(n, true, 1.), p);
        }
        for frame in 0..8000 {
            match frame {
                2880 => {
                    p.values[..9]
                        .copy_from_slice(&[0.28, 0.7, 4200., 0.30, 0., 0.02, 0.25, 0.7, 0.25]);
                    engine.configure(p);
                }
                3300 => {
                    p.values[1] = 0.33;
                    engine.configure(p);
                }
                4150 => {
                    p.values[1] = 0.86;
                    p.values[4] = 0.73;
                    engine.configure(p);
                }
                6000 => {
                    for n in [59, 62, 65, 69, 72] {
                        engine.action(Action::Note(n, false, 0.), p);
                    }
                }
                _ => {}
            }
            let x = engine.sample(p)[0];
            let expected = match frame {
                350 => 0.038677145377252184,
                1800 => 0.12571428205967017,
                2801 => -0.03173267776348279,
                2953 => 0.5987490794187101,
                3280 => 0.027621172815075,
                3421 => -0.052178265008884686,
                4100 => 0.06941916854834443,
                4300 => 0.2163511594178721,
                6300 => -0.12907104007865863,
                7951 => -0.14271779137509225,
                _ => continue,
            };
            assert!(
                (x - expected).abs() < 2e-7,
                "frame {frame}: {x} != {expected}"
            );
        }
    }

    #[test]
    fn live_chord_keeps_playing_until_all_replacement_loops_are_ready() {
        let mut p = Patch::new(Engine::Omni);
        p.values[4] = 0.65;
        p.values[1] = 0.2;
        let mut engine = Instrument::new(48000.);
        engine.set_realtime(true);
        engine.configure(p);
        for n in 12..20 {
            engine.action(Action::Note(n, true, 1.), p);
        }
        let settle = |engine: &mut Instrument, p: Patch| {
            let start = std::time::Instant::now();
            while engine.pending {
                for _ in 0..128 {
                    engine.sample(p);
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(3));
                std::thread::sleep(std::time::Duration::from_micros(250));
            }
        };
        settle(&mut engine, p);
        for _ in 0..512 {
            engine.sample(p);
        }
        p.values[1] = 0.23;
        engine.configure(p);
        assert!(engine.pending);
        assert_eq!(engine.voices.len(), 8);
        assert!(engine.voices.iter().all(|v| !v.layers.is_empty()));
        assert!((0..128).any(|_| engine.sample(p)[0].abs() > 0.001));
        p.values[1] = 0.97;
        engine.configure(p);
        settle(&mut engine, p);
        assert!(engine
            .voices
            .iter()
            .all(|v| v.tone == Some(Tone::from_patch(p))));
        let start = engine.voices[0].layers.last().unwrap().start;
        assert!(engine
            .voices
            .iter()
            .all(|v| v.layers.last().unwrap().start == start));
    }
}
