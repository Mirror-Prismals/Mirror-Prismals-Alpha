//! Fixed-capacity MIDI/MPE voice control shared by desktop and AUv3 renderers.
//!
//! This module owns no audio engines and allocates no memory. The caller handles
//! each event before rendering its timestamped sample, resets the engine slot
//! returned by `handle`, then calls `next_voice_frame` once per active slot.

pub const MAX_VOICES: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub min_rate: f64,
    pub max_rate: f64,
    pub mpe: bool,
    pub bend_range: f64,
    pub mpe_bend_range: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { min_rate: 2.0, max_rate: 4000.0, mpe: true, bend_range: 2.0, mpe_bend_range: 48.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    NoteOn { voice_id: Option<i32>, channel: u8, note: u8, velocity: f32 },
    NoteOff { voice_id: Option<i32>, channel: u8, note: u8 },
    Choke { voice_id: Option<i32>, channel: u8, note: u8 },
    PitchBend { channel: u8, value: f32 },
    ChannelPressure { channel: u8, pressure: f32 },
    ControlChange { channel: u8, cc: u8, value: f32 },
    PolyTuning { voice_id: Option<i32>, channel: u8, note: u8, tuning: f32 },
    PolyPressure { voice_id: Option<i32>, channel: u8, note: u8, pressure: f32 },
    PolyVolume { voice_id: Option<i32>, channel: u8, note: u8, gain: f32 },
    PolyPan { voice_id: Option<i32>, channel: u8, note: u8, pan: f32 },
    PolyTimbre { voice_id: Option<i32>, channel: u8, note: u8, timbre: f32 },
    PolyExpression { voice_id: Option<i32>, channel: u8, note: u8, expression: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct VoiceFrame {
    /// Complete circuit cycles per second, already bounded to the engine range.
    pub rate: f64,
    /// Velocity, envelope, channel/master volume and note expression combined.
    pub gain: f32,
    pub pressure: f32,
    /// Neutral timbre is 0.5; this is independent of pressure and tuning.
    pub timbre: f32,
    pub pan: f32,
}

#[derive(Clone, Copy)]
struct Channel {
    bend: f32,
    pressure: f32,
    timbre: f32,
    volume: f32,
    expression: f32,
    pan: f32,
    sustain: bool,
    bend_range: Option<f64>,
    rpn_msb: u8,
    rpn_lsb: u8,
    data_msb: u8,
    data_lsb: u8,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            bend: 0.0, pressure: 0.0, timbre: 0.5, volume: 1.0,
            expression: 1.0, pan: 0.0, sustain: false, bend_range: None,
            rpn_msb: 127, rpn_lsb: 127, data_msb: 0, data_lsb: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    held: bool,
    channel: u8,
    note: u8,
    voice_id: Option<i32>,
    age: u64,
    velocity: f32,
    envelope: f32,
    tuning: f32,
    pressure: Option<f32>,
    timbre: Option<f32>,
    volume: f32,
    expression: f32,
    pan: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            active: false, held: false, channel: 0, note: 0, voice_id: None,
            age: 0, velocity: 0.0, envelope: 0.0, tuning: 0.0,
            pressure: None, timbre: None, volume: 1.0, expression: 1.0, pan: 0.0,
        }
    }
}

pub struct Controller {
    voices: [Voice; MAX_VOICES],
    channels: [Channel; 16],
    age: u64,
    attack_step: f32,
    release_step: f32,
    lower_members: u8,
    upper_members: u8,
    voice_limit: usize,
}

fn finite(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

fn finite64(value: f64, fallback: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

fn bounds(config: &Config) -> (f64, f64) {
    let min = finite64(config.min_rate, 2.0, 0.001, 192000.0);
    let max = finite64(config.max_rate, 4000.0, min, 192000.0);
    (min, max)
}

fn key_rate(note: u8) -> f64 {
    440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0)
}

impl Controller {
    pub fn new(sample_rate: f64) -> Self {
        let sr = finite64(sample_rate, 48000.0, 1.0, 768000.0);
        Self {
            voices: [Voice::default(); MAX_VOICES], channels: [Channel::default(); 16],
            age: 0, attack_step: (1.0 / (0.005 * sr)).min(1.0) as f32,
            release_step: (1.0 / (0.030 * sr)).min(1.0) as f32,
            lower_members: 15, upper_members: 0, voice_limit: MAX_VOICES,
        }
    }

    pub fn reset(&mut self) {
        self.voices.fill(Voice::default());
        // A transport reset must not forget the controller's negotiated MPE
        // zone or bend sensitivity. Those are commonly sent only on connection.
        for channel in &mut self.channels {
            let bend_range = channel.bend_range;
            *channel = Channel { bend_range, ..Channel::default() };
        }
        self.age = 0;
    }

    /// Change polyphony without allocating or disturbing the newest held notes.
    pub fn set_voice_limit(&mut self, limit: usize) {
        let limit = limit.clamp(1, MAX_VOICES);
        if self.voice_limit == limit { return; }
        self.voice_limit = limit;
        while self.voices.iter().filter(|v| v.active).count() > limit {
            let oldest = self.voices.iter().enumerate().filter(|(_, v)| v.active)
                .min_by_key(|(_, v)| (v.held, v.age)).map(|(i, _)| i).unwrap();
            self.voices[oldest] = Voice::default();
        }
    }

    fn master(&self, channel: u8, config: &Config) -> Option<u8> {
        if !config.mpe { return None; }
        if self.lower_members > 0 && channel > 0 && channel <= self.lower_members {
            Some(0)
        } else if self.upper_members > 0 && channel < 15 && channel >= 15 - self.upper_members {
            Some(15)
        } else { None }
    }

    fn applies(&self, control_channel: u8, voice_channel: u8, config: &Config) -> bool {
        control_channel == voice_channel || self.master(voice_channel, config) == Some(control_channel)
    }

    fn matches(voice: &Voice, voice_id: Option<i32>, channel: u8, note: u8) -> bool {
        voice.active && match voice_id {
            Some(id) => voice.voice_id == Some(id),
            None => voice.channel == channel && voice.note == note,
        }
    }

    fn update_note(&mut self, id: Option<i32>, channel: u8, note: u8, mut update: impl FnMut(&mut Voice)) {
        for voice in &mut self.voices {
            if Self::matches(voice, id, channel, note) { update(voice); }
        }
    }

    /// Returns the preallocated DSP slot that must be reset for a new note.
    /// Rejected keys and controller/note-off events return `None`.
    pub fn handle(&mut self, event: Event, config: &Config) -> Option<usize> {
        match event {
            Event::NoteOn { voice_id, channel, note, velocity } => {
                if channel >= 16 || note >= 128 || !velocity.is_finite() { return None; }
                if velocity <= 0.0 {
                    self.update_note(voice_id, channel, note, |voice| voice.held = false);
                    return None;
                }
                let (min, max) = bounds(config);
                let rate = key_rate(note);
                if rate < min || rate > max { return None; }
                let slot = self.voices.iter().position(|voice| Self::matches(voice, voice_id, channel, note))
                    .or_else(|| (self.voices.iter().filter(|v| v.active).count() < self.voice_limit)
                        .then(|| self.voices.iter().position(|voice| !voice.active)).flatten())
                    .unwrap_or_else(|| self.voices.iter().enumerate()
                        .filter(|(_, voice)| voice.active)
                        .min_by_key(|(_, voice)| (voice.held, voice.age)).unwrap().0);
                self.age = self.age.wrapping_add(1);
                self.voices[slot] = Voice {
                    active: true, held: true, channel, note, voice_id, age: self.age,
                    velocity: velocity.clamp(0.0, 1.0), ..Voice::default()
                };
                return Some(slot);
            }
            Event::NoteOff { voice_id, channel, note } =>
                self.update_note(voice_id, channel, note, |voice| voice.held = false),
            Event::Choke { voice_id, channel, note } =>
                self.update_note(voice_id, channel, note, |voice| { voice.active = false; voice.held = false; voice.envelope = 0.0; }),
            Event::PitchBend { channel, value } if channel < 16 => {
                self.channels[channel as usize].bend = 2.0 * finite(value, 0.5, 0.0, 1.0) - 1.0;
            }
            Event::ChannelPressure { channel, pressure } if channel < 16 => {
                self.channels[channel as usize].pressure = finite(pressure, 0.0, 0.0, 1.0);
            }
            Event::ControlChange { channel, cc, value } if channel < 16 && cc < 128 => {
                self.control_change(channel, cc, finite(value, 0.0, 0.0, 1.0), config);
            }
            Event::PolyTuning { voice_id, channel, note, tuning } => {
                let tuning = finite(tuning, 0.0, -128.0, 128.0);
                self.update_note(voice_id, channel, note, |voice| voice.tuning = tuning);
            }
            Event::PolyPressure { voice_id, channel, note, pressure } => {
                let pressure = finite(pressure, 0.0, 0.0, 1.0);
                self.update_note(voice_id, channel, note, |voice| voice.pressure = Some(pressure));
            }
            Event::PolyVolume { voice_id, channel, note, gain } => {
                let gain = finite(gain, 1.0, 0.0, 4.0);
                self.update_note(voice_id, channel, note, |voice| voice.volume = gain);
            }
            Event::PolyPan { voice_id, channel, note, pan } => {
                let pan = finite(pan, 0.0, -1.0, 1.0);
                self.update_note(voice_id, channel, note, |voice| voice.pan = pan);
            }
            Event::PolyTimbre { voice_id, channel, note, timbre } => {
                let timbre = finite(timbre, 0.5, 0.0, 1.0);
                self.update_note(voice_id, channel, note, |voice| voice.timbre = Some(timbre));
            }
            Event::PolyExpression { voice_id, channel, note, expression } => {
                let expression = finite(expression, 1.0, 0.0, 1.0);
                self.update_note(voice_id, channel, note, |voice| voice.expression = expression);
            }
            _ => (),
        }
        None
    }

    fn control_change(&mut self, channel: u8, cc: u8, value: f32, config: &Config) {
        let raw = (value * 127.0).round() as u8;
        if cc == 120 || cc == 123 {
            for index in 0..MAX_VOICES {
                if self.applies(channel, self.voices[index].channel, config) {
                    self.voices[index].held = false;
                    if cc == 120 { self.voices[index].active = false; self.voices[index].envelope = 0.0; }
                }
            }
            return;
        }
        let ch = &mut self.channels[channel as usize];
        match cc {
            7 => ch.volume = value,
            10 => ch.pan = (value * 2.0 - 1.0).clamp(-1.0, 1.0),
            11 => ch.expression = value,
            64 => ch.sustain = raw >= 64,
            74 => ch.timbre = value,
            99 | 98 => { ch.rpn_msb = 127; ch.rpn_lsb = 127; },
            101 => { ch.rpn_msb = raw; ch.data_msb = 0; ch.data_lsb = 0; },
            100 => { ch.rpn_lsb = raw; ch.data_msb = 0; ch.data_lsb = 0; },
            6 => ch.data_msb = raw,
            38 => ch.data_lsb = raw,
            121 => *ch = Channel { bend_range: ch.bend_range, ..Channel::default() },
            _ => (),
        }
        if cc == 6 || cc == 38 {
            let ch = self.channels[channel as usize];
            match (ch.rpn_msb, ch.rpn_lsb) {
                (0, 0) => self.channels[channel as usize].bend_range =
                    Some(f64::from(ch.data_msb) + f64::from(ch.data_lsb.min(99)) / 100.0),
                (0, 6) if channel == 0 => {
                    self.lower_members = ch.data_msb.min(15);
                    if self.lower_members == 15 { self.upper_members = 0; }
                    else if self.lower_members + self.upper_members > 14 {
                        self.upper_members = 14 - self.lower_members;
                    }
                }
                (0, 6) if channel == 15 => {
                    self.upper_members = ch.data_msb.min(15);
                    if self.upper_members == 15 { self.lower_members = 0; }
                    else if self.lower_members + self.upper_members > 14 {
                        self.lower_members = 14 - self.upper_members;
                    }
                }
                _ => (),
            }
        }
    }

    fn voice_rate(&self, voice: &Voice, config: &Config) -> f64 {
        let ch = self.channels[voice.channel as usize];
        let master = self.master(voice.channel, config);
        let normal_range = finite64(config.bend_range, 2.0, 0.0, 128.0);
        let member_range = finite64(config.mpe_bend_range, 48.0, 0.0, 128.0);
        let mut tuning = f64::from(voice.tuning)
            + f64::from(ch.bend) * ch.bend_range.unwrap_or(if master.is_some() { member_range } else { normal_range });
        if let Some(master) = master {
            let master = self.channels[master as usize];
            tuning += f64::from(master.bend) * master.bend_range.unwrap_or(normal_range);
        }
        let (min, max) = bounds(config);
        (key_rate(voice.note) * 2.0_f64.powf(tuning / 12.0)).clamp(min, max)
    }

    /// Advance this slot's envelope by exactly one output sample.
    pub fn next_voice_frame(&mut self, slot: usize, config: &Config) -> Option<VoiceFrame> {
        if slot >= MAX_VOICES || !self.voices[slot].active { return None; }
        let voice = self.voices[slot];
        let channel = self.channels[voice.channel as usize];
        let master = self.master(voice.channel, config).map(|index| self.channels[index as usize]);
        let sustain = channel.sustain || master.is_some_and(|master| master.sustain);
        let envelope = if voice.held || sustain {
            (voice.envelope + self.attack_step).min(1.0)
        } else { (voice.envelope - self.release_step).max(0.0) };
        self.voices[slot].envelope = envelope;
        if envelope == 0.0 && !voice.held && !sustain {
            self.voices[slot].active = false;
            return None;
        }
        let mut gain = envelope * voice.velocity * voice.volume * voice.expression
            * channel.volume * channel.expression;
        let mut pressure = voice.pressure.unwrap_or(channel.pressure);
        let mut timbre = voice.timbre.unwrap_or(channel.timbre);
        let mut pan = (voice.pan + channel.pan).clamp(-1.0, 1.0);
        if let Some(master) = master {
            gain *= master.volume * master.expression;
            pressure = pressure.max(master.pressure);
            timbre = (timbre + master.timbre - 0.5).clamp(0.0, 1.0);
            pan = (pan + master.pan).clamp(-1.0, 1.0);
        }
        Some(VoiceFrame { rate: self.voice_rate(&voice, config), gain, pressure, timbre, pan })
    }

    pub fn active_notes(&self) -> usize { self.voices.iter().filter(|voice| voice.active).count() }

    pub fn latest_voice(&self) -> Option<usize> {
        self.voices.iter().enumerate().filter(|(_, voice)| voice.active)
            .max_by_key(|(_, voice)| voice.age).map(|(slot, _)| slot)
    }

    pub fn latest_rate(&self, config: &Config) -> Option<f64> {
        self.latest_voice().map(|slot| self.voice_rate(&self.voices[slot], config))
    }

    pub fn keyboard_range(&self, config: &Config) -> (u8, u8) {
        let (min, max) = bounds(config);
        let first = (0..=127).find(|&note| key_rate(note) >= min).unwrap_or(127);
        let last = (0..=127).rev().find(|&note| key_rate(note) <= max).unwrap_or(0);
        (first, last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectable_polyphony_limits_chords_and_releases_cleanly() {
        for limit in [1, 2, 4, 8, 16] {
            let mut c = Controller::new(48000.);
            let config = Config::default();
            c.set_voice_limit(limit);
            for note in 48..72 { c.handle(on(0, note), &config); }
            assert_eq!(c.active_notes(), limit);
            for note in 48..72 { c.handle(Event::NoteOff { voice_id: None, channel: 0, note }, &config); }
            for _ in 0..1600 { for slot in 0..MAX_VOICES { c.next_voice_frame(slot, &config); } }
            assert_eq!(c.active_notes(), 0);
        }
        let mut c = Controller::new(48000.);
        let config = Config::default();
        for note in 48..64 { c.handle(on(0, note), &config); }
        c.set_voice_limit(2);
        assert_eq!(c.active_notes(), 2);
        assert_eq!(c.latest_rate(&config), Some(key_rate(63)));
        c.set_voice_limit(16);
        for note in 64..78 { c.handle(on(0, note), &config); }
        assert_eq!(c.active_notes(), 16);
    }

    fn on(channel: u8, note: u8) -> Event {
        Event::NoteOn { voice_id: None, channel, note, velocity: 1.0 }
    }
    fn cc(channel: u8, number: u8, raw: u8) -> Event {
        Event::ControlChange { channel, cc: number, value: f32::from(raw) / 127.0 }
    }
    fn config() -> Config { Config { mpe: false, ..Config::default() } }
    fn near(actual: f64, expected: f64) { assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}"); }

    #[test]
    fn keys_have_finite_engine_limits_and_bends_clamp_without_retriggering() {
        let mut controller = Controller::new(48000.0);
        let cfg = config();
        assert_eq!(controller.keyboard_range(&cfg), (0, 107));
        assert_eq!(controller.keyboard_range(&Config { max_rate: 2000.0, ..cfg }), (0, 95));
        assert_eq!(controller.handle(on(0, 108), &cfg), None);
        assert_eq!(controller.active_notes(), 0);
        let slot = controller.handle(on(0, 69), &cfg).unwrap();
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, 440.0);
        controller.handle(Event::PolyTuning { voice_id: None, channel: 0, note: 69, tuning: 0.5 }, &cfg);
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, 440.0 * 2.0_f64.powf(0.5 / 12.0));
        controller.handle(Event::PitchBend { channel: 0, value: 1.0 }, &cfg);
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, 440.0 * 2.0_f64.powf(2.5 / 12.0));
        controller.handle(Event::PolyTuning { voice_id: None, channel: 0, note: 69, tuning: 128.0 }, &cfg);
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, 4000.0);
    }

    #[test]
    fn mpe_member_expression_is_independent_and_master_bend_adds() {
        let mut controller = Controller::new(48000.0);
        let cfg = Config::default();
        let first = controller.handle(on(1, 60), &cfg).unwrap();
        let second = controller.handle(on(2, 60), &cfg).unwrap();
        controller.handle(Event::PitchBend { channel: 1, value: 0.75 }, &cfg);
        controller.handle(Event::PitchBend { channel: 0, value: 1.0 }, &cfg);
        controller.handle(Event::ChannelPressure { channel: 1, pressure: 0.7 }, &cfg);
        controller.handle(cc(1, 74, 127), &cfg);
        let a = controller.next_voice_frame(first, &cfg).unwrap();
        let b = controller.next_voice_frame(second, &cfg).unwrap();
        near(a.rate, key_rate(60) * 2.0_f64.powf(26.0 / 12.0));
        near(b.rate, key_rate(60) * 2.0_f64.powf(2.0 / 12.0));
        assert_eq!(a.pressure, 0.7);
        assert_eq!(a.timbre, 1.0);
        assert_eq!(b.pressure, 0.0);
        assert_eq!(b.timbre, 0.5);
    }

    #[test]
    fn sustain_envelopes_panic_and_velocity_zero_are_complete() {
        let mut controller = Controller::new(48000.0);
        let cfg = config();
        let slot = controller.handle(on(0, 60), &cfg).unwrap();
        for _ in 0..250 { controller.next_voice_frame(slot, &cfg); }
        controller.handle(cc(0, 64, 127), &cfg);
        controller.handle(Event::NoteOff { voice_id: None, channel: 0, note: 60 }, &cfg);
        for _ in 0..2000 { assert!(controller.next_voice_frame(slot, &cfg).is_some()); }
        controller.handle(cc(0, 64, 0), &cfg);
        for _ in 0..1500 { controller.next_voice_frame(slot, &cfg); }
        assert_eq!(controller.active_notes(), 0);
        let slot = controller.handle(on(0, 60), &cfg).unwrap();
        controller.next_voice_frame(slot, &cfg);
        controller.handle(Event::NoteOn { voice_id: None, channel: 0, note: 60, velocity: 0.0 }, &cfg);
        for _ in 0..1500 { controller.next_voice_frame(slot, &cfg); }
        assert_eq!(controller.active_notes(), 0);
        controller.handle(on(0, 60), &cfg);
        controller.handle(cc(0, 120, 0), &cfg);
        assert_eq!(controller.active_notes(), 0);
    }

    #[test]
    fn rpn_bend_range_and_upper_mpe_zone_work() {
        let mut controller = Controller::new(48000.0);
        let cfg = Config::default();
        controller.handle(cc(15, 101, 0), &cfg);
        controller.handle(cc(15, 100, 6), &cfg);
        controller.handle(cc(15, 6, 7), &cfg);
        let slot = controller.handle(on(14, 60), &cfg).unwrap();
        for (number, raw) in [(101, 0), (100, 0), (6, 12), (38, 50)] {
            controller.handle(cc(14, number, raw), &cfg);
        }
        controller.handle(Event::PitchBend { channel: 14, value: 1.0 }, &cfg);
        controller.handle(Event::PitchBend { channel: 15, value: 1.0 }, &cfg);
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, key_rate(60) * 2.0_f64.powf(14.5 / 12.0));
        // Host transport resets clear notes/controllers but retain the MPE
        // configuration a physical controller sent when it was connected.
        controller.reset();
        assert_eq!(controller.active_notes(), 0);
        let slot = controller.handle(on(14, 60), &cfg).unwrap();
        controller.handle(Event::PitchBend { channel: 14, value: 1.0 }, &cfg);
        controller.handle(Event::PitchBend { channel: 15, value: 1.0 }, &cfg);
        near(controller.next_voice_frame(slot, &cfg).unwrap().rate, key_rate(60) * 2.0_f64.powf(14.5 / 12.0));
    }

    #[test]
    fn fixed_voice_capacity_ids_and_nonfinite_events_are_safe() {
        let mut controller = Controller::new(48000.0);
        let cfg = config();
        for note in 40..72 { controller.handle(on(0, note), &cfg); }
        assert_eq!(controller.active_notes(), MAX_VOICES);
        let event = Event::NoteOn { voice_id: Some(123), channel: 3, note: 60, velocity: 0.5 };
        let slot = controller.handle(event, &cfg).unwrap();
        controller.handle(Event::PolyTuning { voice_id: Some(123), channel: 3, note: 60, tuning: 0.25 }, &cfg);
        controller.handle(Event::PitchBend { channel: 3, value: f32::NAN }, &cfg);
        controller.handle(Event::ChannelPressure { channel: 3, pressure: f32::INFINITY }, &cfg);
        let value = controller.next_voice_frame(slot, &cfg).unwrap();
        near(value.rate, key_rate(60) * 2.0_f64.powf(0.25 / 12.0));
        assert!(value.gain.is_finite());
        controller.handle(Event::Choke { voice_id: Some(123), channel: 0, note: 0 }, &cfg);
        assert_eq!(controller.active_notes(), MAX_VOICES - 1);
        controller.reset();
        assert_eq!(controller.active_notes(), 0);
    }
}
