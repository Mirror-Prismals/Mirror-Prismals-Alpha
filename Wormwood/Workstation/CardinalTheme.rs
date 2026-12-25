//! Saved appearance data, independent of audio/document state.
//! July preserves the original red gem artwork with lane-colored gem handles.
//! Cardinal v1–5 presets remain 2D; v6 can mix 2D and baked 3D elements.
//! All loading/editing runs on the control thread, never an audio callback.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
pub(crate) type Color = [f32; 4];
const LIMIT: u64 = 1024 * 1024;
const DEFAULT: &str = include_str!("../Art/AudioWorkstation/CardinalThemes/Default.json");
const JULY: &str = include_str!("../Art/AudioWorkstation/CardinalThemes/July.json");
pub(crate) const DEFAULT_THEME: &str = "July";
const CLASSIC_MINIMAL: &str = "Classic Minimal";
const MODERN_MINIMAL: &str = "Modern Minimal";
pub(crate) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dimension {
    Two,
    Three,
}
impl Dimension {
    fn parse(value: &Value) -> Result<Self, String> {
        match value.as_str() {
            Some("2d") => Ok(Self::Two),
            Some("3d") => Ok(Self::Three),
            _ => Err("theme dimensions must be 2d or 3d".into()),
        }
    }
}
/// The previous command-line/saved-preference token remains a July alias.
pub(crate) fn canonical_name(name: &str) -> &str {
    match name {
        "ruby-3d" => DEFAULT_THEME,
        MODERN_MINIMAL => "Default",
        _ => name,
    }
}
pub(crate) fn is_default_selection(name: &str) -> bool {
    canonical_name(name) == DEFAULT_THEME
}
/// Compatibility backends may use the old ruby path only for this exact
/// appearance document. A custom theme merely named July is not equivalent.
pub(crate) fn is_original_ruby(theme: &Theme) -> bool {
    if super::theme_studio::Design::parse(&theme.document["visual_layers"]).is_ok_and(|d|d.has_layers()){return false;}
    static ORIGINAL: OnceLock<Value> = OnceLock::new();
    theme.matches_artwork(
        ORIGINAL.get_or_init(|| serde_json::from_str(JULY).expect("bundled July JSON")),
    )
}
#[derive(Clone, Debug)]
pub(crate) struct Theme {
    pub name: String,
    pub document: Value,
    colors: BTreeMap<String, Color>,
}
#[derive(Clone, Debug)]
pub(crate) struct Material {
    pub color: Color,
    pub a: Color,
    pub b: Color,
    pub gradient: [f32; 4],
    pub effects: [f32; 4],
    pub glyph: Color,
    pub gem: bool,
    pub jelly: bool,
}
pub(crate) fn color_hex(s: &str) -> Result<Color, String> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 8 || !s.is_ascii() {
        return Err("theme colors require RRGGBBAA (not ARGB)".into());
    }
    let mut c = [0.; 4];
    for (i, x) in c.iter_mut().enumerate() {
        *x = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| "invalid theme hex color")?
            as f32
            / 255.;
    }
    Ok(c)
}
/// Independent unlit indicator colors; missing fields preserve legacy themes.
pub(crate) const INDICATOR_KEYS: [&str;4] = ["playhead_laser","playhead_chevron","routing_hologram","clip_overview_hologram"];
pub(crate) const INDICATOR_DEFAULTS: [[u8;3];4] = [[255,0,0],[255,255,255],[230,15,15],[255,40,48]];
pub(crate) fn indicator_color(index:usize)->Option<Color>{
    if let Some(c) = super::theme_studio::preview_indicator(index) {return Some(c);}
    selected(&root()).ok().flatten().and_then(|theme|theme.document[INDICATOR_KEYS[index]].as_str().and_then(|s|color_hex(s).ok()))
}
impl Theme {
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if file.metadata().map_err(|e| e.to_string())?.len() > LIMIT {
            return Err("theme exceeds 1 MiB".into());
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("theme exceeds 1 MiB".into());
        }
        Self::parse(serde_json::from_slice(&bytes).map_err(|e| format!("theme JSON: {e}"))?)
    }
    pub fn parse(document: Value) -> Result<Self, String> {
        if document["format"] != "salamander_theme_preset"
            || !matches!(document["version"].as_u64(), Some(1..=6))
        {
            return Err("expected salamander_theme_preset version 1..6".into());
        }
        super::theme_studio::Design::parse(&document["visual_layers"])?;
        let name = document["name"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .ok_or("theme needs a name (1..256 bytes)")?
            .to_owned();
        if let Some(value) = document.get("presentation") {
            Dimension::parse(value)?;
        }
        if let Some(value) = document.get("edison_style") {
            Dimension::parse(value)?;
        }
        if let Some(value) = document.get("element_dimensions") {
            for (target, dimension) in value
                .as_object()
                .ok_or("element_dimensions must be an object")?
            {
                if target.is_empty()
                    || target.len() > 256
                    || target.chars().any(char::is_whitespace)
                    || target.strip_suffix('*').unwrap_or(target).contains('*')
                    || (target != "*"
                        && !target.split_once(':').is_some_and(|(kind, id)| {
                            matches!(kind, "panel" | "button" | "surface" | "glyph" | "text")
                                && !id.is_empty()
                        }))
                {
                    return Err(format!("invalid theme element target: {target}"));
                }
                Dimension::parse(dimension)?;
            }
        }
        if let Some(value) = document.get("artwork_bank") {
            if value.as_str() != Some("CandyShell") { return Err("unsupported 3D artwork bank".into()); }
        }
        if let Some(value) = document.get("gem_color") {
            color_hex(value.as_str().ok_or("gem_color must be a hex color")?)?;
        }
        if let Some(style)=document.get("text_style"){if !matches!(style.as_str(),Some("etched"|"flat"|"outline")){return Err("unknown text style".into());}}
        for field in ["emissive_intensity", "background_grain"] {
            if let Some(v) = document.get(field) {
                finite_unit(v, field)?;
            }
        }
        let mut colors = BTreeMap::new();
        for field in [
            "panel",
            "panel_top",
            "panel_bottom",
            "panel_left",
            "panel_right",
            "button",
            "lane",
            "background",
            "plain_background_color",
            "piano_roll",
            "piano_roll_accent",
            "transport_rewind_button",
            "transport_stop_button",
            "transport_record_button",
            "transport_play_button",
            "transport_rewind_glyph",
            "transport_stop_glyph",
            "transport_record_glyph",
            "transport_play_glyph",
            "playhead_laser",
            "playhead_chevron",
            "routing_hologram",
            "clip_overview_hologram",
        ] {
            if let Some(v) = document.get(field) {
                colors.insert(
                    field.into(),
                    color_hex(
                        v.as_str()
                            .ok_or_else(|| format!("{field} must be a hex color"))?,
                    )?,
                );
            }
        }
        for field in [
            "button_colors",
            "glyph_colors",
            "surface_colors",
            "text_colors",
        ] {
            if let Some(v) = document.get(field) {
                for (k, c) in v
                    .as_object()
                    .ok_or_else(|| format!("{field} must be an object"))?
                {
                    colors.insert(
                        format!("{field}:{k}"),
                        color_hex(c.as_str().ok_or("theme map values must be hex colors")?)?,
                    );
                }
            }
        }
        if let Some(v) = document.get("gradients") {
            for (_, g) in v.as_object().ok_or("gradients must be an object")? {
                for key in ["color_a", "color_b"] {
                    color_hex(g[key].as_str().ok_or("gradient requires both colors")?)?;
                }
                for key in ["anchor_a", "anchor_b"] {
                    if !matches!(g[key].as_u64(), Some(0..=4)) {
                        return Err("gradient anchor must be 0..4".into());
                    }
                }
                finite_unit(&g["warp"], "gradient warp")?;
            }
        }
        for field in [
            "element_emissive",
            "element_gloss",
            "element_grain",
            "element_specular",
        ] {
            if let Some(v) = document.get(field) {
                for (_, x) in v.as_object().ok_or("material effects must be objects")? {
                    finite_unit(x, field)?;
                }
            }
        }
        for (field, n) in [("midi_pitch_palette", 12), ("waveform_fft_palette", 5)] {
            if let Some(v) = document.get(field) {
                let a = v
                    .as_array()
                    .filter(|a| a.len() == n)
                    .ok_or_else(|| format!("{field} needs {n} colors"))?;
                for c in a {
                    color_hex(c.as_str().ok_or("palette color must be hex")?)?;
                }
            }
        }
        if let Some(v) = document.get("meter_palettes") {
            let a = v
                .as_array()
                .filter(|a| a.len() == 3)
                .ok_or("meter_palettes needs three palettes")?;
            for palette in a {
                let p = palette
                    .as_array()
                    .filter(|a| a.len() == 6)
                    .ok_or("meter palette needs six colors")?;
                for c in p {
                    color_hex(c.as_str().ok_or("meter color must be hex")?)?;
                }
            }
        }
        Ok(Self {
            name,
            document,
            colors,
        })
    }
    /// Exact targets override the longest matching trailing-wildcard target,
    /// then the preset's presentation. Legacy presets always default to 2D.
    pub fn dimension(&self, kind: &str, id: &str) -> Dimension {
        let default = self
            .document
            .get("presentation")
            .and_then(|v| Dimension::parse(v).ok())
            .unwrap_or(Dimension::Two);
        let Some(overrides) = self.document["element_dimensions"].as_object() else {
            return default;
        };
        let target = format!("{kind}:{id}");
        if let Some(value) = overrides.get(&target) {
            return Dimension::parse(value).unwrap_or(default);
        }
        overrides
            .iter()
            .filter_map(|(pattern, value)| {
                pattern
                    .strip_suffix('*')
                    .filter(|prefix| target.starts_with(prefix))
                    .map(|prefix| (prefix.len(), value))
            })
            .max_by_key(|(length, _)| *length)
            .and_then(|(_, value)| Dimension::parse(value).ok())
            .unwrap_or(default)
    }
    pub fn needs_3d(&self) -> bool {
        self.needs_dimension(Dimension::Three)
    }
    pub fn needs_2d(&self) -> bool {
        self.needs_dimension(Dimension::Two)
    }
    fn needs_dimension(&self, dimension: Dimension) -> bool {
        let base = self
            .document
            .get("presentation")
            .and_then(|v| Dimension::parse(v).ok())
            .unwrap_or(Dimension::Two);
        let overrides = self.document["element_dimensions"].as_object();
        let global = overrides
            .and_then(|o| o.get("*"))
            .and_then(|v| Dimension::parse(v).ok())
            .unwrap_or(base);
        global == dimension
            || overrides.is_some_and(|o| o.values().any(|v| Dimension::parse(v) == Ok(dimension)))
    }
    pub fn gem_color(&self) -> Option<Color> {
        self.document["gem_color"]
            .as_str()
            .and_then(|value| color_hex(value).ok())
    }
    pub fn needs_crystal_artwork(&self) -> bool {
        if !self.needs_2d() {
            return false;
        }
        // Check the paint category and dimension together. A 2D label over
        // a 3D gem must not demand unrelated Cardinal crystal artwork.
        let mut targets: Vec<(String, String)> = [
            ("panel", "panel_top"),
            ("panel", "panel_bottom"),
            ("panel", "panel_left"),
            ("panel", "panel_right"),
            ("button", "transport_rewind"),
            ("button", "transport_stop"),
            ("button", "transport_record"),
            ("button", "transport_play"),
            ("button", "control:__default"),
            ("surface", "timeline_zoom"),
            ("surface", "timeline_loop"),
            ("surface", "clip:midi:__default"),
            ("surface", "clip:audio:__default"),
            ("surface", "fader_knob:audio:__default"),
            ("surface", "fader_housing:audio:__default"),
            ("surface", "track:audio:__default"),
            ("surface", "audio_sphere"),
            ("surface", "fader_housing_default"),
        ]
        .into_iter()
        .map(|(kind, id)| (kind.to_owned(), id.to_owned()))
        .collect();
        if let Some(overrides) = self.document["element_dimensions"].as_object() {
            for target in overrides.keys() {
                if let Some((kind, id)) = target.split_once(':') {
                    targets.push((
                        kind.to_owned(),
                        id.strip_suffix('*')
                            .map(|prefix| format!("{prefix}__default"))
                            .unwrap_or_else(|| id.to_owned()),
                    ));
                }
            }
        }
        targets.iter().any(|(kind, id)| {
            self.dimension(kind, id) == Dimension::Two && self.material(kind, id).gem
        })
    }
    pub fn color(&self, key: &str, fallback: Color) -> Color {
        self.colors.get(key).copied().unwrap_or(fallback)
    }
    pub fn surface(&self, key: &str, fallback: Color) -> Color {
        self.color(&format!("surface_colors:{key}"), fallback)
    }
    pub fn palette(&self, field: &str, index: usize, fallback: Color) -> Color {
        self.document[field]
            .get(index)
            .and_then(Value::as_str)
            .and_then(|s| color_hex(s).ok())
            .unwrap_or(fallback)
    }
    pub fn meter(&self, family: usize, index: usize) -> Color {
        self.document["meter_palettes"][family % 3][index.min(5)]
            .as_str()
            .and_then(|s| color_hex(s).ok())
            .unwrap_or([1.; 4])
    }
    fn target_value<'a>(&'a self,field:&str,key:&str)->&'a Value{
        let map=&self.document[field];if !map[key].is_null(){return &map[key];}
        map.as_object().and_then(|m|m.iter().filter_map(|(pattern,v)|pattern.strip_suffix('*').filter(|prefix|key.starts_with(prefix)).map(|prefix|(prefix.len(),v))).max_by_key(|v|v.0).map(|v|v.1)).unwrap_or(&Value::Null)
    }
    pub fn shape(&self,kind:&str,id:&str)->&str{self.target_value("element_shapes",&format!("{kind}:{id}")).as_str().unwrap_or(if self.uses_classic_panel_geometry(){"classic"}else{"modern"})}
    /// Metal finishes reuse immutable clip artwork, independently per target.
    pub fn metal_finish(&self,kind:&str,id:&str)->Option<usize>{
        if !matches!(kind,"panel"|"button")&&!(kind=="surface"&&id.starts_with("track:")){return None;}
        match self.target_value("element_materials",&format!("{kind}:{id}")).as_str(){Some("brushed-aluminum")=>Some(0),Some("black-brushed-aluminum")=>Some(1),_=>None}
    }
    pub fn geometry_id(&self, kind:&str, id:&str)->Option<u8>{
        match self.target_value("element_geometry", &format!("{kind}:{id}")).as_str(){
            Some("gem"|"modern"|"pill")=>Some(0),Some("classic-minimal")=>Some(1),Some("porcelain")=>Some(2),_=>None
        }
    }
    /// Surface selection is independent of the target's geometry and dimensions.
    pub fn surface_id(&self, kind: &str, id: &str) -> Option<u8> {
        match self.target_value("element_materials", &format!("{kind}:{id}")).as_str() {
            Some("classic-painted") => Some(11), Some("ruby-tips"|"ruby-dye") => Some(12),
            Some("original") => Some(0), Some("rainbow") => Some(1),
            Some("gem") => Some(2), Some("liquid-ink") => Some(3),
            Some("brushed-aluminum") => Some(4), Some("porcelain") => Some(5),
            Some("black-brushed-aluminum") => Some(13),
            Some("amethyst-dye") => Some(6), Some("velvet-plum") => Some(7),
            Some("porcelain-colored") => Some(8), Some("liquid-ink-black") => Some(10), _ => None,
        }
    }
    pub fn material(&self, kind: &str, id: &str) -> Material {
        let ivory = [230. / 255., 224. / 255., 212. / 255., 1.];
        let generic = self.color(if kind == "panel" { "panel" } else { "button" }, ivory);
        let mut color = match kind {
            "panel" => self.color(id, generic),
            "button" => self.color(
                &format!("button_colors:{id}"),
                self.color(&format!("{id}_button"), generic),
            ),
            "glyph" => self.color(
                &format!("glyph_colors:{id}"),
                self.color(
                    &format!("{id}_glyph"),
                    [17. / 255., 17. / 255., 17. / 255., 1.],
                ),
            ),
            "text" => self.color(
                &format!("text_colors:{id}"),
                self.surface("button_text", self.surface("text", [0.12, 0.14, 0.14, 1.])),
            ),
            _ => {
                let default = if let Some(rest) = id.strip_prefix("clip:") {
                    format!("clip_default:{}", rest.split(':').next().unwrap_or("midi"))
                } else if let Some(rest) = id.strip_prefix("track:") {
                    format!(
                        "track_default:{}",
                        rest.split(':').next().unwrap_or("audio")
                    )
                } else if id.starts_with("fader_knob:") {
                    "fader_knob_default".to_owned()
                } else if id.starts_with("fader_housing:") {
                    "fader_housing_default".to_owned()
                } else {
                    id.to_owned()
                };
                self.surface(
                    id,
                    self.surface(
                        &default,
                        if id.starts_with("clip:") {
                            self.color("lane", ivory)
                        } else {
                            generic
                        },
                    ),
                )
            }
        };
        let key = format!("{kind}:{id}");
        let g = self.target_value("gradients",&key);
        let on = g["enabled"].as_bool().unwrap_or(false);
        let a = g["color_a"]
            .as_str()
            .and_then(|s| color_hex(s).ok())
            .unwrap_or(color);
        let b = g["color_b"]
            .as_str()
            .and_then(|s| color_hex(s).ok())
            .unwrap_or(color);
        if on {
            color[3] = (a[3] + b[3]) * 0.5;
        }
        let effects = [
            "element_emissive",
            "element_grain",
            "element_specular",
            "element_gloss",
        ]
        .map(|field| {
            self.target_value(field,&key)
                .as_f64()
                .unwrap_or(if field == "element_emissive" {
                    self.document["emissive_intensity"].as_f64().unwrap_or(0.)
                } else {
                    0.
                }) as f32
        });
        let field = match kind {
            "panel" => "panel_material",
            "button" => "button_material",
            _ if id.starts_with("fader_") => "fader_material",
            _ if id.starts_with("track_") || id.starts_with("track:") => "track_handle_material",
            _ => "timeline_material",
        };
        Material {
            color,
            a,
            b,
            gradient: [
                if on { 1. } else { 0. },
                g["anchor_a"].as_u64().unwrap_or(0) as f32,
                g["anchor_b"].as_u64().unwrap_or(3) as f32,
                g["warp"].as_f64().unwrap_or(0.35) as f32,
            ],
            effects,
            glyph: self.material_glyph(id),
            gem: self.metal_finish(kind,id).is_none() && kind != "text"
                && kind != "glyph"
                && id != "midi_note"
                && !id.starts_with("meter:")
                && self.document[field] == "gem",
            jelly: self.metal_finish(kind,id).is_none() && kind != "text" && kind != "glyph" && (self.document[field] == "jelly" || self.shape(kind,id)=="pill"),
        }
    }
    fn material_glyph(&self, id: &str) -> Color {
        self.color(
            &format!("glyph_colors:{id}"),
            self.color(
                &format!("{id}_glyph"),
                [17. / 255., 17. / 255., 17. / 255., 1.],
            ),
        )
    }
    /// Save a copy without discarding fields unsupported by the current host.
    /// Callers choose the destination explicitly; bundled presets stay immutable.
    pub fn save_copy(&self, path: &Path) -> Result<(), String> {
        let mut d = self.document.clone();
        d["builtin"] = json!(false);
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&d).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }
    pub fn matches_artwork(&self, source: &Value) -> bool {
        let mut expected = self.document.clone();
        let mut source = source.clone();
        // These fields are drawn separately from the baked crystal surfaces.
        // Compare every material field even when a copy names a source atlas.
        for doc in [&mut expected,&mut source] {
            if let Some(d)=doc.as_object_mut(){
                for key in ["builtin","name","visual_layers","artwork_source","clip_finish",
                    "waveform_palette","workspace_background","background_parameters",
                    "piano_appearance","font_percent","square_handles","small_handles","edison_style"].into_iter().chain(INDICATOR_KEYS) {
                    d.remove(key);
                }
            }
        }
        artwork_equal(&expected, &source)
    }
    pub fn summary(&self) -> Value {
        json!({"name":self.name,"format":"salamander_theme_preset","version":self.document["version"],"renderer":if self.needs_2d()&&self.needs_3d(){"mixed-2d-3d"}else if self.needs_3d(){"baked-3d"}else{"cardinal-2d"},"main_theme":DEFAULT_THEME,"gem_name":self.document["gem_name"],"gem_color":self.document["gem_color"],"fields_preserved":true})
    }
    pub(crate) fn uses_classic_panel_geometry(&self) -> bool {
        self.document["panel_geometry"] == "cardinal-original"
    }
}
// Python's offline JSON writer and serde_json can decode the same decimal
// one ULP apart. Ignore only numerical roundoff, never changed color strings,
// keys or meaningful material settings, when checking immutable artwork.
fn artwork_equal(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-12 * (1. + a.abs().max(b.abs())),
            _ => false,
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| artwork_equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|b| artwork_equal(v, b)))
        }
        _ => false,
    }
}
fn finite_unit(v: &Value, name: &str) -> Result<(), String> {
    if !v
        .as_f64()
        .is_some_and(|n| n.is_finite() && (0. ..=1.).contains(&n))
    {
        return Err(format!("{name} must be a finite number in 0..1"));
    }
    Ok(())
}
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TOKEN: OnceLock<Mutex<Option<String>>> = OnceLock::new();
fn token() -> &'static Mutex<Option<String>> {
    TOKEN.get_or_init(|| Mutex::new(None))
}
static OVERRIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PREVIEW_ERROR:OnceLock<Mutex<Option<String>>>=OnceLock::new();
pub(crate) fn reject_preview(previous:Option<Arc<Theme>>,previous_selection:String,error:String){
    if let Ok(mut selected)=choice().lock(){
        super::track_handles::select_theme(previous.as_ref().map_or(&Value::Null, |theme| &theme.document));
        *selected=Some(previous);
    }
    if let Ok(mut selected)=token().lock(){*selected=Some(previous_selection);}
    if let Ok(mut notice)=PREVIEW_ERROR.get_or_init(||Mutex::new(None)).lock(){*notice=Some(format!("Theme preview could not be loaded: {error}"));}
    GENERATION.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
}
pub(crate) fn take_preview_error()->Option<String>{PREVIEW_ERROR.get_or_init(||Mutex::new(None)).lock().ok()?.take()}
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}
pub fn label(root: &Path) -> String {
    let selected = selected(root).ok().flatten();
    token()
        .lock()
        .ok()
        .and_then(|v| v.clone())
        .unwrap_or_else(|| selected.map_or_else(|| DEFAULT_THEME.into(), |t| t.name.clone()))
}
pub fn select_preference(root: &Path, name: &str) -> Result<(), String> {
    if OVERRIDE.load(std::sync::atomic::Ordering::Relaxed)
        || std::env::var_os("WORMWOOD_THEME").is_some()
    {
        return Ok(());
    }
    set_selection(root, name)
}
static CHOICE: OnceLock<Mutex<Option<Option<Arc<Theme>>>>> = OnceLock::new();
fn choice() -> &'static Mutex<Option<Option<Arc<Theme>>>> {
    CHOICE.get_or_init(|| Mutex::new(None))
}
pub fn select(root: &Path, name: &str) -> Result<(), String> {
    OVERRIDE.store(true, std::sync::atomic::Ordering::Relaxed);
    set_selection(root, name)
}
/// Preview an authored theme in memory. Existing baked material responses are
/// reused; the editor never writes temporary theme files or triggers a baker.
pub(crate) fn preview_document(document:Value)->Result<(),String>{
    let theme=Theme::parse(document)?;
    if theme.needs_crystal_artwork(){return Err("This preview requires separately baked crystal artwork".into());}
    let mut current=choice().lock().map_err(|_|"theme selection lock poisoned")?;
    if current.as_ref().and_then(|v|v.as_ref()).is_some_and(|old|old.document==theme.document){return Ok(());}
    super::track_handles::select_theme(&theme.document);
    *current=Some(Some(Arc::new(theme)));
    OVERRIDE.store(true,std::sync::atomic::Ordering::Relaxed);
    GENERATION.fetch_add(1,std::sync::atomic::Ordering::Relaxed);Ok(())
}
pub fn validate_selection(root: &Path, name: &str) -> Result<(), String> {
    let theme = load_choice(root, name)?;
    if theme.needs_crystal_artwork() {
        // Use the same source as the renderer when validating a Studio copy.
        let artwork_name=theme.document["artwork_source"].as_str().unwrap_or(&theme.name);
        if artwork_name.contains('/') || artwork_name.contains('\\') || artwork_name == ".." {
            return Err("invalid crystal atlas name".into());
        }
        let p = root
            .join("Art/AudioWorkstation/CardinalThemes/Baked")
            .join(artwork_name)
            .join("manifest.json");
        let d: Value = serde_json::from_slice(&std::fs::read(&p).map_err(|_| {
            "Crystal theme needs an explicit offline bake_cardinal_themes.py build"
        })?)
        .map_err(|e| e.to_string())?;
        if !theme.matches_artwork(&d["theme"]) {
            return Err(
                "Crystal theme artwork is stale; rebuild with bake_cardinal_themes.py".into(),
            );
        }
    }
    Ok(())
}
fn set_selection(root: &Path, name: &str) -> Result<(), String> {
    validate_selection(root, name)?;
    let name = canonical_name(name);
    let theme = Some(Arc::new(load_choice(root, name)?));
    let mut current = choice()
        .lock()
        .map_err(|_| "theme selection lock poisoned")?;
    if current.as_ref().is_some_and(|old| match (old, &theme) {
        (None, None) => true,
        (Some(a), Some(b)) => a.document == b.document,
        _ => false,
    }) {
        return Ok(());
    }
    *token().lock().map_err(|_| "theme token lock poisoned")? = Some(name.to_owned());
    if let Some(selected)=&theme{super::track_handles::select_theme(&selected.document);}
    *current = Some(theme);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
pub(crate) fn load_choice(root: &Path, name: &str) -> Result<Theme, String> {
    let name = canonical_name(name);
    if name == DEFAULT_THEME {
        return Theme::parse(serde_json::from_str(JULY).map_err(|e| e.to_string())?);
    }
    if name == "cardinal" {
        return Theme::parse(serde_json::from_str(DEFAULT).map_err(|e| e.to_string())?);
    }
    if name == CLASSIC_MINIMAL {
        let mut document: Value = serde_json::from_str(DEFAULT).map_err(|e| e.to_string())?;
        document["name"] = json!(CLASSIC_MINIMAL);
        document["panel_geometry"] = json!("cardinal-original");
        return Theme::parse(document);
    }
    let path = PathBuf::from(name);
    if path.is_file() {
        return Theme::load(&path);
    }
    if name.contains('/') || name.contains('\\') || name == ".." {
        return Err("theme file not found".into());
    }
    Theme::load(
        &root
            .join("Art/AudioWorkstation/CardinalThemes")
            .join(format!(
                "{}.json",
                name.strip_suffix(".json").unwrap_or(name)
            )),
    )
}
pub fn root() -> PathBuf {
    std::env::var_os("WORMWOOD_ASSET_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}
pub fn display_label(root: &Path, name: &str) -> String {
    let name = canonical_name(name);
    match load_choice(root, name) {
        Ok(theme) => {
            let dimensions = if theme.needs_2d() && theme.needs_3d() {
                "2D + 3D"
            } else if theme.needs_3d() {
                "3D"
            } else {
                "2D"
            };
            let gem = theme.document["gem_name"]
                .as_str()
                .map(|gem| format!(" {gem}"))
                .unwrap_or_default();
            let label = if name == "Default" { MODERN_MINIMAL } else { &theme.name };
            format!(
                "{label}{gem} · {dimensions}{}",
                if name == DEFAULT_THEME {
                    " (default)"
                } else {
                    ""
                }
            )
        }
        Err(_) => name.to_owned(),
    }
}
pub fn presets(root: &Path) -> Vec<String> {
    let mut names = vec![DEFAULT_THEME.into()];
    names.extend(
        MONTHS
            .into_iter()
            .filter(|name| *name != DEFAULT_THEME)
            .map(str::to_owned),
    );
    if let Ok(entries) = std::fs::read_dir(root.join("Art/AudioWorkstation/CardinalThemes")) {
        let mut saved: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension().is_some_and(|s| s == "json"))
                    .then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
            })
            .filter(|name| !MONTHS.contains(&name.as_str()))
            .collect();
        saved.retain(|name| name != CLASSIC_MINIMAL && name != MODERN_MINIMAL);
        saved.push(CLASSIC_MINIMAL.into());
        saved.sort();
        names.extend(saved);
    } else {
        names.push(CLASSIC_MINIMAL.into());
    }
    // Completed onboarding themes live outside the immutable bundled presets.
    if let Some(parent)=super::settings::library_path().and_then(|p|p.parent().map(Path::to_path_buf)) {
        if let Ok(entries)=std::fs::read_dir(parent.join("Themes")) {
            let mut saved:Vec<String>=entries.flatten().filter_map(|entry|{
                let path=entry.path();
                (path.extension().is_some_and(|ext|ext=="json")&&Theme::load(&path).is_ok())
                    .then(||path.to_string_lossy().into_owned())
            }).collect();
            saved.sort();names.extend(saved);
        }
    }
    names
}
pub fn selected(root: &Path) -> Result<Option<Arc<Theme>>, String> {
    let mut c = choice()
        .lock()
        .map_err(|_| "theme selection lock poisoned")?;
    if c.is_none() {
        let name = std::env::var("WORMWOOD_THEME")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_THEME.into());
        let name = canonical_name(&name);
        validate_selection(root, name)?;
        *token().lock().map_err(|_| "theme token lock poisoned")? = Some(name.to_owned());
        let theme=load_choice(root, name)?;
        super::track_handles::select_theme(&theme.document);
        *c = Some(Some(Arc::new(theme)));
    }
    Ok(c.as_ref().cloned().flatten())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_six_dimensions_resolve_exact_then_longest_prefix_then_default() {
        let mut document: Value = serde_json::from_str(JULY).unwrap();
        document["element_dimensions"] = json!({"*":"2d","panel:*":"3d","surface:fader_*":"2d","surface:fader_knob:*":"3d","surface:fader_knob:audio:2":"2d"});
        let theme = Theme::parse(document).unwrap();
        assert_eq!(theme.dimension("panel", "panel_top"), Dimension::Three);
        assert_eq!(
            theme.dimension("surface", "fader_housing:audio:1"),
            Dimension::Two
        );
        assert_eq!(
            theme.dimension("surface", "fader_knob:audio:1"),
            Dimension::Three
        );
        assert_eq!(
            theme.dimension("surface", "fader_knob:audio:2"),
            Dimension::Two
        );
        assert_eq!(theme.dimension("surface", "background"), Dimension::Two);
        assert!(theme.needs_2d() && theme.needs_3d());
    }
    #[test]
    fn crystal_artwork_is_required_only_for_2d_gem_categories() {
        let mut document: Value = serde_json::from_str(JULY).unwrap();
        document["panel_material"] = json!("gem");
        document["element_dimensions"] = json!({"text:*":"2d"});
        assert!(!Theme::parse(document.clone())
            .unwrap()
            .needs_crystal_artwork());
        document["element_dimensions"]["panel:panel_top"] = json!("2d");
        assert!(Theme::parse(document.clone())
            .unwrap()
            .needs_crystal_artwork());
        document["element_dimensions"] = json!({"surface:fader_knob:audio:42":"2d"});
        assert!(!Theme::parse(document.clone())
            .unwrap()
            .needs_crystal_artwork());
        document["fader_material"] = json!("gem");
        assert!(Theme::parse(document).unwrap().needs_crystal_artwork());
    }
    #[test]
    fn clip_and_track_defaults_follow_their_content_type() {
        let mut document: Value = serde_json::from_str(DEFAULT).unwrap();
        document["surface_colors"] = json!({"clip_default:audio":"112233FF","clip_default:midi":"445566FF","track_default:audio":"778899FF","track_default:midi":"AABBCCFF"});
        document["track_handle_material"] = json!("gem");
        let theme = Theme::parse(document).unwrap();
        for (target, color) in [
            ("clip:audio:1", "112233FF"),
            ("clip:midi:1", "445566FF"),
            ("track:audio:2", "778899FF"),
            ("track:midi:2", "AABBCCFF"),
        ] {
            assert_eq!(
                theme.material("surface", target).color,
                color_hex(color).unwrap()
            );
        }
        assert!(theme.material("surface", "track:audio:2").gem);
    }
    #[test]
    fn candy_shell_is_a_separate_3d_bank_and_rejects_unknown_banks() {
        let mut d:Value=serde_json::from_str(include_str!("../Art/AudioWorkstation/CardinalThemes/CandyShell.json")).unwrap();
        let theme=Theme::parse(d.clone()).unwrap();
        assert!(theme.needs_3d());assert!(!is_original_ruby(&theme));
        d["artwork_bank"]=json!("../../arbitrary");assert!(Theme::parse(d).is_err());
    }
    #[test]
    fn original_ruby_requires_the_document_not_just_the_name() {
        let mut document: Value = serde_json::from_str(JULY).unwrap();
        assert!(is_original_ruby(&Theme::parse(document.clone()).unwrap()));
        document["builtin"] = json!(false);
        assert!(is_original_ruby(&Theme::parse(document.clone()).unwrap()));
        document["gem_color"] = json!("123456FF");
        assert!(!is_original_ruby(&Theme::parse(document).unwrap()));
    }
    #[test]
    fn old_presets_stay_2d_and_invalid_dimensions_are_rejected() {
        let theme = Theme::parse(serde_json::from_str(DEFAULT).unwrap()).unwrap();
        assert!(!theme.needs_3d());
        assert!(theme.needs_2d());
        for invalid in [
            json!({"presentation":"4d"}),
            json!({"element_dimensions":[]}),
            json!({"element_dimensions":{"panel:**":"2d"}}),
            json!({"element_dimensions":{"surface:é*oops":"3d"}}),
            json!({"element_dimensions":{"panel:*":"flat"}}),
            json!({"gem_color":"not a color"}),
        ] {
            let mut document: Value = serde_json::from_str(JULY).unwrap();
            document
                .as_object_mut()
                .unwrap()
                .extend(invalid.as_object().unwrap().clone());
            assert!(Theme::parse(document).is_err(), "accepted {invalid}");
        }
    }
    #[test]
    fn classic_and_modern_minimal_share_the_original_palette_but_use_distinct_geometry() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let modern = load_choice(root, MODERN_MINIMAL).unwrap();
        let classic = load_choice(root, CLASSIC_MINIMAL).unwrap();
        assert_eq!(modern.document, load_choice(root, "Default").unwrap().document);
        assert!(!modern.uses_classic_panel_geometry());
        assert!(classic.uses_classic_panel_geometry());
        assert!(!classic.needs_3d() && !classic.needs_crystal_artwork());
        let mut classic_document = classic.document;
        classic_document["name"] = modern.document["name"].clone();
        classic_document.as_object_mut().unwrap().remove("panel_geometry");
        assert_eq!(modern.document, classic_document);
        assert_eq!(display_label(root, "Default"), "Modern Minimal · 2D");
        assert_eq!(display_label(root, CLASSIC_MINIMAL), "Classic Minimal · 2D");
    }
    #[test]
    fn monthly_gems_keep_july_as_the_default_with_gem_handles() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let names = presets(root);
        assert_eq!(names.first().map(String::as_str), Some(DEFAULT_THEME));
        assert_eq!(canonical_name("ruby-3d"), DEFAULT_THEME);
        let july = load_choice(root, DEFAULT_THEME).unwrap();
        let legacy = load_choice(root, "ruby-3d").unwrap();
        assert_eq!(july.document, legacy.document);
        assert_eq!(july.name, "July");
        assert_eq!(july.gem_color(), None);
        let mut colors = std::collections::BTreeSet::new();
        for (index, name) in MONTHS.iter().enumerate() {
            assert_eq!(
                names.iter().filter(|entry| entry.as_str() == *name).count(),
                1
            );
            let theme = load_choice(root, name).unwrap();
            assert_eq!(theme.document["month"], json!(index + 1));
            assert!(theme.needs_3d());
            assert!(!theme.needs_2d());
            assert!(!theme.needs_crystal_artwork());
            assert_eq!(theme.dimension("panel", "panel_top"), Dimension::Three);
            if *name == "July" {
                assert_eq!(theme.dimension("surface", "track:audio:1"), Dimension::Three);
                assert_ne!(theme.shape("surface", "track:audio:1"), "classic");
                assert_eq!(theme.dimension("surface", "timeline_zoom"), Dimension::Three);
            }
            if *name != "July" {
                assert!(theme.gem_color().is_some());
                assert!(colors.insert(theme.document["gem_color"].as_str().unwrap().to_owned()));
            }
        }
    }
    #[test]
    fn cardinal_presets_load_without_losing_fields() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("Art/AudioWorkstation/CardinalThemes");
        for f in std::fs::read_dir(root).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|s| s == "json") {
                let raw: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
                let t = Theme::load(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                assert_eq!(raw, t.document);
            }
        }
    }
    #[test]
    fn rgba_and_target_fallbacks_match_cardinal() {
        assert_eq!(color_hex("FF0000D6").unwrap(), [1., 0., 0., 214. / 255.]);
        let mut d: Value = serde_json::from_str(DEFAULT).unwrap();
        d["surface_colors"]["fader_knob_default"] = json!("12345678");
        let t = Theme::parse(d).unwrap();
        assert_eq!(
            t.material("surface", "fader_knob:audio:1").color,
            color_hex("12345678").unwrap()
        );
        assert_eq!(
            t.material("panel", "panel_left").color,
            color_hex("E6E0D4CC").unwrap()
        );
    }
    #[test]
    fn rejects_invalid_effects_and_bad_color() {
        let mut d: Value = serde_json::from_str(DEFAULT).unwrap();
        d["element_grain"]["panel:panel_top"] = json!(2.);
        assert!(Theme::parse(d).is_err());
        assert!(color_hex("00FF00").is_err());
        assert!(color_hex("é000000").is_err());
    }
}
