//! Shared Sample Galaxy view and input state. This ports Cardinal's camera,
//! logarithmic sample arms, particle attributes and display layout. File scans,
//! audio decoding and audition remain with the existing library/audio owners.
use serde_json::{Value, json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

pub(crate) const KINDS: [&str; 5] = ["DRUMS", "BASS", "VOCALS", "MELODIC", "FX"];
const COLORS: [[f32; 3]; 5] = [
    [0.68, 0.82, 1.00], [0.44, 0.60, 0.95], [1.00, 0.98, 0.94],
    [0.78, 0.85, 1.00], [0.72, 0.68, 0.91],
];
const WHITE: [f64; 4] = [0.96, 0.97, 1., 0.94];
const DIM: [f64; 4] = [0.57, 0.64, 0.76, 0.68];
const BORDER: [f64; 4] = [0.52, 0.64, 0.83, 0.30];
const ACCENT: [f64; 4] = [0.30, 0.49, 0.78, 0.72];

/// Cardinal's interleaved instance layout: 3+3+4+4 floats, 56 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Particle {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub style: [f32; 4],
    pub detail: [f32; 4],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Frame {
    pub active: bool,
    pub size: [f32; 2],
    /// yaw, pitch, zoom, rotation, in the reference shader's convention.
    pub camera: [f32; 4],
    pub offset: [f32; 2],
    pub clip: [f32; 4],
    pub progress: f32,
    pub time: f32,
    pub samples: Vec<Particle>,
}

fn presentation() -> &'static Mutex<Frame> {
    static FRAME: OnceLock<Mutex<Frame>> = OnceLock::new();
    FRAME.get_or_init(|| Mutex::new(Frame::default()))
}

/// Publication is a presentation-thread operation, never an audio callback.
pub(crate) fn publish(frame: Frame) {
    if let Ok(mut current) = presentation().lock() { *current = frame; }
}

pub(crate) fn presented() -> Frame {
    presentation().lock().map(|frame| frame.clone()).unwrap_or_default()
}

/// Exact C++ reference payload generated offline. Decode explicitly instead
/// of relying on byte-array alignment or the host machine's endianness.
pub(crate) fn ambient_particles() -> &'static [Particle] {
    static PARTICLES: OnceLock<Vec<Particle>> = OnceLock::new();
    PARTICLES.get_or_init(|| {
        let bytes = include_bytes!("../Procedures/Assets/SampleGalaxy/ambient.bin");
        assert_eq!(bytes.len(), 42_000 * 56, "Sample Galaxy reference particle count");
        bytes.chunks_exact(56).map(|record| {
            let f: [f32; 14] = std::array::from_fn(|i| f32::from_le_bytes(record[i * 4..i * 4 + 4].try_into().unwrap()));
            Particle { position: [f[0], f[1], f[2]], color: [f[3], f[4], f[5]],
                style: [f[6], f[7], f[8], f[9]], detail: [f[10], f[11], f[12], f[13]] }
        }).collect()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    Audition(String),
    StopAudition,
    RecordNote,
    SelectInput,
}

#[derive(Clone, Debug)]
struct Sample {
    path: String,
    name: String,
    duration: f32,
    kind: usize,
    confidence: f32,
    low_ratio: f32,
    position: [f32; 3],
    waveform_columns: Option<(f32, Vec<[f32; 2]>)>,
}

pub(crate) struct State {
    target: bool,
    progress: f32,
    direction: u8,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    rotation: f32,
    elapsed: f64,
    samples: Vec<Sample>,
    catalog: Vec<Value>,
    tags: BTreeMap<String, usize>,
    selected: Option<usize>,
    hovered: Option<usize>,
    filter: Option<usize>,
    list_scroll: usize,
    pub sidebar_open: bool,
    sidebar: Option<[f64; 4]>,
    canvas: Option<[f64; 4]>,
    left: bool,
    right: bool,
    space: bool,
    navigation: bool,
    numbers: [bool; 5],
    record: bool,
    dragging: bool,
    press_ui: bool,
    pressed_at: [f64; 2],
    last_pointer: [f64; 2],
    menu: Option<([f64; 2], usize, bool)>,
    toast: String,
    toast_until: f64,
    loading: bool,
    load_progress: [usize; 2],
    audition_path: Option<String>,
    audition_level: f32,
    audio_online: bool,
    input_number: usize,
    recording: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            target: false, progress: 0., direction: 2, yaw: -0.15, pitch: 0.68,
            zoom: 11.5, rotation: 0., elapsed: 0., samples: vec![], catalog: vec![],
            tags: BTreeMap::new(), selected: None, hovered: None, filter: None,
            list_scroll: 0, sidebar_open: true, sidebar: None, canvas: None,
            left: false, right: false, space: false, navigation: false,
            numbers: [false; 5], record: false, dragging: false, press_ui: false,
            pressed_at: [0.; 2], last_pointer: [0.; 2], menu: None,
            toast: "DROP AUDIO ANYWHERE TO CREATE A STAR".into(), toast_until: 0.,
            loading: false, load_progress: [0; 2], audition_path: None, audition_level: 0.,
            audio_online: false, input_number: 1, recording: false,
        }
    }
}

/// The same five logarithmic ridges are used by samples, labels and shaders.
pub(crate) fn arm_position(t: f32, arm: usize, offset: f32, y: f32) -> [f32; 3] {
    let radius = 0.36 + t * 5.28;
    let phase = arm.min(4) as f32 * (std::f32::consts::TAU / 5.)
        + (radius.max(0.36) / 0.36).ln() / (21. * std::f32::consts::PI / 180.).tan()
        + 0.035 * (radius * 5.1).sin() + 0.016 * (radius * 12.7).sin() + offset;
    [radius * phase.cos(), y, radius * phase.sin()]
}

fn finite(value: &Value, fallback: f32) -> f32 {
    value.as_f64().filter(|n| n.is_finite()).map(|n| n as f32)
        .filter(|n| n.is_finite()).unwrap_or(fallback)
}

/// Metadata producers can supply Cardinal's decoded features and explicit kind.
/// Until analysis is available the filename score is used; no PCM work runs here.
fn classification(value: &Value, name: &str, duration: f32) -> (usize, f32) {
    if let Some(kind) = value["galaxy_kind"].as_u64().or(value["kind"].as_u64()).filter(|n| *n < 5) {
        return (kind as usize, finite(&value["features"]["confidence"], 1.).clamp(0., 1.));
    }
    let name = name.to_lowercase();
    let f = &value["features"];
    let transient = finite(&f["transient"], 0.);
    let low = finite(&f["lowRatio"], finite(&f["low_ratio"], 0.));
    let centroid = finite(&f["centroid"], 0.);
    let zcr = finite(&f["zcr"], 0.);
    let words: [&[&str]; 5] = [
        &["kick", "snare", "clap", "hat", "drum", "perc", "rim", "tom"],
        &["bass", "808", "sub"], &["vox", "vocal", "voice", "chant", "acapella"],
        &["pad", "lead", "keys", "piano", "guitar", "synth", "arp", "chord", "melody"],
        &["fx", "riser", "impact", "sweep", "noise", "foley", "texture"],
    ];
    let mut scores = words.map(|hints| if hints.iter().any(|hint| name.contains(hint)) { 5. } else { 0. });
    scores[0] += (transient * 1.8).clamp(0., 3.) + if duration < 1.2 { 1.3 } else { 0. };
    scores[1] += low * 4.5 + if centroid < 650. { 1. } else { 0. };
    scores[2] += if centroid > 500. && centroid < 3200. { 1.2 } else { 0. }
        + if zcr > 0.03 && zcr < 0.18 { 0.8 } else { 0. };
    scores[3] += if transient < 1.3 { 1. } else { 0. } + if duration > 1. { 0.8 } else { 0. };
    scores[4] += if zcr > 0.15 { 1.2 } else { 0. } + if centroid > 3500. { 1.2 } else { 0. };
    let mut best = 0;
    for i in 1..5 { if scores[i] > scores[best] { best = i; } }
    let second = (0..5).filter(|i| *i != best).map(|i| scores[i]).fold(f32::NEG_INFINITY, f32::max);
    (best, (0.52 + (scores[best] - second) * 0.09).clamp(0.52, 0.96))
}

impl Frame {
    pub(crate) fn revealed_rect(&self)->[f32;4] {
        let [x,y,w,h]=self.clip;
        let [dx,dy]=self.offset;
        [x+dx.max(0.),y+dy.max(0.),(w-dx.abs()).max(0.),(h-dy.abs()).max(0.)]
    }
}
impl State {
    pub(crate) fn open(&mut self, direction: u8) { self.target = true; self.direction = direction.min(3); }
    pub(crate) fn close(&mut self) { self.target = false; self.dragging = false; self.menu = None; self.audition_path = None; }
    pub(crate) fn toggle(&mut self) { if self.target { self.close(); } else { self.open(2); } }
    pub(crate) fn active(&self) -> bool { self.target || self.progress > 0.001 }
    pub(crate) fn target_active(&self) -> bool { self.target }
    pub(crate) fn reset_camera(&mut self) { self.yaw = -0.15; self.pitch = 0.68; self.zoom = 11.5; }
    pub(crate) fn section_layout(&mut self, [width,height]:[f64;2]) {
        let sidebar=(width*0.23).min(320.);
        self.set_layout([0.,0.,width,height],Some([0.,0.,sidebar,height]));
    }
    pub(crate) fn set_layout(&mut self, canvas: [f64; 4], sidebar: Option<[f64; 4]>) {
        self.canvas = valid_rect(canvas);
        self.sidebar = sidebar.and_then(valid_rect);
    }
    pub(crate) fn set_audio_status(&mut self, online: bool, path: Option<&str>, level: f32, recording: bool, input: usize) {
        self.audio_online = online;
        self.audition_path = path.map(str::to_owned);
        self.audition_level = if level.is_finite() { level.clamp(0., 1.) } else { 0. };
        self.recording = recording;
        self.input_number = input.max(1);
    }
    pub(crate) fn set_loading(&mut self, loading: bool) {
        if loading && !self.loading { self.notice("INDEXING SAMPLE LIBRARY IN BACKGROUND"); }
        self.loading = loading;
    }
    pub(crate) fn set_loading_progress(&mut self, processed: usize, total: usize) { self.load_progress = [processed.min(total), total]; }
    pub(crate) fn notice(&mut self, text: impl Into<String>) { self.toast = text.into(); self.toast_until = self.elapsed + 3.; }

    pub(crate) fn sync_library(&mut self, entries: &[Value]) {
        if self.catalog == entries { return; }
        let selected = self.selected.and_then(|i| self.samples.get(i)).map(|s| s.path.clone());
        self.catalog = entries.to_vec();
        self.samples = entries.iter().filter(|v| v["path"].is_string()
            && (v["format"] == "WAV" || v["format"].is_null()))
            .take(100_000).map(|v| {
                let path = v["path"].as_str().unwrap().to_owned();
                let name = v["name"].as_str().unwrap_or(&path).to_owned();
                let duration = finite(&v["duration"], finite(&v["duration_seconds"], 0.)).max(0.);
                let (kind, confidence) = classification(v, &name, duration);
                let tagged = self.tags.get(&path).copied();
                let waveform_columns = v["waveform_columns"]["width"].as_f64()
                    .filter(|w| w.is_finite() && *w > 0. && *w <= 32768.)
                    .zip(v["waveform_columns"]["columns"].as_array())
                    .map(|(width, columns)| (width as f32, columns.iter().take(10924)
                        .filter_map(|v| serde_json::from_value::<[f32; 2]>(v.clone()).ok())
                        .filter(|v| v.iter().all(|n| n.is_finite()) && v[0] >= 0. && v[0] < width as f32)
                        .collect()));
                Sample { path, name, duration, kind: tagged.unwrap_or(kind),
                    confidence: if tagged.is_some() { 1. } else { confidence },
                    low_ratio: finite(&v["features"]["lowRatio"], finite(&v["features"]["low_ratio"], 0.)),
                    position: [0.; 3], waveform_columns }
            }).collect();
        self.selected = selected.and_then(|path| self.samples.iter().position(|s| s.path == path));
        self.hovered = None;
        self.menu = None;
        self.position_samples();
    }

    fn position_samples(&mut self) {
        let mut ordinals = [0usize; 5];
        for sample in &mut self.samples {
            let n = ordinals[sample.kind]; ordinals[sample.kind] += 1;
            let sequence = (n as f32 * 0.381966 + 0.17) % 1.;
            sample.position = arm_position(0.31 + sequence * 0.62, sample.kind,
                ((n % 5) as f32 - 2.) * 0.018, 0.075 * (n as f32 * 1.7).sin());
        }
    }

    fn offsets(&self, width: f64, height: f64) -> [f32; 2] {
        let p = self.progress;
        let remaining = 1. - p * p * p * (p * (p * 6. - 15.) + 10.);
        match self.direction { 0 => [-remaining * width as f32, 0.],
            1 => [remaining * width as f32, 0.], 2 => [0., -remaining * height as f32],
            _ => [0., remaining * height as f32] }
    }

    pub(crate) fn project(&self, position: [f32; 3], width: f64, height: f64) -> Option<[f64; 3]> {
        let (sr, cr) = self.rotation.sin_cos();
        let rotated = [cr * position[0] - sr * position[2], position[1], sr * position[0] + cr * position[2]];
        let (sy, cy) = self.yaw.sin_cos(); let (sp, cp) = self.pitch.sin_cos();
        let qx = cy * rotated[0] + sy * rotated[2];
        let z = -sy * rotated[0] + cy * rotated[2];
        let yy = cp * rotated[1] - sp * z;
        let qz = sp * rotated[1] + cp * z - self.zoom;
        if qz >= -0.1 { return None; }
        let offset = self.offsets(width, height);
        let (wf, hf) = (width as f32, height as f32);
        let x = (wf * 0.5 + (qx * 2.45 / (wf / hf) / -qz) * wf * 0.5 + offset[0]) as f64;
        let y = (hf * 0.5 - (yy * 2.45 / -qz) * hf * 0.5 + offset[1]) as f64;
        (x > -64. && x < width + 64. && y > -64. && y < height + 64.).then_some([x, y, -qz as f64])
    }

    fn pick(&self, point: [f64; 2], width: f64, height: f64) -> Option<usize> {
        let mut distance = 28_f64.powi(2); let mut found = None;
        for (i, sample) in self.samples.iter().enumerate() {
            if let Some(p) = self.project(sample.position, width, height) {
                let d = (p[0] - point[0]).powi(2) + (p[1] - point[1]).powi(2);
                if d < distance { distance = d; found = Some(i); }
            }
        }
        found
    }

    fn audition(&self) -> Option<Action> { self.selected.and_then(|i| self.samples.get(i)).map(|s| Action::Audition(s.path.clone())) }
    /// The analysis worker samples the first source channel at these exact
    /// three-pixel columns; no reduced envelope is substituted for this view.
    pub(crate) fn waveform_request(&self) -> Option<(String, f32)> {
        if !self.active() || !self.sidebar_open { return None; }
        let sample = self.samples.get(self.selected?)?;
        let panel = self.sidebar?;
        Some((sample.path.clone(), (panel[2] as f32 - 44.).max(1.)))
    }
    fn tag(&mut self, kind: usize) {
        if let Some(sample) = self.selected.and_then(|i| self.samples.get_mut(i)) {
            sample.kind = kind; sample.confidence = 1.; self.tags.insert(sample.path.clone(), kind);
            self.notice(format!("MOVED TO {}", KINDS[kind])); self.position_samples();
        }
    }

    /// Preserve complete clicks delivered between two presentation frames.
    pub(crate) fn update_packet(&mut self,input:&Value,width:f64,height:f64,dt:f64)->Option<Action>{
        let mut action=None;
        for sample in input["transport_pointer_events"].as_array().into_iter().flatten().take(16){
            let mut event=input.clone();event["pointer"]=sample["pointer"].clone();event["left"]=sample["left"].clone();
            // Pointer edges may share one scroll snapshot; apply that delta
            // only in the final update, never once for each replayed edge.
            event["wheel"]=json!([0.,0.]);event["scroll"]=json!(0.);
            if let Ok(point)=serde_json::from_value::<[f64;2]>(event["pointer"].clone()){
                let canvas=self.canvas.unwrap_or([0.,0.,width,height]);
                event["blocked"]=json!(!inside(canvas,point)&&!self.sidebar.is_some_and(|r|inside(r,point)));
            }
            if let Some(next)=self.update(&event,width,height,0.){action=Some(next);}
        }
        self.update(input,width,height,dt).or(action)
    }

    /// Input is a shared, already-normalized logical-pixel snapshot. The module
    /// returns commands; it never plays audio, opens files or changes transport.
    pub(crate) fn update(&mut self, input: &Value, width: f64, height: f64, dt: f64) -> Option<Action> {
        let [width, height] = dimensions(width, height);
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        self.elapsed += dt;
        let left = input["left"] == true; let right = input["right"] == true;
        let pressed = left && !self.left; let released = !left && self.left;
        let space = input["space"] == true;
        let navigation = input["shift"] == true && (input["up"] == true || input["down"] == true);
        let mut action = None;
        if navigation && !self.navigation && input["navigation_allowed"] != false {
            if input["up"] == true && !self.active() { self.open(2); }
            else if input["down"] == true && self.active() { self.close(); action = Some(Action::StopAudition); }
        }
        self.navigation = navigation;
        self.progress = (self.progress + if self.target { dt as f32 * 2. } else { -dt as f32 * 2. }).clamp(0., 1.);
        if self.active() { self.rotation = (self.rotation - dt as f32 * 0.012) % std::f32::consts::TAU; }
        if input["sidebar"].is_array() { self.sidebar = serde_json::from_value(input["sidebar"].clone()).ok().and_then(valid_rect); }
        if input["canvas"].is_array() { self.canvas = serde_json::from_value(input["canvas"].clone()).ok().and_then(valid_rect); }
        if input["reset"] == true { self.reset_camera(); }
        if let Some(shown) = input["sidebar_open"].as_bool() { self.sidebar_open = shown; }
        let pointer = serde_json::from_value::<[f64; 2]>(input["pointer"].clone()).ok().filter(|p| p.iter().all(|v| v.is_finite()));
        if self.target && self.progress >= 0.98 {
            if space && !self.space { action = self.audition(); }
            let record = input["record"] == true;
            if record && !self.record { action = Some(Action::RecordNote); } self.record = record;
            for i in 0..5 {
                let down = input["numbers"][i] == true || input["number"].as_u64() == Some(i as u64 + 1);
                if down && !self.numbers[i] { self.tag(i); } self.numbers[i] = down;
            }
            if let Some(point) = pointer {
                let sidebar = self.sidebar.filter(|r| self.sidebar_open && inside(*r, point));
                let over_ui = sidebar.is_some() || self.menu.is_some() || input["blocked"] == true;
                self.hovered = if over_ui { None } else { self.pick(point, width, height) };
                let scroll = finite(&input["wheel"][1], finite(&input["scroll"], 0.));
                if scroll != 0. {
                    if let Some(panel) = sidebar {
                        let count = self.samples.iter().filter(|s| self.filter.is_none_or(|kind| kind == s.kind)).count();
                        let rows = ((panel[3] - 380.) / 30.).max(1.) as usize;
                        self.list_scroll = (self.list_scroll as isize - scroll.round() as isize).clamp(0, count.saturating_sub(rows) as isize) as usize;
                    } else if !over_ui { self.zoom = (self.zoom - scroll * 0.45).clamp(5., 18.); }
                }
                if right && !self.right {
                    self.menu = self.hovered.map(|i| { self.selected = Some(i); (point, i, false) });
                }
                if pressed {
                    self.pressed_at = point; self.last_pointer = point;
                    let canvas = self.canvas.unwrap_or([0., 0., width, height]);
                    let record = [canvas[0] + 26., 68., 292., 30.];
                    self.press_ui = over_ui || inside(record, point);
                    self.dragging = !self.press_ui;
                }
                if self.dragging && left {
                    self.yaw += ((point[0] - self.last_pointer[0]) * 0.006) as f32;
                    self.pitch = (self.pitch + ((point[1] - self.last_pointer[1]) * 0.006) as f32).clamp(-1.35, 1.35);
                    self.last_pointer = point;
                }
                if released {
                    if (point[0] - self.pressed_at[0]).abs() < 4. && (point[1] - self.pressed_at[1]).abs() < 4. {
                        let handled = self.menu_click(point, width, height);
                        if !handled {
                            if let Some(panel) = sidebar { action = self.sidebar_click(panel, point); }
                            else {
                                let canvas = self.canvas.unwrap_or([0., 0., width, height]);
                                if inside([canvas[0] + 26., 68., 154., 30.], point) { action = Some(Action::RecordNote); }
                                else if inside([canvas[0] + 192., 68., 126., 30.], point) { action = Some(Action::SelectInput); }
                                else if !self.press_ui { if let Some(i) = self.pick(point, width, height) { self.selected = Some(i); action = self.audition(); } }
                            }
                        }
                    }
                    self.dragging = false; self.press_ui = false;
                }
            } else { self.hovered = None; self.dragging = false; self.press_ui = false; }
        } else { self.dragging = false; self.hovered = None; }
        self.left = left; self.right = right; self.space = space;
        action
    }

    fn menu_rect(&self, width: f64, height: f64) -> Option<[f64; 4]> {
        let (p, _, expanded) = self.menu?; let h = if expanded { 238. } else { 74. };
        Some([p[0].clamp(12., (width - 216.).max(12.)), p[1].clamp(72., (height - h - 12.).max(72.)), 204., h])
    }
    fn menu_click(&mut self, p: [f64; 2], width: f64, height: f64) -> bool {
        let Some([x, y, w, _]) = self.menu_rect(width, height) else { return false; };
        if inside([x + 8., y + 34., w - 16., 30.], p) { self.menu.as_mut().unwrap().2 = true; return true; }
        if self.menu.is_some_and(|m| m.2) {
            for kind in 0..5 { if inside([x + 8., y + 92. + kind as f64 * 28., w - 16., 25.], p) {
                self.selected = self.menu.map(|m| m.1); self.tag(kind); self.menu = None;
                return true;
            } }
        }
        self.menu = None; true
    }
    fn sidebar_click(&mut self, panel: [f64; 4], p: [f64; 2]) -> Option<Action> {
        let [x, y, w, h] = panel; let inner = (w as f32 - 44.).max(1.) as f64; let filter_width = ((inner - 20.) / 6.).max(24.);
        for i in 0usize..6 { if inside([x + 22. + i as f64 * (filter_width + 4.), y + 72., filter_width, 28.], p) {
            self.filter = i.checked_sub(1); self.list_scroll = 0; return None;
        } }
        let bottom = y + h - if self.selected.is_some() { 238. } else { 34. };
        let mut row_y = y + 116.;
        for (i, _) in self.samples.iter().enumerate().filter(|(_, s)| self.filter.is_none_or(|kind| kind == s.kind)).skip(self.list_scroll) {
            if row_y + 28. > bottom { break; }
            if inside([x + 22., row_y, inner, 28.], p) { self.selected = Some(i); return self.audition(); }
            row_y += 30.;
        }
        if self.selected.is_some() {
            let top = y + h - 220.;
            if inside([x + 22., top + 118., 72., 30.], p) { return self.audition(); }
            let tag_width = ((inner - 16.) / 5.).max(34.);
            for i in 0..5 { if inside([x + 22. + i as f64 * (tag_width + 4.), top + 162., tag_width, 28.], p) { self.tag(i); break; } }
        }
        None
    }

    pub(crate) fn frame(&self, width: f64, height: f64) -> Frame {
        let [width, height] = dimensions(width, height);
        let offset = self.offsets(width, height);
        Frame { active: self.active(), size: [width as f32, height as f32],
            camera: [self.yaw, self.pitch, self.zoom, self.rotation], offset,
            clip: self.canvas.unwrap_or([0., 0., width, height]).map(|v| v as f32),
            progress: self.progress, time: self.elapsed as f32,
            samples: self.samples.iter().enumerate().map(|(i, sample)| {
                let selected = self.selected == Some(i);
                let playing = self.audition_path.as_deref() == Some(sample.path.as_str());
                Particle { position: sample.position, color: COLORS[sample.kind],
                    style: [18. + (sample.duration * 0.45).min(8.), i as f32 * 0.173 + 0.31,
                        if selected { 5. } else { 4. }, if selected { 1. } else { 0.82 }],
                    detail: [sample.kind as f32, if selected && playing { self.audition_level } else { 0. }, sample.low_ratio, sample.duration] }
            }).collect() }
    }

    pub(crate) fn overlay(&self, width: f64, height: f64) -> Value {
        if !self.active() { return json!({"groups": []}); }
        let [width, height] = dimensions(width, height);
        let canvas = self.canvas.unwrap_or([0., 0., width, height]);
        let offset = self.offsets(width, height).map(|v| v as f64);
        let mut main = Display::default();
        main.text(canvas[0] + 26. + offset[0], 26. + offset[1], "SAMPLE GALAXY", WHITE, 1.35);
        main.text(canvas[0] + 27. + offset[0], 47. + offset[1], "LOCAL AUDIO CONSTELLATION", DIM, 0.78);
        main.text(canvas[0] + canvas[2] - 188. + offset[0], 28. + offset[1],
            if self.loading { format!("INDEXING {} / {}", self.load_progress[0], self.load_progress[1]) } else { format!("{} STARS", self.samples.len()) }, WHITE, 0.96);
        main.text(canvas[0] + canvas[2] - 188. + offset[0], 48. + offset[1],
            if self.audio_online { "JACK ONLINE" } else { "JACK OFFLINE" }, if self.audio_online { [0.70, 0.84, 1., 0.84] } else { DIM }, 0.74);
        let record = [canvas[0] + 26. + offset[0], 68. + offset[1], 154., 30.];
        main.face(record, if self.recording { [0.65, 0.12, 0.08, 0.9] } else { [0.30, 0.49, 0.78, 0.38] });
        main.text(record[0] + 10., record[1] + 9., if self.recording { "STOP + SAVE  [R]" } else { "RECORD NOTE  [R]" }, WHITE, 0.76);
        main.face([record[0] + 166., record[1], 126., 30.], [0.30, 0.49, 0.78, 0.38]);
        main.text(record[0] + 176., record[1] + 9., format!("INPUT {}", self.input_number), WHITE, 0.76);
        for (kind, name) in KINDS.iter().enumerate() {
            if let Some(point) = self.project(arm_position(0.73, kind, 0., 0.), width, height) {
                main.text(point[0] - 28., point[1] - 5., *name, [0.78, 0.85, 0.96, 0.48], 0.82);
            }
        }
        if self.elapsed < self.toast_until { main.text(width * 0.5 - self.toast.chars().count() as f64 * 3., 116. + offset[1], &self.toast, WHITE, 1.); }
        let help = ["SHIFT+RIGHT  RETURN TO TIMELINE", "SHIFT+LEFT  RETURN TO TIMELINE", "SHIFT+DOWN  RETURN TO TIMELINE", "SHIFT+UP  RETURN TO TIMELINE"];
        main.text(width - 330. + offset[0], height - 24. + offset[1], help[self.direction as usize], DIM, 0.76);
        let panel = self.sidebar.filter(|_| self.sidebar_open).map(|panel| self.sidebar_display(panel));
        if let Some([x, y, w, h]) = self.menu_rect(width, height) {
            let mut menu = Display::default();
            menu.face([x, y, w, h], [0.018, 0.027, 0.047, 0.98]);
            menu.face([x, y - 0.5, w, 1.], BORDER); menu.face([x, y + h - 0.5, w, 1.], BORDER);
            if let Some((_, i, expanded)) = self.menu { if let Some(sample) = self.samples.get(i) {
                menu.text(x + 10., y + 10., shorten(&sample.name, 25, 22), WHITE, 0.72);
                menu.face([x + 8., y + 34., w - 16., 30.], [0.30, 0.49, 0.78, 0.78]);
                menu.text(x + 20., y + 43., "RELABEL TO HELP", WHITE, 0.76);
                if expanded {
                    menu.text(x + 10., y + 73., "CHOOSE CATEGORY  /  +5", DIM, 0.64);
                    for (kind, name) in KINDS.iter().enumerate() {
                        menu.face([x + 8., y + 92. + kind as f64 * 28., w - 16., 25.], if kind == sample.kind { ACCENT } else { [0.055, 0.075, 0.115, 0.92] });
                        menu.text(x + 18., y + 99. + kind as f64 * 28., *name, if kind == sample.kind { WHITE } else { DIM }, 0.70);
                    }
                }
            } }
            main.faces.extend(menu.faces);
            main.labels.extend(menu.labels);
        }
        // Match Cardinal's stage order: canvas faces, unscissored panel faces,
        // canvas text whose command origins are visible, then panel text. The
        // font pass itself is unscissored; clipping glyphs at the canvas border
        // would cut off text which the original still draws in full.
        let screen = [0., 0., width, height];
        let mut groups = vec![json!({"clip":canvas,"faces":main.faces,"gradients":self.transition_veil(width,height),"labels":[]})];
        if let Some(panel) = &panel { groups.push(json!({"clip":screen,"faces":panel.faces,"labels":[]})); }
        let labels: Vec<_> = main.labels.into_iter().filter(|label| {
            serde_json::from_value::<[f64; 2]>(label["reference_position"].clone()).ok().is_some_and(|p|inside(canvas,p))
        }).collect();
        groups.push(json!({"clip":screen,"faces":[],"labels":labels}));
        if let Some(panel) = panel { groups.push(json!({"clip":screen,"faces":[],"labels":panel.labels})); }
        json!({"groups":groups})
    }

    fn transition_veil(&self, width: f64, height: f64) -> Vec<Value> {
        let p = self.progress.clamp(0., 1.);
        if p <= 0.001 || p >= 0.999 { return Vec::new(); }
        let alpha = (0.70 * (1. - p).powf(0.62) + 0.12 * (p * std::f32::consts::PI).sin()).clamp(0., 0.78);
        let dark = [0., 0., 0.008 * 255., alpha as f64];
        let clear = [0.; 4];
        let offset = self.offsets(width, height);
        let w = width as f32; let h = height as f32;
        let (rect, colors) = match self.direction {
            0 => { let edge=(offset[0]+w).clamp(0.,w); let span=220_f32.min(w-edge);
                ([edge,0.,span,h],[dark,clear,clear,dark]) },
            1 => { let edge=offset[0].clamp(0.,w); let span=220_f32.min(edge);
                ([edge-span,0.,span,h],[clear,dark,dark,clear]) },
            2 => { let edge=(offset[1]+h).clamp(0.,h); let span=220_f32.min(h-edge);
                ([0.,edge,w,span],[dark,dark,clear,clear]) },
            _ => { let edge=offset[1].clamp(0.,h); let span=220_f32.min(edge);
                ([0.,edge-span,w,span],[clear,clear,dark,dark]) },
        };
        if rect[2] <= 0. || rect[3] <= 0. { return Vec::new(); }
        vec![json!({"rect":rect,"colors":colors})]
    }

    fn sidebar_display(&self, panel: [f64; 4]) -> Display {
        let [x, y, w, h] = panel; let inner = (w as f32 - 44.).max(1.) as f64;
        let mut d = Display::default();
        d.text(x + 22., y + 26., "SAMPLE GALAXY", WHITE, 1.10);
        d.text(x + 22., y + 47., if self.loading { format!("{} READY  /  LOADING", self.samples.len()) } else { format!("{} LOCAL SAMPLES", self.samples.len()) }, DIM, 0.76);
        let filter_width = ((inner - 20.) / 6.).max(24.);
        for i in 0usize..6 {
            let bx = x + 22. + i as f64 * (filter_width + 4.); let active = self.filter == i.checked_sub(1);
            if active { d.face([bx, y + 72., filter_width, 28.], ACCENT); }
            let label = if i == 0 { "ALL" } else { &KINDS[i - 1][..3.min(KINDS[i - 1].len())] };
            d.text(bx + 5., y + 80., label, if active { WHITE } else { DIM }, 0.70);
        }
        let top = y + 116.; let bottom = y + h - if self.selected.is_some() { 238. } else { 34. };
        d.face([x + 22., top - 9.5, inner, 1.], BORDER);
        let mut row = top; let mut visible = 0;
        for (i, sample) in self.samples.iter().enumerate().filter(|(_, s)| self.filter.is_none_or(|kind| kind == s.kind)).skip(self.list_scroll) {
            if row + 28. > bottom { break; }
            let selected = self.selected == Some(i);
            if selected { d.face([x + 18., row, inner + 8., 28.], [0.11, 0.20, 0.36, 0.62]); }
            d.text(x + 24., row + 7., shorten(&sample.name, 24, 21), if selected { WHITE } else { DIM }, 0.78);
            let name = KINDS[sample.kind];
            d.text(x + w - 72., row + 7., &name[..name.len().min(3)], if selected { WHITE } else { DIM }, 0.64);
            row += 30.; visible += 1;
        }
        if visible == 0 { d.text(x + 22., top + 12., "DROP WAV / AIFF / FLAC", WHITE, 0.86); d.text(x + 22., top + 34., "A NEW STAR APPEARS HERE", DIM, 0.72); }
        if let Some(sample) = self.selected.and_then(|i| self.samples.get(i)) {
            let top = y + h - 220.;
            d.face([x + 22., top - 10.5, inner, 1.], BORDER);
            d.text(x + 22., top, shorten(&sample.name, 30, 27), WHITE, 0.92);
            d.text(x + 22., top + 24., format!("{}  {:.2} SEC  {}%", KINDS[sample.kind], sample.duration, (sample.confidence * 100.) as i32), DIM, 0.68);
            d.face([x + 22., top + 68.5, inner, 1.], BORDER);
            if let Some((width, columns)) = &sample.waveform_columns { if *width == inner as f32 {
                for [px, peak] in columns {
                    if *peak * 30. < 0.001 { continue; }
                    // Cardinal line() expands a vertical segment by half the
                    // 1.5px thickness on either side of its x coordinate.
                    d.face([x + 22. + *px as f64 - 0.75, top + 69. - *peak as f64 * 15.,
                        1.5, *peak as f64 * 30.], [0.96, 0.56, 0.20, 0.78]);
                }
            } }
            d.face([x + 22., top + 118., 72., 30.], ACCENT); d.text(x + 40., top + 126., "PLAY", WHITE, 0.78);
            let tag_width = ((inner - 16.) / 5.).max(34.);
            for (kind, name) in KINDS.iter().enumerate() {
                let bx = x + 22. + kind as f64 * (tag_width + 4.); let selected = sample.kind == kind;
                if selected { d.face([bx, top + 162., tag_width, 28.], ACCENT); }
                d.text(bx + 5., top + 170., &name[..name.len().min(3)], if selected { WHITE } else { DIM }, 0.66);
            }
        }
        d
    }

    pub(crate) fn status(&self) -> Value {
        json!({"open":self.target,"visible":self.active(),"progress":self.progress,
            "camera":{"yaw":self.yaw,"pitch":self.pitch,"zoom":self.zoom,"rotation":self.rotation},
            "samples":self.samples.len(),"selected":self.selected.and_then(|i|self.samples.get(i)).map(|s|&s.path),
            "hovered":self.hovered.and_then(|i|self.samples.get(i)).map(|s|&s.path),"filter":self.filter,
            "sidebar_open":self.sidebar_open,"loading":self.loading,"classification":"metadata features or filename fallback",
            "labels":"session-only; learned classification and persistence not yet ported"})
    }
}

fn valid_rect(rect: [f64; 4]) -> Option<[f64; 4]> { (rect.iter().all(|v| v.is_finite()) && rect[2] > 0. && rect[3] > 0.).then_some(rect) }
fn inside([x, y, w, h]: [f64; 4], [px, py]: [f64; 2]) -> bool { px >= x && py >= y && px <= x + w && py <= y + h }
fn dimensions(width: f64, height: f64) -> [f64; 2] { [width, height].map(|v| if v.is_finite() { v.clamp(1., 32768.) } else { 1. }) }
fn shorten(text: &str, limit: usize, prefix: usize) -> String { if text.chars().count() > limit { format!("{}...", text.chars().take(prefix).collect::<String>()) } else { text.into() } }

#[derive(Default)]
struct Display { labels: Vec<Value>, faces: Vec<Value> }
impl Display {
    fn text(&mut self, x: f64, y: f64, text: impl AsRef<str>, color: [f64; 4], scale: f64) {
        let requested = (12. * scale).max(8.);
        let reference_size = requested.round();
        // Cardinal's stbtt atlas takes a pixel height; CoreText and the shared
        // baked overlay atlas take em/point sizes. Alegreya Sans has 1000 UPEM
        // and hhea ascent=900, descent=-300, lineGap=0. Preserve the original
        // rounded atlas size, command center and baseline explicitly.
        let size = reference_size * (1000. / 1200.);
        let top = y + (requested - reference_size) * 0.5;
        let baseline = y + requested * 0.5 + reference_size * 0.25;
        // Reference FontDrawCommand multiplies RGB by alpha before submission.
        self.labels.push(json!({"text":text.as_ref(),"rect":[x,top,4096.,reference_size],
            "size":size,"baseline":baseline,"reference_size":reference_size,
            "reference_position":[x,y+requested*0.5],"reference_font":"AlegreyaSans-Regular.ttf",
            "reference_alignment":"left","color":[color[0]*color[3]*255.,color[1]*color[3]*255.,color[2]*color[3]*255.],"alpha":1.}));
    }
    fn face(&mut self, rect: [f64; 4], color: [f64; 4]) { self.faces.push(json!({"rect":rect,"color":[color[0]*255.,color[1]*255.,color[2]*255.],"alpha":color[3]})); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_camera_and_arm_projection_share_particle_coordinates() {
        let mut s = State::default(); s.open(2); s.update(&Value::Null, 1280., 720., 0.5);
        assert_eq!([s.yaw, s.pitch, s.zoom], [-0.15, 0.68, 11.5]);
        let projected = s.project([0.; 3], 1280., 720.).unwrap();
        assert_eq!(projected, [640., 360., 11.5]);
        for kind in 0..5 { let p = arm_position(0.73, kind, 0., 0.); assert!((p[0].hypot(p[2]) - (0.36 + 0.73 * 5.28)).abs() < 1e-5); }
        assert_eq!(std::mem::size_of::<Particle>(), 56);
    }
    #[test]
    fn selection_follows_path_when_library_changes_and_uses_reference_particle_style() {
        let mut s = State::default();
        s.sync_library(&[json!({"path":"/kick.wav","name":"kick.wav","format":"WAV","duration":2.})]);
        s.selected = Some(0);
        s.sync_library(&[json!({"path":"/new.wav","name":"bass.wav","format":"WAV"}), json!({"path":"/kick.wav","name":"kick.wav","format":"WAV","duration":2.})]);
        assert_eq!(s.selected, Some(1));
        let frame = s.frame(1280., 720.);
        for (value, expected) in frame.samples[1].style.into_iter().zip([18.9, 0.483, 5., 1.]) { assert!((value - expected).abs() < 1e-5); }
        assert_eq!(frame.samples[1].detail[0], 0.);
    }
    #[test]
    fn transition_orbit_and_short_click_do_not_confuse_drag_with_audition() {
        let mut s = State::default(); s.open(2);
        s.sync_library(&[json!({"path":"/sample.wav","name":"sample.wav","format":"WAV","galaxy_kind":0})]);
        s.update(&Value::Null, 1280., 720., 0.25);
        assert!((s.frame(1280., 720.).offset[1] + 360.).abs() < 0.001);
        s.update(&Value::Null, 1280., 720., 0.25);
        let point = s.project(s.samples[0].position, 1280., 720.).unwrap();
        assert!(s.update(&json!({"pointer":[point[0],point[1]],"left":true}),1280.,720.,0.).is_none());
        assert_eq!(s.update(&json!({"pointer":[point[0],point[1]],"left":false}),1280.,720.,0.), Some(Action::Audition("/sample.wav".into())));
        s.update(&json!({"pointer":[400.,300.],"left":true}),1280.,720.,0.);
        s.update(&json!({"pointer":[430.,310.],"left":true}),1280.,720.,0.);
        assert!(s.update(&json!({"pointer":[430.,310.],"left":false}),1280.,720.,0.).is_none());
        assert!((s.yaw - 0.03).abs() < 1e-5);
    }
    #[test]
    fn source_cpp_arm_fixtures_and_frozen_population_are_preserved() {
        // Emitted by a standalone C++17 build of the unchanged source formula.
        for (n, expected) in [
            (0, [0.617514729, 0., 2.47751451]),
            (3, [-0.742686033, -0.0694360882, 2.93852305]),
            (11, [-1.01761842, -0.0111748707, 3.04796672]),
        ] {
            let sequence = (n as f32 * 0.381966 + 0.17) % 1.;
            let actual = arm_position(0.31 + sequence * 0.62, 2, ((n % 5) as f32 - 2.) * 0.018,
                0.075 * (n as f32 * 1.7).sin());
            for (a, b) in actual.into_iter().zip(expected) { assert!((a - b).abs() < 2e-6, "{n}: {actual:?}"); }
        }
        let population = ambient_particles();
        assert_eq!(population.len(), 42_000);
        assert_eq!(population.iter().filter(|p| p.style[2] == 6.).count(), 1_479);
        assert_eq!(population.iter().filter(|p| p.style[2] == 10.).count(), 47);
        assert!(population.iter().all(|p| p.position.iter().chain(&p.color).chain(&p.style).chain(&p.detail).all(|n| n.is_finite())));
    }
    #[test]
    fn text_retains_source_pixel_height_command_center_and_baseline() {
        let mut d = Display::default(); d.text(26., 26., "SAMPLE GALAXY", WHITE, 1.35);
        let label = &d.labels[0];
        assert_eq!(label["reference_size"], 16.);
        assert!((label["size"].as_f64().unwrap() - 40. / 3.).abs() < 1e-10);
        assert!((label["reference_position"][1].as_f64().unwrap() - 34.1).abs() < 1e-10);
        assert!((label["baseline"].as_f64().unwrap() - 38.1).abs() < 1e-10);
        assert!((label["rect"][1].as_f64().unwrap() - 26.1).abs() < 1e-10);
    }
    #[test]
    fn selected_waveform_requires_exact_requested_column_width() {
        let mut s = State::default(); s.open(2); s.set_layout([300.,0.,980.,720.],Some([0.,0.,300.,720.]));
        s.sync_library(&[json!({"path":"/a.wav","name":"a.wav","format":"WAV","waveform_columns":{"width":256.,"columns":[[0.,0.5],[3.,0.25]]}})]);
        s.selected = Some(0);
        assert_eq!(s.waveform_request(),Some(("/a.wav".into(),256.)));
        let d = s.sidebar_display([0.,0.,300.,720.]);
        assert!(d.faces.iter().any(|f| f["rect"] == json!([21.25,561.5,1.5,15.])));
        let resized = s.sidebar_display([0.,0.,301.,720.]);
        assert!(!resized.faces.iter().any(|f| f["rect"][2] == 1.5));
    }
    #[test]
    fn source_transition_veil_tracks_all_four_leading_edges() {
        let mut s=State::default();s.progress=0.5;
        for (direction,rect) in [(0,[640.,0.,220.,720.]),(1,[420.,0.,220.,720.]),
            (2,[0.,360.,1280.,220.]),(3,[0.,140.,1280.,220.])] {
            s.direction=direction;let veil=s.transition_veil(1280.,720.);
            assert_eq!(veil.len(),1);assert_eq!(veil[0]["rect"],json!(rect));
            let alpha=(0.70*0.5_f32.powf(0.62)+0.12).clamp(0.,0.78) as f64;
            assert!(veil[0]["colors"].as_array().unwrap().iter().any(|c|(c[3].as_f64().unwrap()-alpha).abs()<1e-7));
        }
        s.progress=1.;assert!(s.transition_veil(1280.,720.).is_empty());
    }
    #[test]
    fn modal_navigation_gate_does_not_stop_an_active_transition() {
        let mut s=State::default();
        s.update(&json!({"shift":true,"up":true,"navigation_allowed":false}),1280.,720.,0.1);
        assert!(!s.active());
        s.open(2);
        s.update(&json!({"navigation_allowed":false}),1280.,720.,0.25);
        assert_eq!(s.progress,0.5);
        s.update(&json!({"shift":true,"down":true,"navigation_allowed":false}),1280.,720.,0.25);
        assert!(s.target_active());assert_eq!(s.progress,1.);
    }
}
