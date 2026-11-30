//! Shared, allocation-free audio rendering for the iOS app and AUv3 extension.
//! Uses the original IFS crate and the exact SU(3) source used by the VST3.
mod su3;
use ifs_dsp::{ColorEncoding, Params, Processor, Source};
use ifs_dsp::firmware::{FirmwareConfig, Node};
use ifs_dsp::midi::{Config as MidiConfig, Controller, Event as MidiEvent, MAX_VOICES};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
const N: usize = 46;
const DEFAULT: [f32; N] = [
    0., 2., 0.65, 1., 0.5, 0., 0., 0., 2., 0.65, 0.62, 0.22, 0.28, 0.5, 0., 1., 0., 0., 0., 0., 0., 1., 2., 48.,
    0.,0.,1., 0.,1.,0., 0.,0.,1., 0.,1.,0., 0.,1.,0., 0.,1.,2.,3.,4.,5.,6.,
];
pub const MIN: [f32; N] = [
    0., 2., 0., 0., 0., 0., 0., 0., 2., 0., 0., -1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.,
    0.,0.,0., 0.,0.,0., 0.,0.,0., 0.,0.,0., 0.,0.,0., 0.,0.,0.,0.,0.,0.,0.,
];
pub const MAX: [f32; N] = [
    1., 4000., 1., 1., 1., 0.30, 3., 1., 2000., 1., 1., 1., 1., 1., 0.30, 1., 1., 1., 7., 11., 1., 1., 96., 96.,
    8.,9.,9., 8.,9.,9., 8.,9.,9., 8.,9.,9., 9.,9.,8., 6.,6.,6.,6.,6.,6.,6.,
];
// Preserve old AU automation addresses as aliases of the shared controls.
fn canonical(id: usize) -> usize {
    match id {
        8 => 1,
        9 => 2,
        13 => 4,
        14 => 5,
        _ => id,
    }
}
fn limited(shared: &Shared, id: usize, value: f32) -> f32 {
    let high = if id == 1 && f32::from_bits(shared.params[0].load(Ordering::Relaxed)) >= 0.5 {
        2000.0
    } else {
        MAX[id]
    };
    let value = value.clamp(MIN[id], high);
    if id == 18 || id == 19 || id >= 24 { value.round() }
    else if id == 16 || id == 17 || id == 20 || id == 21 { if value >= 0.5 { 1. } else { 0. } } else { value }
}
#[derive(Clone, Copy, Default)]
struct Ramp {
    remaining: u32,
    step: f32,
}
struct Shared {
    params: [AtomicU32; N],
    reset: AtomicBool,
    sequence: AtomicU64,
    view: [AtomicU64; 28],
    midi_queue: [AtomicU32; 128],
    midi_write: AtomicUsize,
    midi_read: AtomicUsize,
    midi_panic: AtomicBool,
}
pub struct Kernel {
    shared: Shared,
    render: UnsafeCell<Renderer>,
}
#[derive(Clone)]
struct Voices {
    off: Processor,
    on: Processor,
    su3: su3::Processor,
}
impl Voices {
    fn set_firmware(&mut self, config:FirmwareConfig) {
        self.off.set_firmware(config);self.on.set_firmware(config);self.su3.set_firmware(config);
    }
    fn set_lab_mode(&mut self, mode: u8) {
        self.off.set_lab_mode(mode);
        self.on.set_lab_mode(mode);
        self.su3.set_lab_mode(mode);
    }
    fn set_dyn_mode(&mut self, mode: u8) {
        self.off.set_dyn_mode(mode);
        self.on.set_dyn_mode(mode);
        self.su3.set_dyn_mode(mode);
    }
    fn set_subhex(&mut self, enabled: bool) {
        self.off.set_subhex(enabled);
        self.on.set_subhex(enabled);
        self.su3.set_subhex(enabled);
    }
    fn set_encoding(&mut self, encoding: ColorEncoding) {
        self.off.set_color_encoding(encoding);
        self.on.set_color_encoding(encoding);
        self.su3.set_color_encoding(encoding);
    }
    fn frame(
        &mut self,
        l: f32,
        r: f32,
        off: &Params,
        on: &Params,
        su3: su3::Params,
    ) -> [[f32; 2]; 3] {
        [
            self.off.process_sample(l, r, off),
            self.on.process_sample(l, r, on),
            self.su3.frame(l, r, su3),
        ]
    }
}
struct NoteVoice {
    voices: Voices,
    previous: Option<Voices>,
    encoding: ColorEncoding,
    color_mix: f32,
}

struct Renderer {
    voices: Voices,
    previous: Option<Voices>,
    encoding: ColorEncoding,
    color_mix: f32,
    sr: f32,
    current: [f32; N],
    ramps: [Ramp; N],
    cnot: f32,
    blend: f32,
    bypass: f32,
    midi: Controller,
    note_voices: Box<[NoteVoice; MAX_VOICES]>,
    last_note_slot: usize,
    midi_mix: f32,
    voice_normalization: f32,
    was_midi: bool,
}
impl Kernel {
    fn new(sr: f32) -> Self {
        let shared = Shared {
            params: std::array::from_fn(|i| AtomicU32::new(DEFAULT[i].to_bits())),
            reset: AtomicBool::new(false),
            sequence: AtomicU64::new(0),
            view: std::array::from_fn(|_| AtomicU64::new(0)),
            midi_queue: std::array::from_fn(|_| AtomicU32::new(0)),
            midi_write: AtomicUsize::new(0), midi_read: AtomicUsize::new(0),
            midi_panic: AtomicBool::new(false),
        };
        let renderer = Renderer::new(sr, &shared);
        Self {
            shared,
            render: UnsafeCell::new(renderer),
        }
    }
}
impl Renderer {
    fn new(sr: f32, shared: &Shared) -> Self {
        let sr = if sr.is_finite() && sr >= 8000. {
            sr
        } else {
            48000.
        };
        let mut k = Self {
            voices: Voices {
                off: Processor::new(sr as f64),
                on: Processor::new(sr as f64),
                su3: su3::Processor::new(
                    sr as f64,
                    su3::Params { level: 0.08, ..Default::default() },
                ),
            },
            previous: None,
            encoding: ColorEncoding::Rgb,
            color_mix: 1.,
            sr,
            current: DEFAULT,
            ramps: [Ramp::default(); N],
            cnot: 1.,
            blend: 0.,
            bypass: 0.,
            midi: Controller::new(sr as f64),
            note_voices: Box::new(std::array::from_fn(|_| NoteVoice {
                voices: Voices { off: Processor::new(sr as f64), on: Processor::new(sr as f64),
                    su3: su3::Processor::new(sr as f64, Default::default()) },
                previous: None, encoding: ColorEncoding::Rgb, color_mix: 1.,
            })),
            last_note_slot: 0,
            midi_mix: 0.,
            voice_normalization: 1.,
            was_midi: false,
        };
        k.restart(shared);
        k.publish(shared, 0.);
        k
    }
    fn firmware(&self) -> FirmwareConfig {
        FirmwareConfig {
            nodes:std::array::from_fn(|i| Node {op:self.current[24+i*3].round() as u8,
                a:self.current[25+i*3].round() as u8,b:self.current[26+i*3].round() as u8}),
            outputs:[self.current[36].round() as u8,self.current[37].round() as u8],
            feedback:self.current[38].round() as u8,
            knobs:std::array::from_fn(|i|self.current[39+i].round() as u8),
        }.validated()
    }
    fn mapped_values(&self) -> Option<[f64;7]> {
        let firmware=self.firmware();
        if firmware.knobs==FirmwareConfig::default().knobs {return None;}
        let p=&self.current;
        let max_rate=if p[0]>=0.5 {2000.0_f64}else{4000.0_f64.min(self.sr as f64/8.)};
        Some(firmware.map_normalized([
            ((p[1] as f64/2.).ln()/(max_rate/2.).ln()).clamp(0.,1.),p[2] as f64,
            if p[0]>=0.5 {p[10] as f64}else{p[3] as f64},
            (p[11] as f64+1.)*0.5,p[12] as f64,p[4] as f64,p[5] as f64/0.30,
        ]))
    }
    fn cnot_target(&self) -> f32 {
        self.mapped_values().map_or(self.current[3],|m|m[2] as f32)
    }
    fn ifs_params(&self, cnot: bool) -> Params {
        let p = &self.current;
        let mut result=Params {rate:p[1] as f64,feedback:p[2] as f64,cnot,wet:p[4] as f64,gain:p[5] as f64,source:self.source()};
        if let Some(m)=self.mapped_values() {
            result.rate=2.*(4000.0_f64.min(self.sr as f64/8.)/2.).powf(m[0]);
            result.feedback=m[1];result.wet=m[5];result.gain=m[6]*0.30;
        }
        result
    }
    fn source(&self) -> Source {
        match self.current[6].round() as u32 {
            1 => Source::Left,
            2 => Source::Right,
            3 => Source::Side,
            _ => Source::Mid,
        }
    }
    fn su3_params(&self) -> su3::Params {
        let p = &self.current;
        let mut result=su3::Params {rate:p[1] as f64,feedback:p[2] as f64,mix:p[10] as f64,
            twist:p[11] as f64,drive:p[12] as f64,wet:p[4] as f64,level:p[5] as f64,source:self.source()};
        if let Some(m)=self.mapped_values() {
            result.rate=2.*1000.0_f64.powf(m[0]);result.feedback=m[1];result.mix=m[2];
            result.twist=m[3]*2.-1.;result.drive=m[4];result.wet=m[5];result.level=m[6]*0.30;
        }
        result
    }
    fn restart(&mut self, shared: &Shared) {
        self.current =
            std::array::from_fn(|i| f32::from_bits(shared.params[i].load(Ordering::Relaxed)));
        self.ramps = [Ramp::default(); N];
        self.voices.off = Processor::new_with_params(self.sr as f64, &self.ifs_params(false));
        self.voices.on = Processor::new_with_params(self.sr as f64, &self.ifs_params(true));
        self.voices.su3.reset(self.su3_params());
        self.encoding = self.selected_encoding();
        self.voices.set_encoding(self.encoding);
        self.voices.set_firmware(self.firmware());
        self.voices.set_subhex(self.current[17] >= 0.5);
        self.voices.set_dyn_mode(self.current[18].round() as u8);
        self.voices.set_lab_mode(self.current[19].round() as u8);
        self.previous = None;
        self.color_mix = 1.;
        self.cnot = self.cnot_target();
        self.blend = self.current[0];
        self.bypass = self.current[7];
        self.midi.reset();
        self.midi_mix = self.current[20];
        self.was_midi = self.current[20] >= 0.5;
        self.voice_normalization = 1.;
    }
    fn midi_config(&self) -> MidiConfig {
        MidiConfig { min_rate: 2.,
            max_rate: if self.current[0] >= 0.5 { 2000. } else { 4000.0_f64.min(self.sr as f64 / 8.) },
            mpe: self.current[21] >= 0.5, bend_range: self.current[22] as f64,
            mpe_bend_range: self.current[23] as f64 }
    }
    fn note_event(&mut self, shared: &Shared, event: MidiEvent) {
        // Events precede the frame's parameter refresh, including same-sample automation.
        for i in 0..N { if self.ramps[i].remaining == 0 {
            self.current[i] = f32::from_bits(shared.params[i].load(Ordering::Relaxed));
        }}
        if shared.reset.swap(false, Ordering::Relaxed) { self.restart(shared); }
        let trigger = self.current[20] >= 0.5;
        if trigger != self.was_midi { self.midi.reset(); self.was_midi = trigger; }
        if let Some(slot) = self.midi.handle(event, &self.midi_config()) {
            self.last_note_slot = slot;
            let off = self.ifs_params(false);
            let on = self.ifs_params(true);
            let su3 = self.su3_params();
            let encoding = self.selected_encoding();
            let voice = &mut self.note_voices[slot];
            voice.voices.off = Processor::new_with_params(self.sr as f64, &off);
            voice.voices.on = Processor::new_with_params(self.sr as f64, &on);
            voice.voices.su3.reset(su3);
            voice.voices.set_encoding(encoding);
            voice.previous = None;
            voice.encoding = encoding;
            voice.color_mix = 1.;
        }
    }
    fn publish(&mut self, shared: &Shared, peak: f32) {
        let voices = if self.current[20] >= 0.5 && self.midi.active_notes() > 0 {
            &mut self.note_voices[self.last_note_slot].voices
        } else { &mut self.voices };
        let snap = if self.current[0] >= 0.5 {
            voices.su3.snapshot()
        } else {
            let a = voices.off.snapshot();
            let b = voices.on.snapshot();
            let mut s = if self.cnot < 0.5 { a } else { b };
            s.colors = std::array::from_fn(|i| {
                a.colors[i] * (1. - self.cnot as f64) + b.colors[i] * self.cnot as f64
            });
            s
        };
        shared.sequence.fetch_add(1, Ordering::SeqCst);
        for (i, v) in snap
            .colors
            .into_iter()
            .chain(snap.amplitudes)
            .chain([
                snap.concurrence,
                peak as f64,
                snap.frames as f64,
                snap.input_code as f64,
                self.current[0] as f64,
                if self.encoding == ColorEncoding::Icosik { 1.0 } else { 0.0 },
                if self.current[17] >= 0.5 { 1.0 } else { 0.0 },
                self.current[18].round() as f64,
                self.current[19].round() as f64,
                self.midi.active_notes() as f64,
                self.midi.latest_rate(&self.midi_config()).unwrap_or(self.current[1] as f64),
                self.midi.keyboard_range(&self.midi_config()).0 as f64,
                self.midi.keyboard_range(&self.midi_config()).1 as f64,
                if self.firmware().is_bent() {1.} else {0.},
            ])
            .enumerate()
        {
            shared.view[i].store(v.to_bits(), Ordering::SeqCst);
        }
        shared.sequence.fetch_add(1, Ordering::SeqCst);
    }
    fn frame(&mut self, shared: &Shared, l: f32, r: f32) -> [f32; 2] {
        let free = self.frame_free(shared, l, r);
        let trigger = self.current[20] >= 0.5;
        if trigger != self.was_midi {
            self.midi.reset();
            self.was_midi = trigger;
        }
        let target = if trigger { 1. } else { 0. };
        self.midi_mix += (target - self.midi_mix).clamp(-1. / (self.sr * 0.02), 1. / (self.sr * 0.02));
        if self.midi_mix == 0. { return free; }
        let config = self.midi_config();
        let encoding = self.selected_encoding();
        let firmware = self.firmware();
        let mut total = [0.0_f32; 2];
        let count = self.midi.active_notes().max(1) as f32;
        let normalization = 1. / count.sqrt();
        self.voice_normalization += (normalization - self.voice_normalization)
            .clamp(-1. / (self.sr * 0.02), 1. / (self.sr * 0.02));
        for slot in 0..MAX_VOICES {
            let Some(note) = self.midi.next_voice_frame(slot, &config) else { continue };
            let mut off = self.ifs_params(false);
            let mut on = self.ifs_params(true);
            let mut su3 = self.su3_params();
            off.rate = note.rate; on.rate = note.rate; su3.rate = note.rate;
            off.wet = 1.; on.wet = 1.; su3.wet = 1.;
            off.feedback = (off.feedback + note.pressure as f64 * 0.35).clamp(0., 1.);
            on.feedback = off.feedback; su3.feedback = off.feedback;
            su3.mix = (su3.mix + note.timbre as f64 - 0.5).clamp(0., 1.);
            let cnot = (self.cnot + note.timbre - 0.5).clamp(0., 1.);
            let voice = &mut self.note_voices[slot];
            if voice.encoding != encoding {
                if let Some(previous) = voice.previous.as_mut() {
                    std::mem::swap(&mut voice.voices, previous);
                    voice.color_mix = 1. - voice.color_mix;
                } else {
                    voice.previous = Some(voice.voices.clone());
                    voice.voices.set_encoding(encoding);
                    voice.color_mix = 0.;
                }
                voice.encoding = encoding;
            }
            for voices in std::iter::once(&mut voice.voices).chain(voice.previous.iter_mut()) {
                voices.set_firmware(firmware);
                voices.set_subhex(self.current[17] >= 0.5);
                voices.set_dyn_mode(self.current[18].round() as u8);
                voices.set_lab_mode(self.current[19].round() as u8);
            }
            let mix = |[a,b,s]: [[f32;2];3]| -> [f32;2] {
                std::array::from_fn(|i| (a[i]*(1.-cnot)+b[i]*cnot)*(1.-self.blend)+s[i]*self.blend)
            };
            let current = mix(voice.voices.frame(l,r,&off,&on,su3));
            let output = if let Some(previous) = voice.previous.as_mut() {
                let old = mix(previous.frame(l,r,&off,&on,su3));
                voice.color_mix = (voice.color_mix + 1. / (self.sr * 0.02)).min(1.);
                let output = std::array::from_fn(|i| old[i]*(1.-voice.color_mix)+current[i]*voice.color_mix);
                if voice.color_mix == 1. { voice.previous = None; }
                output
            } else { current };
            let pan = note.pan.clamp(-1.,1.);
            total[0] += output[0] * note.gain * if pan > 0. { 1.-pan } else { 1. };
            total[1] += output[1] * note.gain * if pan < 0. { 1.+pan } else { 1. };
        }
        let mapped=self.ifs_params(false);
        let wet=mapped.wet as f32;
        let gain=mapped.gain as f32;
        let dry = [l,r].map(|v| if v.is_finite() {v} else {0.});
        let midi: [f32;2] = std::array::from_fn(|i| {
            let mixed = total[i]*self.voice_normalization*wet + dry[i]*gain*(1.-wet);
            mixed.clamp(-0.98,0.98)*(1.-self.bypass)+dry[i]*self.bypass
        });
        std::array::from_fn(|i| free[i]*(1.-self.midi_mix)+midi[i]*self.midi_mix)
    }
    fn frame_free(&mut self, shared: &Shared, l: f32, r: f32) -> [f32; 2] {
        for i in 0..N {
            if self.ramps[i].remaining > 0 {
                self.current[i] += self.ramps[i].step;
                self.ramps[i].remaining -= 1;
            } else {
                self.current[i] = f32::from_bits(shared.params[i].load(Ordering::Relaxed));
            }
        }
        if self.current[0] >= 0.5 && self.current[1] > 2000.0 {
            self.current[1] = 2000.0;
            self.ramps[1] = Ramp::default();
        }
        let l = if l.is_finite() { l } else { 0. };
        let r = if r.is_finite() { r } else { 0. };
        self.select_encoding();
        let firmware=self.firmware();
        self.voices.set_firmware(firmware);
        if let Some(previous)=self.previous.as_mut(){previous.set_firmware(firmware);}
        let subhex = self.current[17] >= 0.5;
        self.voices.set_subhex(subhex);
        if let Some(previous) = self.previous.as_mut() { previous.set_subhex(subhex); }
        let dyn_mode = self.current[18].round() as u8;
        self.voices.set_dyn_mode(dyn_mode);
        if let Some(previous) = self.previous.as_mut() { previous.set_dyn_mode(dyn_mode); }
        let lab_mode = self.current[19].round() as u8;
        self.voices.set_lab_mode(lab_mode);
        if let Some(previous) = self.previous.as_mut() { previous.set_lab_mode(lab_mode); }
        let off_params = self.ifs_params(false);
        let on_params = self.ifs_params(true);
        let su3_params = self.su3_params();
        let output = self.voices.frame(l, r, &off_params, &on_params, su3_params);
        let old = self.previous.as_mut()
            .map(|voices| voices.frame(l, r, &off_params, &on_params, su3_params));
        self.cnot +=
            (self.cnot_target() - self.cnot).clamp(-1. / (self.sr * 0.01), 1. / (self.sr * 0.01));
        let target = if self.current[0] >= 0.5 { 1. } else { 0. };
        self.blend += (target - self.blend).clamp(-1. / (self.sr * 0.02), 1. / (self.sr * 0.02));
        let bypass = if self.current[7] >= 0.5 { 1. } else { 0. };
        self.bypass += (bypass - self.bypass).clamp(-1. / (self.sr * 0.02), 1. / (self.sr * 0.02));
        let output = self.mix_output(output, [l, r]);
        if let Some(old) = old {
            self.color_mix = (self.color_mix + 1. / (self.sr * 0.02)).min(1.);
            let old = self.mix_output(old, [l, r]);
            let mixed = std::array::from_fn(|i|
                old[i] * (1. - self.color_mix) + output[i] * self.color_mix);
            if self.color_mix == 1. { self.previous = None; }
            mixed
        } else {
            output
        }
    }
    fn selected_encoding(&self) -> ColorEncoding {
        if self.current[16] >= 0.5 { ColorEncoding::Icosik } else { ColorEncoding::Rgb }
    }
    fn select_encoding(&mut self) {
        let encoding = self.selected_encoding();
        if encoding == self.encoding { return; }
        if let Some(previous) = self.previous.as_mut() {
            // Reverse an unfinished fade without dropping either recurrence.
            std::mem::swap(&mut self.voices, previous);
            self.color_mix = 1. - self.color_mix;
        } else {
            self.previous = Some(self.voices.clone());
            self.voices.set_encoding(encoding);
            self.color_mix = 0.;
        }
        self.encoding = encoding;
    }
    fn mix_output(&self, output: [[f32; 2]; 3], dry: [f32; 2]) -> [f32; 2] {
        let [a, b, su3] = output;
        let original: [f32; 2] =
            std::array::from_fn(|i| a[i] * (1. - self.cnot) + b[i] * self.cnot);
        std::array::from_fn(|i| {
            let v = original[i] * (1. - self.blend) + su3[i] * self.blend;
            v * (1. - self.bypass) + dry[i] * self.bypass
        })
    }
}
#[no_mangle]
pub extern "C" fn cd_create(sr: f32) -> *mut Kernel {
    Box::into_raw(Box::new(Kernel::new(sr)))
}
#[no_mangle]
pub unsafe extern "C" fn cd_destroy(k: *mut Kernel) {
    if !k.is_null() {
        drop(Box::from_raw(k));
    }
}
#[no_mangle]
pub unsafe extern "C" fn cd_set(k: *const Kernel, id: u32, v: f32) {
    if let Some(k) = k.as_ref() {
        let i = canonical(id as usize);
        if i < N && v.is_finite() {
            let value = limited(&k.shared, i, v);
            k.shared.params[i].store(value.to_bits(), Ordering::Relaxed);
            if i == 0 && value >= 0.5 {
                let rate = &k.shared.params[1];
                let mut old = rate.load(Ordering::Relaxed);
                while f32::from_bits(old) > 2000.0 {
                    match rate.compare_exchange_weak(
                        old,
                        2000.0_f32.to_bits(),
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => break,
                        Err(actual) => old = actual,
                    }
                }
            }
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn cd_get(k: *const Kernel, id: u32) -> f32 {
    k.as_ref().filter(|_| (id as usize) < N).map_or(0., |k| {
        f32::from_bits(k.shared.params[canonical(id as usize)].load(Ordering::Relaxed))
    })
}
/// Single-producer UI keyboard queue; the render thread owns all voice state.
#[no_mangle]
pub unsafe extern "C" fn cd_enqueue_midi(k: *const Kernel, status: u8, data1: u8, data2: u8) -> bool {
    let Some(k) = k.as_ref() else {return false};
    let write = k.shared.midi_write.load(Ordering::Relaxed);
    let read = k.shared.midi_read.load(Ordering::Acquire);
    if write.wrapping_sub(read) >= 128 {
        k.shared.midi_panic.store(true, Ordering::Release);
        return false;
    }
    let value = status as u32 | ((data1 as u32) << 8) | ((data2 as u32) << 16);
    k.shared.midi_queue[write % 128].store(value, Ordering::Relaxed);
    k.shared.midi_write.store(write.wrapping_add(1), Ordering::Release);
    true
}
fn midi_event(status:u8,data1:u8,data2:u8) -> Option<MidiEvent> {
    let channel=status&15;
    let note=data1&127;
    let value=(data2&127) as f32/127.;
    Some(match status&0xf0 {
        0x80 => MidiEvent::NoteOff {voice_id:None,channel,note},
        0x90 if data2==0 => MidiEvent::NoteOff {voice_id:None,channel,note},
        0x90 => MidiEvent::NoteOn {voice_id:None,channel,note,velocity:value},
        0xa0 => MidiEvent::PolyPressure {voice_id:None,channel,note,pressure:value},
        0xb0 => MidiEvent::ControlChange {channel,cc:note,value},
        0xd0 => MidiEvent::ChannelPressure {channel,pressure:note as f32/127.},
        0xe0 => MidiEvent::PitchBend {channel,value:{let bend=(((data2 as u16&127)<<7)|(data1 as u16&127)) as f32;if bend<=8192. {bend/16384.} else {0.5+(bend-8192.)/16382.}}},
        _ => return None,
    })
}
#[no_mangle]
pub unsafe extern "C" fn cd_midi(k:*mut Kernel,status:u8,data1:u8,data2:u8) {
    if let (Some(k),Some(event))=(k.as_ref(),midi_event(status,data1,data2)) {
        (&mut *k.render.get()).note_event(&k.shared,event);
    }
}
/// Full-resolution event input for MIDI 2.0 and host per-note expressions.
#[no_mangle]
pub unsafe extern "C" fn cd_note_event(k: *mut Kernel, kind: u32, channel: u8, note: u8, value: f32) {
    let Some(k) = k.as_ref() else {return};
    if channel > 15 || note > 127 || !value.is_finite() {return}
    let event = match kind {
        0 => MidiEvent::NoteOn{voice_id:None,channel,note,velocity:value},
        1 => MidiEvent::NoteOff{voice_id:None,channel,note},
        2 => MidiEvent::PitchBend{channel,value},
        3 => MidiEvent::ChannelPressure{channel,pressure:value},
        4 => MidiEvent::ControlChange{channel,cc:note,value},
        5 => MidiEvent::PolyTuning{voice_id:None,channel,note,tuning:value},
        6 => MidiEvent::PolyPressure{voice_id:None,channel,note,pressure:value},
        _ => return,
    };
    (&mut *k.render.get()).note_event(&k.shared,event);
}
#[no_mangle]
pub unsafe extern "C" fn cd_reset(k: *const Kernel) {
    if let Some(k) = k.as_ref() {
        k.shared.reset.store(true, Ordering::Relaxed);
    }
}
// Audio-thread-only functions mutate Renderer through UnsafeCell; UI uses atomics.
#[no_mangle]
pub unsafe extern "C" fn cd_ramp(k: *mut Kernel, id: u32, v: f32, frames: u32) {
    if let Some(k) = k.as_ref() {
        let i = canonical(id as usize);
        if i < N && v.is_finite() {
            let v = limited(&k.shared, i, v);
            cd_set(k, id, v);
            let r = &mut *k.render.get();
            r.ramps[i] = Ramp {
                remaining: frames,
                step: if frames > 0 {
                    (v - r.current[i]) / frames as f32
                } else {
                    0.
                },
            };
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn cd_process(k: *mut Kernel, left: *mut f32, right: *mut f32, n: u32) {
    if let Some(k) = k.as_ref() {
        if left.is_null() {
            return;
        }
        let r = &mut *k.render.get();
        if k.shared.reset.swap(false, Ordering::Relaxed) {
            r.restart(&k.shared);
        }
        let panic = k.shared.midi_panic.swap(false, Ordering::Acquire);
        let write = k.shared.midi_write.load(Ordering::Acquire);
        let mut read = if panic {
            r.midi.reset();
            write // Drop the backlog too, so a dropped note-off cannot leave a note held.
        } else {k.shared.midi_read.load(Ordering::Relaxed)};
        while read != write {
            let bytes = k.shared.midi_queue[read % 128].load(Ordering::Relaxed);
            if let Some(event)=midi_event(bytes as u8,(bytes>>8) as u8,(bytes>>16) as u8) {
                r.note_event(&k.shared,event);
            }
            read = read.wrapping_add(1);
        }
        k.shared.midi_read.store(read, Ordering::Release);
        let mut peak = 0.0_f32;
        for i in 0..n as usize {
            let l = *left.add(i);
            let input_r = if right.is_null() { l } else { *right.add(i) };
            let out = r.frame(&k.shared, l, input_r);
            if right.is_null() {
                *left.add(i) = (out[0] + out[1]) * 0.5;
            } else {
                *left.add(i) = out[0];
                *right.add(i) = out[1];
            }
            peak = peak.max(out[0].abs()).max(out[1].abs());
        }
        r.publish(&k.shared, peak);
    }
}
#[no_mangle]
pub unsafe extern "C" fn cd_snapshot(k: *const Kernel, out: *mut f64) -> bool {
    if let Some(k) = k.as_ref() {
        let s = &k.shared;
        if out.is_null() {
            return false;
        }
        let seq = s.sequence.load(Ordering::SeqCst);
        if seq % 2 != 0 {
            return false;
        }
        let data: [u64; 16] = std::array::from_fn(|i| s.view[i].load(Ordering::SeqCst));
        if seq != s.sequence.load(Ordering::SeqCst) {
            return false;
        }
        for i in 0..16 {
            *out.add(i) = f64::from_bits(data[i]);
        }
        return true;
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;

    fn configured(mode: f32, icosik: f32) -> Kernel {
        let mut k = Kernel::new(48000.);
        unsafe {
            cd_set(&k, 0, mode);
            cd_set(&k, 1, 277.);
            cd_set(&k, 2, 0.85);
            cd_set(&k, 4, 1.);
            cd_set(&k, 5, 0.12);
            cd_set(&k, 16, icosik);
        }
        k.render.get_mut().restart(&k.shared);
        k
    }

    #[test]
    fn firmware_parameters_route_free_and_midi_audio_and_reset_normally() {
        for mode in [0., 1.] {
            for midi in [false, true] {
                let mut normal=configured(mode,0.);
                let mut bent=configured(mode,0.);
                unsafe {
                    // Invert circuit A through module one and select it at the left output.
                    cd_set(&bent,24,1.);cd_set(&bent,36,6.);
                    if midi {
                        for k in [&mut normal,&mut bent] {
                            cd_set(k,20,1.);cd_midi(k,0x91,57,100);
                        }
                    }
                }
                let mut changed=false;
                for i in 0..4096 {
                    let input=(i as f32*0.021).sin()*0.2;
                    let a=normal.render.get_mut().frame(&normal.shared,input,-input);
                    let b=bent.render.get_mut().frame(&bent.shared,input,-input);
                    changed |= a != b;
                    assert!(b.iter().all(|v| v.is_finite()&&v.abs()<=0.98));
                }
                assert!(changed,"firmware must affect mode {mode}, midi={midi}");
                assert!(bent.render.get_mut().firmware().is_bent());
                unsafe {for i in 24..N {cd_set(&bent,i as u32,DEFAULT[i]);} cd_reset(&bent);}
                bent.render.get_mut().frame(&bent.shared,0.,0.);
                assert_eq!(bent.render.get_mut().firmware(),FirmwareConfig::default());
            }
        }
    }
    #[test]
    fn firmware_remaps_normalized_knobs_and_rejects_invalid_selectors() {
        let mut k=configured(0.,0.);
        unsafe {cd_set(&k,39,1.);cd_set(&k,40,0.);cd_set(&k,24,99.);cd_set(&k,25,-1.);}
        k.render.get_mut().restart(&k.shared);
        let render=k.render.get_mut();
        let params=render.ifs_params(true);
        assert!((params.rate-2.*2000.0_f64.powf(0.85_f32 as f64)).abs()<1e-6);
        assert!((params.feedback-(277.0_f64/2.).ln()/2000.0_f64.ln()).abs()<1e-6);
        assert_eq!(render.firmware().nodes[0].op,8);assert_eq!(render.firmware().nodes[0].a,0);
    }

    #[test]
    fn icosik_ffi_parameter_and_legacy_snapshot_sizes() {
        let mut k = Kernel::new(48000.);
        unsafe {
            assert_eq!(cd_get(&k, 16), 0.);
            cd_set(&k, 16, 4.);
            assert_eq!(cd_get(&k, 16), 1.);
            cd_set(&k, 16, f32::NAN);
            assert_eq!(cd_get(&k, 16), 1.);
            cd_set(&k, 16, 0.4);
            assert_eq!(cd_get(&k, 16), 0.);
            cd_set(&k, 16, 1.);
            let mut l = [0.; 1024];
            cd_process(&mut k, l.as_mut_ptr(), std::ptr::null_mut(), 1024);
            let mut guarded = [-1234.; 22];
            assert!(cd_snapshot_extended(&k, guarded.as_mut_ptr().add(1), 19));
            assert_eq!(guarded[0], -1234.);
            assert_eq!(guarded[20], -1234.);
            assert_eq!(guarded[21], -1234.);
            assert!(cd_snapshot_extended(&k, guarded.as_mut_ptr().add(1), 20));
            assert_eq!(guarded[20], 1.);
            assert_eq!(guarded[21], -1234.);
            guarded.fill(-1234.);
            assert!(cd_snapshot(&k, guarded.as_mut_ptr().add(1)));
            assert_eq!(guarded[0], -1234.);
            assert_eq!(guarded[17], -1234.);
            assert!(!cd_snapshot_extended(&k, guarded.as_mut_ptr(), 29));
        }
    }

    #[test]
    fn icosik_both_engines_are_deterministic_bounded_and_different_from_rgb() {
        for mode in [0., 1.] {
            let mut ico = configured(mode, 1.);
            let mut repeat = configured(mode, 1.);
            let mut rgb = configured(mode, 0.);
            let mut changed = false;
            let mut nonzero = false;
            for i in 0..10000 {
                let l = (i as f32 * 0.073).sin() * 0.5;
                let r = (i as f32 * 0.037).cos() * 0.4;
                let out = ico.render.get_mut().frame(&ico.shared, l, r);
                assert_eq!(out, repeat.render.get_mut().frame(&repeat.shared, l, r));
                assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 0.98));
                changed |= out != rgb.render.get_mut().frame(&rgb.shared, l, r);
                nonzero |= out.iter().any(|x| x.abs() > 0.001);
            }
            assert!(changed && nonzero);
            let ico_state = if mode == 0. {
                ico.render.get_mut().voices.on.snapshot()
            } else { ico.render.get_mut().voices.su3.snapshot() };
            let rgb_state = if mode == 0. {
                rgb.render.get_mut().voices.on.snapshot()
            } else { rgb.render.get_mut().voices.su3.snapshot() };
            assert_ne!(ico_state.amplitudes, rgb_state.amplitudes);
        }
    }

    #[test]
    fn encoding_crossfade_and_fast_reversal_preserve_both_histories() {
        for mode in [0., 1.] {
            let mut k = configured(mode, 0.);
            let render = k.render.get_mut();
            for _ in 0..1000 { render.frame(&k.shared, 0.2, -0.1); }
            let mut rgb = render.voices.clone();
            let mut ico = rgb.clone();
            ico.set_encoding(ColorEncoding::Icosik);
            let off = render.ifs_params(false);
            let on = render.ifs_params(true);
            let su3 = render.su3_params();
            for i in 0..1100 {
                let select_ico = i < 99;
                k.shared.params[16].store((if select_ico { 1.0_f32 } else { 0.0 }).to_bits(), Ordering::Relaxed);
                let old = rgb.frame(0.2, -0.1, &off, &on, su3);
                let new = ico.frame(0.2, -0.1, &off, &on, su3);
                let out = render.frame(&k.shared, 0.2, -0.1);
                let rgb_out = render.mix_output(old, [0.2, -0.1]);
                let ico_out = render.mix_output(new, [0.2, -0.1]);
                let expected: [f32; 2] = if select_ico {
                    std::array::from_fn(|j| rgb_out[j] * (1. - render.color_mix) + ico_out[j] * render.color_mix)
                } else if render.previous.is_none() {
                    rgb_out
                } else {
                    // Match the swapped branch's complementary-gain order.
                    std::array::from_fn(|j| ico_out[j] * (1. - render.color_mix) + rgb_out[j] * render.color_mix)
                };
                assert_eq!(out, expected);
            }
            assert!(render.previous.is_none());
            assert_eq!(render.encoding, ColorEncoding::Rgb);
            assert_eq!(render.voices.on.snapshot().frames, 2100);
            assert_eq!(render.voices.su3.snapshot().frames, 2100);
        }
    }

    #[test]
    fn reset_and_prepare_keep_icosik_and_report_actual_rendered_mode() {
        let mut k = configured(1., 1.);
        unsafe {
            let mut l = [0.; 1024];
            cd_reset(&k);
            cd_process(&mut k, l.as_mut_ptr(), std::ptr::null_mut(), 1024);
            assert_eq!(k.render.get_mut().encoding, ColorEncoding::Icosik);
            cd_prepare(&mut k, 44100.);
            assert_eq!(k.render.get_mut().encoding, ColorEncoding::Icosik);
            assert_eq!(k.render.get_mut().voices.on.snapshot().frames, 0);
            let mut s = [0.; 20];
            assert!(cd_snapshot_extended(&k, s.as_mut_ptr(), 20));
            assert_eq!(s[18], 1.);
            assert_eq!(s[19], 1.);
            // Pending UI changes must not relabel the last rendered snapshot.
            cd_set(&k, 16, 0.);
            assert!(cd_snapshot_extended(&k, s.as_mut_ptr(), 20));
            assert_eq!(s[19], 1.);
            cd_process(&mut k, l.as_mut_ptr(), std::ptr::null_mut(), 1024);
            assert!(cd_snapshot_extended(&k, s.as_mut_ptr(), 20));
            assert_eq!(s[19], 0.);
        }
    }

    #[test]
    fn switching_to_su3_clamps_the_shared_rate_and_keeps_it_on_return() {
        let mut k = Kernel::new(48000.0);
        unsafe {
            cd_set(&k, 1, 3000.0);
            assert_eq!(cd_get(&k, 1), 3000.0);
            cd_set(&k, 0, 1.0);
            assert_eq!(cd_get(&k, 1), 2000.0);
            assert_eq!(cd_get(&k, 8), 2000.0);
            cd_set(&k, 0, 0.0);
            assert_eq!(cd_get(&k, 1), 2000.0);
            cd_set(&k, 1, 4000.0);
            assert_eq!(cd_get(&k, 1), 4000.0);
            cd_ramp(&mut k, 0, 1.0, 0);
            assert_eq!(cd_get(&k, 1), 2000.0);
            cd_set(&k, 1, 3000.0);
            assert_eq!(cd_get(&k, 1), 2000.0);
        }
    }
    #[test]
    fn original_matches_reference_and_ffi_handles_mono() {
        let mut k = Kernel::new(48000.);
        unsafe {
            cd_set(&k, 5, 0.12);
            cd_reset(&k);
        }
        let render = k.render.get_mut();
        render.restart(&k.shared);
        let mut original = Processor::new_with_params(48000., &render.ifs_params(true));
        for i in 0..10000 {
            let l = (i as f32 * 0.07).sin();
            let r = (i as f32 * 0.013).cos();
            assert_eq!(
                render.frame(&k.shared, l, r),
                original.process_sample(l, r, &render.ifs_params(true))
            );
        }
        let mut mono = [0.1; 256];
        unsafe {
            cd_process(&mut k, mono.as_mut_ptr(), std::ptr::null_mut(), 256);
        }
        assert!(mono.iter().all(|v| v.is_finite()));
    }
    #[test]
    fn mode_switch_ramps_and_snapshot() {
        let mut k = Kernel::new(44100.);
        unsafe {
            cd_set(&k, 0, 1.);
            cd_set(&k, 5, 0.08);
            cd_ramp(&mut k, 11, -1., 1024);
        }
        let mut l = [0.; 2048];
        let mut r = l;
        unsafe {
            cd_process(&mut k, l.as_mut_ptr(), r.as_mut_ptr(), 2048);
        }
        assert_eq!(k.render.get_mut().blend, 1.);
        assert!((k.render.get_mut().current[11] + 1.).abs() < 1e-6);
        let mut s = [0.; 16];
        assert!(unsafe { cd_snapshot(&k, s.as_mut_ptr()) });
        assert!(s.iter().all(|v| v.is_finite()));
        assert!(l.iter().any(|v| v.abs() > 0.0001));
    }
}
/// Call only while rendering is stopped (AU allocateRenderResources lifecycle).
#[no_mangle]
pub unsafe extern "C" fn cd_prepare(k: *mut Kernel, sr: f32) {
    if let Some(k) = k.as_ref() {
        *k.render.get() = Renderer::new(sr, &k.shared);
    }
}

/// Extended display metadata; the original 16-double ABI remains unchanged.
#[no_mangle]
pub unsafe extern "C" fn cd_snapshot_extended(k: *const Kernel, out: *mut f64, count: u32) -> bool {
    let Some(k) = k.as_ref() else { return false };
    if out.is_null() || count > 28 {
        return false;
    }
    let s = &k.shared;
    let seq = s.sequence.load(Ordering::SeqCst);
    if seq % 2 != 0 {
        return false;
    }
    let values: [u64; 28] = std::array::from_fn(|i| s.view[i].load(Ordering::SeqCst));
    if seq != s.sequence.load(Ordering::SeqCst) {
        return false;
    }
    for i in 0..count as usize {
        *out.add(i) = f64::from_bits(values[i]);
    }
    true
}

#[cfg(test)]
mod midi_tests {
    use super::*;
    fn note_kernel(mode:f32) -> *mut Kernel {
        unsafe {
            let k=cd_create(48000.);
            for (id,value) in [(0,mode),(4,1.),(5,0.12),(20,1.)] {cd_set(k,id,value)}
            cd_reset(k);
            let mut silence=[0.;2048];
            cd_process(k,silence.as_mut_ptr(),std::ptr::null_mut(),2048);
            assert!(silence.iter().all(|x| *x==0.));
            k
        }
    }
    unsafe fn render(k:*mut Kernel)->[f32;2048] {
        let mut output=[0.;2048];
        cd_process(k,output.as_mut_ptr(),std::ptr::null_mut(),2048);
        output
    }
    unsafe fn snapshot(k:*mut Kernel)->[f64;27] {
        let mut s=[0.;27];assert!(cd_snapshot_extended(k,s.as_mut_ptr(),27));s
    }
    #[test]
    fn midi_gate_range_microtuning_and_note_release_both_engines() {
        for mode in [0.,1.] {unsafe {
            let k=note_kernel(mode);
            let max_note=if mode==0. {107} else {95};
            cd_midi(k,0x91,max_note+1,100);
            assert!(render(k).iter().all(|x| *x==0.));
            assert_eq!(snapshot(k)[23],0.);
            cd_midi(k,0x91,69,100);
            assert!(render(k).iter().any(|x| x.abs()>1e-5));
            assert_eq!(snapshot(k)[23],1.);
            assert!((snapshot(k)[24]-440.).abs()<1e-6);
            cd_note_event(k,5,1,69,0.125);
            render(k);
            assert!((snapshot(k)[24]-440.*2.0_f64.powf(0.125/12.)).abs()<1e-5);
            cd_midi(k,0x81,69,0);
            render(k);render(k);
            assert!(render(k).iter().all(|x| *x==0.));
            cd_destroy(k);
        }}
    }
    #[test]
    fn same_frame_trigger_and_note_survive_and_keyboard_overflow_panics() {unsafe {
        let k=cd_create(48000.);
        cd_set(k,4,1.);cd_set(k,5,0.12);cd_set(k,20,1.);
        cd_midi(k,0x90,69,100);
        render(k);assert_eq!(snapshot(k)[23],1.);
        for _ in 0..128 {assert!(cd_enqueue_midi(k,0x90,60,100));}
        assert!(!cd_enqueue_midi(k,0x80,60,0));
        render(k);assert_eq!(snapshot(k)[23],0.);
        cd_destroy(k);
    }}
    #[test]
    fn keyboard_queue_is_consumed_and_dry_audio_is_mixed_once() {unsafe {
        let k=note_kernel(0.);
        cd_set(k,4,0.);
        assert!(cd_enqueue_midi(k,0x90,60,100));
        let mut l=[0.2;2048];cd_process(k,l.as_mut_ptr(),std::ptr::null_mut(),2048);
        assert_eq!(snapshot(k)[23],1.);
        let one=l[2047];
        assert!(cd_enqueue_midi(k,0x90,64,100));
        l.fill(0.2);cd_process(k,l.as_mut_ptr(),std::ptr::null_mut(),2048);
        assert_eq!(snapshot(k)[23],2.);
        assert!((l[2047]-one).abs()<1e-7,"dry input was duplicated per voice");
        assert!(cd_enqueue_midi(k,0xb0,120,0));
        render(k);
        assert_eq!(snapshot(k)[23],0.);
        cd_destroy(k);
    }}
}
