//! Mirror stock inserts share controls, saved state and DSP on Mac and iOS.
use crate::stock_dsp::Engine;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) const DEVICES: &[(&str, &str, bool)] = &[
    ("real-summer", "Real Summer", false),
    ("in-the-box", "In the Box (Audio)", false),
    ("in-the-box-midi", "In the Box (MIDI)", true),
    ("real-tape", "Real Tape", false),
    ("starried", "Starried", false),
    ("hyacinth", "Hyacinth", true),
    ("color-distortion", "Color Distortion (audio)", false),
    ("color-distortion-midi", "Color Distortion (MIDI)", true),
    ("vinyl-sim", "Vinyl Sim", false),
];

pub(crate) fn catalog() -> Vec<Value> {
    DEVICES
        .iter()
        .filter(|(id, _, _)| {
            if *id == "in-the-box-midi" && !crate::platform_profile::CURRENT.native_stock_editor() { return false }
            crate::modding::active_package_root(id.strip_suffix("-midi").unwrap_or(id))
            .is_some()
        })
        .map(|(id, name, instrument)| {
            json!({"stock":id,"plugin_id":id,"name":name,
        "format":"Stock","instrument":instrument})
        })
        .collect()
}

pub(crate) struct Device {
    id: String,
    engine: Engine,
    parameters: Vec<(crate::stock_dsp::Parameter, f64, Option<f64>)>,
    pub bypass: bool,
    frames: u64,
    automation_active: bool,
}
impl Device {
    pub fn new(id: &str, rate: u32) -> Result<Self, String> {
        let engine = Engine::new(id, rate)?;
        let parameters = engine
            .parameters()
            .into_iter()
            .map(|p| {
                let value = p.value;
                (p, value, None)
            })
            .collect();
        Ok(Self {
            id: id.into(),
            engine,
            parameters,
            bypass: false,
            frames: 0,
            automation_active: false,
        })
    }
    pub fn parameters(&self) -> Value {
        Value::Array(self.parameters.iter().map(|(p,default,_)|json!({"id":p.id,"name":p.name,"label":p.name,"writable":true,"value":p.value,"default":default,"text":format!("{:.1}%",p.value*100.)})).collect())
    }
    // A native mod's own editor writes directly to its processor. The cached
    // authored values only see changes made through Mirror's inline controls.
    fn read_editor_parameter(&mut self, id: u32) -> Result<f64, String> {
        let value = match self.engine.control(mirror_stock_api::READ_PARAMETER, &id.to_le_bytes()) {
            Ok(bytes) => f64::from_le_bytes(bytes.try_into().map_err(|_| "Invalid parameter reply")?),
            // Older v1 modules only have a complete processor-side listing.
            Err(_) => self.engine.parameters().into_iter().find(|p| p.id == id)
                .ok_or("Unknown stock parameter")?.value,
        };
        if !(0.0..=1.0).contains(&value) {
            return Err("Invalid editor parameter value".into());
        }
        // An editor move bypasses set(authored=true). Keep its base value
        // for reset_automation and save, without promoting playback to an edit.
        let index = id as usize;
        let slot = if self.parameters.get(index).is_some_and(|(p,_,_)| p.id==id) {
            self.parameters.get_mut(index)
        } else {
            self.parameters.iter_mut().find(|(p,_,_)| p.id==id)
        };
        if let Some((param,_,None)) = slot {
            param.value = value;
        }
        Ok(value)
    }
    pub fn set(&mut self, id: u32, value: f64, authored: bool) -> Result<(), String> {
        let p = self
            .parameters
            .iter_mut()
            .find(|(p, _, _)| p.id == id)
            .ok_or("Unknown stock parameter")?;
        self.engine.set(id, value)?;
        if authored {
            p.0.value = value;
            p.2 = None;
        } else {
            p.2 = Some(value);
            self.automation_active = true;
        }
        Ok(())
    }
    pub fn reset_automation(&mut self) -> Result<(), String> {
        if !self.automation_active {return Ok(())}
        for (p, _, automated) in &mut self.parameters {
            if automated.is_some() {
                self.engine.set(p.id, p.value)?;
                *automated = None;
            }
        }
        self.automation_active = false;
        Ok(())
    }
    pub fn save(&mut self) -> Result<Vec<u8>, String> {
        // Save authored knobs while keeping the live automation value at the
        // current playhead. Saving the project must not audibly move a knob.
        let saved = (|| {
            for (p, _, automated) in &self.parameters {
                if automated.is_some() {
                    self.engine.set(p.id, p.value)?;
                }
            }
            self.engine.state()
        })();
        for (p, _, automated) in &self.parameters {
            if let Some(value) = automated {
                self.engine.set(p.id, *value)?;
            }
        }
        serde_json::to_vec(
            &json!({"version":1,"effect":self.id,"bypassed":self.bypass,"processor":saved?}),
        )
        .map_err(|e| e.to_string())
    }
    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), String> {
        let state: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if state["version"] != 1 || state["effect"] != self.id {
            return Err("Stock effect state identity mismatch".into());
        }
        let processor: Vec<u8> =
            serde_json::from_value(state["processor"].clone()).map_err(|e| e.to_string())?;
        let bypass = state["bypassed"]
            .as_bool()
            .ok_or("Invalid stock bypass state")?;
        self.engine.restore(&processor)?;
        let parameters = self.engine.parameters();
        for (p, _, automated) in &mut self.parameters {
            *automated = None;
            if let Some(current) = parameters.get(p.id as usize).filter(|i| i.id == p.id).or_else(|| parameters.iter().find(|i| i.id == p.id)) {
                p.value = current.value;
            }
        }
        self.bypass = bypass;
        Ok(())
    }
    pub fn rate(&mut self, rate: u32) -> Result<(), String> {
        let state = self.save()?;
        let mut next = Self::new(&self.id, rate)?;
        next.restore(&state)?;
        *self = next;
        Ok(())
    }
    pub fn reset(&mut self) -> Result<(), String> {
        self.engine.reset();
        Ok(())
    }
    pub fn latency(&self) -> usize {
        self.engine.latency()
    }
    pub fn process(&mut self, pcm: &mut [[f32; 2]], held: &[f32; 128]) -> Result<(), String> {
        self.engine.process(pcm, held)?;
        self.frames = self.frames.wrapping_add(pcm.len() as u64);
        Ok(())
    }
    pub fn sample(&mut self, deck: usize, path: &Path) -> Result<(), String> {
        self.engine.load_sample(deck, path)
    }
}

// Native Mac insert order, latency compensation, and third-party hosts continue
// to share one graph. Its stock slots call these in-process Rust adapters.
#[cfg(target_os = "macos")]
mod desktop {
    use super::*;
    use std::ffi::{CStr, CString, c_char};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_new(id: *const c_char, rate: u32) -> *mut Device {
        catch_unwind(|| {
            let id = unsafe { CStr::from_ptr(id) }.to_str().ok()?;
            Some(Box::into_raw(Box::new(Device::new(id, rate).ok()?)))
        })
        .ok()
        .flatten()
        .unwrap_or(std::ptr::null_mut())
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_free(device: *mut Device) {
        if !device.is_null() {
            unsafe {
                drop(Box::from_raw(device));
            }
        }
    }
    // Native views are handed directly from the window owner, never from a project command.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_editor_parent(d: *mut Device, parent: usize) -> bool {
        let Some(device) = (unsafe { d.as_ref() }) else {return false};
        let op = if parent == 0 { mirror_stock_api::EDITOR_DETACH } else { mirror_stock_api::EDITOR_ATTACH };
        device.engine.control(op, &parent.to_ne_bytes()).is_ok()
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_control(
        device: *mut Device,
        request: *const c_char,
    ) -> *mut c_char {
        let result = catch_unwind(AssertUnwindSafe(|| -> Result<Value, String> {
            let d = unsafe { device.as_mut() }.ok_or("Missing stock processor")?;
            let q: Value = serde_json::from_slice(unsafe { CStr::from_ptr(request) }.to_bytes())
                .map_err(|e| e.to_string())?;
            match q["op"].as_str() {
                Some("editor_size") => {
                    let bytes = d.engine.control(mirror_stock_api::EDITOR_SIZE, &[]).unwrap_or_default();
                    if bytes.len() != 8 {return Ok(Value::Null)}
                    Ok(json!([u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                              u32::from_le_bytes(bytes[4..8].try_into().unwrap())]))
                }
                Some("panel_meters") if matches!(d.id.as_str(),"color-distortion"|"color-distortion-midi"|"hyacinth") => {
                    let op=if d.id=="hyacinth"{mirror_stock_api::HYACINTH_METERS}else{mirror_stock_api::COLOR_METERS};
                    let bytes=d.engine.control(op,&[]).unwrap_or_default();
                    if bytes.len()!=12 {return Ok(Value::Null);}
                    let levels:Vec<_>=bytes.chunks_exact(4).map(|x|f32::from_le_bytes(x.try_into().unwrap())).collect();
                    Ok(json!({"frames":d.frames,"levels":levels}))
                }
                Some("starried_meters") if d.id=="starried" => {
                    let bytes=d.engine.control(mirror_stock_api::STARRIED_METERS,&[]).unwrap_or_default();
                    if bytes.len()!=187*4 {return Ok(Value::Null);}
                    let levels:Vec<_>=bytes.chunks_exact(4).map(|x|f32::from_le_bytes(x.try_into().unwrap())).collect();
                    Ok(json!({"frames":d.frames,"levels":levels}))
                }
                Some("summer_meters") if d.id == "real-summer" => {
                    let bytes = d.engine.control(mirror_stock_api::SUMMER_METERS, &[]).unwrap_or_default();
                    if bytes.len() != 20 { return Ok(Value::Null); }
                    let levels: [f32; 5] = std::array::from_fn(|i| f32::from_le_bytes(bytes[i*4..i*4+4].try_into().unwrap()));
                    Ok(json!({"frames":d.frames,"levels":levels}))
                }
                Some("parameters") => Ok(d.parameters()),
                Some("read_editor_parameter") => {
                    let id = q["id"].as_u64().and_then(|i| u32::try_from(i).ok())
                        .ok_or("Invalid parameter ID")?;
                    Ok(json!(d.read_editor_parameter(id)?))
                }
                Some("save") => Ok(json!(d.save()?)),
                Some("restore") => {
                    let bytes: Vec<u8> =
                        serde_json::from_value(q["state"].clone()).map_err(|e| e.to_string())?;
                    d.restore(&bytes)?;
                    Ok(json!(d.bypass))
                }
                Some("bypass") => {
                    d.bypass = q["value"].as_bool().ok_or("Invalid bypass value")?;
                    Ok(Value::Null)
                }
                Some("sample") => {
                    d.sample(
                        q["deck"].as_u64().ok_or("Missing deck")? as usize,
                        Path::new(q["path"].as_str().ok_or("Missing file path")?),
                    )?;
                    Ok(Value::Null)
                }
                Some("rate") => {
                    d.rate(q["rate"].as_u64().ok_or("Missing rate")? as u32)?;
                    Ok(Value::Null)
                }
                _ => Err("Unknown stock command".into()),
            }
        }))
        .unwrap_or_else(|_| Err("Stock processor failed".into()));
        CString::new(
            result
                .unwrap_or_else(|error| json!({"error":error}))
                .to_string(),
        )
        .unwrap()
        .into_raw()
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_release(reply: *mut c_char) {
        unsafe {
            drop(CString::from_raw(reply));
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_latency(d: *mut Device) -> usize {
        unsafe { (*d).latency() }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_set(d: *mut Device, id: u32, value: f64, authored: bool) -> bool {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            (*d).set(id, value, authored).is_ok()
        }))
        .unwrap_or(false)
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_reset(d: *mut Device) -> bool {
        catch_unwind(AssertUnwindSafe(|| unsafe { (*d).reset().is_ok() })).unwrap_or(false)
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_reset_automation(d: *mut Device) -> bool {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            (*d).reset_automation().is_ok()
        }))
        .unwrap_or(false)
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn ww_stock_render(
        d: *mut Device,
        pcm: *mut [f32; 2],
        frames: usize,
        held: *const [f32; 128],
    ) -> bool {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            (*d).process(std::slice::from_raw_parts_mut(pcm, frames), &*held)
                .is_ok()
        }))
        .unwrap_or(false)
    }
}

/// Exercise the same insert graph used for workstation playback without a
/// device, editor, session or transport. The caller supplies Vinyl's test WAV.
#[cfg(target_os = "macos")]
pub(crate) fn check_playback(root: &Path, wav: &Path) -> Result<Value, String> {
    use crate::base_system::layer_one::plugin_connection_system::Connection;
    use crate::workstation::render_clock::Sequence;
    let mut mods = crate::modding::Manager::from_root(root)?;
    mods.activate()?;
    let selected = catalog();
    let mut reports = Vec::new();
    for item in &selected {
        let key = item["stock"].as_str().unwrap();
        let connection = Connection::default();
        let added=connection.command(&json!({"op":"add","track":"check","track_kind":if item["instrument"]==true{"midi"}else{"audio"},"stock":key,"sample_rate":48000}))?;
        let insert = &added["inserts"][0];
        let id = insert["id"].clone();
        if insert["plugin_id"] != key
            || insert["format"] != "Stock"
            || if key == "in-the-box" || key == "in-the-box-midi" {insert["native_editor"] != true || !insert["inline_parameters"].is_null()} else {insert["inline_parameters"]
                .as_array()
                .is_none_or(Vec::is_empty)}
        {
            return Err(format!("{key}: missing stock controls"));
        }
        if insert["native_editor"] == true && std::env::var_os("MIRROR_CHECK_STOCK_WINDOWS").is_some() {
            for visible in [true, false, true, false] {
                let response = connection.command(&json!({"op":"toggle_editor","id":id}))?;
                if response["inserts"][0]["editor_open"] != visible {
                    return Err(format!("{key}: Edison window toggle failed"));
                }
            }
        }
        let configure = match key {
            "hyacinth" => vec![(0, 1. / 18.), (1, 1.)],
            "color-distortion" => vec![(5, 0.4), (1, 0.15)],
            _ => vec![],
        };
        for (p, v) in configure {
            connection.command(&json!({"op":"parameter","id":id,"parameter":p,"value":v}))?;
        }
        if key == "vinyl-sim" {
            connection.command(&json!({"op":"load_deck","id":id,"deck":0,"path":wav}))?;
        }
        let state = connection.command(&json!({"op":"save","id":id}))?;
        connection.command(&json!({"op":"restore","id":id,"state":state["state"]}))?;
        let mut held = [0.; 128];
        held[60] = 0.8;
        let mut peak = 0f32;
        let mut difference = 0f32;
        for block in 0..96 {
            let start = block * 256;
            let input: [[f32; 2]; 256] = std::array::from_fn(|i| {
                let value = if item["instrument"] == true || key == "vinyl-sim" {
                    0.
                } else {
                    0.3 * ((start + i) as f32 * 0.025).sin()
                };
                [value; 2]
            });
            let mut pcm = input;
            connection.process_clocked(
                "check",
                &mut pcm,
                48000,
                start as u64,
                [120., start as f64 / 24000., 4., 4.],
                &held,
                Some(Sequence {
                    generation: 0,
                    frame: start as u64,
                }),
            )?;
            for (out, dry) in pcm.iter().zip(input) {
                for ch in 0..2 {
                    if !out[ch].is_finite() {
                        return Err(format!("{key}: non-finite sample"));
                    }
                    peak = peak.max(out[ch].abs());
                    difference = difference.max((out[ch] - dry[ch]).abs());
                }
            }
        }
        if peak < 1e-7 || difference < 1e-7 {
            return Err(format!(
                "{key}: no processed signal (peak {peak}, difference {difference})"
            ));
        }
        reports.push(json!({"effect":key,"peak":peak,"peak_change":difference}));
    }
    Ok(json!({"mods":mods.inspect()?["enabled"],"stock_playback":reports}))
}
