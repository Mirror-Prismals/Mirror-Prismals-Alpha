//! Mirror's stock DSP adapter. Mac mod packages compile one processor each.
//! Mobile links all five at build time and activates only the selected packages.
use mirror_stock_api::{Api, Buffer, Slice};
use serde_json::json;
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
};

enum Core {
    #[cfg(feature = "real-tape")]
    Tape(realtape_dsp::Processor),
    #[cfg(feature = "starried")]
    Stars(starried_dsp::Processor),
    #[cfg(feature = "vinyl-sim")]
    Decks(vinyl_dsp::Engine),
    #[cfg(feature = "hyacinth")]
    Hyacinth(*mut hyacinth_ios_dsp::HyKernel),
    #[cfg(feature = "color-distortion")]
    Color(*mut color_distortion_ios_dsp::Kernel),
}
struct Effect {
    #[cfg(feature="starried")]
    peaks: [f32;2],
    core: Core,
    controls: Vec<Control>,
    held: [bool; 128],
}
struct Control {
    id: u32,
    name: String,
    low: f64,
    high: f64,
}
impl Control {
    fn new(id: u32, name: &str, low: f64, high: f64) -> Self {
        Self {
            id,
            name: name.into(),
            low,
            high,
        }
    }
    fn unit(id: u32, name: &str) -> Self {
        Self::new(id, name, 0., 1.)
    }
}
impl Drop for Core {
    fn drop(&mut self) {
        unsafe {
            match self {
                #[cfg(feature = "hyacinth")]
                Self::Hyacinth(p) => hyacinth_ios_dsp::hy_destroy(*p),
                #[cfg(feature = "color-distortion")]
                Self::Color(p) => color_distortion_ios_dsp::cd_destroy(*p),
                #[allow(unreachable_patterns)]
                _ => {}
            }
        }
    }
}
impl Effect {
    fn new(id: &str, rate: u32) -> Option<Self> {
        if !(8000..=192000).contains(&rate) {
            return None;
        }
        let (core, controls) = match id {
            #[cfg(feature = "real-tape")]
            "real-tape" => {
                let p = realtape_dsp::Processor::new(rate as f64).ok()?;
                let controls = realtape_dsp::WRITABLE_IDS
                    .iter()
                    .map(|&i| Control::unit(i, realtape_dsp::NAMES[i as usize]))
                    .collect();
                (Core::Tape(p), controls)
            }
            #[cfg(feature = "starried")]
            "starried" => {
                let p = starried_dsp::Processor::new(rate as f64).ok()?;
                let controls = starried_dsp::params::DEFINITIONS
                    .iter()
                    .filter(|d| d.hi > d.lo)
                    .map(|d| Control::unit(d.id as u32, d.name))
                    .collect();
                (Core::Stars(p), controls)
            }
            #[cfg(feature = "vinyl-sim")]
            "vinyl-sim" => {
                let controls = vinyl_dsp::PARAMETER_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Control::unit(i as u32, n))
                    .collect();
                (Core::Decks(vinyl_dsp::Engine::new(rate as f64)), controls)
            }
            #[cfg(feature = "hyacinth")]
            "hyacinth" => {
                use hyacinth_dsp::engines::{Engine, SPECS};
                let p = hyacinth_ios_dsp::hy_create(rate as f32);
                if p.is_null() {
                    return None;
                }
                // Mirror prepares PCM outside the device callback. Allow this
                // engine's render-ahead worker to finish for freeze and export.
                unsafe {
                    hyacinth_ios_dsp::hy_offline(p, true);
                }
                let mut controls = vec![
                    Control::new(0, "Engine", 0., (SPECS.len() - 1) as f64),
                    Control::unit(1, "Run"),
                ];
                for (i, (name, lo, hi)) in [
                    ("Material", 0., 1.),
                    ("Frequency", 20., 1200.),
                    ("Coupling", 0., 1.),
                    ("Resistance", 0., 1.),
                    ("Memory", 0., 1.),
                    ("Drift", 0., 1.),
                    ("Time step", 0.004, 0.12),
                    ("Output", 0., 0.4),
                ]
                .iter()
                .enumerate()
                {
                    controls.push(Control::new(100 + i as u32, name, *lo, *hi));
                }
                for (e, specs) in SPECS.iter().enumerate().skip(1) {
                    for (i, s) in specs.iter().enumerate().filter(|(_, s)| s.hi > s.lo) {
                        controls.push(Control::new(
                            (100 + 32 * e + i) as u32,
                            &format!("{} · {}", Engine::from_index(e).name(), s.label),
                            s.lo,
                            s.hi,
                        ));
                    }
                }
                (Core::Hyacinth(p), controls)
            }
            #[cfg(feature = "color-distortion")]
            "color-distortion" | "color-distortion-midi" => {
                use color_distortion_ios_dsp as color;
                let p = color::cd_create(rate as f32);
                if p.is_null() {
                    return None;
                }
                if id.ends_with("-midi") {
                    unsafe {
                        color::cd_set(p, 20, 1.);
                        color::cd_set(p, 4, 1.);
                        color::cd_set(p, 5, 0.08);
                        color::cd_reset(p);
                    }
                }
                let controls = (0..color::MIN.len())
                    .filter(|i| !matches!(i, 8 | 9 | 13 | 14 | 15 | 20))
                    .map(|i| {
                        Control::new(
                            i as u32,
                            COLOR_NAMES[i],
                            color::MIN[i] as f64,
                            color::MAX[i] as f64,
                        )
                    })
                    .collect();
                (Core::Color(p), controls)
            }
            _ => return None,
        };
        Some(Self {
            #[cfg(feature="starried")]
            peaks:[0.;2],
            core,
            controls,
            held: [false; 128],
        })
    }
    fn value(&self, c: &Control) -> f64 {
        let id = c.id;
        let plain = match &self.core {
            #[cfg(feature = "real-tape")]
            Core::Tape(p) => p.parameter(id).unwrap_or(0.),
            #[cfg(feature = "starried")]
            Core::Stars(p) => p.parameter(id as usize).unwrap_or(0.),
            #[cfg(feature = "vinyl-sim")]
            Core::Decks(p) => p.parameter(id as usize) as f64,
            #[cfg(feature = "hyacinth")]
            Core::Hyacinth(p) => f64::from(unsafe { hyacinth_ios_dsp::hy_get(*p, id) }),
            #[cfg(feature = "color-distortion")]
            Core::Color(p) => f64::from(unsafe { color_distortion_ios_dsp::cd_get(*p, id) }),
        };
        ((plain - c.low) / (c.high - c.low)).clamp(0., 1.)
    }
    fn set(&mut self, id: u32, value: f64) -> bool {
        let Some(c) = self.controls.iter().find(|c| c.id == id) else {
            return false;
        };
        if !(0. ..=1.).contains(&value) {
            return false;
        }
        let plain = c.low + value * (c.high - c.low);
        match &mut self.core {
            #[cfg(feature = "real-tape")]
            Core::Tape(p) => {
                p.set_parameter(id, plain);
            }
            #[cfg(feature = "starried")]
            Core::Stars(p) => p.set_parameter(id as usize, plain),
            #[cfg(feature = "vinyl-sim")]
            Core::Decks(p) => p.set_parameter(id as usize, plain as f32),
            #[cfg(feature = "hyacinth")]
            Core::Hyacinth(p) => unsafe { hyacinth_ios_dsp::hy_set(*p, id, plain as f32) },
            #[cfg(feature = "color-distortion")]
            Core::Color(p) => unsafe { color_distortion_ios_dsp::cd_set(*p, id, plain as f32) },
        };
        true
    }
    fn process(&mut self, frames: &mut [[f32; 2]], held: &[f32; 128]) {
        for (note, (&velocity, was_on)) in held.iter().zip(&mut self.held).enumerate() {
            let on = velocity > 0.;
            if on == *was_on {
                continue;
            }
            *was_on = on;
            let status = if on { 0x90 } else { 0x80 };
            let vel = if on {
                (velocity * 127.).round().clamp(1., 127.) as u8
            } else {
                0
            };
            match &mut self.core {
                #[cfg(feature = "hyacinth")]
                Core::Hyacinth(p) => unsafe {
                    hyacinth_ios_dsp::hy_midi(*p, status, note as u8, vel)
                },
                #[cfg(feature = "color-distortion")]
                Core::Color(p) => unsafe {
                    color_distortion_ios_dsp::cd_midi(*p, status, note as u8, vel)
                },
                #[allow(unreachable_patterns)]
                _ => {}
            }
        }
        match &mut self.core {
            #[cfg(feature = "real-tape")]
            Core::Tape(p) => {
                let mut signal = false;
                for frame in frames.iter_mut() {
                    let (v, active) = p.process_frame([frame[0] as f64, frame[1] as f64], 2);
                    *frame = v.map(|s| s as f32);
                    signal |= active;
                }
                p.finish_block(frames.len(), None, signal);
            }
            #[cfg(feature = "starried")]
            Core::Stars(p) => {
                self.peaks=[0.;2];
                let mut block = p.active_block();
                for frame in frames {
                    self.peaks[0]=self.peaks[0].max(frame[0].abs()).max(frame[1].abs());
                    let s = block.tick(frame[0] as f64, frame[1] as f64);
                    *frame = [s.l as f32, s.r as f32];
                    self.peaks[1]=self.peaks[1].max(frame[0].abs()).max(frame[1].abs());
                }
            }
            #[allow(unreachable_patterns)]
            _ => {
                let mut l = [0.; 256];
                let mut r = [0.; 256];
                for block in frames.chunks_mut(256) {
                    let n = block.len();
                    for (i, f) in block.iter().enumerate() {
                        l[i] = f[0];
                        r[i] = f[1];
                    }
                    match &mut self.core {
                        #[cfg(feature = "vinyl-sim")]
                        Core::Decks(p) => p.process(&mut l[..n], &mut r[..n]),
                        #[cfg(feature = "hyacinth")]
                        Core::Hyacinth(p) => unsafe {
                            hyacinth_ios_dsp::hy_process(
                                *p,
                                l.as_mut_ptr(),
                                r.as_mut_ptr(),
                                n as u32,
                            )
                        },
                        #[cfg(feature = "color-distortion")]
                        Core::Color(p) => unsafe {
                            color_distortion_ios_dsp::cd_process(
                                *p,
                                l.as_mut_ptr(),
                                r.as_mut_ptr(),
                                n as u32,
                            )
                        },
                        #[allow(unreachable_patterns)]
                        _ => unreachable!(),
                    }
                    for (i, f) in block.iter_mut().enumerate() {
                        *f = [l[i], r[i]];
                    }
                }
            }
        }
    }
    fn command(&mut self, op: u32, input: &[u8]) -> Result<Vec<u8>, String> {
        use mirror_stock_api::*;
        match op {
            #[cfg(feature="starried")]
            STARRIED_METERS => match &self.core {
                Core::Stars(p) => {
                    let mut values=Vec::with_capacity(187);
                    values.extend(self.peaks);
                    values.push(p.limiting_gain() as f32);
                    for engine in 0..4 {
                        let t=p.telemetry(engine).ok_or("Missing Starried engine")?;
                        values.extend(t.activity);
                        values.extend(t.real);
                        values.extend(t.imag);
                        values.extend(t.energy);
                        values.extend(t.position);
                        values.extend([t.heat_in,t.heat_out]);
                    }
                    Ok(values.into_iter().flat_map(f32::to_le_bytes).collect())
                }
                #[allow(unreachable_patterns)]
                _=>Err("Not Starried".into()),
            },
            PARAMETERS => serde_json::to_vec(
                &self
                    .controls
                    .iter()
                    .map(|c| json!({"id":c.id,"name":c.name,"value":self.value(c)}))
                    .collect::<Vec<_>>(),
            )
            .map_err(|e| e.to_string()),
            SAVE => match &self.core {
                #[cfg(feature = "real-tape")]
                Core::Tape(p) => Ok(p.save_state()),
                #[cfg(feature = "starried")]
                Core::Stars(p) => Ok(p.state()),
                #[cfg(feature = "vinyl-sim")]
                Core::Decks(p) => Ok(p.save_state()),
                #[allow(unreachable_patterns)]
                _ => serde_json::to_vec(
                    &self
                        .controls
                        .iter()
                        .map(|c| (c.id, self.value(c)))
                        .collect::<Vec<_>>(),
                )
                .map_err(|e| e.to_string()),
            },
            RESTORE => {
                match &mut self.core {
                    #[cfg(feature = "real-tape")]
                    Core::Tape(p) => p.load_state(input).map_err(|_| "Invalid Real Tape state")?,
                    #[cfg(feature = "starried")]
                    Core::Stars(p) => p.set_state(input)?,
                    #[cfg(feature = "vinyl-sim")]
                    Core::Decks(p) => p.load_state(input).map_err(|e| e.0)?,
                    #[allow(unreachable_patterns)]
                    _ => {
                        let values: Vec<(u32, f64)> =
                            serde_json::from_slice(input).map_err(|e| e.to_string())?;
                        if !values.iter().all(|(i, v)| {
                            (0. ..=1.).contains(v) && self.controls.iter().any(|c| c.id == *i)
                        }) {
                            return Err("Invalid stock parameters".into());
                        }
                        for (i, v) in values {
                            self.set(i, v);
                        }
                    }
                };
                Ok(vec![])
            }
            #[cfg(feature = "vinyl-sim")]
            LOAD_DECK_A | LOAD_DECK_B => {
                let Core::Decks(p) = &mut self.core else {
                    return Err("Not a deck".into());
                };
                let deck = (op - LOAD_DECK_A) as usize;
                let sample = vinyl_dsp::Sample::load_audio(
                    std::str::from_utf8(input).map_err(|e| e.to_string())?,
                )?;
                p.publish(deck, Some(sample));
                p.set_deck_playing(deck, true);
                Ok(vec![])
            }
            _ => Err("Unknown stock control".into()),
        }
    }
}
#[cfg(feature = "color-distortion")]
const COLOR_NAMES: [&str; 46] = [
    "Engine",
    "Circuit rate",
    "Feedback",
    "CNOT",
    "Dry / wet",
    "Output",
    "Input channel",
    "Bypass",
    "",
    "",
    "SU(3) mixing",
    "SU(3) phase twist",
    "SU(3) input influence",
    "",
    "",
    "",
    "Icosik",
    "Subhex",
    "DYN mode",
    "LAB mode",
    "MIDI trigger",
    "MPE",
    "Bend range",
    "MPE bend range",
    "Node A",
    "A input 1",
    "A input 2",
    "Node B",
    "B input 1",
    "B input 2",
    "Node C",
    "C input 1",
    "C input 2",
    "Node D",
    "D input 1",
    "D input 2",
    "Output 1",
    "Output 2",
    "Feedback source",
    "Rate mapping",
    "Feedback mapping",
    "Color mapping",
    "Phase mapping",
    "Input mapping",
    "Mix mapping",
    "Output mapping",
];
unsafe extern "C" fn create(id: Slice, rate: u32) -> *mut c_void {
    catch_unwind(|| Effect::new(std::str::from_utf8(id.bytes()).ok()?, rate))
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), |p| Box::into_raw(Box::new(p)).cast())
}
unsafe extern "C" fn destroy(p: *mut c_void) {
    drop(Box::from_raw(p.cast::<Effect>()));
}
unsafe extern "C" fn reset(p: *mut c_void) {
    let e = &mut *p.cast::<Effect>();
    e.held.fill(false);
    match &mut e.core {
        #[cfg(feature = "real-tape")]
        Core::Tape(v) => v.activate(),
        #[cfg(feature = "starried")]
        Core::Stars(v) => v.hard_reset(),
        #[cfg(feature = "vinyl-sim")]
        Core::Decks(v) => {
            v.reset_deck(0);
            v.reset_deck(1);
        }
        #[cfg(feature = "hyacinth")]
        Core::Hyacinth(v) => hyacinth_ios_dsp::hy_midi(*v, 0xb0, 123, 0),
        #[cfg(feature = "color-distortion")]
        Core::Color(v) => {
            color_distortion_ios_dsp::cd_midi(*v, 0xb0, 123, 0);
            color_distortion_ios_dsp::cd_reset(*v);
        }
    }
}
unsafe extern "C" fn latency(p: *mut c_void) -> usize {
    match &(*p.cast::<Effect>()).core {
        #[cfg(feature = "real-tape")]
        Core::Tape(v) => v.latency(),
        #[cfg(feature = "starried")]
        Core::Stars(v) => v.latency_samples(),
        #[cfg(feature = "hyacinth")]
        Core::Hyacinth(_) => 1152,
        #[allow(unreachable_patterns)]
        _ => 0,
    }
}
unsafe extern "C" fn set(p: *mut c_void, id: u32, v: f64) -> bool {
    (*p.cast::<Effect>()).set(id, v)
}
unsafe extern "C" fn process(
    p: *mut c_void,
    pcm: *mut [f32; 2],
    n: usize,
    held: *const [f32; 128],
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        (*p.cast::<Effect>()).process(std::slice::from_raw_parts_mut(pcm, n), &*held)
    }))
    .is_ok()
}
unsafe extern "C" fn control(p: *mut c_void, op: u32, input: Slice, out: *mut Buffer) -> bool {
    let result = catch_unwind(AssertUnwindSafe(|| {
        (*p.cast::<Effect>()).command(op, input.bytes())
    }))
    .unwrap_or_else(|_| Err("Stock DSP control failed".into()));
    let ok = result.is_ok();
    *out = Buffer::new(result.unwrap_or_else(String::into_bytes));
    ok
}
static API: Api = Api {
    version: mirror_stock_api::VERSION,
    create,
    destroy,
    latency,
    reset,
    set,
    process,
    control,
    free: mirror_stock_api::free_buffer,
};
#[no_mangle]
pub extern "C" fn mirror_stock_v1() -> *const Api {
    &API
}
