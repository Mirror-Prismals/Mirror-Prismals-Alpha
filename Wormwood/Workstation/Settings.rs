//! Fullscreen DAW preferences with direct choices and inexpensive unlit previews.
use super::{lightbox::Rig, panel_layout::Viewport, piano_roll::Input};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
#[path = "RoutingEditor.rs"]
mod routing_editor;
type Rect = [f64; 4];
pub(crate) const LIQUID_INK_BASE_COLOR:u32=super::track_color::DEFAULT;
fn theme_clip_color(value:&Value)->u32 {
    value.as_str().and_then(|s|super::cardinal_theme::color_hex(s).ok())
        .map(|c|((c[0]*255.).round()as u32)<<16|((c[1]*255.).round()as u32)<<8|(c[2]*255.).round()as u32)
        .or_else(||super::track_color::parse(value).ok()).unwrap_or(LIQUID_INK_BASE_COLOR)
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Performance, MidiPage, MidiLearn(usize), MidiClear(usize), MidiPanic,
    SystemVst,
    Bind(usize), ClearBinding(usize), DefaultBinding(usize), BindingPage(bool), ResetBindings,
    Accessibility,Language(usize),LanguagePage(bool),Reader,Speech,Keyboard,FeedbackSound(usize),
    CursorAppearance,ThemeLibrary,
    PageMap,PageLocation(usize),PagePreset(usize),PanelEnabled(usize),
    Audio,
    PianoAppearance, PianoPalette(u8), PianoStyle(usize), Camera(bool), PianoBackground(usize), PianoBackgroundPage(usize), PianoEdit,
    Backgrounds, BackgroundModern, BackgroundPinwheel, VrPart(usize),
    BackgroundChoice(usize),
    BackgroundPage(usize),
    EditBackground,
    BackgroundVideo, BackgroundAudio, BackgroundOutput,
    ReloadBackground,
    CopyBackground,
    AudioControl(usize),
    Sounds,
    SoundMute(usize),
    SoundVolume(usize, i16),
    SoundChoose(usize),
    SoundEdit(usize),
    SoundDefault(usize),
    SoundPreview(usize),
    FontSize(u16),
    SmallHandles(bool),
    Trash,
    ClearTrash,
    RedoOnboarding, CreateTheme,
    Routing,
    Themes,
    MatrixColors,
    MeterHousing,
    FaderHousing,
    Edison3d(bool),
    Layout,
    Palette(WaveformPalette),
    Finish(ClipFinish),
    Placement(usize, bool),
    Background(bool),
    ThemeChoice(usize),
    ThemePage(usize),
    ClipDisplay,
    Page(bool),
    Reset,
    Apply,
    Cancel,
}
#[derive(Clone,Copy,Default,Debug,PartialEq)]
enum WaveformPalette { Pcm24Rgb, Rainbow, Cardinal, #[default] LiquidInk }
impl WaveformPalette {
    fn name(self)->&'static str{match self{Self::Pcm24Rgb=>"pcm24-rgb",Self::Rainbow=>"rainbow",Self::Cardinal=>"cardinal",Self::LiquidInk=>"liquid-ink"}}
    fn label(self)->&'static str{match self{Self::Pcm24Rgb=>"PCM 24-bit to RGB",Self::Rainbow=>"Rainbow FFT",Self::Cardinal=>"Cardinal FFT",Self::LiquidInk=>"Liquid Ink"}}
    fn parse(name:&str)->Self{match name{"rainbow"=>Self::Rainbow,"pcm24-rgb"=>Self::Pcm24Rgb,"liquid-ink"=>Self::LiquidInk,_=>Self::Cardinal}}
    fn next(self)->Self{match self{Self::Pcm24Rgb=>Self::Rainbow,Self::Rainbow=>Self::Cardinal,Self::Cardinal=>Self::LiquidInk,Self::LiquidInk=>Self::Pcm24Rgb}}
}
#[derive(Clone,Copy,Default,Debug,PartialEq)]
enum ClipFinish { Aluminum, BlackAluminum, #[default] LiquidInk, PorcelainBare, ClassicTape }
impl ClipFinish {
    fn name(self)->&'static str {match self{Self::Aluminum=>"aluminum",Self::BlackAluminum=>"black-aluminum",Self::LiquidInk=>"porcelain",Self::PorcelainBare=>"porcelain-bare",Self::ClassicTape=>"classic-tape"}}
    fn label(self)->&'static str {match self{Self::Aluminum=>"Aluminum",Self::BlackAluminum=>"Black aluminum",Self::LiquidInk=>"Porcelain metal",Self::PorcelainBare=>"White porcelain",Self::ClassicTape=>"Classic tape"}}
    fn parse(s:&str)->Self {match s{"black-aluminum"=>Self::BlackAluminum,"aluminum"=>Self::Aluminum,"porcelain-bare"=>Self::PorcelainBare,"classic-tape"=>Self::ClassicTape,_=>Self::LiquidInk}}
    fn swatch(self)->[u8;3] {match self{Self::Aluminum=>[164,169,180],Self::BlackAluminum=>[40,42,48],Self::LiquidInk=>[78,48,72],Self::PorcelainBare=>[239,236,222],Self::ClassicTape=>[139,97,61]}}
}
pub(crate) const SOUND_CUES: [(&str, &str); 9] = [
    ("cursor_click", "Cursor click"), ("keyswitch", "Keyboard clack"),
    ("panel_motion", "Panel motion"), ("button_click", "Button click"),
    ("daw_open", "Open"), ("daw_close", "Close"),
    ("daw_startup", "Startup"), ("workspace_swoosh", "Workspace swoosh"),
    ("button_hover", "Button hover"),
];
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct SoundChoice { pub script: Option<String>, pub volume: u16, pub muted: bool }
impl Default for SoundChoice {
    fn default() -> Self { Self { script: None, volume: 100, muted: false } }
}
static FEEDBACK_ON:std::sync::atomic::AtomicU16=std::sync::atomic::AtomicU16::new(0x1ff);
pub(crate) fn onboarding_sound_on(index:usize)->bool{FEEDBACK_ON.load(std::sync::atomic::Ordering::Relaxed)&(1<<index)!=0}
fn publish_feedback(choices:&[SoundChoice;9]){FEEDBACK_ON.store(choices.iter().enumerate().fold(0,|mask,(i,c)|mask|if !c.muted&&c.volume>0{1<<i}else{0}),std::sync::atomic::Ordering::Relaxed);}
fn load_sound_choices(value:&Value)->[SoundChoice;9]{
 let mut choices: [SoundChoice;9]=Default::default();
 for (choice,value) in choices.iter_mut().zip(value.as_array().into_iter().flatten()){*choice=serde_json::from_value(value.clone()).unwrap_or_default();}
 choices
}
#[derive(Default)]
pub(crate) struct Settings {
    pub midi:super::external_midi::Input,
    midi_page:bool,
    performance:Option<crate::host::performance_telemetry::LiveUsage>,
    accessibility_page:bool,language_page:usize,
    pub cursor_request:u64,
    page_mapping:bool,
    pub open: bool,
    pub audio:super::audio_settings::Ui,
    sounds_page: bool,
    sound_feedback_configured:bool,
    onboarding_feedback:Option<[SoundChoice;9]>,
    sounds: [SoundChoice; 9],
    draft_sounds: [SoundChoice; 9],
    live_sounds:Option<[SoundChoice;9]>,
    sound_picker: super::file_picker::Picker,
    sound_picking: Option<usize>,
    sound_import:Option<(usize,std::sync::mpsc::Receiver<Result<PathBuf,String>>,std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    pub sound_preview: Option<(String, f64)>,
    pub redo_onboarding: bool,
    pub create_theme: bool,
    appearance_preview:super::appearance_preview::Preview,
    live_appearance:Option<(ClipFinish,WaveformPalette)>,
    font_percent: u16,
    draft_font_percent: u16,
    trash_page: bool,
    trash_confirm: bool,
    pub trash_request: Option<&'static str>,
    pub trash_entries: Vec<String>,
    pub theme_supported:bool,
    pub(crate) ar_backdrop:bool,
    applied_passthrough: bool,
    piano_page:bool,piano_background_page:usize,
    background_page:bool, background_offset:usize, applied_background:String, draft_background:String,
    waveform_clips: bool,
    finish: ClipFinish,
    live_ink_color:Option<u32>,
    legacy_ink_color: Option<u32>,
    waveform_palette: WaveformPalette,
    draft_waveform_palette: WaveformPalette,
    draft_finish: ClipFinish,
    draft_waveform_clips: bool,
    applied_theme:String,
    draft_theme:String,
    // A settings session edits copies. Only Apply commits overrides, never the
    // monthly artwork files.
    theme_appearances:Value,
    draft_appearances:Value,
    edison_3d: bool,
    draft_edison_3d: bool,
    initial_background_parameters:[f32;3],
    matrix_color_themes:std::collections::BTreeSet<String>,
    draft_matrix_color_themes:std::collections::BTreeSet<String>,
    bare_meter_themes:std::collections::BTreeSet<String>,
    bare_fader_themes:std::collections::BTreeSet<String>,
    draft_bare_meter_themes:std::collections::BTreeSet<String>,
    draft_bare_fader_themes:std::collections::BTreeSet<String>,
    edge_hover_off:bool,
    panel_animations_disabled:bool,
    draft_passthrough: bool,
    applied: Rig,
    draft: Rig,
    pub panel_placement: Option<[bool; 2]>,
    draft_placement: [bool; 2],
    controls: bool,
    binding_page:usize, binding_capture:Option<usize>,
    layout_page: bool,
    themes_page: bool,
    theme_page: usize,
    theme_thumbnails: std::collections::BTreeMap<String,String>,
    liquid_preview: Option<String>,
    routing_page: bool,
    pub(crate) routing: routing_editor::Editor,
    previous_down: bool,
    pressed: Option<Action>,
    loaded: bool,
    path: Option<PathBuf>,
    pub notice: Option<String>,
}
struct Layout {
    rect: Rect,
    buttons: Vec<(Rect, String, Action)>,
    scale: f64,
}
fn contains(r: Rect, p: [f64; 2]) -> bool {
    p.iter().all(|v| v.is_finite())
        && p[0] >= r[0]
        && p[0] < r[0] + r[2]
        && p[1] >= r[1]
        && p[1] < r[1] + r[3]
}
// Resolve the onboarding decision before ANY reader (including audio startup,
// plug-in discovery and lazy process-wide settings). User content always has
// a stable library root, independent of the active preference profile.
#[path="PreferenceSession.rs"]
pub(crate) mod session;
pub(crate) fn preferences_path()->Option<PathBuf>{session::current()}
pub(crate) fn library_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("WORMWOOD_SETTINGS_PATH") {
        return Some(PathBuf::from(path));
    }
    // Applying a theme also saves panel, handle, piano and background files.
    // Redirect all of these in tests, even with a test-specific Settings.path.
    #[cfg(test)]
    {
        static PROFILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        Some(PROFILE.get_or_init(|| {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default().as_nanos();
            std::env::temp_dir().join(format!("mirror-test-{}-{stamp}", crate::platform_runtime::process_id()))
                .join("workstation-settings.json")
        }).clone())
    }
    #[cfg(not(test))]
    crate::native_services::settings_path()
}
// The workstation can stay resident between visits. The current renderer
// selection is a preview, never the source of truth for the other display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backdrop { Computer, Vr, Ar }

impl Backdrop {
    fn choice(self, saved: &Value) -> &str {
        let desktop = saved["background"].as_str().unwrap_or(
            if saved["passthrough"] == false { "plain" } else { "passthrough" });
        // Older builds could write the goggles-only shader into the sole slot.
        match self {
            Self::Ar => "passthrough",
            Self::Vr => saved["vr_background"].as_str().unwrap_or(
                if desktop == "passthrough-vr" { desktop } else { "passthrough" }),
            Self::Computer if desktop == "passthrough-vr" => "plain",
            Self::Computer => desktop,
        }
    }

    fn persist(self, previous: &Value, value: &mut Value) {
        let selection = value["background"].clone();
        if self != Self::Computer {
            let desktop = Self::Computer.choice(previous);
            value["background"] = json!(desktop);
            value["passthrough"] = json!(desktop == "passthrough");
        }
        value["vr_background"] = if self == Self::Vr { selection }
            else { json!(Self::Vr.choice(previous)) };
    }
}

fn save(target: Backdrop, path: &Path, rig: &Rig, passthrough: bool, placement: [bool; 2], theme:&str, waveform_clips:bool, finish:ClipFinish, waveform_palette:WaveformPalette, font_percent:u16, matrix_color_themes:&std::collections::BTreeSet<String>, bare_meter_themes:&std::collections::BTreeSet<String>, bare_fader_themes:&std::collections::BTreeSet<String>, sounds:&[SoundChoice;9], appearances:Option<&Value>) -> Result<(), String> {
    let parent = path.parent().ok_or("settings path has no parent")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut value=json!({"font_percent":font_percent,"version":2,"lightbox":rig.value(),"passthrough":passthrough,"panel_placement":placement,"theme":theme,"spectral_clips":!waveform_clips,"clip_finish":finish.name(),"clip_finish_revision":1,"waveform_palette":waveform_palette.name(),"waveform_color_revision":2,"waveform_style_revision":1,"matrix_color_themes":matrix_color_themes,"bare_meter_themes":bare_meter_themes,"bare_fader_themes":bare_fader_themes,"background":super::background::selected()});
    value["daw_sounds"]=serde_json::to_value(sounds).map_err(|e|e.to_string())?;
    let old=std::fs::read(path).ok().and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or(Value::Null);
    target.persist(&old,&mut value);
    for key in ["onboarding_sfx_configured", "onboarding_version", "onboarding_preferences", "onboarding_skip_new_worlds", "panel_animations","edge_hover","theme_appearances"] { if let Some(v)=old.get(key) {value[key]=v.clone();} }
    if let Some(map)=appearances {value["theme_appearances"]=map.clone();}
    let color=super::cardinal_theme::load_choice(&super::cardinal_theme::root(),theme).ok().map(|t|theme_clip_color(&t.document["clip_color"])).unwrap_or(LIQUID_INK_BASE_COLOR);
    value["liquid_ink_color"]=json!(format!("#{color:06X}"));
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|e| e.to_string())?;
    if bytes.len()>1024*1024 {return Err("Settings exceed 1 MiB".into());}
    let temporary = path.with_extension(format!("json.{}.tmp", crate::platform_runtime::process_id()));
    std::fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, path).map_err(|e| e.to_string())
}
impl Settings {
    pub fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;let _=super::track_handles::small();let _=super::piano_appearance::config();
        self.font_percent=130;self.draft_font_percent=130;set_font_percent(130);
        self.applied_theme=super::cardinal_theme::label(&super::cardinal_theme::root());
        self.draft_theme=self.applied_theme.clone();
        self.path = self.path.take().or_else(preferences_path);
        self.midi.load(self.path.as_deref());
        if let Some(path) = &self.path {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let result = (|| -> Result<_, String> {
                        if bytes.len() > 1024*1024 {
                            return Err("settings file exceeds 1 MiB".to_string());
                        }
                        let value: Value =
                            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                        if value["version"] != 1 && value["version"] != 2 {
                            return Err("unsupported settings version".into());
                        }
                        self.sounds=load_sound_choices(&value["daw_sounds"]);
                        self.sound_feedback_configured=value["onboarding_sfx_configured"]==true;
                        for choice in &mut self.sounds {choice.volume=choice.volume.min(100);}
                        publish_feedback(&self.sounds);self.draft_sounds=self.sounds.clone();
                        self.font_percent=value["font_percent"].as_u64().filter(|n|(100..=180).contains(n)).unwrap_or(130) as u16;self.draft_font_percent=self.font_percent;set_font_percent(self.font_percent);
                        self.waveform_palette=WaveformPalette::parse(value["waveform_palette"].as_str().unwrap_or("cardinal"));
                        // Retire the prior PCM default once; explicitly saved new choices persist.
                        if value["waveform_color_revision"].as_u64().unwrap_or(0)<2 && self.waveform_palette==WaveformPalette::Pcm24Rgb {self.waveform_palette=WaveformPalette::Cardinal;}
                        self.draft_waveform_palette=self.waveform_palette;
                        if value["theme_appearances"].is_object(){self.theme_appearances=value["theme_appearances"].clone();}
                        self.matrix_color_themes=serde_json::from_value(value["matrix_color_themes"].clone()).unwrap_or_default();
                        self.bare_meter_themes=serde_json::from_value(value["bare_meter_themes"].clone()).unwrap_or_default();
                        self.bare_fader_themes=serde_json::from_value(value["bare_fader_themes"].clone()).unwrap_or_default();
                        self.panel_animations_disabled=value["panel_animations"]==false;
                        self.edge_hover_off=value["edge_hover"]==false;
                        self.finish=ClipFinish::parse(value["clip_finish"].as_str().unwrap_or("liquid-ink"));
                        if value["waveform_style_revision"].as_u64().unwrap_or(0)<1&&self.finish==ClipFinish::LiquidInk{self.waveform_palette=WaveformPalette::LiquidInk;self.draft_waveform_palette=self.waveform_palette;}
                        // Older profiles wrote Aluminum as an implicit default. Upgrade that
                        // default once; revisioned profiles preserve an explicit Aluminum choice.
                        if value["clip_finish_revision"].as_u64().unwrap_or(0) < 1
                            && self.finish == ClipFinish::Aluminum {
                            self.finish = ClipFinish::LiquidInk;
                        }
                        self.legacy_ink_color=super::track_color::parse(&value["liquid_ink_color"]).ok();
                        self.draft_finish=self.finish;
                        self.waveform_clips=value["spectral_clips"].as_bool()==Some(false);
                        self.draft_font_percent=self.font_percent;set_font_percent(self.font_percent);
        self.draft_waveform_clips=self.waveform_clips;
                        self.panel_placement = serde_json::from_value(value["panel_placement"].clone()).ok();
                        if let Some(theme)=value["theme"].as_str(){super::cardinal_theme::select_preference(&super::cardinal_theme::root(),theme)?;self.applied_theme=super::cardinal_theme::label(&super::cardinal_theme::root());self.draft_theme=self.applied_theme.clone();if let Some(t)=super::cardinal_theme::selected(&super::cardinal_theme::root())?{if let Some(c)=t.document["clip_color"].as_str().and_then(|s|super::cardinal_theme::color_hex(s).ok()){self.legacy_ink_color=Some(((c[0]*255.).round()as u32)<<16|((c[1]*255.).round()as u32)<<8|(c[2]*255.).round()as u32);}}}
                        // Onboarding can save a background before lighting has been configured.
                        let rig = if value["lightbox"].is_null() {
                            Rig::default()
                        } else {
                            Rig::parse(&value["lightbox"])?
                        };
                        Ok((rig, value["passthrough"] != false))
                    })();
                    match result {
                        Ok((rig,passthrough)) => {
                            self.applied_background=self.saved_backdrop(passthrough);self.draft_background=self.applied_background.clone();
                            if let Err(e)=super::background::select(&self.applied_background){self.notice=Some(e);self.applied_background="plain".into();self.draft_background="plain".into();let _=super::background::select("plain");}
                            self.applied_background=super::background::selected();self.applied_passthrough=self.applied_background=="passthrough";self.draft_passthrough=self.applied_passthrough;self.draft_background=self.applied_background.clone();
                            self.applied = rig.clone();
                            self.draft = rig;
                        }
                        Err(e) => self.notice = Some(format!("Settings could not be loaded: {e}")),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => self.notice = Some(format!("Settings could not be loaded: {e}")),
            }
        }
        if let Ok(Some(theme)) = super::cardinal_theme::selected(&super::cardinal_theme::root()) {
            self.edison_3d = self.saved_edison_3d(&self.applied_theme, &theme.document);
        }
        if let Err(e)=self.complete_legacy_theme_snapshot(){self.notice=Some(format!("Could not complete saved theme: {e}"));}
    }
    // Legacy custom themes shipped with modeled sockets. Only the July preset
    // opts into the flat drawing by default. A saved choice wins per theme.
    fn saved_edison_3d(&self, name: &str, document: &Value) -> bool {
        let key = super::cardinal_theme::canonical_name(name);
        match self.theme_appearances[key]["edison_style"].as_str() {
            Some("2d") => false,
            Some("3d") => true,
            _ => document["edison_style"] != "2d",
        }
    }
    pub(crate) fn edison_style(&self) -> &'static str {
        let modeled = if self.open { self.draft_edison_3d } else { self.edison_3d };
        if modeled { "3d" } else { "2d" }
    }
    fn complete_legacy_theme_snapshot(&self)->Result<(),String>{
        if self.backdrop()!=Backdrop::Computer {return Ok(());}
        let Some(directory)=self.path.as_ref().and_then(|p|p.parent()).map(|p|p.join("Themes"))else{return Ok(());};
        let path=Path::new(&self.applied_theme);
        if self.applied_background.is_empty()||path.parent()!=Some(directory.as_path())||!path.is_file(){return Ok(());}
        let mut theme=super::cardinal_theme::load_choice(&super::cardinal_theme::root(),&self.applied_theme)?;
        if theme.document.get("workspace_background").is_some(){return Ok(());}
        // Older onboarding saved these beside the theme. Capture the active
        // profile once before switching away, preserving its authored materials.
        theme.document["workspace_background"]=json!(self.applied_background);
        theme.document["background_parameters"]=json!(super::background::parameters());
        theme.document["piano_appearance"]=serde_json::to_value(super::piano_appearance::config()).map_err(|e|e.to_string())?;
        if theme.document.get("clip_finish").is_none(){theme.document["clip_finish"]=json!(self.finish.name());}
        if theme.document.get("waveform_palette").is_none(){theme.document["waveform_palette"]=json!(self.waveform_palette.name());}
        let temporary=path.with_extension("json.tmp");theme.save_copy(&temporary)?;std::fs::rename(temporary,path).map_err(|e|e.to_string())
    }
    pub(crate) fn onboarding_theme(&mut self, theme:&str)->Result<(),String> {
        self.apply_onboarding_theme(theme, true)
    }
    /// Start setup from July without overwriting a saved choice on launch.
    /// Use the same applied state as a completed theme step so cancelling a
    /// preview during setup also returns to July.
    pub(crate) fn start_onboarding_theme(&mut self) -> Result<(), String> {
        self.apply_onboarding_theme(super::cardinal_theme::DEFAULT_THEME, false)
    }
    fn apply_onboarding_theme(&mut self, theme: &str, persist: bool) -> Result<(), String> {
        let root=super::cardinal_theme::root();
        if !super::cardinal_theme::is_default_selection(theme)&&super::user_style::selected()?.is_some(){return Err("Select July when a custom model style is active".into());}
        super::cardinal_theme::validate_selection(&root,theme)?;
        let selected=super::cardinal_theme::load_choice(&root,theme)?;
        let finish=ClipFinish::parse(selected.document["clip_finish"].as_str().unwrap_or("porcelain"));
        let palette=WaveformPalette::parse(selected.document["waveform_palette"].as_str().unwrap_or("liquid-ink"));
        if persist {
            let path=self.path.as_ref().ok_or("Settings location is unavailable")?;
            save(self.backdrop(),path,&self.applied,self.applied_passthrough,self.panel_placement.unwrap_or([false;2]),theme,self.waveform_clips,finish,palette,self.font_percent,&self.matrix_color_themes,&self.bare_meter_themes,&self.bare_fader_themes,&self.sounds,None)?;
        }
        super::cardinal_theme::select(&root,theme)?;
        self.edison_3d = if persist { self.saved_edison_3d(theme,&selected.document) }
                         else { selected.document["edison_style"] != "2d" };
        self.draft_edison_3d = self.edison_3d;
        self.applied_theme=theme.into();self.draft_theme=theme.into();
        self.finish=finish;self.draft_finish=finish;self.waveform_palette=palette;self.draft_waveform_palette=palette;self.legacy_ink_color=Some(theme_clip_color(&selected.document["clip_color"]));self.live_ink_color=None;self.live_appearance=None;Ok(())
    }
    fn appearance_fields(&self) -> Value {
        let mut fields = json!({
            "clip_finish":self.draft_finish.name(),
            "edison_style":if self.draft_edison_3d { "3d" } else { "2d" },
            "waveform_palette":self.draft_waveform_palette.name(),

            "font_percent":self.draft_font_percent,
            "small_handles":super::track_handles::small()
        });
        let key=super::cardinal_theme::canonical_name(&self.draft_theme);
        let saved=&self.draft_appearances[key];
        for (target,id,params) in [(Backdrop::Computer,"workspace_background","background_parameters"),
                                  (Backdrop::Vr,"vr_background","vr_background_parameters")] {
            if self.backdrop()==target {
                fields[id]=json!(self.draft_background);
                fields[params]=json!(super::background::parameters());
            } else if saved[id].is_string() {
                fields[id]=saved[id].clone();
                fields[params]=saved[params].clone();
            }
        }
        fields
    }
    fn remember_appearance(&mut self) {
        let key=super::cardinal_theme::canonical_name(&self.draft_theme);
        self.draft_appearances[key]=self.appearance_fields();
    }
    fn theme_section(&self)->bool {
        !(self.midi_page || self.performance.is_some() || self.accessibility_page || self.piano_page || self.page_mapping || self.audio.open
            || self.sounds_page || self.trash_page || self.routing_page || self.controls || self.layout_page)
    }
    fn preview_theme(&mut self,name:&str,reset:bool)->Result<(),String>{
        let root=super::cardinal_theme::root();let mut theme=super::cardinal_theme::load_choice(&root,name)?;
        super::cardinal_theme::validate_selection(&root,name)?;
        let key=super::cardinal_theme::canonical_name(name);
        if !reset && key==super::cardinal_theme::canonical_name(&self.draft_theme){return Ok(());}
        self.remember_appearance();
        if !reset {
            if let Some(fields)=self.draft_appearances[key].as_object() {
                for field in ["clip_finish","waveform_palette","workspace_background","background_parameters","vr_background","vr_background_parameters","font_percent","small_handles","edison_style"] {
                    if let Some(v)=fields.get(field){theme.document[field]=v.clone();}
                }
            }
        }
        // A removed user shader or disconnected VR headset must not lock
        // the entire theme out of the picker.
        let (background,params)=match self.backdrop() {
            Backdrop::Computer => (theme.document["workspace_background"].as_str().unwrap_or("passthrough"),"background_parameters"),
            Backdrop::Vr => (theme.document["vr_background"].as_str().unwrap_or("passthrough"),"vr_background_parameters"),
            Backdrop::Ar => ("passthrough","background_parameters"),
        };
        let piano=&theme.document["piano_appearance"];
        let piano_background=piano["background"].as_str().unwrap_or("passthrough");
        if piano_background!="workspace"{super::background::read_source(piano_background)?;}
        if self.choose_background(background).is_err() {
            self.choose_background("plain")?;
            self.notice=Some("Theme background unavailable. Showing the plain backdrop.".into());
        }
        else if let Ok(values)=serde_json::from_value::<[f32;3]>(theme.document[params].clone()){super::background::set_parameters(values);}
        super::piano_appearance::preview_background(piano_background)?;
        super::piano_appearance::remember_palette(&self.draft_theme);
        super::piano_appearance::theme_palette(name,serde_json::from_value::<super::piano_appearance::Config>(piano.clone()).unwrap_or_default());
        let note=piano["notes"].as_str().unwrap_or("bubble");
        super::piano_appearance::preview_style(super::piano_appearance::STYLES.iter().position(|v|v.0==note).unwrap_or(0));
        super::cardinal_theme::select(&root,name)?;
        self.draft_theme=name.into();self.live_appearance=None;
        self.draft_edison_3d=theme.document["edison_style"]!="2d";
        self.draft_font_percent=theme.document["font_percent"].as_u64().filter(|n|(100..=180).contains(n)).unwrap_or(130) as u16;
        set_font_percent(self.draft_font_percent);
        super::track_handles::preview_small(theme.document["small_handles"]==true);
        self.draft_finish=ClipFinish::parse(theme.document["clip_finish"].as_str().unwrap_or("porcelain"));
        self.draft_waveform_palette=WaveformPalette::parse(theme.document["waveform_palette"].as_str().unwrap_or("liquid-ink"));
        self.draft_waveform_clips=theme.document["spectral_clips"]==false;
        self.live_ink_color=Some(theme_clip_color(&theme.document["clip_color"]));
        Ok(())
    }
    pub fn prepare_previews(&mut self)->bool{self.appearance_preview.pump()}
    pub fn clip_preview(&self,rect:[f64;4],finish:&str,palette:&str)->Value{self.appearance_preview.card(rect,finish,palette,self.liquid_ink_color())}
    pub fn preview_ready(&self)->bool{self.appearance_preview.ready()}
    pub fn preview_custom(&mut self,document:Value,finish:&str,palette:&str)->Result<(),String>{
        if super::user_style::selected()?.is_some(){return Err("Select the default model style before customizing a theme".into());}
        self.live_ink_color=document["clip_color"].as_str().and_then(|s|super::cardinal_theme::color_hex(s).ok()).map(|c|((c[0]*255.).round()as u32)<<16|((c[1]*255.).round()as u32)<<8|(c[2]*255.).round()as u32);
        super::cardinal_theme::preview_document(document)?;
        self.live_appearance=Some((ClipFinish::parse(finish),WaveformPalette::parse(palette)));Ok(())
    }
    pub fn restore_preview(&mut self)->Result<(),String>{
        self.live_appearance=None;self.live_ink_color=None;
        let _=super::background::select(if self.applied_background.is_empty(){"passthrough"}else{&self.applied_background});
        if !self.applied_theme.is_empty(){super::cardinal_theme::select(&super::cardinal_theme::root(),&self.applied_theme)?;}Ok(())
    }
    fn backdrop(&self) -> Backdrop {
        if self.ar_backdrop { Backdrop::Ar }
        else if super::background::vr_available() { Backdrop::Vr }
        else { Backdrop::Computer }
    }

    fn saved_backdrop(&self, passthrough: bool) -> String {
        let saved = self.path.as_deref().and_then(|p|std::fs::read(p).ok())
            .and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok())
            .unwrap_or_else(||json!({"passthrough":passthrough}));
        self.backdrop().choice(&saved).to_owned()
    }

    // Called on every entry, including Resume when load() is already complete.
    pub(crate) fn enter_backdrop(&mut self, standalone: bool) {
        let id = self.saved_backdrop(true);
        let id = if standalone && id == "passthrough" { "plain" } else { &id };
        if self.applied_background==id && super::background::selected()==id {
            // Same shader in both views can still have different parameters.
            super::background::load_parameters(id);
            return;
        }
        if let Err(error) = self.choose_background(id) {
            self.notice = Some(error);
            let _ = self.choose_background(if self.backdrop()==Backdrop::Vr { "passthrough" } else { "plain" });
        }
        self.applied_background = self.draft_background.clone();
        self.applied_passthrough = self.draft_passthrough;
    }

    pub fn enable_camera_passthrough(&mut self){if super::background::selected()!="passthrough"{let _=super::background::select("passthrough");}self.applied_background="passthrough".into();self.draft_background="passthrough".into();self.applied_passthrough=true;self.draft_passthrough=true;}
    pub fn use_plain_backdrop(&mut self){if super::background::selected()=="passthrough"{let _=super::background::select("plain");self.applied_background="plain".into();self.draft_background="plain".into();}self.applied_passthrough=false;self.draft_passthrough=false;}
    pub(crate) fn choose_background(&mut self,id:&str)->Result<(),String>{super::background::select(id)?;self.draft_background=super::background::selected();self.draft_passthrough=self.draft_background=="passthrough";Ok(())}
    pub(crate) fn save_background(&mut self,id:&str)->Result<(),String>{self.choose_background(id)?;let path=self.path.as_ref().ok_or("Settings unavailable")?;save(self.backdrop(),path,&self.applied,self.draft_passthrough,self.panel_placement.unwrap_or([false;2]),&self.applied_theme,self.waveform_clips,self.finish,self.waveform_palette,self.font_percent,&self.matrix_color_themes,&self.bare_meter_themes,&self.bare_fader_themes,&self.sounds,None)?;self.applied_background=id.into();self.applied_passthrough=self.draft_passthrough;Ok(())}
    // Timeline spectral display is temporarily disabled, including saved preferences.
    pub fn spectral_clips(&self)->bool{false}
    pub fn matrix_colors(&self)->bool {self.matrix_color_themes.contains(super::cardinal_theme::canonical_name(&self.applied_theme))}
    pub fn meter_housing(&self)->bool {
        let (theme, bare)=if self.open {(&self.draft_theme,&self.draft_bare_meter_themes)}
            else {(&self.applied_theme,&self.bare_meter_themes)};
        !bare.contains(super::cardinal_theme::canonical_name(theme))
    }
    pub fn fader_housing(&self)->bool {
        let (theme, bare)=if self.open {(&self.draft_theme,&self.draft_bare_fader_themes)}
            else {(&self.applied_theme,&self.bare_fader_themes)};
        !bare.contains(super::cardinal_theme::canonical_name(theme))
    }
    pub fn panel_animations(&self)->bool { !self.panel_animations_disabled }
    /// Right-panel preference: persist immediately without applying a settings draft.
    pub(crate) fn onboarding_panel_defaults(&mut self) {
        self.panel_placement = Some([false; 2]);
        self.panel_animations_disabled = false;
        self.edge_hover_off = false;
    }
    #[cfg(test)]
    pub(crate) fn enable_edge_hover_fixture(&mut self) { self.edge_hover_off = false; }
    pub fn edge_hover(&self)->bool { !self.edge_hover_off }
    pub fn set_edge_hover(&mut self,enabled:bool)->Result<(),String> {
        self.save_panel_flag("edge_hover",enabled)?;
        self.edge_hover_off=!enabled;
        Ok(())
    }
    pub fn set_panel_animations(&mut self, enabled:bool)->Result<(),String> {
        self.save_panel_flag("panel_animations",enabled)?;
        self.panel_animations_disabled=!enabled;
        Ok(())
    }
    fn save_panel_flag(&self,key:&str,enabled:bool)->Result<(),String> {
        let path=self.path.as_ref().ok_or("Settings location is unavailable")?;
        let mut value=match std::fs::read(path) {
            Ok(bytes)=>serde_json::from_slice::<Value>(&bytes).map_err(|e|e.to_string())?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>json!({
                "version":2,"lightbox":self.applied.value(),"passthrough":self.applied_passthrough,
                "panel_placement":self.panel_placement.unwrap_or([false;2]),"theme":self.applied_theme,
                "font_percent":self.font_percent,"spectral_clips":!self.waveform_clips,
                "clip_finish":self.finish.name(),"clip_finish_revision":1,
                "waveform_palette":self.waveform_palette.name(),"waveform_color_revision":2,
                "waveform_style_revision":1,"matrix_color_themes":self.matrix_color_themes,
                "bare_meter_themes":self.bare_meter_themes,"bare_fader_themes":self.bare_fader_themes,"daw_sounds":self.sounds,
                "background":super::background::selected()
            }),
            Err(e)=>return Err(e.to_string()),
        };
        if !value.is_object(){return Err("Invalid settings file".into());}
        value[key]=json!(enabled);
        std::fs::create_dir_all(path.parent().ok_or("Settings directory unavailable")?).map_err(|e|e.to_string())?;
        let temporary=path.with_extension(format!("motion.{}.tmp",crate::platform_runtime::process_id()));
        std::fs::write(&temporary,serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        std::fs::rename(temporary,path).map_err(|e|e.to_string())?;
        Ok(())
    }
    pub fn waveform_palette(&self)->&'static str{self.live_appearance.map(|v|v.1).unwrap_or(if self.open{self.draft_waveform_palette}else{self.waveform_palette}).name()}
    pub fn clip_finish(&self)->&'static str{self.live_appearance.map(|v|v.0).unwrap_or(if self.open{self.draft_finish}else{self.finish}).name()}
    // Legacy global color is read only for unassigned clips. Track color is document-owned.
    pub fn liquid_ink_color(&self)->u32{self.live_ink_color.or(self.legacy_ink_color).unwrap_or(super::track_color::DEFAULT)}
    pub fn piano_preview(&self)->bool{self.open&&self.piano_page}
    pub fn passthrough(&self)->bool{super::background::selected()=="passthrough"}
    pub fn packet(&self) -> Value {
        if self.open {
            self.draft.value()
        } else {
            self.applied.value()
        }
    }
    /// Finite input validation only; applies the same lightbox packet without
    /// opening a modal or persisting a user preference. Never called normally.
    pub(crate) fn benchmark_light_factor(&mut self,factor:f64)->Result<(),String>{
        if std::env::var("WORMWOOD_WORKSTATION_MOTION_INPUT_TEST").is_err(){return Err("light fixture requires finite input test".into());}
        let mut rig=self.applied.clone();
        for light in &mut rig.lights{light[5]=factor;}
        self.applied=Rig::parse(&rig.value())?;self.draft=self.applied.clone();Ok(())
    }
    pub(crate) fn set_onboarding_sounds(&mut self,open:bool){
        if open&&self.onboarding_feedback.is_none(){self.onboarding_feedback=Some(Default::default());}
        if !open{self.onboarding_feedback=None;}
        publish_feedback(self.onboarding_feedback.as_ref().unwrap_or(&self.sounds));
    }
    pub(crate) fn prepare_onboarding_sounds(&mut self)->Result<(),String>{self.set_onboarding_sounds(true);Ok(())}
    pub(crate) fn toggle_feedback_sound(&mut self,index:usize)->Result<(),String>{
        let mut effective=self.sound_choices();let c=&mut effective[index];let enable=c.muted||c.volume==0;c.muted=!enable;if enable&&c.volume==0{c.volume=100;}
        if self.onboarding_feedback.is_some(){let mut saved=self.sounds.clone();saved[index]=effective[index].clone();self.save_sound_choices(saved)?;self.onboarding_feedback=Some(effective.clone());publish_feedback(&effective);Ok(())}
        else{self.save_sound_choices(effective)}
    }
    pub(crate) fn feedback_sound_on(&self,index:usize)->bool{let c=&self.onboarding_feedback.as_ref().unwrap_or(&self.sounds)[index];!c.muted&&c.volume>0}
    pub(crate) fn sound(&self, cue:&str)->(String,f64) {
        let choice=SOUND_CUES.iter().position(|c|c.0==cue).map(|i|&self.live_sounds.as_ref().or(self.onboarding_feedback.as_ref()).unwrap_or(&self.sounds)[i]);
        Self::sound_choice(cue,choice)
    }
    pub(crate) fn sound_choices(&self)->[SoundChoice;9]{self.onboarding_feedback.as_ref().unwrap_or(&self.sounds).clone()}
    pub(crate) fn preview_sound_choices(&mut self,choices:[SoundChoice;9]){self.live_sounds=Some(choices);}
    pub(crate) fn clear_sound_choices_preview(&mut self){self.live_sounds=None;}
    pub(crate) fn save_sound_choices(&mut self,choices:[SoundChoice;9])->Result<(),String>{
        let path=self.path.as_ref().ok_or("Settings location is unavailable")?;
        let mut value=match std::fs::read(path){Ok(bytes)=>serde_json::from_slice::<Value>(&bytes).map_err(|e|e.to_string())?,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>json!({"version":2}),Err(e)=>return Err(e.to_string())};
        if !value.is_object(){return Err("Invalid settings file".into());}
        value["onboarding_sfx_configured"]=json!(true);
        value["daw_sounds"]=serde_json::to_value(&choices).map_err(|e|e.to_string())?;
        std::fs::create_dir_all(path.parent().ok_or("Settings directory unavailable")?).map_err(|e|e.to_string())?;
        let temp=path.with_extension(format!("sounds.{}.tmp",crate::platform_runtime::process_id()));std::fs::write(&temp,serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;
        if self.onboarding_feedback.is_some(){self.onboarding_feedback=Some(choices.clone());}publish_feedback(&choices);self.sound_feedback_configured=true;self.sounds=choices.clone();self.draft_sounds=choices;self.live_sounds=None;Ok(())
    }
    fn sound_choice(cue:&str,choice:Option<&SoundChoice>)->(String,f64) {
        let script=choice.and_then(|c|c.script.clone()).unwrap_or_else(||format!("Procedures/chuck/daw/{cue}.ck"));
        let gain=choice.map(|c|if c.muted {0.} else {c.volume.min(100) as f64/100.}).unwrap_or(1.);
        (script,gain)
    }
    fn cancel_sound_import(&mut self){if let Some((_,_,cancel))=self.sound_import.take(){cancel.store(true,std::sync::atomic::Ordering::Release);}}
    pub fn cancel(&mut self) {
        self.midi_page=false;self.midi.learn=None;
        self.performance=None;
        self.binding_capture=None;
        self.cancel_sound_import();self.sound_picker.close();self.sound_picking=None;self.sound_preview=None;super::piano_appearance::restore();super::track_handles::restore();super::panel_pages::restore();
        publish_feedback(&self.sounds);self.draft_sounds=self.sounds.clone();
        if self.open||self.live_appearance.is_some(){if let Err(e)=self.restore_preview(){self.notice=Some(e);}}
        if self.open {super::background::set_parameters(self.initial_background_parameters);}
        self.open = false;
        self.audio.open=false;
        self.routing.cancel();
        self.draft_font_percent=self.font_percent;set_font_percent(self.font_percent);
        self.draft_waveform_clips=self.waveform_clips;
        self.draft_finish=self.finish;
        self.draft_waveform_palette=self.waveform_palette;
        self.draft = self.applied.clone();
        self.draft_passthrough=self.applied_passthrough;self.draft_background=self.applied_background.clone();
        self.draft_theme=self.applied_theme.clone();
        self.draft_matrix_color_themes=self.matrix_color_themes.clone();
        self.draft_bare_meter_themes=self.bare_meter_themes.clone();
        self.draft_bare_fader_themes=self.bare_fader_themes.clone();
        self.pressed = None;

    }
    pub fn show_audio(&mut self){self.show();self.audio.show();}
    pub(crate) fn show(&mut self) {
        self.midi_page=false;self.midi.learn=None;
        self.performance=None;
        // On first launch there may be no preferences file. Applying an
        // unrelated change must never try to save an empty shader identifier.
        if self.applied_background.is_empty(){
            self.applied_background=super::background::selected();
            self.applied_passthrough=self.applied_background=="passthrough";
        }
        self.page_mapping=false;
        self.draft_appearances=self.theme_appearances.clone();
        self.draft_edison_3d=self.edison_3d;
        self.initial_background_parameters=super::background::parameters();
        self.accessibility_page=false;self.piano_page=false;super::piano_appearance::restore();
        self.background_page=false;
        self.audio.open=false;
        if self.applied_theme.is_empty(){self.applied_theme=super::cardinal_theme::label(&super::cardinal_theme::root());}
        self.open = true;
        self.sounds_page=false;publish_feedback(&self.sounds);self.draft_sounds=self.sounds.clone();
        self.draft_placement = self.panel_placement.unwrap_or([false; 2]);
        self.trash_page=false;self.trash_confirm=false;
        self.controls = false;
        self.layout_page = false;
        self.themes_page = false;
        self.theme_page = 0;
        if self.liquid_preview.is_none(){self.liquid_preview=std::fs::read_to_string(super::cardinal_theme::root().join("Art/AudioWorkstation/Baked/LiquidInk/carrier.base64")).ok();}
        self.theme_thumbnails = std::fs::read(super::cardinal_theme::root().join("Art/AudioWorkstation/CardinalThemes/thumbnails.catalog"))
            .ok().and_then(|bytes|serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        self.routing_page = false;
        self.routing.cancel();
        self.draft_font_percent=self.font_percent;set_font_percent(self.font_percent);
        self.draft_waveform_clips=self.waveform_clips;
        self.draft_finish=self.finish;
        self.draft_waveform_palette=self.waveform_palette;
        self.draft = self.applied.clone();
        self.draft_passthrough=self.applied_passthrough;self.draft_background=self.applied_background.clone();
        self.draft_theme=self.applied_theme.clone();
        self.draft_matrix_color_themes=self.matrix_color_themes.clone();
        self.draft_bare_meter_themes=self.bare_meter_themes.clone();
        self.draft_bare_fader_themes=self.bare_fader_themes.clone();
        // Retain the original profile when the first action is Save a copy.
        // Older profiles only have the active theme's top-level settings.
        self.remember_appearance();
        self.pressed = None;
    }
    fn apply_changes(&mut self)->bool {
        // The UI is single-threaded. Concurrent fixtures share the
        // companion files and must not race on their temporary paths.
        #[cfg(test)]
        static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        #[cfg(test)]
        let _save = SAVE.lock().unwrap_or_else(|e|e.into_inner());
        if self.sound_import.is_some(){self.notice=Some("Wait for the sound import to finish.".into());return true;}
        if let Err(e)=super::panel_pages::save(){self.notice=Some(e);return true;}
        if let Err(e)=super::track_handles::save(){self.notice=Some(e);return true;}
        super::piano_appearance::remember_palette(&self.draft_theme);
        if let Err(e)=super::piano_appearance::save(){self.notice=Some(e);return true;}
        if let Err(e)=super::background::save_parameters(&self.draft_background){self.notice=Some(e);return true;}
        self.remember_appearance();
        let result = self
            .path
            .as_ref()
            .ok_or_else(|| "Settings location is unavailable".to_string())
            .and_then(|p| {if !super::cardinal_theme::is_default_selection(&self.draft_theme)&&super::user_style::selected()?.is_some(){return Err("Select July when a custom model style is active".into());}super::cardinal_theme::validate_selection(&super::cardinal_theme::root(),&self.draft_theme)?;save(self.backdrop(),p, &self.applied,self.draft_passthrough,self.draft_placement,&self.draft_theme,self.draft_waveform_clips,self.draft_finish,self.draft_waveform_palette,self.draft_font_percent,&self.draft_matrix_color_themes,&self.draft_bare_meter_themes,&self.draft_bare_fader_themes,&self.draft_sounds,Some(&self.draft_appearances))});
        match result {
            Ok(()) => {
                if let Err(e)=super::cardinal_theme::select(&super::cardinal_theme::root(),&self.draft_theme){self.notice=Some(e);return true;}
                self.sounds=self.draft_sounds.clone();publish_feedback(&self.sounds);
                self.theme_appearances=self.draft_appearances.clone();
                self.edison_3d=self.draft_edison_3d;
                self.font_percent=self.draft_font_percent;
                self.waveform_clips=self.draft_waveform_clips;
                self.finish=self.draft_finish;
                self.waveform_palette=self.draft_waveform_palette;
                self.applied_theme=self.draft_theme.clone();self.legacy_ink_color=self.live_ink_color.or(self.legacy_ink_color);self.live_ink_color=None;self.live_appearance=None;
                self.matrix_color_themes=self.draft_matrix_color_themes.clone();
                self.bare_meter_themes=self.draft_bare_meter_themes.clone();
                self.bare_fader_themes=self.draft_bare_fader_themes.clone();
                self.panel_placement = Some(self.draft_placement);
                self.applied_passthrough=self.draft_passthrough;self.applied_background=self.draft_background.clone();
                self.open = false;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("Could not save: {e}")),
        }
        true
    }
    fn layout(&self, view: Viewport) -> Layout {
        let scale=(view.width*if self.piano_page{0.73}else{1.}/1100.).min(view.height/700.).max(0.01);
        let x=(view.width-1100.*scale)*if self.piano_page{0.98}else{0.5};
        let y=(view.height-700.*scale)*0.5;
        let r=|a:f64,b:f64,w:f64,h:f64|[x+a*scale,y+b*scale,w*scale,h*scale];
        let mut buttons=vec![
            (r(24.,110. ,190.,44.),"Themes".into(),Action::Themes),
            (r(24.,166. ,190.,44.),"Panel layout".into(),Action::Layout),
            (r(24.,222. ,190.,44.),"Audio routing".into(),Action::Routing),
            (r(24.,278. ,190.,44.),"Controls".into(),Action::Page(true)),
            (r(24.,334. ,190.,44.),"Sample trash".into(),Action::Trash),
            (r(24.,638.,190.,40.),"Back to workstation".into(),Action::Cancel),
        ];
        if crate::platform_profile::CURRENT.native_desktop() {
            buttons.push((r(24.,390. ,190.,44.),"Redo onboarding".into(),Action::RedoOnboarding));
        }
        buttons.push((r(24.,446. ,190.,44.),"DAW SFX".into(),Action::Sounds));
        if self.theme_section() {
            buttons.push((r(254.,76.,120.,30.),"Presets".into(),Action::ThemeLibrary));
            buttons.push((r(382.,76.,148.,30.),"Appearance".into(),Action::Page(false)));
            if crate::platform_profile::CURRENT.native_desktop() {
                buttons.push((r(538.,76.,208.,30.),"Create via onboarding".into(),Action::CreateTheme));
            }
            buttons.push((r(856.,76.,105.,30.),"Edison 2D".into(),Action::Edison3d(false)));
            buttons.push((r(969.,76.,105.,30.),"Edison 3D".into(),Action::Edison3d(true)));
            let colored=self.draft_matrix_color_themes.contains(super::cardinal_theme::canonical_name(&self.draft_theme));
            buttons.push((r(418.,32.,239.,38.),format!("Routing matrix colors: {}",if colored {"On"}else{"Off"}),Action::MatrixColors));
            let housing=!self.draft_bare_meter_themes.contains(super::cardinal_theme::canonical_name(&self.draft_theme));
            let faders=self.fader_housing();
            buttons.push((r(872.,32.,202.,38.),format!("Fader housing: {}",if faders {"On"}else{"Off"}),Action::FaderHousing));
            buttons.push((r(665.,32.,199.,38.),format!("Meter housing: {}",if housing {"On"}else{"Off"}),Action::MeterHousing));
        }
        buttons.push((r(24.,502. ,190.,44.),"Audio device".into(),Action::Audio));
        buttons.push((r(24.,558. ,190.,36.),"Piano appearance".into(),Action::PianoAppearance));
        let midi_available=super::external_midi::AVAILABLE;
        buttons.push((r(24.,600.,if midi_available{118.}else{190.},32.),"Performance".into(),Action::Performance));
        if midi_available{buttons.push((r(148.,600.,66.,32.),"MIDI".into(),Action::MidiPage));}
        if self.midi_page{
            for i in 0..3{
                let y=264.+i as f64*72.;
                buttons.push((r(744.,y,176.,42.),if self.midi.learn==Some(i){"Cancel learn"}else{"Learn"}.into(),Action::MidiLearn(i)));
                buttons.push((r(936.,y,120.,42.),"Clear".into(),Action::MidiClear(i)));
            }
            buttons.push((r(272.,506.,224.,44.),"All notes off".into(),Action::MidiPanic));
            return Layout{rect:r(0.,0.,1100.,700.),buttons,scale};
        }
        if self.performance.is_some() {return Layout {rect:r(0.,0.,1100.,700.),buttons,scale};}
        if self.controls {
            for (i,c) in super::controls::COMMANDS.iter().enumerate().skip(self.binding_page*8).take(8) {
                let y=116.+(i%8) as f64*45.;
                let value=if self.binding_capture==Some(i){"Press shortcut…".into()}else{super::controls::label(super::controls::binding(i))};
                buttons.push((r(254.,y,560.,38.),format!("{}: {}",c.label,value),Action::Bind(i)));
                buttons.push((r(824.,y,116.,38.),"Clear".into(),Action::ClearBinding(i)));
                buttons.push((r(950.,y,124.,38.),"Default".into(),Action::DefaultBinding(i)));
            }
            buttons.push((r(254.,490.,180.,36.),"Previous".into(),Action::BindingPage(false)));
            buttons.push((r(444.,490.,180.,36.),"Next".into(),Action::BindingPage(true)));
            buttons.push((r(744.,490.,330.,36.),"Restore default shortcuts".into(),Action::ResetBindings));
        }
        if self.controls {buttons.push((r(674.,570.,400.,40.),"Language & accessibility".into(),Action::Accessibility));}
        if self.controls {buttons.push((r(254.,570.,400.,40.),"Cursor icons & trails…".into(),Action::CursorAppearance));}
        if self.accessibility_page {
            let c=super::localization::config();for(i,language)in super::localization::languages().iter().enumerate().skip(self.language_page*15).take(15){let slot=i%15;buttons.push((r(254.+(slot%3)as f64*274.,124.+(slot/3)as f64*46.,264.,38.),format!("{}{}",if language["id"]==c.language{"[x] "}else{""},language["name"].as_str().unwrap_or("")),Action::Language(i)));}
            buttons.push((r(254.,368.,180.,36.),"Previous".into(),Action::LanguagePage(false)));buttons.push((r(894.,368.,180.,36.),"Next".into(),Action::LanguagePage(true)));
            buttons.push((r(254.,410.,820.,32.),format!("Screen reader support: {}",if c.screen_reader{"On"}else{"Off"}),Action::Reader));buttons.push((r(254.,445.,820.,32.),format!("Keyboard navigation: {}",if c.keyboard_navigation{"On"}else{"Off"}),Action::Keyboard));buttons.push((r(254.,480.,820.,32.),format!("Spoken guidance: {}",if c.spoken_guidance{"On"}else{"Off"}),Action::Speech));
            for (y,i,label) in [(515.,8,"Button hover SFX"),(550.,3,"Button press SFX")]{buttons.push((r(254.,y,820.,32.),format!("{label}: {}",if self.feedback_sound_on(i){"On"}else{"Off"}),Action::FeedbackSound(i)));}
            return Layout{rect:r(0.,0.,1100.,700.),buttons,scale};
        }
        if self.page_mapping {
            for(i,label)in ["Default pages","Mixer left","Mixer right"].iter().enumerate(){buttons.push((r(254.+i as f64*274.,112.,260.,36.),(*label).into(),Action::PagePreset(i)));}
            let c=super::panel_pages::config();
            for e in 0..4{buttons.push((r(254.+e as f64*205.,524.,195.,40.),format!("{}: {}",super::panel_pages::EDGES[e],if c.hidden[e]{"Off"}else{"On"}),Action::PanelEnabled(e)));}
            for(slot,(i,name))in super::panel_pages::NAMES.iter().enumerate().filter(|(p,_)|super::panel_pages::available(*p)).enumerate(){buttons.push((r(254.+(slot%2)as f64*410.,172.+(slot/2)as f64*68.,398.,52.),format!("{} → {}",name,super::panel_pages::EDGES[c.location[i]]),Action::PageLocation(i)));}
        } else if self.trash_page {
            buttons.push((r(254.,530.,340.,44.),if self.trash_confirm {"Confirm permanent deletion"}else{"Empty trash permanently"}.into(),Action::ClearTrash));
        }
        if self.audio.open{for (rect,text,id) in self.audio.buttons(){buttons.push((r(rect[0],rect[1],rect[2],rect[3]),text,Action::AudioControl(id)));}}
        if !self.audio.open && !self.trash_page && !self.routing_page && !self.controls {
            buttons.extend([
                (r(254.,638.,180.,40.),"Reset this category".into(),Action::Reset),
                (r(830.,638.,100.,40.),"Cancel".into(),Action::Cancel),
                (r(944.,638.,130.,40.),"Apply & return".into(),Action::Apply),
            ]);
            if self.page_mapping {} else if self.sounds_page {
                for (i,_) in SOUND_CUES.iter().enumerate() {
                    let y=118.+i as f64*52.;let choice=&self.draft_sounds[i];
                    let script=choice.script.as_deref().and_then(|s|Path::new(s).file_name()).map(|s|s.to_string_lossy().into_owned()).unwrap_or_else(||"Default script".into());
                    buttons.extend([
                        (r(398.,y,154.,38.),script,Action::SoundChoose(i)),
                        (r(560.,y,60.,38.),"Edit".into(),Action::SoundEdit(i)),
                        (r(626.,y,64.,38.),"Default".into(),Action::SoundDefault(i)),
                        (r(698.,y,68.,38.),if choice.muted {"Muted"} else {"On"}.into(),Action::SoundMute(i)),
                        (r(774.,y,36.,38.),"−".into(),Action::SoundVolume(i,-10)),
                        (r(878.,y,36.,38.),"+".into(),Action::SoundVolume(i,10)),
                        (r(928.,y,140.,38.),"Preview".into(),Action::SoundPreview(i)),
                    ]);
                }
            } else if self.piano_page {
                for(i,(_,name))in super::piano_appearance::STYLES.iter().enumerate(){buttons.push((r(254.+(i%3)as f64*274.,130.+(i/3)as f64*38.,260.,34.),(*name).into(),Action::PianoStyle(i)));}
                let palette=super::piano_appearance::config();
                let divisor=if palette.rgb_divisor==0.{"Follow EDO".into()}else{format!("{:.1}",palette.rgb_divisor)};
                for (i,(label,action)) in [(format!("Keys: {}",if palette.key_rgb{"RGB EDO"}else{"Existing"}),0),(format!("Notes: {}",if palette.note_rgb{"RGB EDO"}else{"Existing"}),1),(format!("RGB: {}",if palette.rgb_endpoints{"Endpoints"}else{"Centers"}),2),(format!("Divisor: {divisor}"),3),("Divisor - (Shift: 0.1)".into(),4),("Divisor + (Shift: 0.1)".into(),5)].into_iter().enumerate(){buttons.push((r(254.+(i%3)as f64*274.,206.+(i/3)as f64*30.,260.,27.),label,Action::PianoPalette(action)));}
                let entries=super::piano_appearance::backgrounds();let page=self.piano_background_page.min(entries.len().saturating_sub(1)/18);
                for(i,e)in entries.iter().enumerate().skip(page*18).take(18){let n=i%18;buttons.push((r(254.+(n%3)as f64*274.,294.+(n/3)as f64*36.,264.,32.),e.name.clone(),Action::PianoBackground(i)));}
                if page>0{buttons.push((r(254.,514.,120.,34.),"Previous".into(),Action::PianoBackgroundPage(page-1)));}if(page+1)*18<entries.len(){buttons.push((r(950.,514.,120.,34.),"Next".into(),Action::PianoBackgroundPage(page+1)));}
                if super::piano_appearance::passthrough(){buttons.push((r(254.,554.,500.,36.),super::piano_appearance::camera_label(true),Action::Camera(true)));}else if !["plain","workspace"].contains(&super::piano_appearance::config().background.as_str()){buttons.push((r(254.,554.,400.,36.),"Edit piano background".into(),Action::PianoEdit));if super::piano_appearance::frame().1.is_some_and(|s|s.contains("video_at(")){buttons.push((r(674.,554.,396.,36.),"Choose video file".into(),Action::BackgroundVideo));}}
            } else if self.background_page {
                let entries=super::background::entries();let page=self.background_offset.min(entries.len().saturating_sub(1)/18);
                for (i,item) in entries.iter().enumerate().skip(page*18).take(18){let n=i%18;buttons.push((r(254.+(n%3)as f64*274.,124.+(n/3)as f64*45.,264.,36.),item.name.clone(),Action::BackgroundChoice(i)));}
                if page>0{buttons.push((r(254.,402.,120.,36.),"Previous".into(),Action::BackgroundPage(page-1)));}
                if (page+1)*18<entries.len(){buttons.push((r(950.,402.,120.,36.),"Next".into(),Action::BackgroundPage(page+1)));}
                if super::background::is_pinwheel(&self.draft_background){buttons.push((r(254.,520.,398.,38.),format!("[{}] Modern style",if self.draft_background=="pinwheel"{"x"}else{" "}),Action::BackgroundModern));buttons.push((r(666.,520.,408.,38.),format!("[{}] Show pinwheel",if super::background::parameters()[0]>0.5{"x"}else{" "}),Action::BackgroundPinwheel));}
                if self.draft_background=="passthrough"{buttons.push((r(254.,466.,500.,36.),super::piano_appearance::camera_label(false),Action::Camera(false)));}
                if self.draft_background=="passthrough-vr"{let v=super::background::parameters();for(i,text)in [format!("Environment: {}",if v[0]<0.5{"Frutiger Aero"}else{"Tiny island"}),format!("Sky: {}",["Blue day","Sunset","Deep space"][(v[1]*2.).round()as usize]),format!("Bubbles: {}",["None","Drifting","Everywhere"][(v[2]*2.).round()as usize])].into_iter().enumerate(){buttons.push((r(254.+i as f64*274.,466.,264.,38.),text,Action::VrPart(i)));}}
                if !["plain","passthrough","passthrough-vr"].contains(&self.draft_background.as_str()){for(i,(label,action))in [("Code & parameters",Action::EditBackground),("Reload shader",Action::ReloadBackground),("Duplicate",Action::CopyBackground)].into_iter().enumerate(){buttons.push((r(254.+i as f64*274.,466.,264.,38.),label.into(),action));}}
                if super::background::source().is_some_and(|code|code.contains("video_at(")){buttons.push((r(254.,520.,820.,38.),format!("Video: {}",super::background::video_label()),Action::BackgroundVideo));}
                else if super::background::source().is_some_and(|code|code.contains("audio_at(")||code.contains("simulation:")){buttons.push((r(254.,520.,540.,38.),format!("Audio file: {}",super::background::audio_label()),Action::BackgroundAudio));buttons.push((r(812.,520.,258.,38.),"Use DAW output".into(),Action::BackgroundOutput));}
            } else if self.themes_page {
                if self.theme_supported {
                    let names=super::cardinal_theme::presets(&super::cardinal_theme::root());
                    let page=self.theme_page.min(names.len().saturating_sub(1)/6);
                    for (i,name) in names.iter().enumerate().skip(page*6).take(6) {
                        let slot=i%6;
                        buttons.push((r(254.+(slot%3) as f64*278.,124.+(slot/3) as f64*210.,264.,196.),super::cardinal_theme::display_label(&super::cardinal_theme::root(),name),Action::ThemeChoice(i)));
                    }
                    if page>0 {buttons.push((r(254.,556.,130.,32.),"Previous".into(),Action::ThemePage(page-1)));}
                    if (page+1)*6<names.len(){buttons.push((r(944.,556.,130.,32.),"Next".into(),Action::ThemePage(page+1)));}
                }
            } else if self.layout_page {
                let c=super::panel_pages::config();
                for e in 0..4{buttons.push((r(254.+e as f64*205.,110.,195.,44.),format!("{} panel: {}",super::panel_pages::EDGES[e],if c.hidden[e]{"Disabled"}else{"Enabled"}),Action::PanelEnabled(e)));}
                buttons.push((r(254.,580.,816.,36.),"Advanced: assign individual pages…".into(),Action::PageMap));
                for (axis,y) in [(0,184.),(1,380.)] {
                    for (value,x) in [(false,254.),(true,650.)] {
                        buttons.push((r(x,y,374.,150.),if value{"Swapped"}else{"Standard"}.into(),Action::Placement(axis,value)));
                    }
                }
            } else {
                buttons.push((r(254.,488.,208.,34.),"Small handles".into(),Action::SmallHandles(true)));
                buttons.push((r(470.,488.,228.,34.),"Large handles".into(),Action::SmallHandles(false)));
                for (i,n) in [100u16,115,130,150,180].into_iter().enumerate(){buttons.push((r(254.+i as f64*164.,532.,158.,40.),format!("Text {n}%"),Action::FontSize(n)));}
                for (i,p) in [WaveformPalette::Pcm24Rgb,WaveformPalette::Rainbow,WaveformPalette::Cardinal,WaveformPalette::LiquidInk].into_iter().enumerate() {
                    buttons.push((r(254.+i as f64*132.,142.,124.,78.),p.label().into(),Action::Palette(p)));
                }
                for (i,finish) in [ClipFinish::Aluminum,ClipFinish::BlackAluminum,ClipFinish::LiquidInk,ClipFinish::PorcelainBare,ClipFinish::ClassicTape].into_iter().enumerate() {
                    buttons.push((r(254.+(i%3) as f64*176.,254.+(i/3) as f64*78.,168.,72.),finish.label().into(),Action::Finish(finish)));
                }
                if !self.ar_backdrop {
                    for (v,x) in [(false,254.),(true,518.)] {
                        buttons.push((r(x,436.,256.,40.),if v{"Choose background…"}else{"Plain backdrop"}.into(),if v{Action::Backgrounds}else{Action::Background(false)}));
                    }
                }

            }
        }
        buttons.push((r(444.,638.,376.,40.),format!("System VST scan: {}",if super::plugin_discovery::enabled(){"On"}else{"Off"}),Action::SystemVst));
        Layout {rect:r(0.,0.,1100.,700.),buttons,scale}
    }
    fn routing_rect(&self,l:&Layout)->Rect {
        [l.rect[0]+240.*l.scale,l.rect[1]+12.*l.scale,700.*l.scale,520.*l.scale]
    }
    pub(crate) fn capture_shortcut(&mut self,editor:&Value)->bool {
        let Some(i)=self.binding_capture else{return false;};
        if !self.open||!self.controls||editor["focused"]==false {self.binding_capture=None;return false;}
        for e in editor["shortcut_presses"].as_array().into_iter().flatten() {
            let (Some(key),Some(mods))=(e[0].as_i64(),e[1].as_i64()) else{continue;};
            if key==256 {self.binding_capture=None;self.notice=Some("Shortcut change cancelled.".into());break;}
            if (340..=348).contains(&key){continue;}
            match super::controls::set(i,Some(super::controls::Binding{key:key as i32,mods:mods as i32&15})) {
                Ok(())=>{self.binding_capture=None;self.notice=Some("Shortcut saved.".into());},
                Err(e)=>self.notice=Some(e),
            }
            break;
        }
        true
    }
    pub fn update(
        &mut self,
        input: &Input,
        view: Viewport,
        open_hit: bool,
        blocked: bool,
        focused: bool,
    ) -> bool {
        if let Some(live)=self.performance.as_mut(){live.refresh();}
        let pressed = input.left && !self.previous_down;
        let released = !input.left && self.previous_down;
        self.previous_down = input.left;
        if !focused {
            self.pressed = None;
            self.routing.cancel();
            return self.open;
        }
        if !self.open {
            if blocked {
                self.pressed = None;
                return false;
            }
            if pressed && open_hit {
                self.pressed = Some(Action::Apply);
            }
            let captured = self.pressed.is_some();
            if released {
                if captured && open_hit {
                    self.show();
                }
                self.pressed = None;
            }
            return captured || self.open;
        }
        if let Some((i,rx,_))=&self.sound_import{let i=*i;match rx.try_recv(){Ok(result)=>{self.sound_import=None;match result{Ok(path)=>{self.draft_sounds[i].script=Some(path.to_string_lossy().into_owned());self.notice=Some("Custom audio ready. Preview or edit the sound, then Apply.".into());},Err(e)=>self.notice=Some(e)}},Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.sound_import=None;self.notice=Some("Sound import stopped.".into());},Err(std::sync::mpsc::TryRecvError::Empty)=>{}}}
        if input.escape && !self.sound_picker.open {
            self.cancel();
            return true;
        }
        if self.sound_picker.open {
            self.sound_picker.input(&json!({"left":input.left,"pointer":input.pointer,"wheel":input.wheel,"escape":input.escape}),view);
            if let Some((paths,false))=self.sound_picker.take_selection() {
                if let (Some(i),Some(path))=(self.sound_picking.take(),paths.first()) {
                    if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("ck")){
                        match std::fs::read_to_string(path).map_err(|e|e.to_string()).and_then(|source|super::sound_setup::create_script(SOUND_CUES[i].0,&source)){Ok(path)=>{self.draft_sounds[i].script=Some(path.to_string_lossy().into_owned());self.notice=None;},Err(e)=>self.notice=Some(e)}
                    }else{
                        self.cancel_sound_import();let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));let token=cancel.clone();let path=path.clone();let (tx,rx)=std::sync::mpsc::channel();let cue=SOUND_CUES[i].0;
                        self.sound_import=Some((i,rx,cancel));self.notice=Some("Importing custom audio…".into());std::thread::spawn(move||{let _=tx.send(super::sound_setup::import_audio_script(cue,&path,&token));});
                    }
                }
            }
            if !self.sound_picker.open {self.previous_down=input.left;}
            return true;
        }
        let layout = self.layout(view);
        if self.routing_page { self.routing.update(input, self.routing_rect(&layout), layout.scale, pressed, released); }
        if pressed {
            self.pressed = input
                .pointer
                .and_then(|p| layout.buttons.iter().find(|(r, _, _)| contains(*r, p)))
                .map(|b| b.2);
        }
        if released {
    
            let action = self.pressed.take().filter(|a| {
                input.pointer.is_some_and(|p| {
                    layout
                        .buttons
                        .iter()
                        .any(|(r, _, b)| a == b && contains(*r, p))
                })
            });
            if matches!(action,Some(Action::Themes|Action::Layout|Action::Page(_)|Action::Routing)){self.trash_page=false;self.trash_confirm=false;}
            if matches!(action,Some(Action::Trash|Action::Themes|Action::Layout|Action::Page(_)|Action::Routing)){self.sounds_page=false;}
            if matches!(action,Some(Action::Sounds|Action::Trash|Action::Themes|Action::Layout|Action::Page(_)|Action::Routing)){self.audio.open=false;}
            if matches!(action,Some(Action::Audio|Action::Sounds|Action::Trash|Action::Themes|Action::Layout|Action::Page(_)|Action::Routing|Action::Backgrounds)){self.piano_page=false;}
            if matches!(action,Some(Action::Audio|Action::Sounds|Action::Trash|Action::Themes|Action::Layout|Action::Page(_)|Action::Routing|Action::Backgrounds|Action::PianoAppearance)){self.page_mapping=false;}
            if matches!(action,Some(Action::Audio|Action::Sounds|Action::Trash|Action::Themes|Action::Layout|Action::Page(_)|Action::Routing|Action::PianoAppearance)){self.accessibility_page=false;}
            if action.is_some() {
                self.binding_capture=None;
                if !matches!(action,Some(Action::MidiPage|Action::MidiLearn(_)|Action::MidiClear(_)|Action::MidiPanic)){self.midi_page=false;self.midi.learn=None;}
                if action!=Some(Action::Performance){self.performance=None;}
            }
            match action {
                Some(Action::MidiLearn(i))=>self.midi.learn=(self.midi.learn!=Some(i)).then_some(i),
                Some(Action::MidiClear(i))=>self.midi.clear(i),
                Some(Action::MidiPanic)=>self.midi.panic(),
                Some(Action::MidiPage|Action::Performance)=>{
                    self.audio.open=false; self.routing.cancel(); self.routing_page=false;
                    self.controls=false; self.accessibility_page=false; self.piano_page=false;
                    self.trash_page=false; self.sounds_page=false; self.themes_page=false;
                    self.layout_page=false; self.page_mapping=false; self.background_page=false;
                    self.notice=None;
                    self.midi_page=action==Some(Action::MidiPage);
                    if !self.midi_page{self.performance.get_or_insert_with(crate::host::performance_telemetry::LiveUsage::start);}
                }
                Some(Action::Bind(i))=>{self.binding_capture=Some(i);self.notice=Some(format!("Press a shortcut for {} (Escape cancels)",super::controls::COMMANDS[i].label));},
                Some(Action::DefaultBinding(i))=>{self.notice=Some(match super::controls::restore(i){Ok(())=>"Default shortcut restored and saved.".into(),Err(e)=>e});},
                Some(Action::ClearBinding(i))=>{self.notice=Some(match super::controls::set(i,None){Ok(())=>"Shortcut cleared and saved.".into(),Err(e)=>e});},
                Some(Action::ResetBindings)=>{self.notice=Some(match super::controls::reset(){Ok(())=>"Default shortcuts restored and saved.".into(),Err(e)=>e});},
                Some(Action::BindingPage(next))=>{let last=(super::controls::COMMANDS.len()-1)/8;self.binding_page=if next{(self.binding_page+1).min(last)}else{self.binding_page.saturating_sub(1)};},
                Some(Action::Accessibility)=>{self.accessibility_page=true;self.audio.open=false;self.controls=false;self.page_mapping=false;self.piano_page=false;self.sounds_page=false;self.trash_page=false;self.themes_page=false;self.layout_page=false;self.routing_page=false;},
                Some(Action::Language(i))=>{if let Some(language)=super::localization::languages().get(i){if let Err(e)=super::localization::set(language["id"].as_str(),None,None,None){self.notice=Some(e);}}},
                Some(Action::LanguagePage(next))=>{self.language_page=if next{(self.language_page+1)%super::localization::languages().len().div_ceil(15)}else{self.language_page.saturating_sub(1)};},
                Some(Action::FeedbackSound(i))=>{if let Err(e)=self.toggle_feedback_sound(i){self.notice=Some(e);}},
                Some(Action::Keyboard)=>{let c=super::localization::config();if let Err(e)=super::localization::set_keyboard(!c.keyboard_navigation){self.notice=Some(e);}},
                Some(Action::Reader)=>{let c=super::localization::config();if let Err(e)=super::localization::set(None,Some(!c.screen_reader),None,None){self.notice=Some(e);}},
                Some(Action::Speech)=>{let c=super::localization::config();if let Err(e)=super::localization::set(None,None,Some(!c.spoken_guidance),None){self.notice=Some(e);}},
                Some(Action::CursorAppearance)=>{self.cursor_request=self.cursor_request.wrapping_add(1);},
                Some(Action::PageMap)=>self.page_mapping=true,
                Some(Action::PageLocation(page))=>super::panel_pages::cycle(page),
                Some(Action::PanelEnabled(edge))=>{if let Err(e)=super::panel_pages::toggle_panel(edge){self.notice=Some(e);}},
                Some(Action::PagePreset(index))=>super::panel_pages::preset(index),
                Some(Action::PianoAppearance)=>{self.piano_page=true;self.audio.open=false;self.background_page=false;self.sounds_page=false;self.trash_page=false;self.themes_page=false;self.controls=false;self.routing_page=false;self.layout_page=false;},
                Some(Action::PianoPalette(action))=>super::piano_appearance::palette_action(action,input.shift),
                Some(Action::PianoStyle(i))=>super::piano_appearance::preview_style(i),
                Some(Action::Camera(piano))=>super::piano_appearance::cycle_camera(piano),
                Some(Action::PianoBackground(i))=>{if let Some(e)=super::piano_appearance::backgrounds().get(i){if let Err(e)=super::piano_appearance::preview_background(&e.id){self.notice=Some(e);}}},
                Some(Action::PianoBackgroundPage(i))=>self.piano_background_page=i,
                Some(Action::PianoEdit)=>{if let Err(e)=super::background::edit(&super::piano_appearance::config().background){self.notice=Some(e);}},
                Some(Action::SystemVst)=>{match super::plugin_discovery::set(!super::plugin_discovery::enabled()){Ok(())=>self.notice=Some(if super::plugin_discovery::enabled(){"System VST scan enabled."}else{"System VST scan disabled. Restart Mirror to remove already discovered plug-ins."}.into()),Err(e)=>self.notice=Some(e)}},
                Some(Action::Audio)=>self.show_audio(),
                Some(Action::AudioControl(id))=>{self.audio.action(id);if id==5 && self.audio.restart{self.cancel();}},
                Some(Action::Sounds)=>{self.background_page=false;self.sounds_page=true;self.trash_page=false;self.themes_page=false;self.layout_page=false;self.controls=false;self.routing_page=false;self.routing.cancel();},
                Some(Action::SoundMute(i))=>self.draft_sounds[i].muted=!self.draft_sounds[i].muted,
                Some(Action::SoundVolume(i,delta))=>self.draft_sounds[i].volume=(self.draft_sounds[i].volume as i16+delta).clamp(0,100) as u16,
                Some(Action::SoundDefault(i))=>self.draft_sounds[i].script=None,
                Some(Action::SoundChoose(i))=>{self.cancel_sound_import();self.sound_picking=Some(i);self.sound_picker.open_custom_sound();},
                Some(Action::SoundEdit(i))=>{let script=self.draft_sounds[i].script.clone().unwrap_or_else(||format!("Procedures/chuck/daw/{}.ck",SOUND_CUES[i].0));let path=PathBuf::from(&script);let path=if path.is_absolute(){path}else{super::cardinal_theme::root().join(path)};let result=std::fs::read_to_string(path).map_err(|e|e.to_string()).and_then(|s|super::sound_setup::create_script(SOUND_CUES[i].0,&s)).and_then(|p|{super::sound_setup::open_editor(&p)?;Ok(p)});match result{Ok(p)=>self.draft_sounds[i].script=Some(p.to_string_lossy().into_owned()),Err(e)=>self.notice=Some(e)}},
                Some(Action::SoundPreview(i))=>{let mut choice=self.draft_sounds[i].clone();choice.muted=false;self.sound_preview=Some(Self::sound_choice(SOUND_CUES[i].0,Some(&choice)));},
                Some(Action::Trash)=>{self.background_page=false;self.trash_page=true;self.trash_confirm=false;self.routing_page=false;self.controls=false;self.trash_request=Some("list");},
                Some(Action::ClearTrash)=>{if self.trash_confirm {self.trash_request=Some("clear");self.trash_confirm=false;}else{self.trash_confirm=true;}},
                Some(Action::Backgrounds)=>{self.background_page=true;self.themes_page=false;self.controls=false;self.layout_page=false;self.routing_page=false;self.sounds_page=false;self.trash_page=false;},
                Some(Action::BackgroundModern)=>{match super::background::modern_pinwheel(self.draft_background!="pinwheel"){Ok(id)=>self.draft_background=id,Err(e)=>self.notice=Some(e)}},
                Some(Action::BackgroundPinwheel)=>{let mut values=super::background::parameters();values[0]=if values[0]>0.5{0.}else{1.};super::background::set_parameters(values);if let Err(e)=super::background::save_parameters(&self.draft_background){self.notice=Some(e);}},
                Some(Action::BackgroundPage(page))=>self.background_offset=page,
                Some(Action::VrPart(i))=>{let mut v=super::background::parameters();v[i]=if i==0{if v[i]<0.5{1.}else{0.}}else{((v[i]*2.).round()+1.)%3./2.};super::background::set_parameters(v);if let Err(e)=super::background::save_parameters("passthrough-vr"){self.notice=Some(e);}},
                Some(Action::BackgroundChoice(i))=>{if let Some(entry)=super::background::entries().get(i){if let Err(e)=self.choose_background(&entry.id){self.notice=Some(e);}}},
                Some(Action::BackgroundVideo)=>{if let Err(e)=super::background::choose_video(){self.notice=Some(e);}},
                Some(Action::BackgroundAudio)=>{if let Err(e)=super::background::choose_audio(){self.notice=Some(e);}},
                Some(Action::BackgroundOutput)=>{if let Err(e)=super::background::use_output_audio(){self.notice=Some(e);}},
                Some(Action::EditBackground)=>{if let Err(e)=super::background::edit(&self.draft_background){self.notice=Some(e);}},
                Some(Action::ReloadBackground)=>{let id=self.draft_background.clone();if let Err(e)=self.choose_background(&id){self.notice=Some(e);}},
                Some(Action::CopyBackground)=>{match super::background::duplicate(&self.draft_background){Ok(id)=>{if let Err(e)=self.choose_background(&id){self.notice=Some(e);}},Err(e)=>self.notice=Some(e)}},
                Some(Action::Themes)=>{self.background_page=false;self.themes_page=true;self.layout_page=false;self.controls=false;self.routing_page=false;self.routing.cancel();},
                Some(Action::Layout)=>{self.background_page=false;self.themes_page=false;self.layout_page=true;self.controls=false;self.routing_page=false;self.routing.cancel();},
                Some(Action::SmallHandles(enabled))=>super::track_handles::preview_small(enabled),
                Some(Action::FontSize(n))=>{self.draft_font_percent=n;set_font_percent(n);},
                Some(Action::Palette(p))=>self.draft_waveform_palette=p,
                Some(Action::Finish(v))=>self.draft_finish=v,
                Some(Action::Placement(axis,v))=>self.draft_placement[axis]=v,
                Some(Action::Background(v))=>{if !self.ar_backdrop {let id=if v{"passthrough"}else{"plain"};if let Err(e)=self.choose_background(id){self.notice=Some(e);}}},
                Some(Action::MatrixColors)=>{
                    let name=super::cardinal_theme::canonical_name(&self.draft_theme);
                    if !self.draft_matrix_color_themes.remove(name){self.draft_matrix_color_themes.insert(name.to_owned());}
                },
                Some(Action::Edison3d(modeled))=>self.draft_edison_3d=modeled,
                Some(Action::MeterHousing)=>{
                    let name=super::cardinal_theme::canonical_name(&self.draft_theme);
                    if !self.draft_bare_meter_themes.remove(name){self.draft_bare_meter_themes.insert(name.to_owned());}
                },
                Some(Action::FaderHousing)=>{
                    let name=super::cardinal_theme::canonical_name(&self.draft_theme);
                    if !self.draft_bare_fader_themes.remove(name){self.draft_bare_fader_themes.insert(name.to_owned());}
                },
                Some(Action::ThemeLibrary)=>{self.background_page=false;self.themes_page=true;},
                Some(Action::ThemePage(page))=>self.theme_page=page,
                Some(Action::ThemeChoice(i))=>{if let Some(name)=super::cardinal_theme::presets(&super::cardinal_theme::root()).get(i){
                    if let Err(e)=self.preview_theme(name,false){self.notice=Some(e);}
                }},
                Some(Action::ClipDisplay)=>{self.draft_waveform_clips=!self.draft_waveform_clips;},
                Some(Action::Page(controls)) => {self.background_page=false; self.themes_page=false; self.controls = controls; self.layout_page=false; self.routing_page = false; self.routing.cancel(); },
                Some(Action::Routing) => {self.background_page=false; self.themes_page=false; self.routing_page = true; self.layout_page=false; self.controls=false; self.routing.cancel(); },
                Some(Action::Reset) => {
                    if self.piano_page{super::piano_appearance::preview_palette(&Default::default());super::piano_appearance::preview_style(0);let _=super::piano_appearance::preview_background("plain");}
                    else if self.sounds_page {self.cancel_sound_import();self.draft_sounds=Default::default();}
                    else if self.themes_page {
                        if let Err(e)=self.preview_theme(super::cardinal_theme::DEFAULT_THEME,true){self.notice=Some(e);}
                        self.draft_matrix_color_themes.remove(super::cardinal_theme::DEFAULT_THEME);
                        self.draft_bare_meter_themes.remove(super::cardinal_theme::DEFAULT_THEME);
                        self.draft_bare_fader_themes.remove(super::cardinal_theme::DEFAULT_THEME);
                    }
                    else if self.page_mapping {super::panel_pages::preset(0);}
                    else if self.layout_page {self.draft_placement=[false;2];}
                    else {self.draft_font_percent=130;set_font_percent(130);self.draft_waveform_palette=WaveformPalette::Cardinal;self.draft_finish=ClipFinish::default();self.draft_waveform_clips=false;if !self.ar_backdrop{self.draft_passthrough=false;}}
                },
                Some(Action::CreateTheme) => {
                    self.cancel();
                    self.create_theme=true;
                },
                Some(Action::RedoOnboarding) => {
                    self.cancel();
                    self.redo_onboarding=true;
                },
                Some(Action::Cancel) => self.cancel(),
                Some(Action::Apply) => return self.apply_changes(),
                None => {}
            }
        }
        true
    }
    pub fn surface(&self, view: Viewport, pointer: Option<[f64; 2]>) -> Value {
        if !self.open {
            return Value::Null;
        }
        if self.sound_picker.open {return self.sound_picker.surface(view);}
        let l = self.layout(view);
        let s = l.scale;
        let [x, y, _, _] = l.rect;
        let mut faces = Vec::new();
        let mut labels = Vec::new();
        let mut images = Vec::new();
        let mut artwork=Vec::new();
        let face = |r: Rect, c: [u8; 3]| json!({"rect":r,"color":c,"radius":8.,"alpha":0.46});
        let label = |r: Rect, text: &str, size: f64, center: bool| json!({"rect":r,"text":text,"size":size,"center":center,"color":[225,235,237]});
        let r=|a:f64,b:f64,w:f64,h:f64|[x+a*s,y+b*s,w*s,h*s];
        faces.push(json!({"rect":[0.,0.,view.width,view.height],"color":[12,22,30],"radius":0.,"alpha":0.18}));
        faces.push(face(r(0.,0.,234.,700.),[42,59,68]));
        faces.push(face(r(234.,620.,866.,80.),[42,59,68]));
        labels.push(label(r(24.,30.,200.,40.),"DAW Settings",24.*s,false));
        let title=if self.midi_page{"External MIDI"}else if self.performance.is_some(){"Performance"}else if self.accessibility_page{"Language & accessibility"}else if self.piano_page{"Piano appearance"}else if self.background_page{"Themes"}else if self.page_mapping{"Panel pages"}else if self.audio.open{"Audio device"}else if self.sounds_page{"DAW SFX"}else if self.trash_page{"Sample trash"}else if self.themes_page{"Themes"}else if self.routing_page{"Audio routing"}else if self.controls{"Controls"}else if self.layout_page{"Panel layout"}else{"Themes"};
        labels.push(label(r(254.,32.,if self.theme_section(){156.}else{800.},36.),title,25.*s,false));
        let hint=if self.midi_page{"Arm an instrument track to play. Choose Learn, then move a slider or button."}else if self.performance.is_some(){"Live usage updates once a second while this page is open."}else if self.piano_page{"Piano note styles and backgrounds are independent of the arrangement. Preview, then Apply to keep them."}else if self.background_page{"Choose a background. Edit shader opens your editable copy; save it, then Reload shader. Apply keeps your choice."}else if self.audio.open{"Choose your input and output, then select Apply devices & return."}else if self.sounds_page{"Choose a ChucK sound script, set volume or mute, and preview. Apply to keep changes."}else if self.trash_page{"Removed samples stay here until you explicitly empty the trash. No automatic deletion."}else if self.routing_page{"Routing changes take effect immediately. Use content Undo to restore a route."}else if self.controls{"Click a command, then press a shortcut. Changes and resets save immediately."}else{"Preview your choices, then Apply & return to keep them."};
        if self.theme_section() {
            let name=super::cardinal_theme::canonical_name(&self.draft_theme);
            let title=Path::new(name).file_stem().and_then(|n|n.to_str()).unwrap_or(name);
            labels.push(label(r(704.,76.,144.,30.),&title.chars().take(18).collect::<String>(),15.*s,false));
        } else {
            labels.push(label(r(254.,78.,820.,28.),hint,13.*s,false));
        }
        if self.midi_page{
            faces.push(face(r(254.,122.,820.,108.),[49,72,84]));
            labels.push(label(r(272.,134.,780.,34.),&self.midi.status.chars().take(74).collect::<String>(),18.*s,false));
            labels.push(label(r(272.,178.,780.,30.),if self.midi.last.is_empty(){"Listening on all channels"}else{&self.midi.last},15.*s,false));
            for (i,name) in ["Track volume","Mute","Solo"].iter().enumerate(){
                let y=264.+i as f64*72.;
                let binding=if self.midi.learn==Some(i){"Move a control…".into()}else{self.midi.mapping[i].map(|n|format!("CC {n}")).unwrap_or_else(||"Unassigned".into())};
                labels.push(label(r(272.,y,230.,42.),name,18.*s,false));
                labels.push(label(r(528.,y,210.,42.),&binding,16.*s,false));
            }
            labels.push(label(r(510.,506.,550.,44.),"CC 1 controls modulation. CC 64 holds sustain.",14.*s,false));
            if let Some(err)=&self.midi.error{labels.push(label(r(272.,564.,780.,26.),err,14.*s,false));}
        }else if let Some(live)=&self.performance {
            let rows=[
                ("GUI","Workstation interface · CPU use relative to one core"),
                ("DSP","Audio processing · share of the buffer deadline used"),
                ("Game rendering","Scene rendering · CPU use relative to one core"),
                ("Overall GPU","Device activity across all apps · busiest GPU"),
            ];
            for (i,(name,detail)) in rows.iter().enumerate(){
                let y=126.+i as f64*108.;
                faces.push(face(r(254.,y,820.,96.),[49,72,84]));
                labels.push(label(r(272.,y+7.,510.,30.),name,19.*s,false));
                labels.push(label(r(272.,y+36.,588.,24.),detail,13.*s,false));
                let value=live.percentages[i];
                let text=match value {
                    Some(v)=>format!("{v:.1}%"),
                    None if !live.ready=>"Measuring…".into(),
                    None if i==1=>"No audio callbacks".into(),
                    None=>"Unavailable".into(),
                };
                labels.push(label(r(864.,y+12.,194.,42.),&text,if value.is_some(){23.*s}else{14.*s},true));
                faces.push(face(r(272.,y+70.,784.,10.),[15,30,39]));
                if let Some(v)=value.filter(|v|*v>0.) {
                    let color=if i==1 && v>=100. {[255,144,91]}else{[100,213,194]};
                    let mut bar=face(r(272.,y+70.,(7.84*v.min(100.)).max(1.),10.),color);
                    bar["alpha"]=json!(1.);faces.push(bar);
                }
            }
            labels.push(label(r(254.,562.,820.,26.),"DSP above 100% means processing took longer than the available audio buffer.",14.*s,false));
        } else if self.page_mapping {labels.push(label(r(254.,566.,816.,24.),"Click a page to move it. Waveform and drum editors stay on horizontal panels.",13.*s,false));}
        else if self.audio.open {
            for (rect,text) in self.audio.labels(){labels.push(label(r(rect[0],rect[1],rect[2],rect[3]),&text,14.*s,false));}
        } else if self.sounds_page {
            for (i,(_,name)) in SOUND_CUES.iter().enumerate() {
                let y=118.+i as f64*52.;
                labels.push(label(r(254.,y,138.,38.),name,14.*s,false));
                labels.push(label(r(814.,y,60.,38.),&format!("{}%",self.draft_sounds[i].volume),13.*s,true));
            }
        } else if self.trash_page {
            labels.push(label(r(254.,120.,800.,30.),&format!("{} samples in USER/Trash",self.trash_entries.len()),18.*s,false));
            for (i,name) in self.trash_entries.iter().take(10).enumerate(){labels.push(label(r(254.,164.+i as f64*30.,800.,28.),name,15.*s,false));}
            if self.trash_entries.len()>10 {labels.push(label(r(254.,470.,800.,28.),"Additional samples are included when emptying trash.",14.*s,false));}
            if self.trash_confirm {labels.push(label(r(254.,490.,800.,28.),"This permanently deletes every trashed sample and cannot be undone.",14.*s,false));}
        } else if self.routing_page {
            self.routing.draw(self.routing_rect(&l),s,pointer,&mut faces,&mut labels);
        } else if self.accessibility_page {
            labels.push(label(r(254.,586.,820.,24.),"Some text is still in English.",16.*s,false));
            labels.push(label(r(254.,610.,820.,24.),"Control-Tab navigates when Keyboard navigation is on. Point at controls for spoken labels.",14.*s,false));
        } else if self.controls {
            if self.notice.is_none(){labels.push(label(r(254.,532.,820.,30.),"Musical typing, Enter/Tab, arrows and world navigation keep their mappings.",13.*s,false));}
        } else if self.piano_page {
            labels.push(label(r(254.,106.,820.,22.),"Piano note style",16.*s,false));labels.push(label(r(254.,264.,820.,28.),"Piano background",16.*s,false));
        } else if self.background_page {
            if let Some(error)=super::background::error(){labels.push(label(r(254.,568.,820.,50.),&error,12.*s,false));}
        } else if self.themes_page {
            let count=super::cardinal_theme::presets(&super::cardinal_theme::root()).len();
            labels.push(label(r(400.,556.,520.,30.),&format!("Page {} of {} · baked artwork previews",self.theme_page.min(count.saturating_sub(1)/6)+1,count.div_ceil(6).max(1)),12.*s,true));
            if !self.theme_supported {labels.push(label(r(254.,140.,700.,30.),"Theme selection requires WebGPU",16.*s,false));}
        } else if self.layout_page {
            labels.push(label(r(254.,154.,750.,30.),"Left / right panels",17.*s,false));
            labels.push(label(r(254.,340.,750.,30.),"Top / bottom panels",17.*s,false));
        } else {
            for (y,text) in [(110.,"Waveform style"),(222.,"Clip finish"),(404.,"Background")] {
                labels.push(label(r(254.,y,510.,28.),text,16.*s,false));
            }
            if self.ar_backdrop {labels.push(label(r(254.,438.,500.,30.),"AR view is controlled by your current session",13.*s,false));}
            if self.notice.is_none(){labels.push(label(r(254.,578.,810.,30.),"Apply saves these settings for the selected theme.",13.*s,false));}
            faces.push(face(r(790.,112.,284.,364.),[52,71,81]));
            labels.push(label(r(808.,120.,250.,30.),"APPEARANCE PREVIEW",14.*s,false));
            labels.push(label(r(808.,440.,250.,32.),if self.preview_ready(){"Actual soundtrack / clip artwork"}else{"Loading soundtrack waveform..."},12.*s,false));
            for row in 0..3 {
                let yy=178.+row as f64*96.;
                let palette=[WaveformPalette::Pcm24Rgb,WaveformPalette::Rainbow,WaveformPalette::LiquidInk][row];
                artwork.push(self.clip_preview(r(806.,yy,252.,66.),self.draft_finish.name(),palette.name()));
                labels.push(label(r(814.,yy-23.,240.,20.),palette.label(),11.*s,false));
            }
        }
        if let Some(message)=&self.notice {labels.push(label(r(254.,if self.controls{532.}else{590.},820.,30.),message,12.*s,false));}
        for (r, text, action) in &l.buttons {
            let hovered = pointer.is_some_and(|p| contains(*r, p));
            let selected=match action {
                Action::MidiPage=>self.midi_page,
                Action::MidiLearn(i)=>self.midi.learn==Some(*i),
                Action::Performance=>self.performance.is_some(),
                Action::Sounds=>self.sounds_page,
                Action::SoundMute(i)=>self.draft_sounds[*i].muted,
                Action::Audio=>self.audio.open,
                Action::Trash=>!self.audio.open&&self.trash_page,
                Action::Page(true)=>self.controls,
                Action::Page(false)=>self.theme_section()&&!self.themes_page,
                Action::Themes=>self.theme_section(),
                Action::ThemeLibrary=>self.themes_page,
                Action::Layout=>!self.trash_page&&self.layout_page,
                Action::Routing=>self.routing_page,
                Action::SmallHandles(enabled)=>*enabled==super::track_handles::small(),
                Action::FontSize(n)=>*n==self.draft_font_percent,
                Action::Palette(p)=>*p==self.draft_waveform_palette,
                Action::Finish(v)=>*v==self.draft_finish,
                Action::Placement(i,v)=>self.draft_placement[*i]==*v,
                Action::PianoStyle(i)=>super::piano_appearance::style_code()==*i,
                Action::PianoBackground(i)=>super::piano_appearance::backgrounds().get(*i).is_some_and(|e|e.id==super::piano_appearance::config().background),
                Action::PianoAppearance=>self.piano_page,
                Action::Background(v)=>if *v {self.draft_background!="plain"} else {self.draft_background=="plain"},
                Action::BackgroundChoice(i)=>super::background::entries().get(*i).is_some_and(|e|super::background::same_choice(&e.id,&self.draft_background)),
                Action::MatrixColors=>self.draft_matrix_color_themes.contains(super::cardinal_theme::canonical_name(&self.draft_theme)),
                Action::MeterHousing=>!self.draft_bare_meter_themes.contains(super::cardinal_theme::canonical_name(&self.draft_theme)),
                Action::FaderHousing=>!self.draft_bare_fader_themes.contains(super::cardinal_theme::canonical_name(&self.draft_theme)),
                Action::Edison3d(modeled)=>*modeled==self.draft_edison_3d,
                Action::ThemeChoice(i)=>super::cardinal_theme::presets(&super::cardinal_theme::root()).get(*i).is_some_and(|n|super::cardinal_theme::canonical_name(&self.draft_theme)==n),
                _=>false,
            };
            let color=if selected{[100,159,180]}else if hovered{[93,123,138]}else{[55,76,89]};
            faces.push(face(*r, color));
            let mut text_rect=*r;
            if matches!(action,Action::Palette(_)|Action::Finish(_)|Action::Placement(_, _)){text_rect[3]=28.*s;}
            if let Action::ThemeChoice(i)=action {
                text_rect[3]=38.*s;
                let preview=[r[0]+8.*s,r[1]+40.*s,r[2]-16.*s,r[3]-48.*s];
                if let Some(png)=super::cardinal_theme::presets(&super::cardinal_theme::root()).get(*i).and_then(|name|self.theme_thumbnails.get(name)) {
                    images.push(json!({"rect":preview,"png":png}));
                } else {labels.push(label(preview,"Preview unavailable",12.*s,true));}
            }
            labels.push(label(text_rect, text, 12. * s, true));
            if let Action::Palette(p)=action {
                artwork.push(self.clip_preview([r[0]+7.*s,r[1]+32.*s,r[2]-14.*s,r[3]-36.*s],self.draft_finish.name(),p.name()));
            }
            if let Action::Finish(finish)=action {
                artwork.push(self.clip_preview([r[0]+7.*s,r[1]+32.*s,r[2]-14.*s,r[3]-36.*s],finish.name(),self.draft_waveform_palette.name()));
            }
            if let Action::Placement(axis,swapped)=action {
                let xx=r[0]+65.*s;let yy=r[1]+40.*s;
                faces.push(face([xx,yy,244.*s,92.*s],[27,23,32]));
                for j in 0..2 {
                    let name=if *axis==0 {if (j==0)^*swapped{"Browser"}else{"Mixer"}}else if (j==0)^*swapped{"Transport"}else{"Editor"};
                    let rr=if *axis==0{[xx+j as f64*170.*s,yy,74.*s,92.*s]}else{[xx,yy+j as f64*64.*s,244.*s,28.*s]};
                    faces.push(face(rr,[103,62,100]));labels.push(label(rr,name,11.*s,true));
                }
            }
        }
        json!({"clip":[0.,0.,view.width,view.height],"frosted_glass":[l.rect],"browser_faces":faces,"labels":labels,"preview_images":images,"preview_artwork":artwork,"accessibility":l.buttons.iter().enumerate().map(|(i,(r,t,_))|super::localization::button(format!("settings-{i}"),t,*r)).collect::<Vec<_>>()})
    }
}
fn palette_color(p:WaveformPalette,i:usize)->[u8;3] {
    match p {
        WaveformPalette::LiquidInk=>[28,21,30],WaveformPalette::Cardinal=>[[243,123,154],[244,182,112],[172,145,236]][i%3],
        WaveformPalette::Rainbow=>[[245,117,143],[247,195,106],[120,218,185],[137,162,248]][(i/5)%4],
        WaveformPalette::Pcm24Rgb=>[80+(i*37%175) as u8,80+(i*61%175) as u8,80+(i*97%175) as u8],
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn hover_sfx_migrates_old_eight_cues_without_changing_them(){
        let old=serde_json::json!((0..8).map(|i|serde_json::json!({"volume":i*10,"muted":true,"script":null})).collect::<Vec<_>>());
        let choices=super::load_sound_choices(&old);
        assert_eq!(choices.len(),9);assert!(choices[..8].iter().all(|c|c.muted));
        assert_eq!(choices[7].volume,70);assert!(!choices[8].muted);assert_eq!(choices[8].volume,100);
    }
    #[test]
    fn onboarding_sfx_isolated_from_daw_mutes_until_guide_closes(){
        let folder=std::env::temp_dir().join(format!("mirror-onboarding-sfx-{}",std::process::id()));
        let mut settings=super::Settings::default();settings.path=Some(folder.join("settings.json"));
        settings.sounds[3].muted=true;settings.sounds[8].volume=0;
        settings.prepare_onboarding_sounds().unwrap();assert!(settings.feedback_sound_on(3));assert!(settings.feedback_sound_on(8));
        settings.toggle_feedback_sound(3).unwrap();settings.prepare_onboarding_sounds().unwrap();assert!(!settings.feedback_sound_on(3));
        let saved:serde_json::Value=serde_json::from_slice(&std::fs::read(settings.path.as_ref().unwrap()).unwrap()).unwrap();
        assert_eq!(saved["onboarding_sfx_configured"],true);assert_eq!(saved["daw_sounds"][3]["muted"],true);
        settings.sounds[8].muted=true;settings.sounds[8].volume=0;assert!(settings.sound("button_hover").1>0.);
        settings.set_onboarding_sounds(false);assert_eq!(settings.sound("button_hover").1,0.);
        std::fs::remove_dir_all(folder).unwrap();
    }

    use super::*;
    fn view() -> Viewport {
        Viewport {
            width: 960.,
            height: 600.,
            canvas_scale: 1.,
        }
    }
    fn click(settings:&mut Settings,action:Action){
        let r=settings.layout(view()).buttons.into_iter().find(|b|b.2==action).unwrap().0;
        let mut input=Input{pointer:Some([r[0]+1.,r[1]+1.]),left:true,..Default::default()};
        settings.update(&input,view(),false,false,true);input.left=false;settings.update(&input,view(),false,false,true);
        if action == Action::Apply {
            assert!(!settings.open,"Settings Apply failed: {:?}",settings.notice);
        }
    }
    #[test]
    fn settings_midi_learn_is_cancelled_on_exit(){
        if !super::super::external_midi::AVAILABLE{return;}
        let mut s=Settings::default();s.show();
        click(&mut s,Action::MidiPage);
        assert!(s.midi_page);
        click(&mut s,Action::MidiLearn(0));
        assert_eq!(s.midi.learn,Some(0));
        assert!(s.surface(view(),None)["labels"].as_array().unwrap().iter().any(|v|v["text"]=="Move a control…"));
        click(&mut s,Action::Performance);
        assert!(!s.midi_page && s.midi.learn.is_none());
    }
    #[test]
    fn settings_performance_is_live_only_on_its_page() {
        let mut s=Settings::default();s.show();
        click(&mut s,Action::Performance);
        let live=s.performance.as_mut().unwrap();
        live.ready=true;
        live.percentages=[Some(12.5),Some(107.5),Some(0.),None];
        let surface=s.surface(view(),None);
        for text in ["GUI","DSP","Game rendering","Overall GPU","12.5%","107.5%","0.0%","Unavailable"] {
            assert!(surface["labels"].as_array().unwrap().iter().any(|item|item["text"]==text),"{text}");
        }
        assert!(!s.layout(view()).buttons.iter().any(|b|b.2==Action::Reset));
        click(&mut s,Action::Layout);
        assert!(s.performance.is_none());
        click(&mut s,Action::Performance);
        click(&mut s,Action::Cancel);
        assert!(s.performance.is_none()&&!s.open);
    }
    #[test]
    fn piano_independent_camera_buttons_fit_preview_and_restore() {
        let mut s=Settings::default();s.show();
        let initial=super::super::piano_appearance::config();
        click(&mut s,Action::PianoAppearance);
        assert!(s.piano_preview());
        let i=super::super::piano_appearance::backgrounds().iter().position(|b|b.id=="passthrough").unwrap();
        click(&mut s,Action::PianoBackground(i));
        assert!(super::super::piano_appearance::passthrough());
        click(&mut s,Action::Camera(true));
        let current=super::super::piano_appearance::config();
        assert_ne!(initial.cameras[1],current.cameras[1]);
        assert_eq!(initial.cameras[0],current.cameras[0]);
        click(&mut s,Action::Cancel);
        assert_eq!(initial.cameras,super::super::piano_appearance::config().cameras);
    }
    #[test]
    fn matrix_colors_are_opt_in_and_saved_per_theme() {
        let path=std::env::temp_dir().join(format!("mirror-matrix-colors-{}.json",crate::platform_runtime::process_id()));
        let mut settings=Settings{path:Some(path.clone()),..Default::default()};
        settings.load();
        assert!(!settings.matrix_colors());
        settings.show();
        settings.draft_theme=super::super::cardinal_theme::DEFAULT_THEME.into();
        click(&mut settings,Action::Themes);
        click(&mut settings,Action::MatrixColors);
        assert!(!settings.matrix_colors());
        click(&mut settings,Action::Cancel);
        settings.show();
        assert!(settings.draft_matrix_color_themes.is_empty());
        settings.draft_theme=super::super::cardinal_theme::DEFAULT_THEME.into();
        click(&mut settings,Action::Themes);
        click(&mut settings,Action::MatrixColors);
        click(&mut settings,Action::Apply);
        let mut restored=Settings{path:Some(path.clone()),..Default::default()};
        restored.load();
        assert!(restored.matrix_colors());
        restored.applied_theme="March".into();
        assert!(!restored.matrix_colors());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn font_preference_applies_persists_and_cancel_restores() {
        let path=std::env::temp_dir().join(format!("mirror-font-{}.json",crate::platform_runtime::process_id()));
        let mut s=Settings{path:Some(path.clone()),..Default::default()};s.load();s.show();
        click(&mut s,Action::FontSize(150));assert_eq!(s.draft_font_percent,150);
        click(&mut s,Action::Apply);assert_eq!(s.font_percent,150);
        let mut restored=Settings{path:Some(path.clone()),..Default::default()};restored.load();assert_eq!(restored.font_percent,150);
        restored.show();click(&mut restored,Action::FontSize(100));restored.cancel();assert_eq!(restored.draft_font_percent,150);
        let _=std::fs::remove_file(path);set_font_percent(130);
    }
    #[test]
    fn waveform_palette_draft_cancel_apply_and_reload(){
        let path=std::env::temp_dir().join(format!("wormwood-wave-palette-{}.json",crate::platform_runtime::process_id()));
        let mut s=Settings::default();s.path=Some(path.clone());assert_eq!(s.waveform_palette(),"liquid-ink");
        s.show();{let next=s.draft_waveform_palette.next();click(&mut s,Action::Palette(next))};assert_eq!(s.waveform_palette(),"pcm24-rgb");assert_eq!(s.waveform_palette,WaveformPalette::LiquidInk); // Preview only until Apply.
        s.cancel();s.show();assert_eq!(s.draft_waveform_palette,WaveformPalette::LiquidInk);
        for expected in ["pcm24-rgb","rainbow","cardinal","liquid-ink"]{
          {let next=s.draft_waveform_palette.next();click(&mut s,Action::Palette(next))};click(&mut s,Action::Apply);assert_eq!(s.waveform_palette(),expected);
          let mut restored=Settings::default();restored.path=Some(path.clone());restored.load();assert_eq!(restored.waveform_palette(),expected);s.show();
        }
        let mut legacy:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();legacy["waveform_palette"]=json!("pcm24-rgb");legacy.as_object_mut().unwrap().remove("waveform_color_revision");std::fs::write(&path,serde_json::to_vec(&legacy).unwrap()).unwrap();
        let mut restored=Settings::default();restored.path=Some(path.clone());restored.load();assert_eq!(restored.waveform_palette(),"cardinal");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn clip_finish_defaults_to_liquid_ink_and_apply_cancel_reset_persist(){
        let path=std::env::temp_dir().join(format!("wormwood-clip-finish-{}.json",crate::platform_runtime::process_id()));
        let mut s=Settings::default();s.path=Some(path.clone());
        assert_eq!(s.clip_finish(),"porcelain");s.show();click(&mut s,Action::Finish(ClipFinish::BlackAluminum));
        assert_eq!(s.clip_finish(),"black-aluminum");assert_eq!(s.finish,ClipFinish::LiquidInk); // Preview only until Apply.
        click(&mut s,Action::Cancel);s.show();assert_eq!(s.draft_finish,ClipFinish::LiquidInk);
        click(&mut s,Action::Finish(ClipFinish::BlackAluminum));click(&mut s,Action::Apply);
        assert!(!s.open);assert_eq!(s.clip_finish(),"black-aluminum");
        let mut restored=Settings::default();restored.path=Some(path.clone());restored.load();
        assert_eq!(restored.clip_finish(),"black-aluminum");
        restored.show();click(&mut restored,Action::Reset);click(&mut restored,Action::Apply);
        assert_eq!(restored.clip_finish(),"porcelain");
        let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["clip_finish"],"porcelain");
        // Pre-existing preference files select the current default.
        let mut old=saved;old.as_object_mut().unwrap().remove("clip_finish");
        std::fs::write(&path,serde_json::to_vec(&old).unwrap()).unwrap();
        let mut legacy=Settings::default();legacy.path=Some(path.clone());legacy.load();
        assert_eq!(legacy.clip_finish(),"porcelain");std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn legacy_aluminum_migrates_but_new_explicit_choices_survive_reload() {
        let path = std::env::temp_dir().join(format!("wormwood-finish-migration-{}.json", crate::platform_runtime::process_id()));
        save(Backdrop::Computer,&path, &Rig::default(), false, [false; 2], "ruby-3d", false,
            ClipFinish::Aluminum, WaveformPalette::Cardinal, 130, &Default::default(), &Default::default(), &Default::default(),&Default::default(),None).unwrap();
        let mut revisioned = Settings { path: Some(path.clone()), ..Default::default() };
        revisioned.load();
        assert_eq!(revisioned.clip_finish(), "aluminum");
        let mut old: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("clip_finish_revision");
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let mut migrated = Settings { path: Some(path.clone()), ..Default::default() };
        migrated.load();
        assert_eq!(migrated.clip_finish(), "porcelain");
        migrated.show();
        click(&mut migrated, Action::Finish(ClipFinish::Aluminum));
        click(&mut migrated, Action::Apply);
        let mut explicit = Settings { path: Some(path.clone()), ..Default::default() };
        explicit.load();
        assert_eq!(explicit.clip_finish(), "aluminum");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn liquid_ink_finish_is_selectable_persistent_and_cancellable(){
        let path=std::env::temp_dir().join(format!("wormwood-liquid-ink-{}.json",crate::platform_runtime::process_id()));
        let mut s=Settings{path:Some(path.clone()),..Default::default()};s.load();s.show();
        click(&mut s,Action::Finish(ClipFinish::LiquidInk));
        assert_eq!(s.draft_finish,ClipFinish::LiquidInk);assert_eq!(s.clip_finish(),"porcelain");
        assert!(super::super::plugin_surface::valid(&json!({"groups":[s.surface(view(),None)]})));
        click(&mut s,Action::Apply);assert_eq!(s.clip_finish(),"porcelain");
        let mut restored=Settings{path:Some(path.clone()),..Default::default()};restored.load();
        assert_eq!(restored.clip_finish(),"porcelain");restored.show();
        click(&mut restored,Action::Finish(ClipFinish::Aluminum));restored.cancel();
        assert_eq!(restored.clip_finish(),"porcelain");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn timeline_waveforms_override_saved_spectral_choice() {
        let mut s=Settings::default();
        assert!(!s.spectral_clips());
        s.waveform_clips=false;
        s.show();
        assert!(!s.spectral_clips());
        assert!(!s.layout(view()).buttons.iter().any(|b|b.2==Action::ClipDisplay));
        s.cancel();
        assert!(!s.spectral_clips());
    }
    #[test]
    fn routing_tab_is_live_and_has_no_workspace_apply_or_reset() {
        let mut settings = Settings::default();
        settings.show();
        settings.routing.sync(&json!({"buses":(["L","S","FF","R"].iter().map(|c|json!({"id":format!("matrix-{c}"),"name":format!("Matrix {c}"),"kind":"matrix","output":"flown_array","output_channel":c})).collect::<Vec<_>>()),"physical_outputs":[{"id":"flown_array","name":"Flown Array","channels":["L","S","FF","R"]}]}));
        let r = settings.layout(view()).buttons.into_iter().find(|b| b.2 == Action::Routing).unwrap().0;
        let mut input = Input { pointer: Some([r[0]+1.,r[1]+1.]), left:true, ..Default::default() };
        settings.update(&input,view(),false,false,true);
        input.left=false;
        settings.update(&input,view(),false,false,true);
        assert!(settings.routing_page);
        assert!(settings.layout(view()).buttons.iter().all(|b| !matches!(b.2,Action::Apply|Action::Reset)));
        let surface=settings.surface(view(),None);
        assert!(surface["labels"].as_array().unwrap().iter().any(|l|l["text"]=="PHYSICAL OUTPUTS"));
        if let Some(path)=std::env::var_os("WORMWOOD_ROUTING_TEST_PREVIEW") {
            std::fs::write(path,serde_json::to_vec_pretty(&surface).unwrap()).unwrap();
        }
    }
    #[test]
    fn opening_release_cancel_and_focus_loss_do_not_leak() {
        let mut s = Settings::default();
        let mut i = Input::default();
        i.left = true;
        assert!(s.update(&i, view(), true, false, true));
        i.left = false;
        assert!(s.update(&i, view(), true, false, true));
        assert!(s.open);
        s.draft.lights[0][5] = 0.2;
        i.escape = true;
        assert!(s.update(&i, view(), false, false, true));
        assert!(!s.open);
        assert_eq!(s.draft, s.applied);
        i.escape = false;
        i.left = true;
        s.update(&i, view(), true, false, true);
        s.update(&i, view(), true, false, false);
        i.left = false;
        s.update(&i, view(), true, false, true);
        assert!(!s.open);
    }
    #[test]
    fn settings_roundtrip_keeps_light_choices() {
        let path = std::env::temp_dir().join(format!(
            "wormwood-settings-test-{}.json",
            crate::platform_runtime::process_id()
        ));
        let mut rig = Rig::default();
        rig.lights[1][0] = 35.;
        rig.lights[1][5] = 0.4;
        save(Backdrop::Computer,&path, &rig,false,[true, false],"ruby-3d",false,ClipFinish::Aluminum,WaveformPalette::Pcm24Rgb,130,&Default::default(),&Default::default(),&Default::default(),&Default::default(),None).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(Rig::parse(&v["lightbox"]).unwrap(), rig);
        assert_eq!(v["panel_placement"], json!([true, false]));
        assert_eq!(v["spectral_clips"],true);
        save(Backdrop::Computer,&path,&rig,false,[true,false],"ruby-3d",true,ClipFinish::Aluminum,WaveformPalette::Pcm24Rgb,130,&Default::default(),&Default::default(),&Default::default(),&Default::default(),None).unwrap();
        let v:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["spectral_clips"],false);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn layout_stays_inside_small_and_fullscreen_viewports() {
        let s = Settings::default();
        for (w, h) in [(640., 480.), (1920., 1200.), (320., 320.)] {
            let l = s.layout(Viewport {
                width: w,
                height: h,
                canvas_scale: 1.,
            });
            assert!(l.rect[0] >= 0. && l.rect[1] >= 0.);
            for (r, _, _) in l.buttons {
                assert!(
                    r[0] >= l.rect[0]
                        && r[0] + r[2] <= l.rect[0] + l.rect[2] + 0.01
                        && r[1] + r[3] <= l.rect[1] + l.rect[3] + 0.01
                );
            }
        }
    }
    #[test]
    fn settings_have_no_light_editor_and_cancel_discards_placement() {
        let mut s = Settings::default();
        s.show();
        let surface = s.surface(view(), None).to_string();
        assert!(!surface.to_lowercase().contains("lightbox"));
        click(&mut s,Action::Layout);
        let r = s.layout(view()).buttons.into_iter().find(|b| b.2 == Action::Placement(0,true)).unwrap().0;
        let mut i = Input { pointer: Some([r[0]+1., r[1]+1.]), left: true, ..Default::default() };
        s.update(&i, view(), false, false, true);
        i.left = false;
        s.update(&i, view(), false, false, true);
        assert!(s.draft_placement[0]);
        assert_eq!(s.panel_placement, None);
        s.cancel();
        s.show();
        assert_eq!(s.draft_placement, [false; 2]);
    }
    #[test]
    fn apply_persists_placement_without_editing_legacy_lighting() {
        let path = std::env::temp_dir().join(format!("wormwood-settings-apply-{}.json", crate::platform_runtime::process_id()));
        let mut s = Settings::default();
        s.path = Some(path.clone());
        s.applied.lights[0][5] = 0.3;
        let original = s.packet();
        s.show();
        s.draft_placement = [true, true];
        let r = s.layout(view()).buttons.into_iter().find(|b| b.2 == Action::Apply).unwrap().0;
        let mut i = Input { pointer: Some([r[0]+1., r[1]+1.]), left: true, ..Default::default() };
        s.update(&i, view(), false, false, true);
        i.left = false;
        s.update(&i, view(), false, false, true);
        assert!(!s.open);
        assert_eq!(s.panel_placement, Some([true, true]));
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["lightbox"], original);
        assert_eq!(saved["panel_placement"], json!([true, true]));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn edison_styles_follow_preset_apply_cancel_and_onboarding() {
        let root = super::super::cardinal_theme::root();
        let path = std::env::temp_dir().join(format!("mirror-edison-{}.json",crate::platform_runtime::process_id()));
        let settings = || Settings{path:Some(path.clone()),theme_supported:true,..Default::default()};
        super::super::cardinal_theme::select(&root,"July").unwrap();
        let mut s=settings();
        s.load();
        assert_eq!(s.edison_style(),"2d");
        s.show();
        click(&mut s,Action::Edison3d(true));
        assert_eq!(s.edison_style(),"3d");
        s.cancel();
        assert_eq!(s.edison_style(),"2d");
        s.show();
        click(&mut s,Action::ThemeLibrary);
        click(&mut s,Action::Edison3d(true));
        s.preview_theme("January",false).unwrap();
        assert_eq!(s.edison_style(),"3d");
        click(&mut s,Action::Edison3d(false));
        s.preview_theme("July",false).unwrap();
        assert_eq!(s.edison_style(),"3d");
        click(&mut s,Action::Apply);
        let mut loaded=settings();
        loaded.load();
        assert_eq!(loaded.edison_style(),"3d");
        loaded.show();
        loaded.preview_theme("January",false).unwrap();
        assert_eq!(loaded.edison_style(),"2d");
        loaded.cancel();
        loaded.start_onboarding_theme().unwrap();
        assert_eq!(loaded.edison_style(),"2d");
        let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["theme_appearances"]["July"]["edison_style"],"3d");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn theme_creation_is_routed_to_onboarding() {
        let settings = Settings { theme_supported: true, ..Default::default() };
        let buttons = settings.layout(view()).buttons;
        assert!(buttons.iter().all(|(_, title, _)| title != "Theme Studio"));
        if crate::platform_profile::CURRENT.native_desktop() {
            assert!(buttons.iter().any(|(_, title, action)| title == "Create via onboarding"
                && matches!(action, Action::CreateTheme)));
        }
    }
    #[test]
    fn theme_appearance_round_trip_and_cancel() {
        let path=std::env::temp_dir().join(format!("mirror-appearance-{}.json",crate::platform_runtime::process_id()));
        let settings=|| Settings{path:Some(path.clone()),theme_supported:true,..Default::default()};
        let mut s=settings();
        s.load();
        s.applied_theme="July".into();
        s.show();
        click(&mut s,Action::Palette(WaveformPalette::Rainbow));
        click(&mut s,Action::Finish(ClipFinish::BlackAluminum));
        click(&mut s,Action::FontSize(150));
        click(&mut s,Action::SmallHandles(true));
        click(&mut s,Action::ThemeLibrary);
        click(&mut s,Action::ThemeChoice(1));
        click(&mut s,Action::Page(false));
        click(&mut s,Action::FontSize(115));
        click(&mut s,Action::Apply);
        assert!(!s.open,"{:?}",s.notice);
        let mut restored=settings();
        restored.load();
        restored.show();
        assert_eq!(restored.draft_font_percent,115);
        restored.preview_theme("July",false).unwrap();
        assert_eq!(restored.draft_font_percent,150);
        assert_eq!(restored.draft_finish,ClipFinish::BlackAluminum);
        assert_eq!(restored.draft_waveform_palette,WaveformPalette::Rainbow);
        assert!(super::super::track_handles::square());
        assert!(super::super::track_handles::small());
        click(&mut restored,Action::FontSize(180));
        restored.cancel();
        restored.show();
        restored.preview_theme("July",false).unwrap();
        assert_eq!(restored.draft_font_percent,150);
        restored.cancel();
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn theme_cards_are_paged_and_use_baked_preview_images() {
        let mut settings=Settings::default(); settings.theme_supported=true; settings.show();
        click(&mut settings,Action::Themes);
        let surface=settings.surface(view(),None);
        assert_eq!(surface["preview_images"].as_array().unwrap().len(),6);
        assert!(super::super::plugin_surface::valid(&json!({"groups":[surface]})));
        let names=super::super::cardinal_theme::presets(&super::super::cardinal_theme::root());
        let mut seen=Vec::new();
        for page in 0..names.len().div_ceil(6) {
            settings.theme_page=page;
            for (r,_,action) in settings.layout(view()).buttons {
                if let Action::ThemeChoice(i)=action {
                    assert!(r[1]+r[3] < view().height*620./700.);
                    seen.push(i);
                }
            }
        }
        assert_eq!(seen,(0..names.len()).collect::<Vec<_>>());
        settings.theme_page=0; click(&mut settings,Action::ThemePage(1));
        assert_eq!(settings.theme_page,1);
    }
    #[test]
    fn theme_chooser_is_draft_until_apply_and_cancel_keeps_july_default() {
        let mut settings=Settings::default();settings.theme_supported=true;settings.applied_theme=super::super::cardinal_theme::DEFAULT_THEME.into();settings.show();click(&mut settings,Action::Themes);
        let button=settings.layout(view()).buttons.into_iter().find(|b|b.2==Action::ThemeChoice(1)).unwrap().0;
        let mut input=Input{pointer:Some([button[0]+2.,button[1]+2.]),left:true,..Default::default()};
        settings.update(&input,view(),false,false,true);input.left=false;settings.update(&input,view(),false,false,true);
        assert_ne!(settings.draft_theme,"July");assert_eq!(settings.applied_theme,"July");
        settings.cancel();assert_eq!(settings.draft_theme,"July");
    }
    #[test]
    fn fader_housing_draft_is_per_theme_and_independent_of_meter() {
        let path = std::env::temp_dir().join(format!("mirror-fader-{}.json",crate::platform_runtime::process_id()));
        let mut s=Settings{path:Some(path.clone()),..Default::default()};
        s.load();
        s.applied_theme="July".into();
        s.show();
        click(&mut s,Action::Themes);
        click(&mut s,Action::FaderHousing);
        assert!(!s.fader_housing() && s.meter_housing());
        s.draft_theme="October".into();
        assert!(s.fader_housing());
        s.cancel();
        assert!(s.fader_housing());
        s.show();
        click(&mut s,Action::Themes);
        click(&mut s,Action::FaderHousing);
        click(&mut s,Action::Apply);
        let mut loaded=Settings{path:Some(path.clone()),..Default::default()};
        loaded.load();
        assert!(!loaded.fader_housing() && loaded.meter_housing());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn meter_housing_is_per_theme_and_draft_changes_are_cancellable() {
        let mut settings=Settings::default();settings.applied_theme="July".into();settings.show();
        assert!(settings.meter_housing());
        click(&mut settings,Action::Themes);click(&mut settings,Action::MeterHousing);
        assert!(!settings.meter_housing());
        settings.draft_theme="October".into();assert!(settings.meter_housing());
        settings.draft_theme="ruby-3d".into();assert!(!settings.meter_housing());
        settings.cancel();assert!(settings.meter_housing());

        let path=std::env::temp_dir().join(format!("wormwood-meter-housing-{}.json",crate::platform_runtime::process_id()));
        let bare=std::collections::BTreeSet::from(["July".to_owned()]);
        save(Backdrop::Computer,&path,&Rig::default(),false,[false;2],"July",false,ClipFinish::default(),
            WaveformPalette::default(),130,&Default::default(),&bare,&Default::default(),&Default::default(),None).unwrap();
        let mut loaded=Settings{path:Some(path.clone()),..Default::default()};loaded.load();
        assert!(!loaded.meter_housing());
        std::fs::remove_file(path).unwrap();
    }
    /// This fixture exercises the real Apply route, including companion
    /// preference files. Run alone with TMPDIR and WORMWOOD_SETTINGS_PATH
    /// pointing into an empty temporary directory, never a player profile.
    #[test]
    fn meter_housing_ui_apply_roundtrip_in_isolated_preferences() {
        if std::env::var("WORMWOOD_METER_HOUSING_APPLY_TEST").as_deref()!=Ok("1"){return;}
        let path=PathBuf::from(std::env::var_os("WORMWOOD_SETTINGS_PATH").expect("explicit isolated settings path"));
        assert!(path.starts_with(std::env::temp_dir()),"fixture settings must be in TMPDIR");
        assert!(!path.exists(),"fixture needs an unused settings file");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path,serde_json::to_vec_pretty(&json!({
            "version":2,"lightbox":Rig::default().value(),"background":"plain","theme":"July",
            "bare_meter_themes":["January"],"panel_animations":false
        })).unwrap()).unwrap();
        let mut settings=Settings{path:Some(path.clone()),theme_supported:true,..Default::default()};
        settings.load();assert!(settings.notice.is_none(),"{:?}",settings.notice);
        assert!(settings.meter_housing());assert!(!settings.panel_animations());
        settings.show();click(&mut settings,Action::Themes);click(&mut settings,Action::MeterHousing);
        assert!(!settings.meter_housing());
        click(&mut settings,Action::Apply);
        assert!(!settings.open,"Apply failed: {:?}",settings.notice);
        assert!(settings.notice.is_none(),"{:?}",settings.notice);
        let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["bare_meter_themes"],json!(["January","July"]));
        assert_eq!(saved["panel_animations"],false);

        let mut restored=Settings{path:Some(path.clone()),theme_supported:true,..Default::default()};
        restored.load();assert!(!restored.meter_housing());
        restored.show();click(&mut restored,Action::Themes);
        let january=super::super::cardinal_theme::presets(&super::super::cardinal_theme::root())
            .iter().position(|name|name=="January").unwrap();
        click(&mut restored,Action::ThemeChoice(january));
        assert_eq!(restored.draft_theme,"January");assert!(!restored.meter_housing());
        click(&mut restored,Action::MeterHousing);assert!(restored.meter_housing());
        click(&mut restored,Action::Apply);
        assert!(!restored.open,"Apply failed: {:?}",restored.notice);
        let mut final_settings=Settings{path:Some(path.clone()),theme_supported:true,..Default::default()};
        final_settings.load();assert_eq!(final_settings.applied_theme,"January");assert!(final_settings.meter_housing());
        assert!(!final_settings.panel_animations());
        final_settings.show();click(&mut final_settings,Action::Themes);click(&mut final_settings,Action::ThemeChoice(0));
        assert_eq!(final_settings.draft_theme,"July");assert!(!final_settings.meter_housing());
        final_settings.cancel();assert!(final_settings.meter_housing());
        let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["bare_meter_themes"],json!(["July"]));
    }
    #[test]
    fn onboarding_opt_out_survives_normal_settings_save(){
        let path=std::env::temp_dir().join(format!("mirror-onboarding-opt-out-{}.json",crate::platform_runtime::process_id()));
        std::fs::write(&path,serde_json::to_vec(&json!({"version":2,"onboarding_version":1,"onboarding_skip_new_worlds":true})).unwrap()).unwrap();
        save(Backdrop::Computer,&path,&Rig::default(),false,[false;2],"July",false,ClipFinish::default(),WaveformPalette::default(),130,&Default::default(),&Default::default(),&Default::default(),&Default::default(),None).unwrap();
        let value:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();assert_eq!(value["onboarding_skip_new_worlds"],true);assert_eq!(value["onboarding_version"],1);std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn panel_animation_preference_preserves_other_fields_and_survives_settings_save() {
        let path=std::env::temp_dir().join(format!("wormwood-panel-animations-{}.json",crate::platform_runtime::process_id()));
        let mut settings=Settings{path:Some(path.clone()),..Default::default()};
        assert!(settings.panel_animations());
        std::fs::write(&path,serde_json::to_vec(&json!({"version":2,"author_preference":{"retain":true}})).unwrap()).unwrap();
        assert!(settings.edge_hover());
        settings.set_edge_hover(false).unwrap();
        settings.set_panel_animations(false).unwrap();assert!(!settings.panel_animations());
        let value:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["author_preference"],json!({"retain":true}));
        save(Backdrop::Computer,&path,&Rig::default(),false,[false;2],"July",false,ClipFinish::default(),
            WaveformPalette::default(),130,&Default::default(),&Default::default(),&Default::default(),&Default::default(),None).unwrap();
        let mut loaded=Settings{path:Some(path.clone()),..Default::default()};loaded.load();
        assert!(!loaded.edge_hover());
        assert!(!loaded.panel_animations());loaded.set_panel_animations(true).unwrap();
        assert!(loaded.panel_animations());
        std::fs::remove_file(&path).unwrap();
        // A rejected write cannot change the active motion preference.
        loaded.path=Some(path.join("unavailable"));
        std::fs::write(&path,b"file, not a directory").unwrap();
        assert!(loaded.set_panel_animations(false).is_err());assert!(loaded.panel_animations());
        assert!(loaded.set_edge_hover(true).is_err());assert!(!loaded.edge_hover());
        loaded.onboarding_panel_defaults();
        assert!(loaded.edge_hover());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn category_reset_preserves_other_drafts_and_cancel_restores() {
        let mut s=Settings::default();s.show();
        click(&mut s,Action::Finish(ClipFinish::BlackAluminum));
        click(&mut s,Action::Layout);click(&mut s,Action::Placement(0,true));
        click(&mut s,Action::Reset);
        assert_eq!(s.draft_placement,[false;2]);assert_eq!(s.draft_finish,ClipFinish::BlackAluminum);
        s.cancel();assert_eq!(s.draft_finish,ClipFinish::LiquidInk);
    }
    #[test]
    fn fullscreen_categories_have_disjoint_targets_and_valid_surfaces() {
        let mut s=Settings::default();s.theme_supported=true;s.show();
        for page in [Action::Page(false),Action::Layout,Action::PageMap,Action::Themes,Action::PianoAppearance,Action::Page(true),Action::Routing] {
            click(&mut s,page);
            for (w,h) in [(320.,320.),(960.,600.),(1920.,1200.)] {
                let v=Viewport{width:w,height:h,canvas_scale:1.};let l=s.layout(v);
                for (i,(a,_,_)) in l.buttons.iter().enumerate() {
                    assert!(a[0]>=0. && a[1]>=0. && a[0]+a[2]<=w+0.01 && a[1]+a[3]<=h+0.01);
                    for (b,_,_) in l.buttons.iter().skip(i+1) {
                        assert!(a[0]+a[2]<=b[0] || b[0]+b[2]<=a[0] || a[1]+a[3]<=b[1] || b[1]+b[3]<=a[1]);
                    }
                }
                let surface=s.surface(v,None);
                if page==Action::Page(false) {
                    // The three large soundtrack previews must never cover a
                    // finish, handle or text-size control at any window size.
                    for preview in surface["preview_artwork"].as_array().unwrap().iter().take(3) {
                        let a:Rect=serde_json::from_value(preview["rect"].clone()).unwrap();
                        for (b,label,_) in &l.buttons {
                            assert!(a[0]+a[2]<=b[0] || b[0]+b[2]<=a[0] || a[1]+a[3]<=b[1] || b[1]+b[3]<=a[1],
                                "Appearance preview overlaps {label}");
                        }
                    }
                }
                if page==Action::Themes {
                    let header=&surface["labels"][1]["rect"];
                    let end=header[0].as_f64().unwrap()+header[2].as_f64().unwrap();
                    let button=l.buttons.iter().find(|b|b.2==Action::MatrixColors).unwrap();
                    assert!(end < button.0[0], "Theme title overlaps matrix colors");
                }
                assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[surface]})));
            }
        }
    }
    #[test]
    fn preview_fixture() {
        let Some(path) = std::env::var_os("WORMWOOD_SETTINGS_TEST_PREVIEW") else {
            return;
        };
        let mut s = Settings::default();
        s.show();
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&json!({"groups":[s.surface(view(),None)]})).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn release_outside_does_not_change_placement() {
        let mut s = Settings::default();
        s.show();
        click(&mut s,Action::Layout);
        let l = s.layout(view());
        let r = l
            .buttons
            .iter()
            .find(|(_, _, a)| *a == Action::Placement(0,true))
            .unwrap()
            .0;
        let mut i = Input {
            pointer: Some([r[0] + 1., r[1] + 1.]),
            left: true,
            ..Default::default()
        };
        s.update(&i, view(), false, false, true);
        i.left = false;
        i.pointer = Some([0., 0.]);
        s.update(&i, view(), false, false, true);
        assert_eq!(s.draft_placement, [false; 2]);
    }
}

#[cfg(test)]
mod trash_settings_tests {
    use super::*;
    #[test]
    fn permanent_clear_requires_two_clicks_and_trash_has_no_apply_or_reset() {
        let view=Viewport{width:1100.,height:700.,canvas_scale:1.};
        let mut settings=Settings::default();settings.show();
        let click=|settings:&mut Settings,action:Action| {
            let r=settings.layout(view).buttons.into_iter().find(|b|b.2==action).unwrap().0;
            let mut input=Input{pointer:Some([r[0]+2.,r[1]+2.]),left:true,..Input::default()};
            settings.update(&input,view,false,false,true);input.left=false;settings.update(&input,view,false,false,true);
        };
        click(&mut settings,Action::Trash);assert_eq!(settings.trash_request.take(),Some("list"));
        assert!(settings.layout(view).buttons.iter().all(|b|!matches!(b.2,Action::Apply|Action::Reset)));
        click(&mut settings,Action::ClearTrash);assert_eq!(settings.trash_request,None);
        click(&mut settings,Action::ClearTrash);assert_eq!(settings.trash_request.take(),Some("clear"));
    }
}

// UI-only shared typography preference; no audio callback reads or writes it.
static FONT_PERCENT:std::sync::atomic::AtomicU16=std::sync::atomic::AtomicU16::new(130);
fn set_font_percent(n:u16){FONT_PERCENT.store(n.clamp(100,180),std::sync::atomic::Ordering::Relaxed);}
pub(crate) fn font_scale()->f64{FONT_PERCENT.load(std::sync::atomic::Ordering::Relaxed) as f64/100.}
pub(crate) fn font_size()->f64{16.8*font_scale()}


#[test]
fn independent_backdrops_survive_goggles_computer_and_ar() {
    let mut saved=json!({"background":"pinwheel"});
    assert_eq!(Backdrop::Vr.choice(&saved),"passthrough");
    for (target,selection,computer,vr) in [
        (Backdrop::Vr,"passthrough-vr","pinwheel","passthrough-vr"),
        (Backdrop::Computer,"passthrough","passthrough","passthrough-vr"),
        (Backdrop::Vr,"plain","passthrough","plain"),
        (Backdrop::Computer,"pinwheel","pinwheel","plain"),
        (Backdrop::Ar,"passthrough","pinwheel","plain"),
    ] {
        let mut next=json!({"background":selection,"passthrough":selection=="passthrough"});
        target.persist(&saved,&mut next);
        assert_eq!(Backdrop::Computer.choice(&next),computer);
        assert_eq!(Backdrop::Vr.choice(&next),vr);
        assert_eq!(Backdrop::Ar.choice(&next),"passthrough");
        assert_eq!(next["passthrough"],computer=="passthrough");
        saved=next;
    }
    let legacy=json!({"background":"passthrough-vr"});
    assert_eq!(Backdrop::Vr.choice(&legacy),"passthrough-vr");
    assert_eq!(Backdrop::Computer.choice(&legacy),"plain");
}

#[test]
fn vr_scene_reopens_while_computer_keeps_its_background() {
    use super::background;
    let path=std::env::temp_dir().join(format!("mirror-goggles-{}.json",std::process::id()));
    let mut settings=Settings{path:Some(path.clone()),..Default::default()};
    settings.load();
    settings.save_background("pinwheel").unwrap();
    background::set_vr_available(true);
    settings.enter_backdrop(false);
    assert_eq!(background::selected(),"passthrough");
    settings.save_background("passthrough-vr").unwrap();
    background::set_parameters([1.,0.5,1.]);
    background::save_parameters("passthrough-vr").unwrap();
    background::set_vr_available(false);
    settings.enter_backdrop(false);
    assert_eq!(background::selected(),"pinwheel");
    settings.save_background("plain").unwrap();
    for _ in 0..2 {
        background::set_vr_available(true);
        settings.enter_backdrop(false);
        assert!(background::vr_active());
        assert_eq!(background::parameters(),[1.,0.5,1.]);
        background::set_vr_available(false);
        settings=Settings{path:Some(path.clone()),..Default::default()};
        settings.load();
        settings.enter_backdrop(false);
        assert_eq!(background::selected(),"plain");
    }
    std::fs::remove_file(path).unwrap();
}
