//! Optional Mac stock rack. Only the enabled mod owns editor code. The
//! workstation owns gestures and the normal insert command/undo path.
use crate::stock_panel_service::{Api, api};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
pub(super) fn available(p: &Value) -> bool {
    matches!(
        p["plugin_id"].as_str(),
        Some(
            "real-summer" | "hyacinth" | "starried" | "color-distortion" | "color-distortion-midi"
        )
    ) && p["inline"] == "mirror-stock"
        && p["available"] != false
        && p["plugin_id"].as_str().and_then(api).is_some()
}
pub(super) fn dimensions(full: bool, id: &str) -> [f64; 2] {
    match id {
        "hyacinth" => [1440., if full { 980. } else { 320. }],
        "color-distortion" | "color-distortion-midi" => {
            if full {
                [1440., 980.]
            } else {
                [1200., 240.]
            }
        }
        "starried" => [1040., if full { 660. } else { 240. }],
        _ => {
            if full {
                [1200., 820.]
            } else {
                [1144., 240.]
            }
        }
    }
}
pub(super) fn expanded(slot: &Value, id: &str) -> bool {
    slot["full"] == true && (id != "real-summer" || api(id).is_some_and(|a| a.frame2.is_some()))
}
const BYTES: usize = 1144 * 240 * 4;
static IMAGES: Mutex<BTreeMap<u64, Vec<u8>>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
// Cocoa copies the pixels only on cache misses. No pointers are serialized.
#[unsafe(no_mangle)]
unsafe extern "C" fn ww_panel_copy(token: u64, dst: *mut u8, len: usize) -> bool {
    if dst.is_null() {
        return false;
    }
    let Ok(images) = IMAGES.lock() else {
        return false;
    };
    let Some(image) = images.get(&token) else {
        return false;
    };
    if len != image.len() {
        return false;
    }
    unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), dst, len) };
    true
}
pub(super) struct Panel {
    api: &'static Api,
    handle: usize,
    token: u64,
    values: Vec<f32>,
    full: bool,
    frames: u64,
    changed: std::time::Instant,
    levels: Vec<f32>,
    star: bool,
    plugin: String,
    down: bool,
    last: [f32; 2],
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { (self.api.free)(self.handle as *mut c_void) }
        if let Ok(mut images) = IMAGES.lock() {
            images.remove(&self.token);
        }
    }
}
pub(super) fn rect([x, y, w, h]: [f64; 4], full: bool, id: &str) -> [f64; 4] {
    let [width, height] = dimensions(full, id);
    let available = if full { (w - 36.).max(1.) } else { w };
    let scale = (available / width).min(h / height);
    [
        x + (w - width * scale) * 0.5,
        y + (h - height * scale) * 0.5,
        width * scale,
        height * scale,
    ]
}
impl Panel {
    pub(super) fn new(id: &str) -> Option<Self> {
        let api = api(id)?;
        let handle = unsafe { (api.new)() };
        if handle.is_null() {
            return None;
        }
        Some(Self {
            api,
            handle: handle as usize,
            token: 0,
            values: vec![],
            full: false,
            frames: 0,
            changed: std::time::Instant::now(),
            levels: vec![],
            star: id == "starried",
            plugin: id.into(),
            down: false,
            last: [-100.; 2],
        })
    }
    pub(super) fn image(&self, r: [f64; 4]) -> Option<Value> {
        (self.token != 0).then(
            || json!({"rack_frame":self.token,"rack_full":self.full,"rack_plugin":self.plugin,"rect":rect(r,self.full,&self.plugin)}),
        )
    }
    pub(super) fn update(
        &mut self,
        p: &Value,
        full: bool,
        event: Option<([f32; 2], bool, bool)>,
    ) -> Option<(bool, Vec<Value>)> {
        let shared_display = matches!(
            self.plugin.as_str(),
            "hyacinth" | "color-distortion" | "color-distortion-midi"
        );
        let params = p["inline_parameters"].as_array()?;
        let mut values = Vec::with_capacity(params.len());
        let mut ids = Vec::with_capacity(params.len());
        for (i, v) in params.iter().enumerate() {
            let id = u32::try_from(v["id"].as_u64()?).ok()?;
            ids.push(id);
            if !self.star && !shared_display && id as usize != i {
                return None;
            }
            values.push(v["value"].as_f64()? as f32);
        }
        let meters = &p[if shared_display {
            "panel_meters"
        } else if self.star {
            "starried_meters"
        } else {
            "summer_meters"
        }];
        let frames = meters["frames"].as_u64().unwrap_or(0);
        let live_display = shared_display && self.frames != frames;
        if self.frames != frames {
            self.frames = frames;
            self.changed = std::time::Instant::now();
        }
        let count = if shared_display {
            3
        } else if self.star {
            187
        } else {
            5
        };
        let mut levels: Vec<f32> =
            serde_json::from_value(meters["levels"].clone()).unwrap_or_default();
        if levels.len() != count {
            levels = vec![0.; count];
        }
        if self.changed.elapsed().as_millis() > 250 || p["bypassed"] == true {
            if shared_display {
                levels[..2].fill(0.);
            } else if self.star {
                levels.fill(0.);
                levels[2] = 1.;
            } else {
                levels[..3].fill(0.);
            }
        }
        let stationary = event.map_or(!self.down, |(pos, down, _)| {
            self.down == down && self.last == pos
        });
        if self.token != 0
            && !live_display
            && stationary
            && full == self.full
            && levels == self.levels
            && self.values == values
        {
            return Some((false, vec![]));
        }
        let (pos, down, shift) = event.unwrap_or((self.last, false, false));
        let [w, h] = dimensions(full, &self.plugin);
        let mut pixels = vec![0; w as usize * h as usize * 4];
        let before = values.clone();
        let mut render = |pos: [f32; 2], pressed: bool| unsafe {
            let flags = pressed as u32 | ((shift as u32) << 1);
            let ptr = self.handle as *mut c_void;
            if self.star || shared_display {
                let Some(frame) = self.api.frame3 else {
                    return false;
                };
                frame(
                    ptr,
                    values.as_mut_ptr(),
                    values.len(),
                    pos[0],
                    pos[1],
                    flags | ((full as u32) << 2),
                    pixels.as_mut_ptr(),
                    levels.as_ptr(),
                    levels.len(),
                    ids.as_ptr(),
                )
            } else if let Some(frame) = self.api.frame2 {
                frame(
                    ptr,
                    values.as_mut_ptr(),
                    values.len(),
                    pos[0],
                    pos[1],
                    flags | ((full as u32) << 2),
                    pixels.as_mut_ptr(),
                    levels.as_ptr().cast(),
                )
            } else {
                (self.api.frame.unwrap())(
                    ptr,
                    values.as_mut_ptr(),
                    values.len(),
                    pos[0],
                    pos[1],
                    flags,
                    pixels.as_mut_ptr(),
                )
            }
        };
        if (self.token == 0 || full != self.full) && !render([-100.; 2], false) {
            return None;
        }
        if !render(pos, down) || (self.down && !down && !render(pos, false)) {
            return None;
        }
        self.full = full;
        self.levels = levels;
        self.last = pos;
        self.down = down;
        let mut edits = vec![];
        for (id, (&v, &old)) in values.iter().zip(&before).enumerate() {
            if !(0.0..=1.0).contains(&v) {
                return None;
            }
            if v != old && event.is_some() {
                let id = ids[id];
                edits.push(json!({"op":"parameter","id":p["id"],"parameter":id,"value":v}));
                // Starried actions are rising-edge triggers, never latched parameters.
                if self.star && (90..=93).contains(&id) && v > 0.5 {
                    edits.push(json!({"op":"parameter","id":p["id"],"parameter":id,"value":0.}));
                }
            }
        }
        self.values = values;
        let mut images = IMAGES.lock().ok()?;
        images.remove(&self.token);
        self.token = NEXT.fetch_add(1, Ordering::Relaxed);
        images.insert(self.token, pixels);
        Some((true, edits))
    }
}

// Native factories must run on the Mac main thread.
pub(crate) fn check_insert(host: &mut super::Host) -> Result<(), String> {
    use super::*;

    let hy = api("hyacinth").is_some();
    let color = !hy && api("color-distortion").is_some();
    let star = !hy && !color && api("starried").is_some();
    let key = if hy {
        "hyacinth"
    } else if color {
        "color-distortion"
    } else if star {
        "starried"
    } else {
        "real-summer"
    };
    let meter_key = if hy || color {
        "panel_meters"
    } else if star {
        "starried_meters"
    } else {
        "summer_meters"
    };
    let bytes = if hy {
        1440 * 320 * 4
    } else if color {
        1200 * 240 * 4
    } else if star {
        1040 * 240 * 4
    } else {
        BYTES
    };
    let kind = if hy { "midi" } else { "audio" };
    let mut add = json!({"op":"add","track":"a","track_kind":kind,"stock":key,"sample_rate":48000});
    host.workstation.with(|s| s.plugins.command(&add))?;
    if hy {
        add["track"] = json!("b");
    }
    let status = host.workstation.with(|s| s.plugins.command(&add))?;
    let item = &status["inserts"][0];
    if !available(item) {
        return Err("Enable a stock insert with its Mac rack panel first".into());
    }
    let mut ui = Ui::default();
    ui.refresh(status.clone());
    let doc = json!({"tracks":[{"id":"a","kind":kind}]});
    let view = Viewport {
        width: 1440.,
        height: 900.,
        canvas_scale: 1.,
    };
    let mut motion = crate::workstation::panel_motion::State::default();
    motion.set_all_open(true);
    motion.advance(1.);
    let motion = motion.snapshot();
    let options = Options::default();
    ui.update(
        host,
        Some(&doc),
        &json!({"pointer":[0.,0.]}),
        0.,
        view,
        &motion,
        options,
        Some("a".into()),
        false,
    )?;
    let groups = ui.surface(view, &motion, options)?;
    if !crate::workstation::plugin_surface::valid(&json!({"groups":groups})) {
        return Err("Invalid insert surface".into());
    }
    let image = &groups[0]["preview_images"][0];
    let token = image["rack_frame"]
        .as_u64()
        .ok_or("Expected panel in bottom insert surface")?;
    let mut pixels = vec![0; bytes];
    if !unsafe { ww_panel_copy(token, pixels.as_mut_ptr(), pixels.len()) }
        || !pixels.iter().any(|&p| p != 0)
    {
        return Err("Empty rack image".into());
    }
    if let Some(path) = std::env::var_os("MIRROR_PANEL_CAPTURE") {
        std::fs::write(path, pixels).map_err(|e| e.to_string())?;
    }
    let r: [f64; 4] = serde_json::from_value(image["rect"].clone()).map_err(|e| e.to_string())?;
    let (x, y) = if hy {
        (508. / 1440., 206.)
    } else if color {
        (438. / 1200., 123.)
    } else if star {
        (127. / 1040., 143.)
    } else {
        (315. / 1144., 111.)
    };
    for (y, down) in [(y, true), (y - 29., true), (y - 29., false)] {
        let point = [r[0] + x * r[2], r[1] + y * r[3] / dimensions(false, key)[1]];
        ui.update(
            host,
            Some(&doc),
            &json!({"pointer":point,"left":down}),
            0.,
            view,
            &motion,
            options,
            Some("a".into()),
            false,
        )?;
        if let Some(e) = ui.error.take() {
            return Err(e);
        }
    }
    let changed = host.workstation.with(|s| Ok(s.plugins.status()))?;
    if changed["inserts"][0]["inline_parameters"] == item["inline_parameters"] {
        return Err(format!(
            "Rack knob drag did not change first insert at {r:?} (clip {})",
            groups[0]["clip"]
        ));
    }
    if changed["inserts"][1]["inline_parameters"] != status["inserts"][1]["inline_parameters"]
        || changed["inserts"][0]["editor_open"] == true
    {
        return Err("Unexpected edit to second insert or floating editor".into());
    }
    let live = host.workstation.with(|s| {
        let rate = s.plugins.status()["sample_rate"].as_f64().unwrap_or(48000.) as u32;
        s.plugins
            .command(&json!({"op":"prepare_rate","sample_rate":rate}))?;
        let mut pcm = vec![[0.4, 0.4]; 512];
        s.plugins.process_clocked(
            "a",
            &mut pcm,
            rate,
            0,
            [120., 0., 4., 4.],
            &[0.; 128],
            Some(crate::workstation::render_clock::Sequence {
                generation: 0,
                frame: 0,
            }),
        )?;
        s.plugins.command(&json!({"op":"tick"}))
    })?;
    if live["inserts"][0][meter_key]["levels"][0]
        .as_f64()
        .unwrap_or(0.)
        <= 0.
    {
        return Err(format!(
            "Missing input reading {:?}",
            live["inserts"][0][meter_key]
        ));
    }
    ui.refresh(live);
    let mut motion = motion;
    for extent in [0.75, 1., 0.] {
        motion.fullscreen[1] = extent;
        ui.update(
            host,
            Some(&doc),
            &json!({"pointer":[0.,0.]}),
            0.,
            view,
            &motion,
            options,
            Some("a".into()),
            false,
        )?;
        let groups = ui.surface(view, &motion, options)?;
        let image = &groups[0]["preview_images"][0];
        let mut pixels = vec![
            0;
            if extent > 0. {
                if hy || color {
                    1440 * 980 * 4
                } else if star {
                    1040 * 660 * 4
                } else {
                    1200 * 820 * 4
                }
            } else {
                bytes
            }
        ];
        if image["rack_full"] != (extent > 0.)
            || !unsafe {
                ww_panel_copy(
                    image["rack_frame"].as_u64().unwrap_or(0),
                    pixels.as_mut_ptr(),
                    pixels.len(),
                )
            }
            || !pixels.iter().any(|&v| v != 0)
        {
            return Err(format!("Bad panel at {extent}"));
        }
    }
    Ok(())
}
