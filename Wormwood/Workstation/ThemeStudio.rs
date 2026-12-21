//! Opt-in, theme-owned appearance layers. Empty documents emit no decorations.
//! All editing, persistence and mesh preparation stay outside audio callbacks.
use super::{panel_layout::Viewport, piano_roll::Input};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, OnceLock};
#[path="StageLightEditor.rs"]
mod stage_lights;
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Panel {
    pub geometry: u8,
    pub surface: u8,
    pub paint_lights: Vec<Value>,
    pub border: f32,
    pub inset: f32,
    pub opacity: f32,
    pub channel: usize,
    pub stripes: u8,
    pub face: f32,
    pub corner: f32,
    pub border_style: u8,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            geometry: 0, surface: 0, paint_lights: Vec::new(),
            border: 0.,
            inset: 0.,
            opacity: 1.,
            channel: 0,
            stripes: 0,
            face: 0.,
            corner: 0.,
            border_style: 0,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Sticker {
    pub name: String,
    pub panel: usize,
    pub anchor: [f32; 2],
    pub offset: [f32; 2],
    pub size: [f32; 2],
    pub rotation: f32,
    pub resize: u8,
    pub channel: usize,
    pub opacity: f32,
    pub depth: f32,
    pub clip: bool,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[usize; 3]>,
    pub face_colors: Vec<[f32; 4]>,
    pub linked_color: bool,
    pub reference_size: [f32; 2],
    pub binding: u8,
    pub response: f32,
    pub group: u8,
}
impl Default for Sticker {
    fn default() -> Self {
        Self {
            name: "Sticker".into(),
            panel: 1,
            anchor: [0., 0.],
            offset: [0., 0.],
            size: [64., 64.],
            rotation: 0.,
            resize: 0,
            channel: 0,
            opacity: 1.,
            depth: 0.001,
            clip: false,
            vertices: Vec::new(),
            triangles: Vec::new(),
            face_colors: Vec::new(),
            linked_color: false,
            reference_size: [1280., 216.],
            binding: 0,
            response: 0.5,
            group: 0,
        }
    }
}
fn primitive(index: usize) -> Sticker {
    let (name, points): (&str, Vec<[f32; 3]>) = match index % 5 {
        0 => ("Rectangle", vec![[-0.5,-0.5,0.], [0.5,-0.5,0.], [0.5,0.5,0.], [-0.5,0.5,0.]]),
        1 => ("Diamond", vec![[0.,-0.5,0.], [0.5,0.,0.], [0.,0.5,0.], [-0.5,0.,0.]]),
        2 => ("Triangle", vec![[0.,-0.5,0.], [0.5,0.5,0.], [-0.5,0.5,0.]]),
        3 => ("Circle", (0..24).map(|i| { let a = i as f32 * std::f32::consts::TAU / 24.; [a.cos()*0.5,a.sin()*0.5,0.] }).collect()),
        _ => ("Hexagon", (0..6).map(|i| { let a = i as f32 * std::f32::consts::TAU / 6.; [a.cos()*0.5,a.sin()*0.5,0.] }).collect()),
    };
    let triangles = (1..points.len()-1).map(|i| [0,i,i+1]).collect();
    Sticker { name: name.into(), vertices: points, triangles, linked_color: true, anchor: [0.5,0.5], ..Sticker::default() }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Design {
    pub version: u32,
    pub palette: [[f32; 3]; 4],
    // Keep undo history in the design, but save into the theme's existing
    // indicator fields, so onboarding and the studio edit the same colors.
    #[serde(skip)]
    indicators: [Option<[u8;3]>;4],
    pub panels: [Panel; 4],
    pub lightbox: Vec<Value>,
    pub stage_enabled: bool,
    pub baked_shading: bool,
    pub stage_ambient: f32,
    pub light_preset: String,
    pub stickers: Vec<Sticker>,
    pub motion: bool,
}
impl Default for Design {
    fn default() -> Self {
        Self {
            version: 1,
            indicators: [None;4],
            palette: [
                [0.9, 0.7, 0.35],
                [0.1, 0.8, 0.9],
                [0.8, 0.2, 0.4],
                [0.9, 0.9, 0.9],
            ],
            panels: std::array::from_fn(|_| Panel::default()),
            lightbox: Vec::new(),
            stage_enabled: true,
            baked_shading: true,
            stage_ambient: 0.16,
            light_preset: String::new(),
            stickers: Vec::new(),
            motion: false,
        }
    }
}
impl Design {
    pub fn has_layers(&self) -> bool {
        !self.stickers.is_empty()
            || self
                .panels
                .iter()
                .any(|p| p.geometry > 0 || p.surface > 0 || p.border > 0. || p.face > 0. || p.stripes > 0)
    }
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v.is_null() {
            return Ok(Self::default());
        }
        let d: Self = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        if d.version != 1 || d.stickers.len() > 64 || d.lightbox.len() > MAX_STAGE_LIGHTS {
            return Err("Unsupported appearance layer version or too many stickers/lights".into());
        }
        let finite = |x: f32| x.is_finite() && x.abs() <= 10000.;
        if d.palette
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || d.panels.iter().any(|p| {
                p.geometry > 2 || p.surface > 12 || p.surface == 9 || p.channel > 3
                    || !finite(p.border)
                    || !(0. ..=32.).contains(&p.border)
                    || !finite(p.inset)
                    || !(0. ..=100.).contains(&p.inset)
                    || !(0. ..=1.).contains(&p.opacity)
                    || !(0. ..=1.).contains(&p.face)
                    || p.stripes > 32
                    || p.border_style > 3
                    || !p.corner.is_finite()
                    || !(0. ..=100.).contains(&p.corner)
            })
        {
            return Err("Invalid panel layer values".into());
        }
        stage_lights::validate_lights(&d.lightbox)?;
        if !d.stage_ambient.is_finite() || !(0. ..=2.).contains(&d.stage_ambient) { return Err("Invalid stage ambient brightness".into()); }
        for s in &d.stickers {
            if s.binding > 4
                || s.group > 15
                || !s.response.is_finite()
                || !(0. ..=1.).contains(&s.response)
                || s.panel > 3
                || s.channel > 3
                || s.resize > 2
                || s.name.len() > 128
                || s.name.chars().any(char::is_control)
                || s.vertices.is_empty()
                || s.triangles.is_empty()
                || (!s.face_colors.is_empty() && s.face_colors.len() != s.triangles.len())
                || s.face_colors
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
                || s.reference_size.iter().any(|v| !v.is_finite() || *v <= 0.)
                || s.vertices.len() > 2048
                || s.triangles.len() > 2048
                || s.triangles.iter().flatten().any(|i| *i >= s.vertices.len())
                || s.vertices
                    .iter()
                    .flatten()
                    .chain(s.anchor.iter())
                    .chain(s.offset.iter())
                    .chain(s.size.iter())
                    .chain([&s.rotation, &s.opacity, &s.depth])
                    .any(|v| !finite(*v))
                || s.size.iter().any(|v| *v <= 0.)
                || s.anchor.iter().any(|v| !(0. ..=1.).contains(v))
                || !(0. ..=1.).contains(&s.opacity)
            {
                return Err("Invalid sticker geometry or placement".into());
            }
        }
        Ok(d)
    }
}
#[derive(Default)]
struct Preview {
    design: Option<Arc<Design>>,
    cached: Arc<Design>,
    cached_revision: Option<u64>,
    bounds: [[f32; 4]; 4],
    activity: [f32; 4],
}
fn shared() -> &'static Mutex<Preview> {
    static S: OnceLock<Mutex<Preview>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Preview::default()))
}
pub(crate) fn activity(transport: &Value, bpm: f64, dt: f64) {
    let rate = transport["sample_rate"]
        .as_f64()
        .filter(|v| *v > 0.)
        .unwrap_or(48000.);
    let seconds = transport["position_frame"].as_f64().unwrap_or(0.) / rate;
    let playing = transport["playing"] == true;
    let recording = transport["recording"] == true;
    let level = transport["visualization"]["monitor_meter_peaks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .fold(0., f64::max)
        .clamp(0., 1.);
    let beat = if playing {
        0.5 + 0.5 * (seconds * bpm / 60. * std::f64::consts::TAU).cos()
    } else {
        0.
    };
    let targets = [
        if playing { 1. } else { 0. },
        if recording { 1. } else { 0. },
        beat,
        level,
    ];
    let a = (1. - (-dt.clamp(0., 0.1) / 0.15).exp()) as f32;
    let mut state = shared().lock().unwrap();
    for (i, target) in targets.into_iter().enumerate() {
        state.activity[i] += (target as f32 - state.activity[i]) * a;
    }
}
pub(crate) fn preview_indicator(i:usize) -> Option<[f32;4]> {
    let [r,g,b] = shared().lock().unwrap().design.as_ref()?.indicators[i]?;
    Some([r as f32/255., g as f32/255., b as f32/255., 1.])
}
pub(crate) fn publish_bounds(bounds: [[f32; 4]; 4]) {
    shared().lock().unwrap().bounds = bounds;
}
pub(crate) fn current(theme: Option<&Value>) -> Arc<Design> {
    let mut state = shared().lock().unwrap();
    if let Some(d) = &state.design {
        return d.clone();
    }
    let revision = super::cardinal_theme::generation();
    if state.cached_revision != Some(revision) {
        state.cached = Arc::new(
            theme
                .and_then(|t| Design::parse(&t["visual_layers"]).ok())
                .unwrap_or_default(),
        );
        state.cached_revision = Some(revision);
    }
    state.cached.clone()
}

#[derive(Default)]
pub(crate) struct Editor {
    pub open: bool,
    light_page: bool,
    light_selected: usize,
    stage: stage_lights::State,
    background_blocks: Vec<super::background::VisualBlock>,
    background_choice: usize,
    design: Design,
    saved: Design,
    selected: usize,
    sticker: Option<usize>,
    down: bool,
    right_down: bool,
    drag: Option<[f64; 2]>,
    undo: Vec<Design>,
    redo: Vec<Design>,
    library: Vec<Sticker>,
    library_index: usize,
    presets: Vec<(String, Design)>,
    preset_index: usize,
    color_channel: Option<usize>,
    original_indicators: [[u8;3];4],
    color_picker: super::theme_picker::Picker,
    pub notice: Option<String>,
    pub save_requested: bool,
    picker: super::file_picker::Picker,
}
impl Editor {
    pub(crate) fn lightbox_capture(view:Viewport)->Value {
        let mut editor=Self::default();
        let root=super::cardinal_theme::root();
        let theme=super::cardinal_theme::selected(&root).ok().flatten();
        editor.begin(theme.as_ref().map(|t|&t.document).unwrap_or(&json!({})));
        editor.light_page=true;editor.stage.popup=!editor.design.lightbox.is_empty();editor.stage.energy=true;
        let result=editor.surface(view);editor.close();result
    }
    pub fn begin(&mut self, theme: &Value) {
        self.design = Design::parse(&theme["visual_layers"]).unwrap_or_default();
        self.color_channel = None;
        self.original_indicators = std::array::from_fn(|i| {
            theme[super::cardinal_theme::INDICATOR_KEYS[i]].as_str()
                .and_then(|s| super::cardinal_theme::color_hex(s).ok())
                .map(|c| std::array::from_fn(|j| (c[j]*255.).round() as u8))
                .unwrap_or(super::cardinal_theme::INDICATOR_DEFAULTS[i])
        });
        self.saved = self.design.clone();
        self.open = true;
        self.light_page=false;self.light_selected=0;self.stage=stage_lights::State::default();self.reload_light_presets();
        self.undo.clear();
        self.redo.clear();
        self.sticker = None;
        self.notice = None;
        self.reload();
        self.reload_presets();
        self.publish();
    }
    pub fn close(&mut self) {
        self.open = false;
        self.drag = None;
        self.picker.close();
        shared().lock().unwrap().design = None;
    }
    pub fn write_theme(&self, document: &mut Value) {
        document["visual_layers"] = self.document();
        for (i, edit) in self.design.indicators.iter().enumerate() {
            if let Some([r,g,b]) = edit {
                document[super::cardinal_theme::INDICATOR_KEYS[i]] =
                    json!(format!("{r:02X}{g:02X}{b:02X}FF"));
            }
        }
    }
    pub fn document(&self) -> Value {
        serde_json::to_value(&self.design).unwrap()
    }
    fn publish(&self) {
        shared().lock().unwrap().design = Some(Arc::new(self.design.clone()));
    }
    fn checkpoint(&mut self) {
        self.undo.push(self.design.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn reload(&mut self) {
        self.library.clear();
        let Some(root) = super::settings::preferences_path()
            .and_then(|p| p.parent().map(|p| p.join("Stickers")))
        else {
            return;
        };
        let _ = std::fs::create_dir_all(&root);
        let Ok(files) = std::fs::read_dir(&root) else {
            return;
        };
        for p in files
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .take(128)
        {
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            if bytes.len() > 262144 {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            let mut d = Design::default();
            if let Ok(s) = serde_json::from_value::<Sticker>(v) {
                d.stickers.push(s);
                if Design::parse(&serde_json::to_value(&d).unwrap()).is_ok() {
                    self.library.push(d.stickers.remove(0));
                }
            }
        }
        self.library.sort_by(|a, b| a.name.cmp(&b.name));
    }
    fn reload_presets(&mut self) {
        self.presets.clear();
        let Some(root) = super::settings::preferences_path()
            .and_then(|p| p.parent().map(|p| p.join("PanelDesigns")))
        else {
            return;
        };
        if let Ok(files) = std::fs::read_dir(root) {
            for p in files.flatten().map(|f| f.path()).take(128) {
                if !p.extension().is_some_and(|e| e == "json") {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&p) else {
                    continue;
                };
                if bytes.len() > 1024 * 1024 {
                    continue;
                }
                if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                    if let Ok(d) = Design::parse(&v) {
                        self.presets.push((
                            p.file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            d,
                        ));
                    }
                }
            }
        }
        self.presets.sort_by(|a, b| a.0.cmp(&b.0));
        self.preset_index = self.preset_index.min(self.presets.len().saturating_sub(1));
    }
    fn save_panel(&mut self) -> Result<(), String> {
        let mut d = Design::default();
        d.palette = self.design.palette;
        d.panels[0] = self.design.panels[self.selected].clone();
        d.stickers = self
            .design
            .stickers
            .iter()
            .filter(|s| s.panel == self.selected)
            .cloned()
            .map(|mut s| {
                s.panel = 0;
                s
            })
            .collect();
        let folder = super::settings::preferences_path()
            .and_then(|p| p.parent().map(|p| p.join("PanelDesigns")))
            .ok_or("Settings unavailable")?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        std::fs::write(
            folder.join(format!("Panel-{stamp}.json")),
            serde_json::to_vec_pretty(&d).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        self.reload_presets();
        Ok(())
    }
    fn buttons(&self, view: Viewport) -> Vec<([f64; 4], String, usize)> {
        let x = (view.width - 340.).max(0.);
        let w = (view.width - 16.).min(324.);
        let mut rows = vec![
            ("Save as new theme".into(), 0),
            ("Cancel".into(), 1),
            ("Undo".into(), 2),
            ("Redo".into(), 3),
            (
                format!(
                    "Panel: {}",
                    ["Top", "Bottom", "Left", "Right"][self.selected]
                ),
                4,
            ),
            ("Deselect sticker".into(), 5),
            (format!("Geometry: {}", ["Original", "Classic", "Porcelain"][self.design.panels[self.selected].geometry as usize]), 60),
            (format!("Surface: {}", ["Original", "Rainbow", "Gem", "Liquid Ink", "Brushed aluminum", "Porcelain", "Amethyst Dye", "Velvet Plum", "Porcelain colored center", "Reserved", "Black Ink", "Classic Painted", "Ruby Dye"][self.design.panels[self.selected].surface as usize]), 61),
        ];
        rows.push(("Stage Light Studio".into(),70));
        rows.push(("Playhead laser color".into(),71));
        rows.push(("Clip overview color".into(),74));
        if let Some(i) = self.sticker {
            let s = &self.design.stickers[i];
            rows.extend([
                (format!("Sticker: {}", s.name), 6),
                (
                    format!(
                        "Anchor: {:.0}, {:.0}",
                        s.anchor[0] * 100.,
                        s.anchor[1] * 100.
                    ),
                    7,
                ),
                (
                    format!(
                        "Resize: {}",
                        ["Keep size", "Scale", "Tile"][s.resize as usize]
                    ),
                    8,
                ),
                (format!("Rotation: {:.0}", s.rotation), 9),
                (format!("Size: {:.0} x {:.0}", s.size[0], s.size[1]), 10),
                (format!("Opacity: {:.0}%", s.opacity * 100.), 11),
                (format!("Palette channel {}", s.channel + 1), 12),
                (format!("Clip to panel: {}", s.clip), 13),
                (format!("Use linked palette: {}", s.linked_color), 16),
                (
                    format!(
                        "Response: {}",
                        ["Static", "Playing", "Recording", "Beat", "Output level"]
                            [s.binding as usize]
                    ),
                    17,
                ),
                (format!("Response amount: {:.0}%", s.response * 100.), 18),
                (format!("Move group: {}", s.group), 19),
                ("Duplicate sticker".into(), 14),
                ("Remove sticker".into(), 15),
            ]);
        }
        rows.extend([
            (format!("Reactive decoration: {}", self.design.motion), 36),
            ("Edit linked channel color".into(), 30),
            (format!("Shape: {}", primitive(self.library_index).name), 35),
            ("Add shape sticker".into(), 31),
            ("Select next sticker".into(), 32),
            (format!("Background block: {}", super::background::entries().get(self.background_choice).map_or("None", |e|e.name.as_str())), 50),
            ("Add background block".into(), 51),
            ("Blend last two blocks".into(), 52),
            ("Adjust last blend amount".into(), 55),
            ("Remove last block".into(), 53),
            ("Save background design".into(), 54),
            ("Save panel design".into(), 40),
            (
                format!(
                    "Choose panel preset: {}",
                    self.presets
                        .get(self.preset_index)
                        .map_or("None", |p| p.0.as_str())
                ),
                41,
            ),
            ("Apply panel preset with current palette".into(), 42),
        ]);
        let h = ((view.height - 100.) / rows.len() as f64).min(31.).max(14.);
        rows.into_iter()
            .enumerate()
            .map(|(i, (s, id))| ([x + 8., 68. + i as f64 * h, w, h - 3.], s, id))
            .collect()
    }
    pub fn update(&mut self, input: &Input, view: Viewport) -> bool {
        if !self.open {
            return false;
        }
        if self.picker.open {
            self.picker.input(&json!({"left":input.left,"pointer":input.pointer,"wheel":input.wheel,"escape":input.escape}),view);
            if let Some((paths, false)) = self.picker.take_selection() {
                let result = (|| -> Result<(), String> {
                    for path in paths {
                        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                        if bytes.len() > 262144 {
                            return Err("Sticker exceeds 256 KiB".into());
                        }
                        let sticker: Sticker =
                            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                        let mut design = Design::default();
                        design.stickers.push(sticker.clone());
                        Design::parse(&serde_json::to_value(design).unwrap())?;
                        let folder = super::settings::preferences_path()
                            .and_then(|p| p.parent().map(|p| p.join("Stickers")))
                            .ok_or("Settings unavailable")?;
                        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                        let target = folder.join(format!(
                            "sticker-{}-{}.json",
                            crate::platform_runtime::process_id(),
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_err(|e| e.to_string())?
                                .as_nanos()
                        ));
                        let mut options = std::fs::OpenOptions::new();
                        options.write(true).create_new(true);
                        use std::io::Write;
                        options
                            .open(target)
                            .and_then(|mut f| f.write_all(&bytes))
                            .map_err(|e| e.to_string())?;
                        self.library.push(sticker);
                    }
                    Ok(())
                })();
                self.notice = Some(match result {
                    Ok(()) => "Imported. Use Add custom sticker.".into(),
                    Err(e) => e,
                });
                self.picker.close();
            }
            return true;
        }
        let pressed = (input.left && !self.down) || (input.right && !self.right_down);
        self.down = input.left;
        self.right_down = input.right;
        if input.escape {
            self.close();
            return true;
        }
        if self.light_page { return self.update_lights(input, view, pressed); }
        let Some(p) = input.pointer else { return true };
        if let Some(channel) = self.color_channel {
            let r = [(view.width - 630.).max(8.), 100., 260., 150.];
            if let Some(c) = self.color_picker.input(p, input.left, pressed, r) {
                if pressed {self.checkpoint();}
                if channel < 4 {
                    self.design.palette[channel] = c.map(|v| v as f32 / 255.);
                } else {
                    self.design.indicators[channel-4] = Some(c);
                }
                self.publish();
            }
            if pressed && !contains([r[0], r[1], r[2], r[3] + 30.], p) {
                self.color_channel = None;
            }
            return true;
        }
        let button = self
            .buttons(view)
            .into_iter()
            .find(|(r, _, _)| contains(*r, p));
        if let Some((_, _, action)) = button {
            if pressed || input.wheel[1] != 0. {
                let d = if input.right || input.wheel[1] < 0. {
                    -1.
                } else {
                    1.
                };
                if !matches!(action, 0..=6 | 30 | 32 | 33 | 71..=74) {
                    self.checkpoint();
                }
                match action {
                    70=>{self.light_page=!self.light_page;self.light_selected=0;self.stage.popup=!self.design.lightbox.is_empty();self.reload_light_presets();},
                    71..=74 => {
                        let i = action - 71;
                        self.color_picker.set(self.design.indicators[i].unwrap_or(self.original_indicators[i]));
                        self.color_channel = Some(4+i);
                    }
                    0 => self.save_requested = true,
                    1 => self.close(),
                    2 => {
                        if let Some(d) = self.undo.pop() {
                            self.redo.push(self.design.clone());
                            self.design = d;
                        }
                    }
                    3 => {
                        if let Some(d) = self.redo.pop() {
                            self.undo.push(self.design.clone());
                            self.design = d;
                        }
                    }
                    4 => {
                        self.selected = (self.selected + 1) % 4;
                        self.sticker = None;
                    }
                    5 => self.sticker = None,
                    17 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].binding =
                                (self.design.stickers[i].binding + 1) % 5;
                        }
                    }
                    18 => {
                        if let Some(i) = self.sticker {
                            let s = &mut self.design.stickers[i];
                            s.response = (s.response + 0.1 * d).clamp(0., 1.);
                        }
                    }
                    19 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].group =
                                (self.design.stickers[i].group + 1) % 16;
                        }
                    }
                    7 => {
                        if let Some(i) = self.sticker {
                            let s = &mut self.design.stickers[i];
                            let k = ((s.anchor[1] * 2.).round() as usize * 3
                                + (s.anchor[0] * 2.).round() as usize
                                + 1)
                                % 9;
                            s.anchor = [(k % 3) as f32 * 0.5, (k / 3) as f32 * 0.5];
                        }
                    }
                    8 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].resize =
                                (self.design.stickers[i].resize + 1) % 3;
                        }
                    }
                    9 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].rotation += 15. * d;
                        }
                    }
                    10 => {
                        if let Some(i) = self.sticker {
                            for v in &mut self.design.stickers[i].size {
                                *v = (*v + 4. * d).clamp(4., 1024.);
                            }
                        }
                    }
                    11 => {
                        if let Some(i) = self.sticker {
                            let s = &mut self.design.stickers[i];
                            s.opacity = (s.opacity + 0.05 * d).clamp(0., 1.);
                        }
                    }
                    12 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].channel =
                                (self.design.stickers[i].channel + 1) % 4;
                        }
                    }
                    13 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].clip ^= true;
                        }
                    }
                    14 => {
                        if let Some(i) = self.sticker {
                            if self.design.stickers.len() < 64 {
                                let mut s = self.design.stickers[i].clone();
                                s.offset[0] += 12.;
                                self.design.stickers.push(s);
                                self.sticker = Some(self.design.stickers.len() - 1);
                            }
                        }
                    }
                    16 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers[i].linked_color ^= true;
                        }
                    }
                    15 => {
                        if let Some(i) = self.sticker {
                            self.design.stickers.remove(i);
                            self.sticker = None;
                        }
                    }
                    27 => {
                        let p = &mut self.design.panels[self.selected];
                        p.corner = (p.corner + 2. * d).clamp(0., 100.);
                    }
                    28 => {
                        let p = &mut self.design.panels[self.selected];
                        p.border_style = (p.border_style + 1) % 4;
                    }
                    29 => {
                        let p = self.design.panels[self.selected].clone();
                        self.design.panels = std::array::from_fn(|_| p.clone());
                    }
                    20 => {
                        let p = &mut self.design.panels[self.selected];
                        p.border = (p.border + d).clamp(0., 32.);
                    }
                    21 => {
                        let p = &mut self.design.panels[self.selected];
                        p.inset = (p.inset + 2. * d).clamp(0., 100.);
                    }
                    22 => {
                        let p = &mut self.design.panels[self.selected];
                        p.opacity = (p.opacity + 0.05 * d).clamp(0., 1.);
                    }
                    23 => {
                        let p = &mut self.design.panels[self.selected];
                        p.channel = (p.channel + 1) % 4;
                    }
                    24 => {
                        let p = &mut self.design.panels[self.selected];
                        p.stripes = (p.stripes as f32 + d).clamp(0., 32.) as u8;
                    }
                    25 => {
                        let p = &mut self.design.panels[self.selected];
                        p.face = (p.face + 0.05 * d).clamp(0., 1.);
                    }
                    26 => self.design.panels[self.selected] = Panel::default(),
                    30 => {
                        let c = if let Some(i) = self.sticker {
                            self.design.stickers[i].channel
                        } else {
                            self.design.panels[self.selected].channel
                        };
                        self.color_picker
                            .set(self.design.palette[c].map(|v| (v * 255.).round() as u8));
                        self.color_channel = Some(c);
                    }
                    31 => {
                        if self.design.stickers.len() < 64 {
                            let mut s = primitive(self.library_index);
                            s.panel = self.selected;
                            let r = shared().lock().unwrap().bounds[self.selected];
                            s.reference_size = [r[2].max(1.), r[3].max(1.)];
                            self.design.stickers.push(s);
                            self.sticker = Some(self.design.stickers.len() - 1);
                        } else { self.notice = Some("Sticker limit reached.".into()); }
                    }
                    32 => {
                        if !self.design.stickers.is_empty() {
                            self.sticker = Some(
                                self.sticker
                                    .map_or(0, |i| (i + 1) % self.design.stickers.len()),
                            );
                            self.selected = self.design.stickers[self.sticker.unwrap()].panel;
                        }
                    }
                    40 => {
                        self.notice = Some(match self.save_panel() {
                            Ok(()) => "Panel design saved.".into(),
                            Err(e) => e,
                        });
                    }
                    41 => {
                        if !self.presets.is_empty() {
                            self.preset_index = (self.preset_index + 1) % self.presets.len();
                        }
                    }
                    42 => {
                        if let Some((_, d)) = self.presets.get(self.preset_index) {
                            let d = d.clone();
                            let incoming = d.stickers.len();
                            let retained = self
                                .design
                                .stickers
                                .iter()
                                .filter(|s| s.panel != self.selected)
                                .count();
                            if retained + incoming <= 64 {
                                self.design.panels[self.selected] = d.panels[0].clone();
                                self.design.stickers.retain(|s| s.panel != self.selected);
                                self.design
                                    .stickers
                                    .extend(d.stickers.into_iter().map(|mut s| {
                                        s.panel = self.selected;
                                        s.group = 0;
                                        s
                                    }));
                                self.sticker = None;
                            } else {
                                self.notice = Some(
                                    "This panel preset would exceed the sticker limit.".into(),
                                );
                            }
                        }
                    }
                    60 => {let p=&mut self.design.panels[self.selected];p.geometry=(p.geometry+1)%3;},
                    61 => {let p=&mut self.design.panels[self.selected];p.surface=match p.surface {8=>10,12=>0,n=>n+1};},
                    50 => { let n=super::background::entries().len(); if n>0 {self.background_choice=(self.background_choice+1)%n;} },
                    51 => { if self.background_blocks.len()<64 {if let Some(e)=super::background::entries().get(self.background_choice) {let b=if e.id=="plain" {super::background::VisualBlock::Solid{color:self.design.palette[0]}} else {super::background::VisualBlock::Builtin{id:e.id.clone()}};self.background_blocks.push(b);}} },
                    52 => { let n=self.background_blocks.len(); if n>=2 && n<64 {self.background_blocks.push(super::background::VisualBlock::Blend{first:n-2,second:n-1,amount:0.5});} },
                    55 => {if let Some(super::background::VisualBlock::Blend{amount,..})=self.background_blocks.last_mut(){*amount=(*amount+0.05*d).clamp(0.,1.);}},
                    53 => {self.background_blocks.pop();},
                    54 => {let graph=super::background::VisualGraph{version:1,blocks:self.background_blocks.clone(),output:self.background_blocks.len().saturating_sub(1)};self.notice=Some(match super::background::save_visual_graph(&graph){Ok(_)=>"Background design saved. Select it in Backgrounds.".into(),Err(e)=>e});},
                    33 => self.reload(),
                    34 => self.picker.open_stickers(),
                    36 => self.design.motion ^= true,
                    35 => self.library_index = (self.library_index + 1) % 5,
                    _ => {}
                }
                if self.open {
                    self.publish();
                }
            }
        } else if pressed {
            let bounds = shared().lock().unwrap().bounds;
            let hit = self
                .design
                .stickers
                .iter()
                .rposition(|s| sticker_hit(s, bounds[s.panel], p));
            if let Some(i) = hit {
                self.selected = self.design.stickers[i].panel;
                self.sticker = Some(i);
                if input.left {
                    self.checkpoint();
                    self.drag = Some(p);
                }
            } else if let Some(i) = bounds.iter().position(|r| contains(r.map(|v| v as f64), p)) {
                self.selected = i;
                self.sticker = None;
            }
        }
        if let (Some(old), Some(i)) = (self.drag, self.sticker) {
            if input.left {
                let group = self.design.stickers[i].group;
                for (j, s) in self.design.stickers.iter_mut().enumerate() {
                    if j == i || (group != 0 && s.group == group) {
                        s.offset[0] += (p[0] - old[0]) as f32;
                        s.offset[1] += (p[1] - old[1]) as f32;
                    }
                }
                self.drag = Some(p);
                self.publish();
            } else {
                self.drag = None;
            }
        }
        true
    }
    pub fn surface(&self, view: Viewport) -> Value {
        if self.picker.open {
            return self.picker.surface(view);
        }
        if self.light_page { return self.light_surface(view); }
        let x = (view.width - 340.).max(0.);
        let mut faces = vec![
            json!({"rect":[x,0.,340.,view.height],"color":[18,25,31],"alpha":0.96,"radius":0.}),
        ];
        let bounds = shared().lock().unwrap().bounds[self.selected];
        if bounds[2] > 0. && bounds[3] > 0. {
            let [px, py, pw, ph] = bounds.map(|v| v as f64);
            for r in [
                [px, py, pw, 1.],
                [px, py + ph - 1., pw, 1.],
                [px, py, 1., ph],
                [px + pw - 1., py, 1., ph],
            ] {
                faces.push(json!({"rect":r,"color":[70,210,230],"radius":0.,"alpha":0.7}));
            }
        }
        let mut labels = vec![
            json!({"rect":[x+12.,12.,316.,32.],"text":"Theme Studio","size":23.,"color":[235,240,242]}),
        ];
        for (r, text, action) in self.buttons(view) {
            faces.push(json!({"rect":r,"color":[44,63,73],"alpha":0.95,"radius":4.}));
            if (71..=74).contains(&action) {
                let i = action - 71;
                let rgb = self.design.indicators[i].unwrap_or(self.original_indicators[i]);
                faces.push(json!({"rect":[r[0]+8.,r[1]+3.,20.,r[3]-6.],"color":rgb,"radius":2.,"alpha":1.}));
            }
            labels
                .push(json!({"rect":r,"text":text,"size":12.,"center":true,"color":[225,235,240]}));
        }
        for (i, block) in self.background_blocks.iter().enumerate() {
            let row=i as f64*42.;let bx=(x-300.).max(8.);
            let text=match block {super::background::VisualBlock::Builtin{id}=>format!("{}  {}",i+1,id),super::background::VisualBlock::Solid{..}=>format!("{}  Palette color",i+1),super::background::VisualBlock::Blend{first,second,amount}=>format!("{}  Blend {} + {}  {:.0}%",i+1,first+1,second+1,amount*100.)};
            faces.push(json!({"rect":[bx,68.+row,280.,34.],"color":[48,72,100],"alpha":0.96,"radius":6.}));
            labels.push(json!({"rect":[bx+8.,68.+row,264.,34.],"text":text,"size":12.,"color":[235,240,245]}));
        }
        if self.color_channel.is_some() {
            let r = [(view.width - 630.).max(8.), 100., 260., 150.];
            faces.extend(self.color_picker.draw(r));
        }
        if let Some(n) = &self.notice {
            labels.push(json!({"rect":[x+8.,view.height-44.,324.,40.],"text":n,"size":11.,"color":[255,190,100]}));
        }
        json!({"clip":[0.,0.,view.width,view.height],"faces":faces,"labels":labels,"accessibility":self.buttons(view).iter().map(|(r,t,id)|super::localization::button(format!("theme-studio-{id}"),t,*r)).collect::<Vec<_>>()})
    }
}
fn contains(r: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}
// Triangles are simple unlit composition, never a runtime lighting pass.
pub(crate) fn compose(
    bounds: [[f32; 4]; 4],
    pixels: [f32; 2],
    theme: Option<&Value>,
) -> Vec<[[f32; 4]; 8]> {
    let d = current(theme);
    let activity = shared().lock().unwrap().activity;
    compose_design(&d, activity, bounds, pixels)
}
fn compose_design(
    d: &Design,
    activity: [f32; 4],
    bounds: [[f32; 4]; 4],
    pixels: [f32; 2],
) -> Vec<[[f32; 4]; 8]> {
    let mpp = 1.3 / pixels[1].max(1.);
    let mut out = Vec::new();
    let world = |p: [f32; 2]| {
        [
            (p[0] - pixels[0] * 0.5) * mpp,
            (pixels[1] * 0.5 - p[1]) * mpp,
        ]
    };
    let mut triangle =
        |points: [[f32; 2]; 3], color: [f32; 3], alpha: f32, z: f32, clip: [f32; 4]| {
            if out.len() >= 4096 || alpha <= 0. {
                return;
            }
            let p = points.map(world);
            let low = [
                p.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min),
                p.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min),
            ];
            let high = [
                p.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max),
                p.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max),
            ];
            if high[0] <= low[0] || high[1] <= low[1] {
                return;
            }
            out.push([
                [
                    (low[0] + high[0]) * 0.5,
                    (low[1] + high[1]) * 0.5,
                    (high[0] - low[0]) * 0.5,
                    (high[1] - low[1]) * 0.5,
                ],
                [z * 0.01, 0., 0., 0.],
                clip,
                [21., 0., 0., 0.],
                [color[0], color[1], color[2], alpha],
                [p[0][0], p[0][1], p[1][0], p[1][1]],
                [p[2][0], p[2][1], 0., 0.],
                [0.; 4],
            ]);
        };
    let unclip = [-1e10, -1e10, 1e10, 1e10];
    for (i, r) in bounds.iter().enumerate() {
        if r[2] <= 0. || r[3] <= 0. {
            continue;
        }
        let p = &d.panels[i];
        let color = d.palette[p.channel];
        let [x, y, w, h] = *r;
        triangle(
            [[x, y], [x + w, y], [x + w, y + h]],
            color,
            p.face * p.opacity,
            0.20,
            unclip,
        );
        triangle(
            [[x, y], [x + w, y + h], [x, y + h]],
            color,
            p.face * p.opacity,
            0.20,
            unclip,
        );
        if p.border > 0. {
            let [x, y, w, h] = *r;
            let k = p.inset.min(w.min(h) * 0.4);
            let t = p.border.min((w - 2. * k).min(h - 2. * k) * 0.15);
            let corners = |inset: f32| {
                let a = x + k + inset;
                let b = y + k + inset;
                let width = (w - 2. * (k + inset)).max(0.);
                let height = (h - 2. * (k + inset)).max(0.);
                let c = (p.corner - inset * 0.5)
                    .max(0.)
                    .min(width.min(height) * 0.5);
                [
                    [a + c, b],
                    [a + width - c, b],
                    [a + width, b + c],
                    [a + width, b + height - c],
                    [a + width - c, b + height],
                    [a + c, b + height],
                    [a, b + height - c],
                    [a, b + c],
                ]
            };
            for ring in 0..if p.border_style == 2 { 2 } else { 1 } {
                let outer = corners(ring as f32 * t * 2.);
                let inner = corners(ring as f32 * t * 2. + t);
                for edge in 0..8 {
                    let next = (edge + 1) % 8;
                    let chunks = if p.border_style == 3 { 8 } else { 1 };
                    for chunk in 0..chunks {
                        if p.border_style == 3 && chunk % 2 == 1 {
                            continue;
                        }
                        let u = chunk as f32 / chunks as f32;
                        let v = (chunk + 1) as f32 / chunks as f32;
                        let lerp = |a: [f32; 2], b: [f32; 2], t: f32| {
                            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                        };
                        let intervals = if p.border_style == 1 && edge % 2 == 0 {
                            vec![(0., 0.2), (0.8, 1.)]
                        } else {
                            vec![(u, v)]
                        };
                        for (u, v) in intervals {
                            let a = lerp(outer[edge], outer[next], u);
                            let b = lerp(outer[edge], outer[next], v);
                            let c = lerp(inner[edge], inner[next], v);
                            let d = lerp(inner[edge], inner[next], u);
                            triangle([a, b, c], color, p.opacity, 0.20, unclip);
                            triangle([a, c, d], color, p.opacity, 0.20, unclip);
                        }
                    }
                }
            }
        }
        if p.stripes > 0 {
            for j in 0..p.stripes {
                let x = r[0] + r[2] * j as f32 / p.stripes as f32;
                let y = r[1];
                let w = (r[2] / p.stripes as f32 * 0.12).max(1.);
                let h = r[3];
                triangle(
                    [[x, y], [x + w, y], [x + w, y + h]],
                    color,
                    p.opacity * 0.2,
                    0.20,
                    unclip,
                );
                triangle(
                    [[x, y], [x + w, y + h], [x, y + h]],
                    color,
                    p.opacity * 0.2,
                    0.20,
                    unclip,
                );
            }
        }
    }
    for s in &d.stickers {
        let reaction = if d.motion && s.binding > 0 {
            1. - s.response + s.response * activity[s.binding as usize - 1]
        } else {
            1.
        };
        let r = bounds[s.panel];
        if r[2] <= 0. || r[3] <= 0. {
            continue;
        }
        let scale = if s.resize == 1 {
            (r[2] / s.reference_size[0]).min(r[3] / s.reference_size[1])
        } else {
            1.
        };
        let size = s.size.map(|v| v * scale);
        let angle = s.rotation.to_radians();
        let (sn, cs) = angle.sin_cos();
        let clip = if s.clip || s.resize == 2 {
            let lo = world([r[0], r[1] + r[3]]);
            let hi = world([r[0] + r[2], r[1]]);
            [lo[0], lo[1], hi[0], hi[1]]
        } else {
            unclip
        };
        let tiles = if s.resize == 2 {
            [
                ((r[2] / size[0]).ceil() as usize).clamp(1, 16),
                ((r[3] / size[1]).ceil() as usize).clamp(1, 16),
            ]
        } else {
            [1, 1]
        };
        for ty in 0..tiles[1] {
            for tx in 0..tiles[0] {
                let center = if s.resize == 2 {
                    [
                        r[0] + size[0] * (tx as f32 + 0.5) + s.offset[0],
                        r[1] + size[1] * (ty as f32 + 0.5) + s.offset[1],
                    ]
                } else {
                    [
                        r[0] + r[2] * s.anchor[0] + s.offset[0] * scale,
                        r[1] + r[3] * s.anchor[1] + s.offset[1] * scale,
                    ]
                };
                for (fi, face) in s.triangles.iter().enumerate() {
                    let points = face.map(|i| {
                        let v = s.vertices[i];
                        let x = v[0] * size[0];
                        let y = v[1] * size[1];
                        [center[0] + x * cs - y * sn, center[1] + x * sn + y * cs]
                    });
                    let c = s.face_colors.get(fi).copied().unwrap_or([1.; 4]);
                    let color = if s.linked_color || s.face_colors.is_empty() {
                        d.palette[s.channel]
                    } else {
                        [c[0], c[1], c[2]]
                    };
                    triangle(
                        points,
                        color,
                        s.opacity * c[3] * reaction,
                        (0.22 + s.depth).clamp(0.201, 0.245),
                        clip,
                    );
                }
            }
        }
    }
    out
}

fn sticker_hit(s: &Sticker, r: [f32; 4], p: [f64; 2]) -> bool {
    if s.resize == 2 {
        return contains(r.map(|v| v as f64), p);
    }
    let scale = if s.resize == 1 {
        (r[2] / s.reference_size[0]).min(r[3] / s.reference_size[1])
    } else {
        1.
    };
    let center = [
        r[0] + r[2] * s.anchor[0] + s.offset[0] * scale,
        r[1] + r[3] * s.anchor[1] + s.offset[1] * scale,
    ];
    let (sn, cs) = s.rotation.to_radians().sin_cos();
    let x = p[0] as f32 - center[0];
    let y = p[1] as f32 - center[1];
    let q = [
        (x * cs + y * sn) / (s.size[0] * scale),
        (-x * sn + y * cs) / (s.size[1] * scale),
    ];
    s.triangles.iter().any(|f| {
        let v = f.map(|i| s.vertices[i]);
        let cross = |a: [f32; 3], b: [f32; 3]| {
            (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])
        };
        let e = [cross(v[0], v[1]), cross(v[1], v[2]), cross(v[2], v[0])];
        e.iter().all(|v| *v >= 0.) || e.iter().all(|v| *v <= 0.)
    })
}
#[cfg(test)]
mod theme_studio_tests {
    use super::*;
    #[test]
    fn sixteen_stage_lights_round_trip_and_reject_seventeenth() {
        let mut d = Design::default();
        d.lightbox = vec![json!({"enabled":true,"intensity":4.}); MAX_STAGE_LIGHTS];
        let saved = serde_json::to_value(&d).unwrap();
        assert_eq!(Design::parse(&saved).unwrap().lightbox.len(), 16);
        d.lightbox.push(json!({"enabled":true}));
        assert!(Design::parse(&serde_json::to_value(&d).unwrap()).is_err());
    }
    fn triangle() -> Sticker {
        Sticker {
            panel: 0,
            anchor: [1., 0.],
            offset: [-20., 20.],
            vertices: vec![[0., 0., 0.], [0.5, 0., 0.], [0., 0.5, 0.]],
            triangles: vec![[0, 1, 2]],
            ..Default::default()
        }
    }
    #[test]
    fn unchanged_themes_emit_zero_extra_draws() {
        let d = Design::default();
        assert!(compose_design(&d, [0.; 4], [[0., 0., 1000., 200.]; 4], [1280., 720.]).is_empty());
    }
    #[test]
    fn anchored_sticker_moves_with_panel_without_resizing() {
        let mut d = Design::default();
        d.stickers.push(triangle());
        let a = compose_design(&d, [0.; 4], [[100., 100., 400., 200.]; 4], [1000., 1000.]);
        let b = compose_design(&d, [0.; 4], [[100., 100., 800., 400.]; 4], [1000., 1000.]);
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        assert!((b[0][5][0] - a[0][5][0] - 400. * 1.3 / 1000.).abs() < 1e-6);
        assert!((a[0][0][2] - b[0][0][2]).abs() < 1e-6);
        assert!(sticker_hit(
            &d.stickers[0],
            [100., 100., 400., 200.],
            [485., 125.]
        ));
        assert!(!sticker_hit(
            &d.stickers[0],
            [100., 100., 400., 200.],
            [300., 125.]
        ));
    }
    #[test]
    fn malformed_meshes_are_rejected_before_composition() {
        let mut d = Design::default();
        d.stickers.push(triangle());
        d.stickers[0].triangles[0][0] = 500;
        assert!(Design::parse(&serde_json::to_value(&d).unwrap()).is_err());
        d.stickers[0].triangles[0][0] = 0;
        assert!(Design::parse(&serde_json::to_value(&d).unwrap()).is_ok());
    }
    #[test]
    fn theme_copy_keeps_baked_source_identity() {
        let original: Value = serde_json::from_str(include_str!(
            "../Art/AudioWorkstation/CardinalThemes/July.json"
        ))
        .unwrap();
        let mut edited = original.clone();
        edited["name"] = json!("My decorated July");
        let mut d = Design::default();
        d.panels[1].border = 3.;
        d.stickers.push(triangle());
        edited["visual_layers"] = serde_json::to_value(&d).unwrap();
        let theme = super::super::cardinal_theme::Theme::parse(edited).unwrap();
        assert!(theme.matches_artwork(&original));
        let restored = Design::parse(&theme.document["visual_layers"]).unwrap();
        assert_eq!(restored.panels[1].border, 3.);
        assert_eq!(restored.stickers[0].anchor, [1., 0.]);
    }
}
#[cfg(test)]
mod theme_studio_surface_tests {
    use super::*;
    #[test]
    fn indicator_edits_save_to_the_original_theme_color_fields() {
        let mut editor=Editor::default();
        let mut doc=json!({"playhead_chevron":"123456FF","playhead_laser":"000000FF"});
        editor.design.indicators[0]=Some([240,31,102]);
        editor.design.indicators[3]=Some([18,52,86]);
        editor.write_theme(&mut doc);
        assert_eq!(doc["playhead_laser"],"F01F66FF");
        assert_eq!(doc["clip_overview_hologram"],"123456FF");
        assert_eq!(doc["playhead_chevron"],"123456FF");
        assert!(doc["visual_layers"].get("indicators").is_none());
    }
    #[test]
    fn theme_studio_inspector_is_a_valid_shared_surface() {
        for (width, height) in [(1280., 720.), (1920., 1080.), (640., 360.)] {
            let editor = Editor {
                open: true,
                ..Default::default()
            };
            let view = Viewport {
                width,
                height,
                canvas_scale: 1.,
            };
            assert!(super::super::plugin_surface::valid(
                &json!({"groups":[editor.surface(view)]})
            ));
            let buttons = editor.buttons(view);
            for (r, _, _) in &buttons {
                assert!(r[2] > 0. && r[3] > 0.);
            }
            for (i, (a, _, _)) in buttons.iter().enumerate() {
                for (b, _, _) in buttons.iter().skip(i + 1) {
                    assert!(
                        a[0] + a[2] <= b[0]
                            || b[0] + b[2] <= a[0]
                            || a[1] + a[3] <= b[1]
                            || b[1] + b[3] <= a[1]
                    );
                }
            }
        }
    }
}

pub(crate) fn panel_surface(theme: Option<&Value>, panel: usize) -> (u8,u8) {let d=current(theme);let p=&d.panels[panel.min(3)];(p.geometry,p.surface)}


pub(crate) const MAX_STAGE_LIGHTS: usize = 16;
