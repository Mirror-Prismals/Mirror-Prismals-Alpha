//! Cardinal bottom pages, adapted without changing the approved gem renderer.
//! Geometry is from DawMixerLayout.h/DawFaderSystem.cpp. This module supplies
//! control poses, labels, shared picking, and typed actions to layer five.
//! It never opens a device/plugin or changes a document behind its owner's back.
use super::{
    loopback_history::{Copy as AudioCopy, History, Source},
    spectral_repair::{Mask, norm_to_hz},
};
use std::collections::BTreeMap;

// Mute lives beside the rail, so it never consumes vertical space from the
// fader or the independently sized Cardinal spectrum.
const MIXER_STRIP_PITCH: f64 = 116.;
const MIXER_CAPTION_HEIGHT: f64 = 22.;
const MIXER_MUTE_SIZE: f64 = 36.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Mixer,
    Plugins,
    Loopback,
    ClipEditor,
    DrumRack,
}
impl Page {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Mixer => 0,
            Self::Plugins => 1,
            Self::Loopback => 2,
            Self::ClipEditor => 3,
            Self::DrumRack => 4,
        }
    }
    pub(crate) fn from_index(index: usize) -> Self {
        if index == 2 && !super::retrospective_runtime::ENABLED {return Self::Mixer;}
        [Self::Mixer, Self::Plugins, Self::Loopback, Self::ClipEditor, Self::DrumRack][index.min(4)]
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorTab {
    #[default]
    Waveform,
    Warp,
    Spectral,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub(crate) fn contains(self, p: [f64; 2]) -> bool {
        self.w > 0.
            && self.h > 0.
            && p.iter().all(|v| v.is_finite())
            && p[0] >= self.x
            && p[0] < self.x + self.w
            && p[1] >= self.y
            && p[1] < self.y + self.h
    }
    fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self {
            x,
            y,
            w: (self.x + self.w).min(other.x + other.w).max(x) - x,
            h: (self.y + self.h).min(other.y + other.h).max(y) - y,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ControlId {
    SelectPage(usize),
    SelectPluginTrack(usize),
    NextSoundtrack,
    NextSpeaker,
    LoopbackTab,
    RecallAudio,
    RecallMidi,
    Memory,
    Source,
    ClearBuffer,
    CapturePrevious, CaptureNext, CaptureToggle, CaptureMemory, CaptureInputs, CaptureMatrices, CaptureRecall, CaptureClear,
    Waveform,
    Warp,
    Spectral,
    Strength,
    Attenuate,
    UndoMask,
    ClearMasks,
    Feather,
    WarpToggle,
    ClipOutput,
    ClipGainDown, ClipGainReset, ClipGainUp, WaveTrim, WaveSplit,
    WarpPitchDown, WarpPitchUp, WarpAdd, WarpRemove, WarpBpm, WarpSelectAll,
    EditorContext, EditorTarget(Option<usize>), EditorStyle, RackTool(u8), ZoomIn, ZoomOut, PadReset, BackSequencer,
    ClipStart, ClipEnd, ClipLoop, ClipReverse, ClipBeatOne,
    SelectTrack(String),
    SelectBus(String),
    Fader(String),
    Mute(String),
}
#[derive(Clone, Debug)]
pub(crate) struct Control {
    pub id: ControlId,
    pub label: String,
    pub rect: Rect,
    pub active: bool,
    pub enabled: bool,
    pub pressure: f64,
}
#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub id: String,
    pub label: String,
    pub gain: f64,
    pub muted: bool,
    pub meter: [f64; 2],
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AudioClip {
    pub loop_range:Option<[f64;2]>,
    pub trackless:bool,
    pub output:String,
    pub id: String,
    pub source_offset: u64,
    pub frames: u64,
    pub sample_rate: u32,
    pub gain:f64,
    pub start_seconds:f64,
    pub warp:serde_json::Value,
    pub warp_enabled: bool,
    pub spectral_masks: usize,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Context {
    pub rack_channel:Option<usize>,
    pub pad_sample:Option<super::pad_sample_editor::Target>,
    pub revision: u64,
    pub tracks: Vec<Track>,
    pub selected_audio: Option<AudioClip>,
    pub plugin_track_count: usize,
    pub plugin_track_index: usize,
    pub buses:Vec<serde_json::Value>,
    pub selected_bus:Option<String>,
    pub master_meters: [f64; 6],
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Input {
    pub pointer: Option<[f64; 2]>,
    pub left: bool,
    pub wheel: f64,
    pub command: bool,
    pub select_all:bool,
    pub delete:bool,
    pub focused: bool,
    pub cancelled: bool,
}
#[derive(Debug)]
pub(crate) enum Action {
    SetMute {revision:u64,id:String,muted:bool,bus:bool},
    SelectTrack(String),
    SelectBus(String),
    PageChanged(Page),
    SelectEditorContext(Option<usize>),
    RackTool(u8),
    SelectPluginTrack(usize),
    NextSoundtrack,
    NextSpeaker,
    SetTrackGain {
        revision: u64,
        id: String,
        gain: f64,
    },
    RecallAudio {
        seconds: u32,
    },
    RecallMidi {
        seconds: u32,
    },
    SetCaptureSource(Source),
    Capture(serde_json::Value),
    EditorLoop {start:f64,end:f64},
    ClearCapture,
    CopyLoopback {
        audio: AudioCopy,
        pointer: [f64; 2],
        snap: bool,
    },
    ClipEdit {revision:u64,id:String,hook:&'static str,input:serde_json::Value},
    SetClipWarp {
        revision: u64,
        id: String,
        enabled: bool,
    },
    AddSpectralMask {
        revision: u64,
        id: String,
        mask: Mask,
    },
    UndoSpectralMask {
        revision: u64,
        id: String,
    },
    ClearSpectralMasks {
        revision: u64,
        id: String,
    },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SpectralSelection {
    pub x0: f64,
    pub x1: f64,
    pub f0: f64,
    pub f1: f64,
}
#[derive(Clone, Debug)]
pub(crate) struct Fader {
    pub track: String,
    pub housing: Rect,
    pub caption: Rect,
    pub knob: Rect,
    pub normalized: f64,
    pub meters: [Rect; 2],
    pub levels: [f64; 2],
}
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub panel: Rect,
    pub content: Rect,
    pub controls: Vec<Control>,
    pub faders: Vec<Fader>,
    pub view: Rect,
    pub master_meters: Vec<(String, Rect, f64)>,
    pub scrollbar: Option<(Rect, Rect, f64)>,
}
impl Layout {
    pub(crate) fn hit(&self, p: [f64; 2]) -> Option<&Control> {
        if !self.panel.contains(p) {
            return None;
        }
        self.controls
            .iter()
            .find(|c| c.enabled && c.rect.intersect(self.panel).contains(p))
    }
}
#[derive(Clone, Debug)]
enum Gesture {
    MixerScroll { offset: f64, panel: Rect },
    Button(ControlId),
    Fader { id: String, offset: f64 },
    Spectral { clip: AudioClip },
    CaptureRange {anchor:u64,first:u64,end:u64,panel:Rect},
    LoopSelection { anchor: u64 },
    LoopCopy,
    EditorBar {zoom:bool,anchor:f64,origin:[f64;2],range:[f64;2],mode:u8,clip:AudioClip,revision:u64,panel:Rect},
    Wave {clip:AudioClip,revision:u64,anchor:f64,panel:Rect},
    ClipGain {clip:AudioClip,revision:u64,anchor_y:f64,db:f64,value:f64,panel:Rect},
    WarpBpm {clip:AudioClip,revision:u64,anchor_y:f64,bpm:f64,value:f64,panel:Rect},
    WarpMarker {clip:AudioClip,revision:u64,index:usize,markers:serde_json::Value,panel:Rect},
}
#[derive(Debug)]
pub(crate) struct State {
    warp_tools: bool,
    editor_targets:bool,
    pub editor_style:u8,
    pub horizontal:bool,
    pub external_pages:bool,
    pub page: Page,
    pub editor_tab: EditorTab,
    pub mixer_scroll: f64,
    pub mixer_scroll_visible: bool,
    plugin_nav_start: usize,
    plugin_nav_selected: usize,
    pub attenuation_db: f32,
    pub feather: f32,
    pub spectral_selection: Option<SpectralSelection>,
    pub wave_selection:Option<[f64;2]>,
    pub wave_view:[f64;2],
    pub wave_loop:Option<[f64;2]>,
    pub warp_selected:Option<usize>,
    pub warp_selection:Vec<usize>,
    delete_held:bool,
    pub loopback: History,
    pub capture_status:serde_json::Value,
    pub capture_source:String,
    pub capture_selection:Option<[u64;2]>,
    pressure: BTreeMap<ControlId, f64>,
    gesture: Option<Gesture>,
    left_held: bool,
    blocked_until_release: bool,
    cancelled_capture: bool,
    selected_audio: Option<AudioClip>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            warp_tools: super::WARP_EDITOR_ENABLED,
            page: Page::Mixer,
            editor_tab: EditorTab::Waveform,
            editor_targets:false,editor_style:0,horizontal:false,external_pages:false,mixer_scroll: 0.,
            mixer_scroll_visible: false,
            plugin_nav_start: 0,
            plugin_nav_selected: 0,
            attenuation_db: -24.,
            feather: 0.12,
            spectral_selection: None,
            wave_selection:None,warp_selected:None,warp_selection:Vec::new(),delete_held:false,wave_view:[0.,1.],wave_loop:None,
            loopback: History::default(),
            capture_status:serde_json::Value::Null,capture_source:"matrix:0".into(),capture_selection:None,
            pressure: BTreeMap::new(),
            gesture: None,
            left_held: false,
            blocked_until_release: false,
            cancelled_capture: false,
            selected_audio: None,
        }
    }
}
impl State {
    /// Audio context-menu action: select Waveform and expand/open the
    /// bottom panel through its motion owner after this method. No new button.
    pub(crate) fn open_clip_editor(&mut self, left: bool) {
        self.set_page(Page::ClipEditor, left);
        self.editor_tab = EditorTab::Waveform;
        self.spectral_selection = None;
    }
    /// Original physical depression: 0..0.5 over 150 ms; renderer applies this
    /// to the authored model, never by tinting a cached screen rectangle.
    pub(crate) fn advance_pressure(&mut self, dt: f64) {
        if !dt.is_finite() {
            return;
        }
        let active = match &self.gesture {
            Some(Gesture::Button(id)) => Some(id.clone()),
            Some(Gesture::Fader { id, .. }) => Some(ControlId::Fader(id.clone())),
            _ => None,
        };
        if let Some(id) = &active {
            self.pressure.entry(id.clone()).or_insert(0.);
        }
        for (id, value) in &mut self.pressure {
            let target = if Some(id) == active.as_ref() && self.left_held {
                0.5
            } else {
                0.
            };
            let step = dt.max(0.) * (0.5 / 0.15);
            *value = if *value < target {
                (*value + step).min(target)
            } else {
                (*value - step).max(target)
            };
        }
        self.pressure.retain(|_, value| *value > 0.);
    }
    pub(crate) fn gain_preview(&self)->Option<f64>{match &self.gesture{Some(Gesture::ClipGain{value,..})=>Some(*value),_=>None}}
    pub(crate) fn warp_preview(&self)->Option<(&str,&serde_json::Value)>{match &self.gesture{Some(Gesture::WarpMarker{clip,markers,..})=>Some((&clip.id,markers)),_=>None}}
    pub(crate) fn warp_bpm_preview(&self)->Option<(&str,f64)>{match &self.gesture{Some(Gesture::WarpBpm{clip,value,..})=>Some((&clip.id,*value)),_=>None}}

    pub(crate) fn dragging_fader(&self)->bool {matches!(self.gesture,Some(Gesture::Fader{..}))}
    pub(crate) fn consumes_pointer(&self) -> bool {
        self.gesture.is_some() || self.cancelled_capture
    }
    pub(crate) fn cancel(&mut self, left: bool) {
        // Remember held edges without claiming another panel's gesture.
        self.cancelled_capture=left&&(self.gesture.is_some()||self.cancelled_capture);
        if matches!(self.gesture,Some(Gesture::Wave{..})){self.wave_selection=None;}
        if matches!(self.gesture,Some(Gesture::CaptureRange{..})){self.capture_selection=None;}
        self.gesture = None;
        self.mixer_scroll_visible=false;
        self.left_held = left;
        self.blocked_until_release = left;
    }
    pub(crate) fn set_page(&mut self, page: Page, left: bool) {
        if self.page != page {
            self.page = page;
            self.cancel(left);
        }
    }
    pub(crate) fn sync(&mut self, context: &Context) {
        if !self.warp_tools && self.editor_tab == EditorTab::Warp {
            self.editor_tab = EditorTab::Waveform;
            self.warp_selected = None;
            self.warp_selection.clear();
            self.gesture = None;
        }
        if self.plugin_nav_selected != context.plugin_track_index {
            self.plugin_nav_selected = context.plugin_track_index;
            if context.plugin_track_index < self.plugin_nav_start || context.plugin_track_index >= self.plugin_nav_start + 3 {
                self.plugin_nav_start = context.plugin_track_index / 3 * 3;
            }
        }
        self.plugin_nav_start = self.plugin_nav_start.min(context.plugin_track_count.saturating_sub(1) / 3 * 3);
        // A stale spectral selection or gesture must never be applied to the
        // next selected clip, or to the old source range after an external edit.
        if self.selected_audio != context.selected_audio {
            let same_range = match (&self.selected_audio, &context.selected_audio) {
                (Some(a), Some(b)) => {
                    a.id == b.id
                        && a.source_offset == b.source_offset
                        && a.frames == b.frames
                        && a.sample_rate == b.sample_rate
                }
                _ => false,
            };
            if !same_range {
                self.spectral_selection = None;
                self.wave_selection=None;self.warp_selected=None;self.warp_selection.clear();self.wave_view=[0.,1.];self.wave_loop=None;
                if matches!(self.gesture, Some(Gesture::Spectral { .. })) {
                    self.cancelled_capture=self.left_held;
                    self.gesture = None;
                    self.blocked_until_release = self.left_held;
                }
            }
            self.selected_audio = context.selected_audio.clone();
        }
        if matches!(&self.gesture,Some(Gesture::Fader{id,..}) if !context.tracks.iter().any(|t|&t.id==id))
        {
            self.cancelled_capture=self.left_held;
            self.gesture = None;
            self.blocked_until_release = self.left_held;
        }
    }
    /// Use the actual logical bottom panel rectangle, including swapping,
    /// expansion and origami transforms already resolved by panel_layout.
    pub(crate) fn layout(&self,panel:Rect,context:&Context)->Layout{
        if !self.horizontal{return self.layout_vertical(panel,context,false);}
        let mut result=self.layout_vertical(Rect{x:0.,y:0.,w:panel.h,h:panel.w},context,true);
        let map=|r:Rect|Rect{x:panel.x+panel.w-r.y-r.h,y:panel.y+r.x,w:r.h,h:r.w};
        result.panel=panel;result.content=map(result.content);result.view=map(result.view);
        for c in &mut result.controls{c.rect=map(c.rect);}
        for f in &mut result.faders{f.housing=map(f.housing);f.caption=map(f.caption);f.knob=map(f.knob);f.meters=f.meters.map(map);}
        for (_,r,_) in &mut result.master_meters{*r=map(*r);}
        result.scrollbar=result.scrollbar.map(|(a,b,c)|(map(a),map(b),c));result
    }
    fn layout_vertical(&self, panel: Rect, context: &Context, rotated: bool) -> Layout {
        let x = panel.x + 40.;
        let y = panel.y + 36.;
        let left = if self.external_pages {panel.x+12.}else if self.page == Page::Plugins { x + 192. } else { panel.x + 64. };
        let right = panel.x + panel.w - 40.;
        let bottom = panel.y + panel.h - 24.;
        let content = Rect {
            x: left,
            y,
            w: (right - left).max(0.),
            h: (bottom - y).max(0.),
        };
        let mut result = Layout {
            panel,
            content,
            controls: Vec::new(),
            faders: Vec::new(),
            view: Rect::default(),
            master_meters: Vec::new(),
            scrollbar: None,
        };
        let mut add = |id, label: &str, rect, active, enabled| {
            result.controls.push(Control {
                pressure: self.pressure.get(&id).copied().unwrap_or(0.),
                id,
                label: label.into(),
                rect,
                active,
                enabled,
            })
        };
        // Stack the page gems on the left bevel, leaving the face for meters.
        // Fit the bevel and center the whole unnumbered stack vertically.
        let page_size = 32f64.min(((panel.h - 40.) / 4.).max(1.));
        let page_pitch = page_size + 8.;
        let page_top = panel.y + (panel.h - (3. * page_pitch + page_size)) * 0.5;
        // Buffer retains its internal page ID but is deliberately not exposed.
        for (number, page) in [Page::Mixer, Page::Plugins, Page::ClipEditor, Page::DrumRack].into_iter().enumerate().filter(|_|!self.external_pages) {
            add(ControlId::SelectPage(page.index()), "",
                Rect { x: panel.x + 7., y: page_top + number as f64 * page_pitch, w: page_size, h: page_size },
                self.page == page, true);
        }
        match self.page {
            Page::DrumRack => {},
            Page::Plugins => {
                if context.plugin_track_count>0 {
                    // Keep the label on the upper bevel, away from the B/X
                    // buttons above individual stock insert faces.
                    let w=(panel.w*0.3).clamp(96.,206.).min((panel.w-48.).max(0.));
                    add(ControlId::SelectPluginTrack(context.plugin_track_index), "INSERTS",
                        Rect{x:panel.x+panel.w-w-18.,y:panel.y+2.,w,h:16.},false,w>0.);
                }
            }
            Page::Mixer => {
                let width = context.tracks.len() as f64 * MIXER_STRIP_PITCH + context.buses.iter().map(|b|if b["kind"]!="matrix"{120.}else{80.}).sum::<f64>() + 60.;
                let range = (width - content.w).max(0.);
                if content.w > 48. && range > 0. {
                    let track = Rect{x:left,y:panel.y+3.,w:content.w,h:18.};
                    let thumb_w=(track.w*content.w/width).max(32.).min(track.w);
                    let thumb=Rect{x:track.x+(-self.mixer_scroll/range).clamp(0.,1.)*(track.w-thumb_w),y:track.y+3.,w:thumb_w,h:12.};
                    result.scrollbar=Some((track,thumb,range));
                }
                // Cardinal's DecibelMeterSystem uses the complete content
                // height for its 5-point channels (top = panel.y + 24 + 12).
                // The optional housing is fitted around that live spectrum;
                // its authored 156/180 aperture must not shorten the display.
                let housing_height = (content.h - MIXER_CAPTION_HEIGHT).max(0.);
                let mute_size = MIXER_MUTE_SIZE.min(housing_height);
                let mute_y = y + housing_height - mute_size;
                let meter_y = content.y;
                let meter_height = content.h;
                for (i, track) in context.tracks.iter().enumerate() {
                    // The meter casing extends beyond its five-point aperture. Keep the
                    // first strip inside the left bevel even when the panel is wide.
                    let column = left + 26. + self.mixer_scroll + i as f64 * MIXER_STRIP_PITCH;
                    let normalized = gain_to_fader(track.gain);
                    // Authored slider travel inside the 180 mm casing, rather
                    // than a separately inset screen-space rail.
                    let (top, usable) = fader_travel(y, content.h);
                    let center_y = top + (1. - normalized) * usable;
                    let knob_size = 25f64.min(housing_height * (25. / 180.));
                    let knob = Rect {
                        x: column + 40. - knob_size * 0.5,
                        y: center_y - knob_size * 0.5,
                        w: knob_size,
                        h: knob_size,
                    };
                    let meters = [
                        Rect {
                            x: column,
                            y: meter_y,
                            w: 5.,
                            h: meter_height,
                        },
                        Rect {
                            x: column + 5.,
                            y: meter_y,
                            w: 5.,
                            h: meter_height,
                        },
                    ];
                    // Both the displayed name and its click target use this
                    // rectangle. In a side panel, define it in inverse-rotated
                    // coordinates so rendering and pointer conversion agree.
                    let caption = if rotated {
                        Rect{x:column+MIXER_STRIP_PITCH-16.,y:content.y,w:14.,h:content.h}
                    }else{
                        Rect{x:column-10.,y:content.y+content.h,w:110.,h:20.}
                    };
                    add(ControlId::SelectTrack(track.id.clone()), &track.label,
                        caption,false,true);
                    add(ControlId::Mute(track.id.clone()), "M", Rect{x:column+64.,y:mute_y,w:mute_size,h:mute_size},track.muted,mute_size>0.);
                    result.faders.push(Fader {
                        track: track.id.clone(),
                        caption,
                        housing: Rect {
                            x: column + 20.,
                            y,
                            w: 40.,
                            h: housing_height,
                        },
                        knob,
                        normalized,
                        meters,
                        levels: track.meter,
                    });
                    add(
                        ControlId::Fader(track.id.clone()),
                        &track.label,
                        knob,
                        false,
                        content.w > 1. && content.h > 71.,
                    );
                    add(ControlId::SelectTrack(track.id.clone()), &track.label,
                        Rect{x:column+20.,y,w:40.,h:housing_height},false,true);
                    add(ControlId::SelectTrack(track.id.clone()), &track.label,
                        Rect{x:column-4.,y:meter_y,w:18.,h:meter_height},false,true);
                }
                let master_start =
                    left + self.mixer_scroll + (context.tracks.len() as f64 * MIXER_STRIP_PITCH + 56.).max(content.w - context.buses.iter().map(|b|if b["kind"]!="matrix"{120.}else{80.}).sum::<f64>());
                // Keep the existing casing-aware horizontal pitch. Cardinal
                // gives track, master and monitor spectra identical Y bounds.
                let master_spacing = 40.;
                let master_y = meter_y;
                let master_height = meter_height;
                let mut column=0;
                for bus in &context.buses {
                    let id=bus["id"].as_str().unwrap_or("");
                    let channels=if bus["kind"]!="matrix"{2}else{1};
                    for ch in 0..channels {
                        let r=Rect{x:master_start+column as f64*master_spacing,y:master_y,w:10.,h:master_height};
                        let level=bus["meter"][ch].as_f64().unwrap_or(0.);
                        let name=bus["name"].as_str().unwrap_or(id);
                        let label=if channels==1 {name.to_owned()} else {
                            format!("{name} {}", if ch==0 {"L"} else {"R"})
                        };
                        result.master_meters.push((label.clone(),r,level));
                        add(ControlId::SelectBus(id.into()),&label,Rect{x:r.x-12.,y:meter_y,w:34.,h:meter_height+20.},context.selected_bus.as_deref()==Some(id),true);
                        column+=1;
                    }
                    add(ControlId::Mute(id.into()), "M", Rect{x:master_start+(column-1) as f64*master_spacing+28.,y:mute_y,w:mute_size,h:mute_size},bus["mute"]==true,mute_size>0.);
                    column+=1;
                }
            }
            Page::Loopback => {
                let source=super::capture_listeners::Source::parse(&self.capture_source).unwrap_or(super::capture_listeners::Source::Matrix(0));
                let enabled=self.capture_status["sources"].as_array().into_iter().flatten().find(|s|s["key"]==self.capture_source).is_some_and(|s|s["enabled"]==true);
                let seconds=self.capture_status["memory_seconds"].as_u64().unwrap_or(300);
                let group_label=|matrix:bool|{let rows:Vec<_>=self.capture_status["sources"].as_array().into_iter().flatten().filter(|s|s["key"].as_str().is_some_and(|k|k.starts_with(if matrix{"matrix:"}else{"input:"}))).collect();let on=rows.iter().filter(|s|s["enabled"]==true).count();let name=if matrix{"MATRIX"}else{"INPUTS"};format!("{name} {}",if on==0{"OFF"}else if on==rows.len(){"ON"}else{"SOME"})};
                let width=((right-left-18.)/4.).max(1.);
                let row_height=if content.h<130.{22.}else{32.};
                let rows=[
                    [(ControlId::CapturePrevious,"< SOURCE".into(),false),(ControlId::CaptureToggle,format!("{} {}",if enabled{"STOP"}else{"START"},source.label()),enabled),(ControlId::CaptureNext,"SOURCE >".into(),false),(ControlId::CaptureMemory,format!("HISTORY {} MIN",seconds/60),false)],
                    [(ControlId::CaptureInputs,group_label(false),false),(ControlId::CaptureMatrices,group_label(true),false),(ControlId::CaptureRecall,if self.capture_selection.is_some(){"RECALL RANGE".into()}else{"RECALL ALL".into()},false),(ControlId::CaptureClear,"CLEAR SOURCE".into(),false)],
                ];
                for (row,buttons) in rows.into_iter().enumerate(){for (column,(id,label,active)) in buttons.into_iter().enumerate(){let busy=self.capture_status["busy"]==true;let enabled=if id==ControlId::CaptureRecall{!busy&&self.capture_status["end_frame"].as_u64().unwrap_or(0)>self.capture_status["first_frame"].as_u64().unwrap_or(0)}else{!busy};add(id,&label,Rect{x:left+column as f64*(width+6.),y:y+row as f64*row_height,w:width,h:row_height-4.},active,enabled);}}
                result.view=Rect{x:left+8.,y:y+row_height*2.+28.,w:(right-left-16.).max(0.),h:(bottom-y-row_height*2.-52.).max(0.)};
            }
            Page::ClipEditor => {
                let valid = context.selected_audio.is_some();
                let controls_y = y + 52.;
                for (i, (id, tab, label)) in [
                    (ControlId::Waveform, EditorTab::Waveform, "WAVEFORM"),
                    (ControlId::Warp, EditorTab::Warp, "WARP"),
                ]
                .into_iter()
                .enumerate()
                {
                    if !self.warp_tools {continue;}
                    if tab==EditorTab::Warp && (context.rack_channel.is_some()||context.pad_sample.is_some()){continue;}
                    add(
                        id,
                        label,
                        Rect {
                            x: left + i as f64 * 106.,
                            y,
                            w: 100.,
                            h: 30.,
                        },
                        self.editor_tab == tab,
                        tab != EditorTab::Spectral && (context.pad_sample.is_none() || tab==EditorTab::Waveform),
                    );
                }
                let context_label=context.rack_channel.map(|channel|format!("PAD {:02}",channel+1)).unwrap_or_else(||"TIMELINE".into());
                add(ControlId::EditorContext,&context_label,Rect{x:left,y,w:100.,h:30.},self.editor_targets,true);
                let style = ["WHITE","LASER ENGRAVED","CARDINAL","PCM RGB","LIQUID INK"][self.editor_style as usize];
                add(ControlId::EditorStyle,&format!("DISPLAY  {style}"),Rect{x:left,y,w:100.,h:30.},false,true);
                if self.editor_tab==EditorTab::Waveform && context.rack_channel.is_some(){
                    for (i,name) in ["MODE","BANK","PLAY / STOP","LOAD","BPM -","BPM +","STEP PITCH","PITCH OK","OCT -","OCT +"].iter().enumerate(){
                        add(ControlId::RackTool(i as u8),name,Rect{x:left,y,w:92.,h:30.},false,true);
                    }
                }
                for (i,id,label) in [(0,ControlId::ZoomOut,"ZOOM OUT"),(1,ControlId::ZoomIn,"ZOOM IN")] {
                    add(id,label,Rect{x:left+212.+i as f64*54.,y,w:48.,h:30.},false,valid);
                }
                if valid && self.editor_tab == EditorTab::Waveform {
                    if context.pad_sample.is_some() {
                        add(ControlId::PadReset,"FULL SAMPLE",Rect{x:left,y:controls_y,w:140.,h:28.},false,true);
                    }else{
                    if let Some(c)=context.selected_audio.as_ref().filter(|c|c.trackless){
                        let label=context.buses.iter().find(|b|b["id"]==c.output).map(|b|format!("TO {}",b["name"].as_str().unwrap_or("CHANNEL"))).unwrap_or("TO OFF".into());
                        add(ControlId::ClipOutput,&label.chars().take(16).collect::<String>(),Rect{x:left+604.,y:controls_y,w:124.,h:28.},false,true);
                    }
                    let c=context.selected_audio.as_ref().unwrap();
                    let gain=self.gain_preview().unwrap_or(c.gain);
                    let label=if gain>0.{format!("GAIN {:+.1} DB",20.*gain.log10())}else{"GAIN -INF DB".into()};
                    for (id,label,offset,width,enabled,active) in [
                                                (ControlId::ClipGainReset,label,0.,140.,true,false),
                        (ControlId::ClipLoop,if c.loop_range.is_some(){"LOOP ON".into()}else{"LOOP OFF".into()},382.,112.,true,c.loop_range.is_some()),
                        (ControlId::ClipReverse,"REVERSE".into(),500.,98.,!c.warp_enabled,false)] {
                        add(id,&label,Rect{x:left+offset,y:controls_y,w:width,h:28.},active,enabled);
                    }
                }
                }
                if self.warp_tools && valid && context.pad_sample.is_none() && matches!(self.editor_tab,EditorTab::Waveform|EditorTab::Warp) {
                    add(ControlId::ClipBeatOne,"SET BEAT 1 HERE",Rect{x:left+if self.editor_tab==EditorTab::Warp{614.}else{734.},y:controls_y,w:142.,h:28.},false,
                        context.selected_audio.as_ref().is_some_and(|c|c.loop_range.is_none())&&self.wave_selection.is_some());
                }
                if self.warp_tools && valid && self.editor_tab == EditorTab::Warp {
                    let enabled = context
                        .selected_audio
                        .as_ref()
                        .is_some_and(|c| c.warp_enabled);
                    add(
                        ControlId::WarpToggle,
                        if enabled { "WARP ON" } else { "WARP OFF" },
                        Rect {
                            x: left,
                            y: controls_y,
                            w: 118.,
                            h: 28.,
                        },
                        enabled,
                        valid,
                    );
                }
                if self.warp_tools && valid && self.editor_tab == EditorTab::Warp {
                    for (id,label,offset,width) in [(ControlId::WarpPitchDown,"PITCH -1",124.,86.),(ControlId::WarpPitchUp,"PITCH +1",216.,86.),(ControlId::WarpAdd,"ADD MARK",308.,90.),(ControlId::WarpRemove,"REMOVE",404.,86.),(ControlId::WarpBpm,"BPM",496.,112.)] {
                        let enabled = context.selected_audio.as_ref().is_some_and(|c| {
                            if !c.warp_enabled { return false; }
                            match id {
                                ControlId::WarpAdd => self.wave_selection.is_some_and(|s| {
                                    let source = warp_source_at(c,s[0]*c.frames as f64/c.sample_rate as f64);
                                    c.warp["markers"].as_array().is_some_and(|markers| markers.windows(2).any(|p| {
                                        source > p[0]["source_frame"].as_f64().unwrap_or(f64::INFINITY) + 1.
                                            && source < p[1]["source_frame"].as_f64().unwrap_or(f64::NEG_INFINITY) - 1.
                                    }))
                                }),
                                ControlId::WarpRemove => c.warp["markers"].as_array().is_some_and(|markers|
                                    self.warp_selected.is_some_and(|i| i > 0 && i + 1 < markers.len()) || !self.warp_selection.is_empty()),
                                _ => true,
                            }
                        });
                        let text=if id==ControlId::WarpBpm{format!("{}{:.1} BPM",if context.selected_audio.as_ref().is_some_and(|c|c.warp["bpm_estimated"]==true){"~"}else{""},self.warp_bpm_preview().map(|(_,b)|b).or_else(||context.selected_audio.as_ref().and_then(|c|c.warp["bpm"].as_f64())).unwrap_or(120.))}else{label.into()};
                        add(id,&text,Rect{x:left+offset,y:controls_y,w:width,h:28.},false,enabled);
                    }
                }
                if valid && self.editor_tab == EditorTab::Spectral {
                    for (id, offset, width, label, enabled) in [
                        (
                            ControlId::Strength,
                            0.,
                            105.,
                            format!("{} dB", self.attenuation_db.round()),
                            valid,
                        ),
                        (
                            ControlId::Attenuate,
                            113.,
                            112.,
                            "ATTENUATE".into(),
                            valid && self.spectral_selection.is_some(),
                        ),
                        (
                            ControlId::UndoMask,
                            233.,
                            90.,
                            "UNDO MASK".into(),
                            valid
                                && context
                                    .selected_audio
                                    .as_ref()
                                    .is_some_and(|c| c.spectral_masks > 0),
                        ),
                        (
                            ControlId::ClearMasks,
                            331.,
                            96.,
                            "CLEAR MASKS".into(),
                            valid
                                && context
                                    .selected_audio
                                    .as_ref()
                                    .is_some_and(|c| c.spectral_masks > 0),
                        ),
                        (
                            ControlId::Feather,
                            435.,
                            112.,
                            format!("FEATHER {}%", (self.feather * 100.).round()),
                            valid,
                        ),
                    ] {
                        add(
                            id,
                            &label,
                            Rect {
                                x: left + offset,
                                y: controls_y,
                                w: width,
                                h: 28.,
                            },
                            false,
                            enabled,
                        );
                    }
                }
                result.view = Rect {
                    x: left,
                    y: controls_y + if self.editor_tab==EditorTab::Waveform {82.}else{38.},
                    w: content.w,
                    h: (bottom - controls_y - if self.editor_tab==EditorTab::Waveform {82.}else{38.}).max(0.),
                };
            }
        }
        if self.page == Page::ClipEditor {
            // Page selectors retain the shared 43.2-point size and position.
            // Reserve their left gutter; fit only editor tools above its display.
            let inset = panel.w.min(panel.h) * 0.155;
            let editor_left = left.max(panel.x + inset);
            let face = Rect {
                x: editor_left,
                y: panel.y + inset,
                w: (panel.x + panel.w - inset - editor_left).max(0.),
                h: (panel.h - 2. * inset).max(0.),
            };
            if self.editor_targets{
                result.controls.retain(|c|matches!(c.id,ControlId::SelectPage(_)|ControlId::EditorContext));
                for target in std::iter::once(None).chain((0..16).map(Some)){
                    let label=target.map_or_else(||"TIMELINE".into(),|i|format!("PAD {:02}",i+1));
                    result.controls.push(Control{id:ControlId::EditorTarget(target),label,rect:Rect::default(),active:context.rack_channel==target,enabled:true,pressure:0.});
                }
            }
            let mut x=face.x;
            let mut row_y=face.y;
            for control in &mut result.controls {
                if matches!(control.id,ControlId::SelectPage(_)){continue;}
                let padding = if control.id == ControlId::EditorContext { 38. } else { 22. };
                let width = (control.label.chars().count() as f64 * 7. + padding).clamp(42., 180.).min(face.w);
                if x>face.x && x+width>face.x+face.w{x=face.x;row_y+=30.;}
                control.rect=Rect{x,y:row_y,w:width,h:26.};
                x+=width+5.;
            }
            result.content=face;
            let wave_y=row_y+52.;
            result.view=Rect{x:face.x,y:wave_y,w:face.w,h:(panel.y+panel.h-8.-wave_y).max(1.)};

        }
        result
    }
    pub(crate) fn update(&mut self,input:&Input,panel:Rect,context:&Context)->Vec<Action>{
        if !self.horizontal{return self.update_vertical(input,panel,context,false);}
        let mut mapped=input.clone();mapped.pointer=input.pointer.map(|p|[p[1]-panel.y,panel.x+panel.w-p[0]]);
        self.horizontal=false;let actions=self.update_vertical(&mapped,Rect{x:0.,y:0.,w:panel.h,h:panel.w},context,true);self.horizontal=true;actions
    }
    fn update_vertical(&mut self, input: &Input, panel: Rect, context: &Context, rotated: bool) -> Vec<Action> {
        self.sync(context);
        let pressed = input.left && !self.left_held;
        let released = !input.left && self.left_held;
        self.left_held = input.left;
        if !input.focused
            || input.cancelled
            || ![panel.x, panel.y, panel.w, panel.h]
                .iter()
                .all(|v| v.is_finite())
            || panel.w <= 1.
            || panel.h <= 1.
        {
            self.cancel(input.left);
            return Vec::new();
        }
        if self.blocked_until_release {
            self.blocked_until_release = input.left;
            self.cancelled_capture &= input.left;
            return Vec::new();
        }
        let mut result = Vec::new();
        if self.page==Page::Loopback && input.select_all {self.capture_selection=None;}
        let delete_edge=input.delete&&!self.delete_held;self.delete_held=input.delete;
        if self.page==Page::ClipEditor&&self.editor_tab==EditorTab::Warp{
            if input.select_all{self.activate(ControlId::WarpSelectAll,context,&mut result);}
            if delete_edge{self.activate(ControlId::WarpRemove,context,&mut result);}
        }
        let layout = self.layout_vertical(panel, context, rotated);
        if self.page==Page::ClipEditor && self.editor_tab==EditorTab::Waveform
            && input.wheel.is_finite() && input.wheel!=0. && self.gesture.is_none()
            && input.pointer.is_some_and(|p|layout.view.contains(p)) {
            if let Some(clip)=&context.selected_audio {
                let width=self.wave_view[1]-self.wave_view[0];
                let x=wave_point(layout.view,input.pointer.unwrap());
                let next=if input.command {(width*1.18f64.powf(input.wheel.clamp(-100.,100.))).clamp(1./clip.frames.max(1) as f64,1.)}else{width};
                let start=if input.command {self.wave_view[0]+x*(width-next)}else{self.wave_view[0]+input.wheel*width*0.1};
                let start=start.clamp(0.,1.-next);
                self.wave_view=[start,start+next];
            }
        }
        if self.page == Page::Mixer {
            let range=layout.scrollbar.map_or(0.,|s|s.2);
            self.mixer_scroll=self.mixer_scroll.clamp(-range,0.);
        }
        self.mixer_scroll_visible = self.page==Page::Mixer && (matches!(self.gesture,Some(Gesture::MixerScroll{..})) || layout.scrollbar.is_some_and(|(r,_,_)|input.pointer.is_some_and(|p|Rect{x:r.x-6.,y:r.y-5.,w:r.w+12.,h:24.}.contains(p))));
        if pressed {
            if let Some(pointer) = input.pointer {
                if let Some((track,thumb,range))=layout.scrollbar.filter(|(r,_,_)|Rect{x:r.x-6.,y:r.y-5.,w:r.w+12.,h:24.}.contains(pointer)) {
                    let offset=if thumb.contains(pointer){pointer[0]-thumb.x}else{thumb.w*0.5};
                    self.mixer_scroll=-((pointer[0]-track.x-offset)/(track.w-thumb.w)).clamp(0.,1.)*range;
                    self.gesture=Some(Gesture::MixerScroll{offset,panel});
                    self.mixer_scroll_visible=true;
                } else if self.page==Page::ClipEditor && matches!(self.editor_tab,EditorTab::Waveform|EditorTab::Warp) && pointer[0]>=layout.view.x && pointer[0]<layout.view.x+layout.view.w && pointer[1]>=layout.view.y-20. && pointer[1]<layout.view.y-4. {
                    if let Some(clip)=context.selected_audio.clone(){
                        let x=((pointer[0]-layout.view.x)/layout.view.w).clamp(0.,1.);
                        let width=self.wave_view[1]-self.wave_view[0];
                        if x<self.wave_view[0] || x>self.wave_view[1] {
                            let start=(x-width*0.5).clamp(0.,(1.-width).max(0.));
                            self.wave_view=[start,start+width];
                        }
                        self.gesture=Some(Gesture::EditorBar{zoom:true,anchor:x,origin:pointer,range:self.wave_view,mode:0,clip,revision:context.revision,panel});
                    }
                } else if self.page==Page::ClipEditor && self.editor_tab==EditorTab::Waveform && layout.view.contains(pointer) && context.selected_audio.as_ref().is_some_and(|c|!c.warp_enabled && (context.pad_sample.is_some()||c.loop_range.is_none())) && {
                    let range=context.pad_sample.as_ref().map_or([0.,1.],|p|p.range.map(|v|v/p.duration));
                    range.iter().any(|v|{let u=(v-self.wave_view[0])/(self.wave_view[1]-self.wave_view[0]);(0.0..=1.0).contains(&u)&&(layout.view.x+u*layout.view.w-pointer[0]).abs()<=10.})
                } {
                    let clip=context.selected_audio.clone().unwrap();
                    let range=context.pad_sample.as_ref().map_or([0.,1.],|p|p.range.map(|v|v/p.duration));
                    let x=self.wave_view[0]+wave_point(layout.view,pointer)*(self.wave_view[1]-self.wave_view[0]);let mode=if (x-range[0]).abs()<=(x-range[1]).abs(){1}else{2};
                    self.gesture=Some(Gesture::EditorBar{zoom:false,anchor:x,origin:pointer,range,mode,clip,revision:context.revision,panel});
                } else if let Some(control) = layout.hit(pointer) {
                    self.gesture = Some(match &control.id {
                        ControlId::ClipGainReset => {let clip=context.selected_audio.as_ref().unwrap().clone();let db=20.*clip.gain.max(0.0001).log10();Gesture::ClipGain{clip:clip.clone(),revision:context.revision,anchor_y:pointer[1],db,value:clip.gain,panel}},
                        ControlId::WarpBpm => {let clip=context.selected_audio.as_ref().unwrap().clone();let bpm=clip.warp["bpm"].as_f64().unwrap_or(120.);Gesture::WarpBpm{clip,revision:context.revision,anchor_y:pointer[1],bpm,value:bpm,panel}},
                        ControlId::Fader(id) => { result.push(Action::SelectTrack(id.clone())); Gesture::Fader {
                            id: id.clone(),
                            offset: control.rect.y + control.rect.h * 0.5 - pointer[1],
                        }},
                        _ => Gesture::Button(control.id.clone()),
                    });
                } else if layout.view.contains(pointer) && panel.contains(pointer) {
                    if self.page == Page::Loopback {
                        let first=self.capture_status["first_frame"].as_u64().unwrap_or(0);let end=self.capture_status["end_frame"].as_u64().unwrap_or(0);
                        if end>first{let at=first+(((pointer[0]-layout.view.x)/layout.view.w).clamp(0.,1.)*(end-first-1)as f64).round()as u64;self.capture_selection=Some([at,at+1]);self.gesture=Some(Gesture::CaptureRange{anchor:at,first,end,panel});} else if self.capture_status.is_null(){
                            if let Some(frame)=self.loopback.frame_at_fraction((pointer[0]-layout.view.x)/layout.view.w){
                                self.gesture=Some(if self.loopback.selection().is_some_and(|r|frame>=r.start && frame<r.end){Gesture::LoopCopy}else{Gesture::LoopSelection{anchor:frame}});
                            }
                        }
                    } else if self.page==Page::ClipEditor && self.editor_tab==EditorTab::Waveform {
                        if let Some(clip)=&context.selected_audio {let x=self.wave_view[0]+wave_point(layout.view,pointer)*(self.wave_view[1]-self.wave_view[0]);self.wave_selection=Some([x,x]);self.gesture=Some(Gesture::Wave{clip:clip.clone(),revision:context.revision,anchor:x,panel});}
                    } else if self.page==Page::ClipEditor && self.editor_tab==EditorTab::Warp {
                        if let Some(clip)=context.selected_audio.as_ref().filter(|c|c.warp_enabled) {
                            let x=self.wave_view[0]+wave_point(layout.view,pointer)*(self.wave_view[1]-self.wave_view[0]);self.wave_selection=Some([x,x]);
                            if let Some(markers)=clip.warp["markers"].as_array() {
                                let nearest=markers.iter().enumerate().filter_map(|(i,m)|{let mx=warp_marker_seconds(m,clip)/ (clip.frames.max(1) as f64/clip.sample_rate as f64);let dist=(mx-x).abs()/(self.wave_view[1]-self.wave_view[0])*(layout.view.w-16.).max(1.);(dist<=9.).then_some((i,dist))}).min_by(|a,b|a.1.total_cmp(&b.1)).map(|p|p.0);
                                self.warp_selected=nearest;
                                if !input.command {self.warp_selection.clear();}if let Some(i)=nearest {if input.command && self.warp_selection.contains(&i){self.warp_selection.retain(|v|*v!=i);}else{self.warp_selection.push(i);}}
                                if let Some(index)=nearest.filter(|i|*i>0&&*i+1<markers.len()){self.gesture=Some(Gesture::WarpMarker{clip:clip.clone(),revision:context.revision,index,markers:clip.warp["markers"].clone(),panel});}
                            }
                        }
                    } else if self.page == Page::ClipEditor
                        && self.editor_tab == EditorTab::Spectral
                    {
                        if let Some(clip) = &context.selected_audio {
                            let [x, f] = selection_point(layout.view, pointer);
                            self.spectral_selection = Some(SpectralSelection {
                                x0: x,
                                x1: x,
                                f0: f,
                                f1: f,
                            });
                            self.gesture = Some(Gesture::Spectral { clip: clip.clone() });
                        }
                    }
                }
            }
        }
        if let Some(gesture) = self.gesture.clone() {
            match gesture {
                Gesture::MixerScroll{offset,panel:original} => {
                    if original!=panel || input.pointer.is_none() || !input.left {self.gesture=None;}
                    else if let (Some(p),Some((track,thumb,range)))=(input.pointer,layout.scrollbar) {
                        self.mixer_scroll=-((p[0]-track.x-offset)/(track.w-thumb.w)).clamp(0.,1.)*range;
                    } else {self.gesture=None;}
                }
                Gesture::Button(id) => {
                    if released {
                        self.gesture = None;
                        if input
                            .pointer
                            .is_some_and(|p| layout.hit(p).is_some_and(|c| c.id == id))
                        {
                            self.activate(id, context, &mut result);
                        }
                    }
                }
                Gesture::Fader { id, offset } => {
                    if input.left && !pressed {
                        if let Some(pointer) = input.pointer {
                            let (top, usable) = fader_travel(layout.content.y, layout.content.h);
                            let value = (1. - (pointer[1] + offset - top) / usable).clamp(0., 1.);
                            let gain = fader_to_gain(value);
                            if context
                                .tracks
                                .iter()
                                .find(|track| track.id == id)
                                .is_some_and(|track| track.gain as f32 != gain as f32)
                            {
                                result.push(Action::SetTrackGain {
                                    revision: context.revision,
                                    id,
                                    gain,
                                });
                            }
                        }
                    } else if !input.left {
                        self.gesture = None;
                    }
                }
                Gesture::EditorBar{zoom,anchor,origin,range,mode,clip,revision,panel:original}=>{
                    if panel!=original||context.revision!=revision||context.selected_audio.as_ref()!=Some(&clip)||input.pointer.is_none(){self.gesture=None;}
                    else if let Some(p)=input.pointer {
                        let tick=1./clip.frames.max(1) as f64;
                        if zoom {
                            let width=(range[1]-range[0]).clamp(tick,1.);
                            let start=(range[0]+(p[0]-origin[0])/layout.view.w).clamp(0.,1.-width);
                            self.wave_view=[start,start+width];
                        }else{
                            let x=(self.wave_view[0]+((p[0]-layout.view.x)/layout.view.w).clamp(0.,1.)*(self.wave_view[1]-self.wave_view[0])).clamp(0.,1.);
                            let span=match mode{1=>[x.min(range[1]-tick).max(0.),range[1]],2=>[range[0],x.max(range[0]+tick).min(1.)],3=>{let start=(range[0]+x-anchor).clamp(0.,1.-(range[1]-range[0]));[start,start+range[1]-range[0]]},_=>[anchor.min(x),anchor.max(x)]};
                            self.wave_loop=Some(span);
                            if released && span[1]-span[0]>=tick {
                                let duration=clip.frames as f64/clip.sample_rate as f64;
                                if context.pad_sample.is_some(){
                                result.push(Action::ClipEdit{revision,id:clip.id.clone(),hook:"WorkstationDataSystem.SetClipLoop",input:serde_json::json!({"enabled":true,"start_seconds":span[0]*duration,"end_seconds":span[1]*duration})});
                                }else if span!=range{result.push(Action::ClipEdit{revision,id:clip.id.clone(),hook:"WorkstationDataSystem.TrimAudioClip",input:serde_json::json!({"start_fraction":span[0],"end_fraction":span[1]})});}
                            }
                        }
                        if released{self.gesture=None;}
                    }
                }
                Gesture::ClipGain{clip,revision,anchor_y,db,mut value,panel:original}=>{
                    if panel!=original||context.revision!=revision||input.pointer.is_none(){self.gesture=None;}
                    else if let Some(p)=input.pointer {
                        let next=(db+(anchor_y-p[1])*if input.command{0.02}else{0.2}).clamp(-80.,24.08239965);
                        value=if next<= -80.{0.}else{10f64.powf(next/20.).min(16.)};
                        if released {if (value-clip.gain).abs()>1e-9 {result.push(Action::ClipEdit{revision,id:clip.id.clone(),hook:"WorkstationDataSystem.SetClipGain",input:serde_json::json!({"gain":value})});}self.gesture=None;}
                        else{self.gesture=Some(Gesture::ClipGain{clip,revision,anchor_y,db,value,panel:original});}
                    }
                }
                Gesture::Wave{clip,revision,anchor,panel:original}=>{
                    if context.revision!=revision||context.selected_audio.as_ref().map(|c|&c.id)!=Some(&clip.id)||panel!=original||input.pointer.is_none(){self.gesture=None;self.wave_selection=None;}
                    else if let Some(p)=input.pointer {self.wave_selection=Some([anchor,self.wave_view[0]+wave_point(layout.view,p)*(self.wave_view[1]-self.wave_view[0])]);}
                    if released{self.gesture=None;}
                }
                Gesture::WarpBpm{clip,revision,anchor_y,bpm,mut value,panel:original}=>{
                    if context.revision!=revision||context.selected_audio.as_ref().map(|c|&c.id)!=Some(&clip.id)||panel!=original||input.pointer.is_none(){self.gesture=None;}
                    else if let Some(p)=input.pointer{value=(bpm+(anchor_y-p[1])*0.15).clamp(20.,400.);
                        if released{if (value-bpm).abs()>1e-6{result.push(Action::ClipEdit{revision,id:clip.id.clone(),hook:"WorkstationDataSystem.SetWarpMap",input:serde_json::json!({"bpm":value})});}self.gesture=None;}
                        else{self.gesture=Some(Gesture::WarpBpm{clip,revision,anchor_y,bpm,value,panel:original});}
                    }
                }
                Gesture::WarpMarker{clip,revision,index,mut markers,panel:original}=>{
                    if context.revision!=revision||context.selected_audio.as_ref().map(|c|&c.id)!=Some(&clip.id)||panel!=original||input.pointer.is_none(){self.gesture=None;}
                    else if let Some(p)=input.pointer {
                        let value=(self.wave_view[0]+wave_point(layout.view,p)*(self.wave_view[1]-self.wave_view[0]))*clip.frames as f64/clip.sample_rate as f64;
                        let low=warp_marker_seconds(&markers[index-1],&clip)+1./clip.sample_rate as f64;let high=warp_marker_seconds(&markers[index+1],&clip)-1./clip.sample_rate as f64;
                        if low<=high{markers[index]["destination_seconds"]=serde_json::json!(value.clamp(low,high));markers[index]["manual"]=serde_json::json!(true);}
                        if released {result.push(Action::ClipEdit{revision,id:clip.id.clone(),hook:"WorkstationDataSystem.SetWarpMap",input:serde_json::json!({"markers":markers,"transpose_semitones":clip.warp["transpose_semitones"].as_f64().unwrap_or(0.)})});self.gesture=None;}
                        else{self.gesture=Some(Gesture::WarpMarker{clip,revision,index,markers,panel:original});}
                    }
                }
                Gesture::Spectral { clip } => {
                    if context.selected_audio.as_ref().is_none_or(|c| {
                        c.id != clip.id
                            || c.source_offset != clip.source_offset
                            || c.frames != clip.frames
                    }) {
                        self.gesture = None;
                        self.spectral_selection = None;
                    } else if let Some(pointer) = input.pointer {
                        let [x, f] = selection_point(layout.view, pointer);
                        if let Some(s) = &mut self.spectral_selection {
                            s.x1 = x;
                            s.f1 = f;
                        }
                    }
                    if released {
                        self.gesture = None;
                    }
                }
                Gesture::CaptureRange{anchor,first,end,panel:original}=>{
                    if panel!=original{self.capture_selection=None;self.gesture=None;}
                    else {if let Some(p)=input.pointer{let at=first+(((p[0]-layout.view.x)/layout.view.w).clamp(0.,1.)*(end-first-1)as f64).round()as u64;self.capture_selection=Some([anchor.min(at),anchor.max(at)+1]);}if released{if self.capture_selection.is_some_and(|r|r[1]-r[0]<=1){self.capture_selection=None;}self.gesture=None;}}
                }
                Gesture::LoopSelection { anchor } => {
                    if let Some(pointer) = input.pointer {
                        if let Some(frame) = self
                            .loopback
                            .frame_at_fraction((pointer[0] - layout.view.x) / layout.view.w)
                        {
                            self.loopback.select(anchor, frame);
                        }
                    }
                    if released {
                        self.gesture = None;
                    }
                }
                Gesture::LoopCopy => {
                    if self.loopback.selection().is_none() {
                        self.gesture = None;
                    } else if released {
                        self.gesture = None;
                        if let (Some(pointer), Some(audio)) =
                            (input.pointer, self.loopback.copy_selection())
                        {
                            result.push(Action::CopyLoopback {
                                audio,
                                pointer,
                                snap: !input.command,
                            });
                        }
                    }
                }
            }
        }
        result
    }
    fn activate(&mut self, id: ControlId, context: &Context, result: &mut Vec<Action>) {
        if !self.warp_tools && matches!(id, ControlId::Warp | ControlId::WarpToggle |
            ControlId::WarpPitchDown | ControlId::WarpPitchUp | ControlId::WarpAdd |
            ControlId::WarpRemove | ControlId::WarpBpm | ControlId::WarpSelectAll |
            ControlId::ClipBeatOne) {
            return;
        }
        match id {
            ControlId::CapturePrevious|ControlId::CaptureNext=>{
                let keys:Vec<_>=self.capture_status["sources"].as_array().into_iter().flatten().filter_map(|s|s["key"].as_str()).collect();
                if !keys.is_empty(){let i=keys.iter().position(|k|*k==self.capture_source).unwrap_or(0);let next=if id==ControlId::CaptureNext{(i+1)%keys.len()}else{(i+keys.len()-1)%keys.len()};self.capture_source=keys[next].into();self.capture_selection=None;result.push(Action::Capture(serde_json::json!({"action":"listeners","selected":self.capture_source})));}
            }
            ControlId::CaptureToggle|ControlId::CaptureMemory|ControlId::CaptureInputs|ControlId::CaptureMatrices|ControlId::CaptureRecall|ControlId::CaptureClear=>{
                if matches!(id,ControlId::CaptureInputs|ControlId::CaptureMatrices) {
                    let prefix=if id==ControlId::CaptureInputs{"input:"}else{"matrix:"};
                    if let Some(input)=self.capture_status["sources"].as_array().into_iter().flatten().filter_map(|s|s["key"].as_str()).find(|key|key.starts_with(prefix)){
                        if !self.capture_source.starts_with(prefix){self.capture_source=input.to_owned();self.capture_selection=None;}
                    }
                }
                let action=match id{ControlId::CaptureToggle=>"toggle_listener",ControlId::CaptureMemory=>"listener_memory",ControlId::CaptureInputs=>"toggle_inputs",ControlId::CaptureMatrices=>"toggle_matrix",ControlId::CaptureRecall=>"recall_listener",_=>"clear_listener"};
                let mut request=serde_json::json!({"action":action,"selected":self.capture_source});
                if action=="recall_listener"{if let Some([first,end])=self.capture_selection{request["first_frame"]=serde_json::json!(first);request["end_frame"]=serde_json::json!(end);}}
                if action=="clear_listener"{self.capture_selection=None;}
                result.push(Action::Capture(request));
            }
            ControlId::Mute(id)=>{let bus=context.buses.iter().find(|b|b["id"]==id);let muted=bus.map(|b|b["mute"]==true).unwrap_or_else(||context.tracks.iter().any(|t|t.id==id&&t.muted));result.push(Action::SetMute{revision:context.revision,id,muted:!muted,bus:bus.is_some()});},
            ControlId::ClipOutput=>{if let Some(c)=context.selected_audio.as_ref().filter(|c|c.trackless){
                let choices:Vec<_>=std::iter::once("OFF").chain(context.buses.iter().filter(|b|b["kind"]=="matrix"||b["kind"]=="channel").filter_map(|b|b["id"].as_str())).collect();
                let index=choices.iter().position(|id|*id==c.output).unwrap_or(0);
                result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetClipRouting",input:serde_json::json!({"output":choices[(index+1)%choices.len()]})});
            }},
            ControlId::SelectPage(index) => {
                self.page = Page::from_index(index);
                result.push(Action::PageChanged(self.page));
            }
            ControlId::SelectPluginTrack(index) if index < context.plugin_track_count => result.push(Action::SelectPluginTrack(index)),
            ControlId::SelectPluginTrack(_) => {},
            ControlId::NextSoundtrack => result.push(Action::NextSoundtrack),
            ControlId::SelectTrack(id)=>result.push(Action::SelectTrack(id)),
            ControlId::SelectBus(id)=>result.push(Action::SelectBus(id)),
            ControlId::NextSpeaker => result.push(Action::NextSpeaker),
            ControlId::RecallAudio => result.push(Action::RecallAudio {
                seconds: self.loopback.memory_seconds(),
            }),
            ControlId::RecallMidi => result.push(Action::RecallMidi {
                seconds: self.loopback.memory_seconds(),
            }),
            ControlId::Memory => {
                let _ = self.loopback.cycle_memory();
            }
            ControlId::Source => result.push(Action::SetCaptureSource(
                if self.loopback.source() == Source::Microphone {
                    Source::Player
                } else {
                    Source::Microphone
                },
            )),
            ControlId::ClearBuffer => {
                self.loopback.clear();
                result.push(Action::ClearCapture);
            }
            ControlId::Waveform => {
                self.editor_tab = EditorTab::Waveform;
            }
            ControlId::Warp => {
                self.editor_tab = EditorTab::Warp;
                if let Some(c)=context.selected_audio.as_ref().filter(|c|!c.warp_enabled){result.push(Action::SetClipWarp{revision:context.revision,id:c.id.clone(),enabled:true});}
            }
            ControlId::Spectral => {
                // Temporarily disabled; retain spectral implementation and edits.
                return;
            }
            ControlId::Strength => {
                self.attenuation_db = cycle(self.attenuation_db, &[-6., -12., -24., -48., -80.]);
            }
            ControlId::Feather => {
                self.feather = cycle(self.feather, &[0.04, 0.12, 0.24, 0.40]);
            }
            ControlId::WarpSelectAll=>{if let Some(c)=&context.selected_audio {self.warp_selection=(1..c.warp["markers"].as_array().map_or(1,Vec::len).saturating_sub(1)).collect();}},
            ControlId::ClipLoop=>{if let Some(c)=&context.selected_audio{let duration=c.frames as f64/c.sample_rate as f64;let range=self.wave_selection.filter(|r|r[0]!=r[1]).map(|r|[r[0].min(r[1]),r[0].max(r[1])]).or(self.wave_loop).unwrap_or([0.,1.]);result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetClipLoop",input:serde_json::json!({"enabled":c.loop_range.is_none(),"start_seconds":range[0]*duration,"end_seconds":range[1]*duration})});}},
            ControlId::ClipReverse=>{if let Some(c)=&context.selected_audio{result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.ReverseAudioClip",input:serde_json::json!({})});}},
            ControlId::ClipBeatOne=>{if let (Some(c),Some(r))=(&context.selected_audio,self.wave_selection){
                let seconds=r[0].min(r[1])*c.frames as f64/c.sample_rate as f64;
                let source=if self.editor_tab==EditorTab::Warp&&c.warp_enabled{warp_source_at(c,seconds)}else{c.source_offset as f64+seconds*c.sample_rate as f64};
                result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetWarpMap",input:serde_json::json!({"beat_one_source":source})});
            }},
            ControlId::EditorContext=>self.editor_targets=!self.editor_targets,
            ControlId::EditorTarget(target)=>{self.editor_targets=false;result.push(Action::SelectEditorContext(target));},
            ControlId::EditorStyle=>self.editor_style=(self.editor_style+1)%5,
            ControlId::RackTool(i)=>result.push(Action::RackTool(i)),
            ControlId::ZoomIn|ControlId::ZoomOut=>{
                if let Some(c)=&context.selected_audio {
                    let width=((self.wave_view[1]-self.wave_view[0])*if id==ControlId::ZoomIn{0.5}else{2.}).clamp(1./c.frames.max(1) as f64,1.);
                    let center=self.wave_selection.map(|r|(r[0]+r[1])*0.5).filter(|v|*v>=self.wave_view[0]&&*v<=self.wave_view[1]).unwrap_or((self.wave_view[0]+self.wave_view[1])*0.5);
                    let start=(center-width*0.5).clamp(0.,1.-width);
                    self.wave_view=[start,start+width];
                }
            }
            ControlId::BackSequencer=>{self.set_page(Page::DrumRack,false);result.push(Action::PageChanged(Page::DrumRack));},
            ControlId::PadReset=>{if let Some(c)=&context.selected_audio{result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetClipLoop",input:serde_json::json!({"start_seconds":0.,"end_seconds":c.frames as f64/c.sample_rate as f64})});}},
            ControlId::ClipStart|ControlId::ClipEnd=>{if let (Some(c),Some(r))=(&context.selected_audio,self.wave_selection){if let Some(pad)=&context.pad_sample {let r=[r[0].min(r[1]),r[0].max(r[1])];result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetClipLoop",input:serde_json::json!({"start_seconds":if id==ControlId::ClipStart{r[0]*pad.duration}else{pad.range[0]},"end_seconds":if id==ControlId::ClipEnd{r[1]*pad.duration}else{pad.range[1]}})});return;}result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.TrimAudioClip",input:serde_json::json!({"start_fraction":if id==ControlId::ClipStart{r[0].min(r[1])}else{0.},"end_fraction":if id==ControlId::ClipEnd{r[0].max(r[1])}else{1.}})});}},
            ControlId::ClipGainDown|ControlId::ClipGainReset|ControlId::ClipGainUp=>{
                if let Some(c)=&context.selected_audio{let gain=match id{ControlId::ClipGainReset=>1.,ControlId::ClipGainDown=>c.gain/10f64.powf(1./20.),_=>c.gain.max(0.001)*10f64.powf(1./20.)}.clamp(0.,16.);result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetClipGain",input:serde_json::json!({"gain":gain})});}
            }
            ControlId::WaveTrim|ControlId::WaveSplit=>{
                if let (Some(c),Some(range))=(&context.selected_audio,self.wave_selection){if id==ControlId::WaveSplit&&!(range[0]>0.&&range[0]<1.){return;}let duration=c.frames as f64/c.sample_rate as f64;
                    let (hook,input)=if id==ControlId::WaveTrim{("WorkstationDataSystem.TrimAudioClip",serde_json::json!({"start_fraction":range[0].min(range[1]),"end_fraction":range[0].max(range[1])}))}else{("WorkstationDataSystem.SplitClip",serde_json::json!({"time_seconds":c.start_seconds+duration*range[0]}))};
                    result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook,input});}
            }
            ControlId::WarpPitchDown|ControlId::WarpPitchUp|ControlId::WarpAdd|ControlId::WarpRemove=>{
                if let Some(c)=&context.selected_audio {if let Some(mut markers)=c.warp["markers"].as_array().cloned(){
                    let mut pitch=c.warp["transpose_semitones"].as_f64().unwrap_or(0.);
                    match id {ControlId::WarpPitchDown=>pitch=(pitch-1.).max(-24.),ControlId::WarpPitchUp=>pitch=(pitch+1.).min(24.),
                        ControlId::WarpRemove=>{let end=markers.len()-1;let mut n=0;markers.retain(|_|{let keep=n==0||n==end||!(self.warp_selection.contains(&n)||self.warp_selected==Some(n));n+=1;keep});self.warp_selected=None;self.warp_selection.clear();},
                        _=>{if let Some(range)=self.wave_selection{let source=warp_source_at(c,range[0]*c.frames as f64/c.sample_rate as f64);
                            if let Some(i)=markers.windows(2).position(|p|source>p[0]["source_frame"].as_f64().unwrap()+1.&&source<p[1]["source_frame"].as_f64().unwrap()-1.){let a=&markers[i];let b=&markers[i+1];let f=(source-a["source_frame"].as_f64().unwrap())/(b["source_frame"].as_f64().unwrap()-a["source_frame"].as_f64().unwrap());let beat=a["destination_beat"].as_f64().unwrap()+(b["destination_beat"].as_f64().unwrap()-a["destination_beat"].as_f64().unwrap())*f;markers.insert(i+1,serde_json::json!({"source_frame":source,"destination_beat":beat,"destination_seconds":range[0]*c.frames as f64/c.sample_rate as f64,"manual":true}));self.warp_selected=Some(i+1);}}
                        }}
                    result.push(Action::ClipEdit{revision:context.revision,id:c.id.clone(),hook:"WorkstationDataSystem.SetWarpMap",input:serde_json::json!({"markers":markers,"transpose_semitones":pitch})});
                }}
            }
            ControlId::WarpBpm => {}, // Owned by the continuous drag gesture.
            ControlId::WarpToggle => {
                if let Some(c) = &context.selected_audio {
                    result.push(Action::SetClipWarp {
                        revision: context.revision,
                        id: c.id.clone(),
                        enabled: !c.warp_enabled,
                    });
                }
            }
            ControlId::Attenuate => {
                if let (Some(c), Some(s)) = (&context.selected_audio, self.spectral_selection) {
                    let mask = Mask {
                        start: c
                            .source_offset
                            .saturating_add((s.x0.min(s.x1) * c.frames as f64).floor() as u64),
                        end: c
                            .source_offset
                            .saturating_add((s.x0.max(s.x1) * c.frames as f64).ceil() as u64),
                        low_hz: norm_to_hz(s.f0.min(s.f1) as f32, c.sample_rate),
                        high_hz: norm_to_hz(s.f0.max(s.f1) as f32, c.sample_rate),
                        attenuation_db: self.attenuation_db,
                        feather: self.feather,
                    };
                    if let Ok(mask) = mask.validated() {
                        result.push(Action::AddSpectralMask {
                            revision: context.revision,
                            id: c.id.clone(),
                            mask,
                        });
                    }
                }
            }
            ControlId::UndoMask => {
                if let Some(c) = &context.selected_audio {
                    result.push(Action::UndoSpectralMask {
                        revision: context.revision,
                        id: c.id.clone(),
                    });
                }
            }
            ControlId::ClearMasks => {
                if let Some(c) = &context.selected_audio {
                    result.push(Action::ClearSpectralMasks {
                        revision: context.revision,
                        id: c.id.clone(),
                    });
                }
            }
            ControlId::LoopbackTab | ControlId::Fader(_) => {}
        }
    }
}
fn wave_point(rect:Rect,p:[f64;2])->f64{((p[0]-rect.x-8.)/(rect.w-16.).max(1.)).clamp(0.,1.)}
fn selection_point(rect: Rect, p: [f64; 2]) -> [f64; 2] {
    [
        ((p[0] - rect.x) / rect.w.max(1.)).clamp(0., 1.),
        (1. - (p[1] - rect.y) / rect.h.max(1.)).clamp(0., 1.),
    ]
}
fn cycle(current: f32, values: &[f32]) -> f32 {
    let nearest = values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - current).abs().total_cmp(&(**b - current).abs()))
        .unwrap()
        .0;
    values[(nearest + 1) % values.len()]
}
pub(crate) fn fader_to_gain(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.02 {
        0.
    } else {
        10f64.powf((-60. + (value.clamp(0., 1.) - 0.02) / 0.98 * 65.) / 20.)
    }
}
pub(crate) fn gain_to_fader(gain: f64) -> f64 {
    if !gain.is_finite() || gain <= 0. {
        0.
    } else {
        (0.02 + ((20. * gain.log10()).clamp(-60., 5.) + 60.) / 65. * 0.98).clamp(0., 1.)
    }
}
// GemFader_Ivory motion_components.travel_y_m, scaled with its casing.
fn fader_travel(y: f64, content_height: f64) -> (f64, f64) {
    let height = (content_height - MIXER_CAPTION_HEIGHT).max(0.);
    (y + height * (0.5 - 0.0655 / 0.18), (height * (0.109 / 0.18)).max(1.))
}

/// Parameters come from DecibelMeterContext, so existing attack/decay settings
/// stay authoritative. Input is the audio engine's normalized peak level.
pub(crate) fn meter_step(
    current: f64,
    target: f64,
    dt: f64,
    attack_speed: f64,
    decay_per_second: f64,
) -> f64 {
    if ![current, target, dt, attack_speed, decay_per_second]
        .iter()
        .all(|v| v.is_finite())
    {
        return 0.;
    }
    let dt = dt.max(0.);
    (if target > current {
        current + (target - current) * attack_speed.max(0.) * dt
    } else {
        target.max(current - decay_per_second.max(0.) * dt)
    })
    .clamp(0., 1.)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_editor_reserves_navigation_and_keeps_tools_on_top_bevel() {
        let c = context();
        for tab in [EditorTab::Waveform, EditorTab::Warp, EditorTab::Spectral] {
            let s = State { page: Page::ClipEditor, editor_tab: tab, ..Default::default() };
            let p = panel();
            let l = s.layout(p, &c);
            let inset = p.h * 0.155;
            assert_eq!(l.content.x, (p.x + 64.).max(p.x + inset));
            assert_eq!(l.content.w, p.x + p.w - inset - l.content.x);
            assert_eq!(l.view.x, l.content.x);
            assert_eq!(l.view.w, l.content.w);
            assert!(l.view.h>0. && l.view.y+l.view.h<=p.y+p.h);
            for control in l.controls.iter().filter(|c| !matches!(c.id, ControlId::SelectPage(_))) {
                assert!(control.rect.y >= p.y);
                assert!(control.rect.y + control.rect.h <= l.view.y-20.);
                assert!(control.rect.x >= l.content.x);
                assert!(control.rect.x + control.rect.w <= l.content.x + l.content.w);
            }
            for pair in l.controls[4..].windows(2) {
                assert!(pair[0].rect.y+pair[0].rect.h<=pair[1].rect.y || pair[0].rect.x + pair[0].rect.w <= pair[1].rect.x);
            }
        }
    }
    #[test] fn normal_track_header_and_fader_both_select_the_track(){
        let c=context();let mut s=State::default();
        assert!(matches!(click(&mut s,&c,ControlId::SelectTrack("audio".into())).as_slice(),[Action::SelectTrack(id)] if id=="audio"));
        let knob=s.layout(panel(),&c).faders[0].knob;
        let actions=s.update(&Input{pointer:Some([knob.x+knob.w/2.,knob.y+knob.h/2.]),left:true,focused:true,..Default::default()},panel(),&c);
        assert!(actions.iter().any(|a|matches!(a,Action::SelectTrack(id) if id=="audio")));
    }
    fn panel() -> Rect {
        Rect {
            x: 0.,
            y: 500.,
            w: 1100.,
            h: 300.,
        }
    }
    pub(super) fn context() -> Context {
        Context {
            revision: 7,
            tracks: vec![Track {
                id: "audio".into(),
                label: "AUDIO 1".into(),
                gain: 1.,
                muted:false,
                meter: [0.2, 0.3],
            }],
            plugin_track_count: 2,
            selected_audio: Some(AudioClip {loop_range:None,trackless:false,output:String::new(),
                id: "clip".into(),
                source_offset: 1000,
                frames: 48000,
                sample_rate: 48000,
                gain:1.,start_seconds:0.,warp:serde_json::Value::Null,
                warp_enabled: false,
                spectral_masks: 1,
            }),
            ..Default::default()
        }
    }
    fn click(s: &mut State, c: &Context, id: ControlId) -> Vec<Action> {
        let r = s
            .layout(panel(), c)
            .controls
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .rect;
        let p = Some([r.x + r.w / 2., r.y + r.h / 2.]);
        s.update(
            &Input {
                pointer: p,
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            c,
        );
        s.update(
            &Input {
                pointer: p,
                focused: true,
                ..Default::default()
            },
            panel(),
            c,
        )
    }
    #[test]
    fn page_selector_rectangles_match_every_page_and_editor_tab() {
        let c=context();
        for p in [panel(), Rect{x:11.,y:19.,w:720.,h:240.}, Rect{x:0.,y:0.,w:1600.,h:900.}] {
            let mixer=State::default().layout(p,&c);
            let baseline=mixer.controls[..4].iter().map(|b|b.rect).collect::<Vec<_>>();
            assert_eq!(mixer.content.x, p.x + 64.);
            for (i, button) in baseline.iter().enumerate() {
                assert_eq!(button.x, p.x + 7.);
                assert!(button.x + button.w <= mixer.content.x);
                assert!(button.y + button.h <= p.y + p.h - 24.);
                if i > 0 { assert!(baseline[i-1].y + baseline[i-1].h < button.y); }
            }
            for page in [Page::Mixer,Page::Plugins,Page::ClipEditor,Page::DrumRack] {
                for tab in [EditorTab::Waveform,EditorTab::Warp,EditorTab::Spectral] {
                    let state=State{page,editor_tab:tab,..Default::default()};
                    let layout=state.layout(p,&c);
                    assert_eq!(layout.controls[..4].iter().map(|b|b.rect).collect::<Vec<_>>(),baseline);
                    if page==Page::ClipEditor {
                        for button in &layout.controls[..4] {assert!(button.rect.x+button.rect.w<=layout.view.x);}
                    }
                }
            }
        }
    }
    #[test]
    fn mixer_meter_bounds_match_cardinal_reference() {
        // Salamander137/Host/DawMixerLayout.h: kPaddingY=24,
        // kPanelTopInset=12, kMeterWidth=5. DecibelMeterSystem.cpp:141-166
        // applies the full resulting content height, without a housing ratio.
        let mut context=context();
        context.buses=vec![serde_json::json!({"id":"master","kind":"matrix","input":"L"})];
        for (height,expected_height) in [(216.,156.),(300.,240.),(720.,660.)] {
            for horizontal in [false,true] {
                let panel=Rect{x:27.,y:39.,w:if horizontal{height}else{900.},h:if horizontal{900.}else{height}};
                let state=State{horizontal,..Default::default()};
                let layout=state.layout(panel,&context);
                for fader in &layout.faders {
                    for meter in fader.meters {
                        let center = [meter.x + meter.w * 0.5, meter.y + meter.h * 0.5];
                        assert_eq!(layout.hit(center).map(|c| &c.id),
                            Some(&ControlId::SelectTrack(fader.track.clone())));
                        if horizontal {
                            assert_eq!(meter.x,panel.x+24.);
                            assert_eq!(meter.w,expected_height);
                            assert_eq!(meter.h,5.);
                        }else{
                            assert_eq!(meter.y,panel.y+36.);
                            assert_eq!(meter.h,expected_height);
                            assert_eq!(meter.w,5.);
                        }
                    }
                }
                for (_,meter,_) in layout.master_meters {
                    if horizontal {
                        assert_eq!(meter.x,panel.x+24.);
                        assert_eq!(meter.w,expected_height);
                        assert_eq!(meter.h,10.);
                    }else{
                        assert_eq!(meter.y,panel.y+36.);
                        assert_eq!(meter.h,expected_height);
                        assert_eq!(meter.w,10.);
                    }
                }
            }
        }
    }
    #[test]
    fn mixer_mutes_beside_full_height_faders_and_meter_groups() {
        let mut c=context();
        c.buses=vec![serde_json::json!({"id":"matrix","kind":"matrix"}),serde_json::json!({"id":"mix","kind":"mix"})];
        let p=panel();let l=State::default().layout(p,&c);
        let buttons=&l.controls[..4];
        assert!(((buttons[0].rect.y+buttons[3].rect.y+buttons[3].rect.h)*0.5-(p.y+p.h*0.5)).abs()<1e-9);
        for f in &l.faders {
            let mute=l.controls.iter().find(|b|b.id==ControlId::Mute(f.track.clone())).unwrap();
            assert!(mute.rect.x>f.housing.x+f.housing.w);
            assert_eq!(mute.rect.h,36.);
            assert_eq!(f.housing.h,l.content.h-22.);
            assert_eq!(f.housing.y+f.housing.h,mute.rect.y+mute.rect.h);
            assert_eq!(f.meters[0].y,l.content.y);
            assert_eq!(f.meters[0].h,l.content.h);
            assert!(mute.rect.x+mute.rect.w<f.meters[0].x+MIXER_STRIP_PITCH-10.);
        }
        let mut index=0;
        for (id,channels) in [("matrix",1),("mix",2)] {
            let mute=l.controls.iter().find(|b|b.id==ControlId::Mute(id.into())).unwrap();
            let last=l.master_meters[index+channels-1].1;
            assert!(mute.rect.x>last.x+last.w+10.);
            assert_eq!(mute.rect.y+mute.rect.h,l.content.y+l.content.h-22.);
            assert_eq!(last.y,l.content.y);
            assert_eq!(last.h,l.content.h);
            index+=channels;
        }
    }
    #[test]
    fn numbered_pages_select_directly_and_skip_buffer() {
        let c = context();
        let mut s = State::default();
        for page in [Page::ClipEditor, Page::Mixer, Page::Plugins, Page::DrumRack] {
            assert!(matches!(click(&mut s, &c, ControlId::SelectPage(page.index())).as_slice(),
                [Action::PageChanged(p)] if *p == page));
            let layout = s.layout(panel(), &c);
            let buttons = &layout.controls[..4];
            assert_eq!(buttons.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(), ["", "", "", ""]);
            assert_eq!(buttons.iter().filter(|b| b.active).count(), 1);
            assert!(buttons.iter().all(|b| b.enabled && b.rect.w > 0. && b.rect.w <= 43.2 && b.rect.h > 0. && b.rect.h <= 43.2));
            assert!(buttons.iter().find(|b| b.active).unwrap().id == ControlId::SelectPage(page.index()));
        }
    }
    #[test]
    fn inserts_have_one_selector_even_for_large_sessions() {
        let mut c=context();c.plugin_track_count=32;c.plugin_track_index=7;
        let mut s=State{page:Page::Plugins,..Default::default()};
        let layout=s.layout(panel(),&c);
        let selectors=layout.controls.iter().filter(|c|matches!(c.id,ControlId::SelectPluginTrack(_))).collect::<Vec<_>>();
        assert_eq!(selectors.len(),1);
        let r=selectors[0].rect;
        assert!(r.y>=panel().y && r.y+r.h<=panel().y+18.,"selector stays on the upper bevel");
        assert!(matches!(click(&mut s,&c,ControlId::SelectPluginTrack(7)).as_slice(),[Action::SelectPluginTrack(7)]));
    }
    #[test]
    fn navigation_requires_press_origin_and_release_inside() {
        let c = context();
        let mut s = State::default();
        let p = Some([90., 550.]);
        s.update(
            &Input {
                pointer: Some([0., 0.]),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert!(
            s.update(
                &Input {
                    pointer: p,
                    focused: true,
                    ..Default::default()
                },
                panel(),
                &c
            )
            .is_empty()
        );
        assert_eq!(s.page, Page::Mixer);
    }
    #[test]
    fn fader_cap_stays_on_authored_rail_when_panel_resizes() {
        for height in [180., 300., 620.] {
            let mut c = context();
            let mut p = panel();
            p.h = height;
            for normalized in [0., 0.5, 1.] {
                c.tracks[0].gain = fader_to_gain(normalized);
                let f = State::default().layout(p, &c).faders[0].clone();
                let center = f.knob.y + f.knob.h * 0.5;
                let local_y = (f.housing.y + f.housing.h * 0.5 - center) / f.housing.h * 0.18;
                assert!((local_y - (-0.0435 + f.normalized * 0.109)).abs() < 1e-10);
                assert!(f.knob.y >= f.housing.y && f.knob.y + f.knob.h <= f.housing.y + f.housing.h);
            }
        }
    }
    #[test]
    fn fader_uses_original_gain_law_and_identity() {
        assert_eq!(fader_to_gain(0.02), 0.);
        assert!((fader_to_gain(1.) - 10f64.powf(5. / 20.)).abs() < 1e-10);
        assert!((fader_to_gain(gain_to_fader(1.)) - 1.).abs() < 1e-10);
        let mut c = context();
        let mut s = State::default();
        let knob = s.layout(panel(), &c).faders[0].knob;
        let x = knob.x + 12.5;
        s.update(
            &Input {
                pointer: Some([x, knob.y + 12.5]),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        let out = s.update(
            &Input {
                pointer: Some([x, 550.]),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert!(
            matches!(out.as_slice(),[Action::SetTrackGain{revision:7,id,gain}] if id=="audio"&&*gain>1.)
        );
        if let Action::SetTrackGain{gain,..}=&out[0] {
            c.tracks.iter_mut().find(|t|t.id=="audio").unwrap().gain=(*gain as f32) as f64;
        }
        assert!(s.update(&Input{pointer:Some([x,550.]),left:true,focused:true,..Default::default()},panel(),&c).is_empty());
    }
    #[test]
    fn press_uses_physical_pressure_and_stationary_grip_does_not_edit() {
        let c = context();
        let mut s = State::default();
        let knob = s.layout(panel(), &c).faders[0].knob;
        let input = Input {
            pointer: Some([knob.x + 12.5, knob.y + 12.5]),
            left: true,
            focused: true,
            ..Default::default()
        };
        assert!(matches!(s.update(&input, panel(), &c).as_slice(),[Action::SelectTrack(id)] if id=="audio"));
        s.advance_pressure(0.075);
        let value = s
            .layout(panel(), &c)
            .controls
            .into_iter()
            .find(|c| matches!(c.id, ControlId::Fader(_)))
            .unwrap()
            .pressure;
        assert!((value - 0.25).abs() < 1e-9);
        assert!(s.update(&input, panel(), &c).is_empty());
        s.update(
            &Input {
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        s.advance_pressure(0.15);
        assert!(
            s.layout(panel(), &c)
                .controls
                .iter()
                .all(|c| c.pressure == 0.)
        );
    }
    #[test]
    fn focus_loss_cancels_drag_and_requires_release() {
        let c = context();
        let mut s = State::default();
        let r = s.layout(panel(), &c).faders[0].knob;
        s.update(
            &Input {
                pointer: Some([r.x + 2., r.y + 2.]),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert!(
            s.update(
                &Input {
                    left: true,
                    focused: false,
                    ..Default::default()
                },
                panel(),
                &c
            )
            .is_empty()
        );
        assert!(
            s.update(
                &Input {
                    pointer: Some([200., 600.]),
                    left: true,
                    focused: true,
                    ..Default::default()
                },
                panel(),
                &c
            )
            .is_empty()
        );
        assert!(s.consumes_pointer());
        s.update(
            &Input {
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert!(!s.consumes_pointer());
    }
    #[test]
    fn original_spectral_control_cycles_and_source_coordinates() {
        let c = context();
        let mut s = State {
            page: Page::ClipEditor,
            ..Default::default()
        };
        assert!(!s.layout(panel(),&c).controls.iter().any(|c|c.id==ControlId::Spectral));
        assert_eq!(s.editor_tab, EditorTab::Waveform);
        // Retained implementation remains testable while its UI entry is disabled.
        s.editor_tab = EditorTab::Spectral;
        click(&mut s, &c, ControlId::Strength);
        assert_eq!(s.attenuation_db, -48.);
        click(&mut s, &c, ControlId::Feather);
        assert_eq!(s.feather, 0.24);
        let r = s.layout(panel(), &c).view;
        s.update(
            &Input {
                pointer: Some([r.x + r.w * 0.8, r.y + r.h * 0.2]),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        s.update(
            &Input {
                pointer: Some([r.x + r.w * 0.2, r.y + r.h * 0.8]),
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        let out = click(&mut s, &c, ControlId::Attenuate);
        assert!(
            matches!(out.as_slice(),[Action::AddSpectralMask{revision:7,id,mask}] if id=="clip"&&mask.start==10600&&mask.end==39400&&mask.low_hz<mask.high_hz)
        );
    }
    #[test]
    fn selection_never_leaks_to_new_audio_clip() {
        let mut c = context();
        let mut s = State {
            page: Page::ClipEditor,
            editor_tab: EditorTab::Spectral,
            ..Default::default()
        };
        s.sync(&c);
        s.spectral_selection = Some(SpectralSelection {
            x0: 0.,
            x1: 1.,
            f0: 0.,
            f1: 1.,
        });
        c.selected_audio.as_mut().unwrap().id = "other".into();
        s.sync(&c);
        assert!(s.spectral_selection.is_none());
    }
    #[test]
    fn loopback_drag_copies_original_span_with_command_disabling_snap() {
        let c = context();
        let mut s = State {
            page: Page::Loopback,
            ..Default::default()
        };
        s.loopback.configure(Source::Microphone, 8000).unwrap();
        s.loopback
            .drain(Source::Microphone, 0, 100, |i| Some([i as f32, 0.]))
            .unwrap();
        let r = s.layout(panel(), &c).view;
        let p = |x| Some([r.x + r.w * x, r.y + 5.]);
        s.update(
            &Input {
                pointer: p(0.2),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        s.update(
            &Input {
                pointer: p(0.6),
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        let selected = s.loopback.selection().unwrap();
        s.update(
            &Input {
                pointer: p(0.4),
                left: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        let out = s.update(
            &Input {
                pointer: Some([300., 100.]),
                command: true,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert!(
            matches!(out.as_slice(),[Action::CopyLoopback{audio,snap:false,..}] if audio.absolute_start==selected.start&&audio.interleaved.len()==(selected.end-selected.start)as usize)
        );
    }
    #[test]
    fn waveform_gain_and_edit_controls_use_selected_clip() {
        let pointer=|p,left|Input{pointer:Some(p),left,focused:true,..Default::default()};
        let c=context();let mut s=State{page:Page::ClipEditor,..Default::default()};s.sync(&c);
        let layout=s.layout(panel(),&c);
        assert!(!layout.controls.iter().any(|c|matches!(c.id,ControlId::Spectral|ControlId::WaveTrim|ControlId::WaveSplit|ControlId::ClipGainUp|ControlId::ClipGainDown)));
        let r=layout.controls.iter().find(|c|c.id==ControlId::ClipGainReset).unwrap().rect;
        let p=[r.x+r.w*0.5,r.y+r.h*0.5];
        s.update(&pointer(p,true),panel(),&c);
        assert!(s.update(&pointer([p[0],p[1]-30.],true),panel(),&c).is_empty());
        let out=s.update(&pointer([p[0],p[1]-30.],false),panel(),&c);
        assert!(matches!(&out[0],Action::ClipEdit{hook:"WorkstationDataSystem.SetClipGain",input,..}if input["gain"].as_f64().unwrap()>1.9));
        let v=layout.view;
        s.update(&pointer([v.x+2.,v.y+10.],true),panel(),&c);
        let out=s.update(&pointer([v.x+v.w*0.25,v.y+10.],false),panel(),&c);
        assert!(matches!(&out[0],Action::ClipEdit{hook:"WorkstationDataSystem.TrimAudioClip",input,..}if input["start_fraction"]==0.25&&input["end_fraction"]==1.));

    }
    #[test]
    fn alpha_waveform_hides_warp_even_for_existing_maps() {
        let mut c = context();
        c.selected_audio.as_mut().unwrap().warp_enabled = true;
        let mut state = State {page: Page::ClipEditor, ..Default::default()};
        let mut actions = Vec::new();
        state.activate(ControlId::Warp, &c, &mut actions);
        assert!(actions.is_empty());
        assert_eq!(state.editor_tab, EditorTab::Waveform);
        for control in state.layout(panel(), &c).controls {
            assert!(!matches!(control.id, ControlId::Warp | ControlId::ClipBeatOne | ControlId::Waveform));
        }
    }
    #[test]
    fn warp_marker_actions_require_an_editable_selection() {
        let mut c=context();
        let clip=c.selected_audio.as_mut().unwrap();
        clip.warp_enabled=true;
        clip.warp=serde_json::json!({"markers":[
            {"source_frame":1000.,"destination_beat":0.},
            {"source_frame":25000.,"destination_beat":1.},
            {"source_frame":49000.,"destination_beat":2.}]});
        let mut s=State{page:Page::ClipEditor,editor_tab:EditorTab::Warp,warp_tools:true,..Default::default()};
        assert!(click(&mut s,&c,ControlId::WarpAdd).is_empty());
        s.wave_selection=Some([0.25,0.25]);
        let out=click(&mut s,&c,ControlId::WarpAdd);
        assert!(matches!(&out[0],Action::ClipEdit{hook,input,..}
            if *hook=="WorkstationDataSystem.SetWarpMap" && input["markers"].as_array().unwrap().len()==4));
        s.warp_selected=Some(0);
        assert!(click(&mut s,&c,ControlId::WarpRemove).is_empty());
        s.warp_selected=Some(1);
        let out=click(&mut s,&c,ControlId::WarpRemove);
        assert!(matches!(&out[0],Action::ClipEdit{input,..} if input["markers"].as_array().unwrap().len()==2));
    }
    #[test]
    fn disabled_and_clipped_controls_cannot_activate() {
        let mut c = context();
        c.selected_audio = None;
        let mut s = State {
            page: Page::ClipEditor,
            editor_tab: EditorTab::Warp,
            ..Default::default()
        };
        for tab in [EditorTab::Waveform, EditorTab::Warp, EditorTab::Spectral] {
            s.editor_tab=tab;
            let layout=s.layout(panel(),&c);
            assert!(layout.controls.iter().all(|control| matches!(control.id,
                ControlId::SelectPage(_) | ControlId::Waveform | ControlId::Warp | ControlId::Spectral | ControlId::EditorContext | ControlId::EditorStyle | ControlId::ZoomIn | ControlId::ZoomOut)));
        }
        let small = Rect {
            x: 0.,
            y: 0.,
            w: 80.,
            h: 200.,
        };
        let layout = s.layout(small, &c);
        assert!(layout.hit([100., 50.]).is_none());
    }
    #[test]
    fn mixer_meter_labels_and_content_wheel_is_disabled() {
        let mut c = context();
        let mut session = crate::workstation::State::default();
        let mut s = State::default();
        let labels = |layout: Layout| layout.master_meters.into_iter().map(|m| m.0).collect::<Vec<_>>();
        c.buses = session.buses.snapshot().as_array().unwrap().clone();
        assert_eq!(labels(s.layout(panel(), &c)), ["M1", "M2", "M3", "M4"]);
        c.buses[0]["input"]=serde_json::json!("FF");
        assert_eq!(labels(s.layout(panel(), &c))[0],"M1");
        c.buses[0]["name"]=serde_json::json!("Drums");
        assert_eq!(labels(s.layout(panel(), &c))[0],"Drums");
        // A stereo pair appears only when the user adds a listening bus.
        super::super::buses::patch_test_mix(&mut session, "listen", &[]);
        c.buses = session.buses.snapshot().as_array().unwrap().clone();
        assert_eq!(labels(s.layout(panel(), &c)), ["M1", "M2", "M3", "M4", "listen L", "listen R"]);
        s.update(
            &Input {
                pointer: Some([200., 600.]),
                wheel: 1.,
                focused: true,
                ..Default::default()
            },
            panel(),
            &c,
        );
        assert_eq!(s.mixer_scroll, 0.);
    }
}

#[cfg(test)]mod capture_ownership_regressions{
 use super::*;
 #[test]fn blocking_foreign_held_input_does_not_steal_timeline_or_piano_capture(){let mut s=State::default();s.cancel(true);assert!(!s.consumes_pointer());assert!(s.blocked_until_release);s.cancel(false);assert!(!s.consumes_pointer());}
 #[test]fn cancelling_our_own_gesture_keeps_release_owned(){let mut s=State::default();s.gesture=Some(Gesture::Button(ControlId::SelectPage(1)));s.cancel(true);assert!(s.consumes_pointer());s.cancel(false);assert!(!s.consumes_pointer());}
}

#[cfg(test)]mod clip_editor_controls {
 use super::*;use serde_json::json;
 #[test]fn waveform_command_wheel_reaches_one_sample_and_keeps_pointer_time(){
 let c=context();let mut s=State{page:Page::ClipEditor,..Default::default()};s.sync(&c);let v=s.layout(panel(),&c).view;
 let p=[v.x+v.w*0.5,v.y+v.h*0.5];let mut input=pointer(p,false);input.command=true;input.wheel= -1.;
 for _ in 0..150{s.update(&input,panel(),&c);}
 assert!((s.wave_view[1]-s.wave_view[0]-1./48000.).abs()<1e-12);
 assert!(((s.wave_view[0]+s.wave_view[1])*0.5-0.5).abs()<1e-12);
 input.command=false;input.wheel=1.;let before=s.wave_view;s.update(&input,panel(),&c);assert!(s.wave_view[0]>before[0]);
 assert!(s.wave_selection.is_none());
 }
 #[test]fn waveform_scrollbar_pans_without_changing_magnification(){
 let c=context();let mut s=State{page:Page::ClipEditor,..Default::default()};s.sync(&c);
 click(&mut s,&c,ControlId::ZoomIn);assert_eq!(s.wave_view,[0.25,0.75]);
 let v=s.layout(panel(),&c).view;let p=[v.x+v.w*0.5,v.y-12.];
 s.update(&pointer(p,true),panel(),&c);s.update(&pointer([p[0]+v.w*0.125,p[1]+15.],false),panel(),&c);
 assert_eq!(s.wave_view,[0.375,0.875]);
 click(&mut s,&c,ControlId::ZoomOut);assert_eq!(s.wave_view,[0.,1.]);
 }

 fn context()->Context{Context{revision:7,selected_audio:Some(AudioClip{loop_range:None,trackless:false,output:String::new(),id:"c".into(),source_offset:0,frames:48000,sample_rate:48000,gain:1.,start_seconds:2.,warp_enabled:true,spectral_masks:0,warp:json!({"markers":[{"source_frame":0.,"destination_beat":0.},{"source_frame":24000.,"destination_beat":1.},{"source_frame":48000.,"destination_beat":2.}],"transpose_semitones":0.})}),..Default::default()}}
 fn panel()->Rect{Rect{x:0.,y:0.,w:900.,h:300.}}
 fn pointer(p:[f64;2],left:bool)->Input{Input{pointer:Some(p),left,focused:true,..Default::default()}}
 fn click(s:&mut State,c:&Context,id:ControlId)->Vec<Action>{let r=s.layout(panel(),c).controls.into_iter().find(|x|x.id==id).unwrap().rect;let p=[r.x+r.w*0.5,r.y+r.h*0.5];s.update(&pointer(p,true),panel(),c);s.update(&pointer(p,false),panel(),c)}
 #[test]fn warp_select_all_delete_keeps_only_fixed_endpoints(){let c=context();let mut s=State{page:Page::ClipEditor,editor_tab:EditorTab::Warp,warp_tools:true,..Default::default()};s.sync(&c);let mut input=pointer([200.,150.],false);input.select_all=true;s.update(&input,panel(),&c);assert_eq!(s.warp_selection,vec![1]);input.select_all=false;input.delete=true;let out=s.update(&input,panel(),&c);assert!(matches!(&out[0],Action::ClipEdit{hook:"WorkstationDataSystem.SetWarpMap",input,..}if input["markers"].as_array().unwrap().len()==2));}

 #[test]fn warp_drag_previews_then_commits_and_revision_change_cancels(){let c=context();let mut s=State{page:Page::ClipEditor,editor_tab:EditorTab::Warp,warp_tools:true,..Default::default()};let view=s.layout(panel(),&c).view;let p=[view.x+view.w*0.5,view.y+view.h*0.5];assert!(s.update(&pointer(p,true),panel(),&c).is_empty());assert!(s.update(&pointer([p[0]+20.,p[1]],true),panel(),&c).is_empty());assert!(s.warp_preview().is_some());let out=s.update(&pointer([p[0]+20.,p[1]],false),panel(),&c);assert!(matches!(&out[0],Action::ClipEdit{revision:7,hook:"WorkstationDataSystem.SetWarpMap",input,..}if input["markers"][1]["source_frame"]==24000. && input["markers"][1]["destination_seconds"].as_f64().unwrap()>0.5));s.update(&pointer(p,true),panel(),&c);let mut changed=c.clone();changed.revision+=1;assert!(s.update(&pointer(p,false),panel(),&changed).is_empty());assert!(s.warp_preview().is_none());let out=click(&mut s,&changed,ControlId::WarpPitchUp);assert!(matches!(&out[0],Action::ClipEdit{input,..}if input["transpose_semitones"]==1.));}
}

#[cfg(test)]mod waveform_bar_tests {
 use super::*;
 #[test]fn waveform_hit_fraction_matches_transparent_display_inset(){let r=Rect{x:20.,y:30.,w:216.,h:100.};assert_eq!(wave_point(r,[78.,50.]),0.25);assert_eq!(wave_point(r,[178.,50.]),0.75);assert_eq!(wave_point(r,[0.,50.]),0.);}
}

#[cfg(test)]mod trackless_routing_tests {
 use super::*;use serde_json::json;
 #[test]fn waveform_route_control_only_exists_for_trackless_audio_and_cycles_real_buses(){
  let mut context=super::tests::context();
  context.buses=vec![json!({"id":"matrix-L","kind":"matrix","input":"L"}),json!({"id":"channel","kind":"channel","name":"Channel Bus 1"})];
  let mut s=State{page:Page::ClipEditor,..Default::default()};
  let panel=Rect{x:0.,y:0.,w:1000.,h:400.};
  assert!(!s.layout(panel,&context).controls.iter().any(|c|c.id==ControlId::ClipOutput));
  let c=context.selected_audio.as_mut().unwrap();c.trackless=true;c.output="matrix-L".into();
  assert!(s.layout(panel,&context).controls.iter().any(|c|c.id==ControlId::ClipOutput&&c.label=="TO L"));
  let mut actions=Vec::new();s.activate(ControlId::ClipOutput,&context,&mut actions);
  assert!(matches!(&actions[0],Action::ClipEdit{hook:"WorkstationDataSystem.SetClipRouting",input,..}if input["output"]=="channel"));
  s.warp_tools=true;s.editor_tab=EditorTab::Warp;assert!(!s.layout(panel,&context).controls.iter().any(|c|c.id==ControlId::ClipOutput));
 }
}

fn warp_marker_seconds(marker:&serde_json::Value,clip:&AudioClip)->f64 {
 marker["destination_seconds"].as_f64().unwrap_or_else(||(marker["source_frame"].as_f64().unwrap_or(clip.source_offset as f64)-clip.source_offset as f64)/clip.sample_rate as f64)
}
fn warp_source_at(clip:&AudioClip,seconds:f64)->f64 {
 let Some(markers)=clip.warp["markers"].as_array().filter(|m|m.len()>=2)else{return clip.source_offset as f64+seconds*clip.sample_rate as f64};
 let i=markers.partition_point(|m|warp_marker_seconds(m,clip)<=seconds).clamp(1,markers.len()-1);let a=&markers[i-1];let b=&markers[i];
 let t0=warp_marker_seconds(a,clip);let t1=warp_marker_seconds(b,clip);let f=(seconds-t0)/(t1-t0).max(1e-12);
 a["source_frame"].as_f64().unwrap()+f*(b["source_frame"].as_f64().unwrap()-a["source_frame"].as_f64().unwrap())
}

#[cfg(test)]mod clip_bpm_drag_tests{
 use super::*;use serde_json::json;
 #[test]fn bpm_drag_is_continuous_previews_and_commits_once(){
  let mut clip=AudioClip{loop_range:None,trackless:false,output:String::new(),id:"c".into(),source_offset:0,frames:48000,sample_rate:48000,gain:1.,start_seconds:0.,warp_enabled:true,spectral_masks:0,warp:json!({"bpm":120.,"markers":[{"source_frame":0.,"destination_beat":0.,"destination_seconds":0.},{"source_frame":48000.,"destination_beat":2.,"destination_seconds":1.}]})};
  let c=Context{revision:7,selected_audio:Some(clip.clone()),..Default::default()};let panel=Rect{x:0.,y:0.,w:1000.,h:400.};let mut s=State{page:Page::ClipEditor,editor_tab:EditorTab::Warp,warp_tools:true,..Default::default()};
  let rect=s.layout(panel,&c).controls.iter().find(|c|c.id==ControlId::WarpBpm).unwrap().rect;let p=[rect.x+rect.w/2.,rect.y+rect.h/2.];
  assert!(s.update(&Input{pointer:Some(p),left:true,focused:true,..Default::default()},panel,&c).is_empty());
  let moved=[p[0],p[1]-10.];assert!(s.update(&Input{pointer:Some(moved),left:true,focused:true,..Default::default()},panel,&c).is_empty());assert_eq!(s.warp_bpm_preview().unwrap().1,121.5);
  let actions=s.update(&Input{pointer:Some(moved),focused:true,..Default::default()},panel,&c);assert!(matches!(&actions[..],[Action::ClipEdit{input,..}]if input["bpm"]==121.5));
  clip.warp["bpm"]=json!(121.5);assert_eq!(clip.frames,48000);
 }
}

#[cfg(test)] mod mixer_scrollbar_tests {
 use super::*;
 fn context()->Context {Context{tracks:(0..20).map(|i|Track{id:i.to_string(),label:i.to_string(),gain:1.,muted:false,meter:[0.;2]}).collect(),..Default::default()}}
 fn panel()->Rect{Rect{x:0.,y:100.,w:900.,h:230.}}
 fn input(p:[f64;2],left:bool)->Input{Input{pointer:Some(p),left,focused:true,..Default::default()}}
 #[test] fn hover_drag_and_release_preserve_content_and_capture(){
  let mut s=State::default();let c=context();let p=panel();let l=s.layout(p,&c);let (r,t,range)=l.scrollbar.unwrap();
  let start=[t.x+t.w/2.,r.y+6.];s.update(&input(start,false),p,&c);assert!(s.mixer_scroll_visible);
  s.update(&input(start,true),p,&c);assert!(s.consumes_pointer());
  s.update(&input([r.x+r.w+50.,r.y+80.],true),p,&c);assert_eq!(s.mixer_scroll,-range);assert!(s.mixer_scroll_visible);
  s.update(&input([r.x+r.w+50.,r.y+80.],false),p,&c);assert!(!s.consumes_pointer());
  s.update(&input([200.,200.],false),p,&c);assert!(!s.mixer_scroll_visible);
  let mut wheel=input([200.,200.],false);wheel.wheel=4.;s.update(&wheel,p,&c);assert_eq!(s.mixer_scroll,-range);
 }
 #[test] fn fit_has_no_bar_and_page_switch_or_resize_cancels_drag(){
  let mut s=State::default();assert!(s.layout(panel(),&Context::default()).scrollbar.is_none());let c=context();let (r,t,_)=s.layout(panel(),&c).scrollbar.unwrap();
  s.update(&input([t.x+2.,r.y+6.],true),panel(),&c);let mut p=panel();p.w+=100.;s.update(&input([t.x+50.,r.y+6.],true),p,&c);assert!(!s.consumes_pointer());
  s.set_page(Page::Plugins,false);s.update(&input([200.,110.],false),p,&c);assert!(!s.mixer_scroll_visible);assert!(s.layout(p,&c).scrollbar.is_none());
 }
}

#[cfg(test)]
mod mixer_caption_picking_tests {
    use super::*;

    fn context() -> Context {
        Context { revision:7, tracks:vec![Track {
            id:"voice".into(), label:"Voice".into(), gain:1., muted:false, meter:[0.2,0.3],
        }], ..Default::default() }
    }
    fn input(point:[f64;2], down:bool) -> Input {
        Input { pointer:Some(point), left:down, focused:true, ..Default::default() }
    }
    fn panel(horizontal:bool) -> Rect {
        Rect { x:27., y:39., w:if horizontal {300.} else {900.}, h:if horizontal {900.} else {300.} }
    }
    #[test]
    fn visible_caption_clicks_select_in_both_orientations_and_outside_release_cancels() {
        for horizontal in [false,true] {
            for release_inside in [true,false] {
                let mut state=State {horizontal, external_pages:true, ..Default::default()};
                let context=context();let panel=panel(horizontal);
                let layout=state.layout(panel,&context);let caption=layout.faders[0].caption;
                let point=[caption.x+caption.w*0.5,caption.y+caption.h*0.5];
                assert!(caption.y>=layout.faders[0].housing.y+layout.faders[0].housing.h);
                assert!(caption.y>=layout.faders[0].meters[0].y+layout.faders[0].meters[0].h);
                assert!(matches!(layout.hit(point).map(|control|&control.id),Some(ControlId::SelectTrack(id)) if id=="voice"));
                let packet=super::super::bottom_panel_adapter::presentation(&state,&layout);
                assert_eq!(packet["faders"][0]["label_rect"],serde_json::json!([caption.x,caption.y,caption.w,caption.h]));
                assert!(state.update(&input(point,true),panel,&context).is_empty());
                let release=if release_inside {point} else {[panel.x+panel.w+10.,panel.y+panel.h+10.]};
                let actions=state.update(&input(release,false),panel,&context);
                if release_inside {
                    assert!(matches!(actions.as_slice(),[Action::SelectTrack(id)] if id=="voice"));
                }else{assert!(actions.is_empty());}
            }
        }
    }

    #[test]
    fn caption_geometry_does_not_change_fader_drag_mapping() {
        for horizontal in [false,true] {
            let mut state=State {horizontal, external_pages:true, ..Default::default()};
            let context=context();let panel=panel(horizontal);
            let layout=state.layout(panel,&context);let knob=layout.faders[0].knob;
            let point=[knob.x+knob.w*0.5,knob.y+knob.h*0.5];
            assert!(state.update(&input(point,true),panel,&context).iter().any(|action|matches!(action,Action::SelectTrack(id) if id=="voice")));
            let (top,travel)=if horizontal {
                fader_travel(36.,panel.w-60.)
            }else{fader_travel(layout.content.y,layout.content.h)};
            let target_y=top+travel*0.2;
            let target=if horizontal {[panel.x+panel.w-target_y,point[1]]}else{[point[0],target_y]};
            let actions=state.update(&input(target,true),panel,&context);
            let gain=actions.iter().find_map(|action|if let Action::SetTrackGain{gain,..}=action{Some(*gain)}else{None}).unwrap();
            assert!((gain-fader_to_gain(0.8)).abs()<1e-10);
            state.update(&input(target,false),panel,&context);
            assert!(!state.dragging_fader());
        }
    }
}

#[cfg(test)] mod capture_panel_tests {
 use super::*;use serde_json::json;
 fn state()->State{let mut s=State{page:Page::Loopback,external_pages:true,..Default::default()};s.capture_status=json!({"memory_seconds":300,"first_frame":100,"end_frame":900,"sources":[{"key":"input:0","enabled":false},{"key":"matrix:0","enabled":true}]});s}
 #[test]fn capture_buttons_fit_and_dispatch_independent_actions(){let mut s=state();let context=Context::default();for height in [108.,216.,540.,900.]{let panel=Rect{x:10.,y:20.,w:900.,h:height};let layout=s.layout(panel,&context);assert_eq!(layout.controls.len(),8);for c in &layout.controls{assert!(c.rect.x>=panel.x&&c.rect.y>=panel.y&&c.rect.x+c.rect.w<=panel.x+panel.w&&c.rect.y+c.rect.h<=panel.y+panel.h);assert!(c.label.is_ascii()&&c.label.len()<=16);}}
  let mut actions=Vec::new();s.activate(ControlId::CaptureToggle,&context,&mut actions);assert!(matches!(&actions[0],Action::Capture(v)if v["action"]=="toggle_listener"&&v["selected"]=="matrix:0"));actions.clear();s.activate(ControlId::CaptureNext,&context,&mut actions);assert_eq!(s.capture_source,"input:0");s.capture_selection=Some([123,456]);actions.clear();s.activate(ControlId::CaptureRecall,&context,&mut actions);assert!(matches!(&actions[0],Action::Capture(v)if v["first_frame"]==123&&v["end_frame"]==456));
 }
 #[test]fn capture_range_does_not_create_midi_or_legacy_audio_copies(){let mut s=state();let panel=Rect{x:0.,y:0.,w:900.,h:400.};let context=Context::default();let area=s.layout(panel,&context).view;for(left,fraction)in[(true,0.25),(true,0.75),(false,0.75)]{let actions=s.update(&Input{pointer:Some([area.x+area.w*fraction,area.y+5.]),left,focused:true,..Default::default()},panel,&context);assert!(actions.is_empty());}let [a,b]=s.capture_selection.unwrap();assert!((a as i64-300).abs()<=1&&(b as i64-700).abs()<=2);}
}

#[cfg(test)]mod pad_viewer_tests{
 use super::*;use serde_json::json;
 fn setup()->(State,Context,Rect){let mut c=Context::default();super::super::pad_sample_editor::apply(&mut c,&json!({"revision":1,"sources":[{"id":"pcm","sample_rate":8000,"frames":8000}],"drum_rack":{"channels":[{"track":"pad","source":"pcm","name":"Kick","sample_start":0.25,"sample_end":0.75}]}}),Some("pad"));let mut s=State::default();s.open_clip_editor(false);let r=Rect{x:0.,y:0.,w:1200.,h:420.};s.update(&Input{focused:true,..Default::default()},r,&c);(s,c,r)}
 #[test]fn pad_marker_drag_emits_range_edit_and_viewer_returns_to_sequencer(){let(mut s,c,r)=setup();let v=s.layout(r,&c).view;
  let start=[v.x+v.w*0.25,v.y+v.h*0.5];let end=[v.x+v.w*0.5,start[1]];
  s.update(&Input{pointer:Some(start),left:true,focused:true,..Default::default()},r,&c);s.update(&Input{pointer:Some(end),left:true,focused:true,..Default::default()},r,&c);
  let actions=s.update(&Input{pointer:Some(end),focused:true,..Default::default()},r,&c);
  assert!(actions.iter().any(|a|matches!(a,Action::ClipEdit{hook:"WorkstationDataSystem.SetClipLoop",input,..} if (input["start_seconds"].as_f64().unwrap()-0.5).abs()<1e-9 && input["end_seconds"]==0.75)));
  assert!(!s.layout(r,&c).controls.iter().any(|b|b.id==ControlId::BackSequencer));
 }
 #[test]fn pad_editor_does_not_offer_timeline_gain_reverse_or_warp(){let(s,c,r)=setup();let l=s.layout(r,&c);assert!(!l.controls.iter().any(|b|matches!(b.id,ControlId::ClipReverse|ControlId::ClipGainReset)));assert!(l.controls.iter().filter(|b|b.id==ControlId::Warp).all(|b|!b.enabled));}
}
