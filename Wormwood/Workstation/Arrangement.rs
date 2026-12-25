//! Control-side elapsed-time track arrangement. Layer five dispatches proposals
//! through the document API and synchronizes after every accepted/rejected edit.
//! Picking and presentation share logical point dimensions; no audio callback,
//! file import or inferred tempo. Loop snapping uses meter ticks and clip starts.
use super::piano_roll::{Input, Rect};
use serde_json::{Value, json};
use std::{collections::{BTreeSet,BTreeMap},sync::Arc,time::Instant};
// Deterministic Host input tests only; production always uses monotonic wall time.
#[cfg(test)]thread_local!{static TEST_CLICK_CLOCK:std::cell::Cell<Option<f64>>=const{std::cell::Cell::new(None)};}
#[cfg(test)]pub(crate) fn test_click_clock(time:Option<f64>){TEST_CLICK_CLOCK.with(|c|c.set(time));}
struct SourceDrag{id:String,revision:u64,origin:f64,start:f64,value:f64,canvas:Rect}
struct TrimDrag {stretch:bool,id:String,revision:u64,edge:usize,start:f64,duration:f64,origin:f64,fraction:f64,canvas:Rect}
#[derive(Clone, Debug)]
struct FadeDrag{id:String,revision:u64,edge:usize,start:f64,duration:f64,values:[f64;2],canvas:Rect}
struct CcDrag {origin:[f64;2],moved:bool,clip:Value,index:usize,revision:u64,canvas:Rect,top:f64,height:f64,grab_offset:[f64;2]}
struct WarpDrag {id:String,index:usize,revision:u64,entry:Value,start:f64,canvas:Rect,changed:bool}
struct ClipClick {point:[f64;2],id:String,track:String,time:f64}
#[derive(Clone,Debug)]
struct Marquee {origin:[f64;2],end:[f64;2],canvas:Rect,revision:u64}
#[derive(Clone,Debug)]
struct TimeRange {anchor:f64,end:f64,first:usize,last:usize,dragging:bool}

pub(crate) const RULER_HEIGHT: f64 = super::timeline_bars::HEADER_HEIGHT;
pub(crate) const LANE_HEIGHT: f64 = 64.;
// Cardinal DawTrackHandleLayout: 13 px face, 19 px pick width, 12 px lane inset.
pub(crate) const HANDLE_FACE_WIDTH: f64 = 13.;
pub(crate) const HANDLE_WIDTH: f64 = super::track_handles::LEFT_INSET + 19.;
pub(crate) const HANDLE_INSET: f64 = 12.;
pub(crate) const BODY_OFFSET: f64 = super::track_handles::LEFT_INSET + HANDLE_FACE_WIDTH + HANDLE_INSET;
pub(crate) fn body_offset()->f64{super::track_handles::gutter()+HANDLE_INSET}
pub(crate) fn handle_width()->f64{super::track_handles::gutter()+6.}
pub(crate) const MONITOR_GUTTER_WIDTH: f64 = 57.;
pub(crate) const CLIP_MARGIN: f64 = 8.;
pub(crate) const MIN_CLIP_WIDTH: f64 = 6.;
// The scene reserves 32 handle rows in its bounded dynamic geometry packet.
pub(crate) const MAX_VISIBLE_TRACKS: usize = 32;
const MAX_VISIBLE_CLIPS: usize = 128;
const MAX_SECONDS: f64 = 86_400.;

// View-only sizes follow stable track IDs and never touch the audio document.
pub(crate) fn lane_height(track:&Value)->f64 {let minimum=if super::track_handles::square(){super::track_handles::side()}else{32.};if let Some(h)=track["display_height"].as_f64(){return h.max(minimum*track["overview_scale"].as_f64().unwrap_or(1.));}track["lane_height"].as_f64().filter(|h|h.is_finite()).unwrap_or(if track["kind"]=="audio"||track["kind"]=="cc3d"{96.}else{LANE_HEIGHT}).clamp(minimum,256.)}
pub(crate) fn lane_top(tracks:&[Value],scroll:usize,row:usize)->f64 {if let Some(top)=tracks.get(row).and_then(|t|t["layout_top"].as_f64()){return top;}tracks.iter().take(row).skip(scroll).map(lane_height).sum::<f64>()-tracks.get(scroll).and_then(|t|t["vertical_remainder"].as_f64()).unwrap_or(0.)}
pub(crate) fn lane_count(tracks:&[Value],scroll:usize,height:f64)->usize {if tracks.iter().any(|t|t["layout_top"].is_number()){return tracks.iter().enumerate().skip(scroll).take(MAX_VISIBLE_TRACKS).filter(|(i,_)|lane_top(tracks,scroll,*i)<height).map(|(i,_)|i-scroll+1).max().unwrap_or(0);}if tracks.get(scroll).is_none_or(|t|t.get("vertical_remainder").is_none()){let mut used=0.;return tracks.iter().skip(scroll).take(MAX_VISIBLE_TRACKS).take_while(|t|{used+=lane_height(t);used<=height}).count();}let mut used=-tracks.get(scroll).and_then(|t|t["vertical_remainder"].as_f64()).unwrap_or(0.);tracks.iter().skip(scroll).take(MAX_VISIBLE_TRACKS).take_while(|t|{let visible=used<height;used+=lane_height(t);visible}).count()}
/// Shared time axis. Callers reserve space only for visible lane furniture.
pub(crate) fn clip_body(canvas: Rect) -> Rect {
    Rect {
        left: canvas.left,
        top: canvas.top + RULER_HEIGHT,
        width: canvas.width.max(0.),
        height: (canvas.height - RULER_HEIGHT).max(0.),
    }
}

#[derive(Debug)]
pub(crate) enum Action {
    Document { hook: &'static str, request: Value },
    OpenPianoRoll(String),
    OpenMida(String),
    OpenTrackPlugins(String),
    OpenWaveform(String),
    TimeMenu(f64,Option<String>),
    ClipMenu(String),
    MeterClipMenu(String),
    OpenAudioPlaylistMenu(String),
    TrackMenu(String),
    Seek(f64),
    SetLoop(super::timeline_bars::LoopRange),
    Rebase {request:super::timeline_bars::Rebase,revision:u64},
}

#[derive(Clone, Debug)]
struct Drag {
    id: String,
    revision: u64,
    origin_x: f64,
    origin_y: f64,
    click_moved: bool,
    original_start: f64,
    duration: f64,
    preview_start: f64,
    seconds_per_point: f64,
    moved: bool,
    target_row: Option<usize>,
    free_lane: Option<f64>,
    canvas: Rect,
}

#[derive(Clone, Debug)]
struct TrackDrag {
    id: String,
    revision: u64,
    origin_y: f64,
    origin_x: f64,
    original_height: f64,
    last_x: f64,
    last_time: f64,
    edge_direction: f64,
    resize: bool,
    original_index: usize,
    preview_index: usize,
    moved: bool,
    canvas: Rect,
}

fn reordered_tracks(tracks: &[Value], drag: &TrackDrag) -> Vec<Value> {
    if drag.original_index==drag.preview_index||tracks[drag.original_index]["comp_parent"].is_string(){return tracks.to_vec();}
    let mut ordered = tracks.to_vec();
    let parent=&tracks[drag.original_index]["id"];
    let group=ordered.iter().filter(|t|t["id"]==*parent||t["comp_parent"]==*parent).cloned().collect::<Vec<_>>();
    let target=&tracks[drag.preview_index];
    let target_id=target["comp_parent"].as_str().or(target["id"].as_str()).unwrap();
    if target_id==parent.as_str().unwrap(){return tracks.to_vec();}
    ordered.retain(|t|t["id"]!=*parent&&t["comp_parent"]!=*parent);
    let mut index=ordered.iter().position(|t|t["id"]==target_id).unwrap_or(ordered.len());
    if drag.preview_index>drag.original_index {while index<ordered.len()&&(ordered[index]["id"]==target_id||ordered[index]["comp_parent"]==target_id){index+=1;}}
    ordered.splice(index..index,group);ordered
}

/// Equality is conservative: identical keys guarantee identical presentation
/// with a null browser payload. Document identity changes on full content edits,
/// including same-revision replacements; keys retain the allocation while used.
#[derive(Debug)]
pub(crate) struct PresentationKey { document:Arc<()>, state:Value }
impl PartialEq for PresentationKey {
    fn eq(&self,other:&Self)->bool {
        Arc::ptr_eq(&self.document,&other.document)&&self.state==other.state
    }
}

pub(crate) struct Arrangement {
    pub(crate) viewports: super::viewports::State,
    mix_preview: Value,
    all_track_ids: Vec<Value>,
    pub(crate) lane_controls:[bool;3],
    pub(crate) input_monitoring_visible:bool,
    pub(crate) lane_recording:bool,

    pub(crate) lane_record_tracks:Value,
    lane_fader:Option<(String,f64,u64,Rect,f64)>,
    waveform_key:Option<Value>,
    waveform_pending:bool,
    waveform_details:BTreeMap<String,Value>,
    heights:BTreeMap<String,f64>,
    pub lane_layout:usize,
    free_tops:BTreeMap<String,f64>,
    presentation_document:Arc<()>,
    revision: Option<u64>,
    ready: bool,
    tracks: Vec<Value>,
    clips: Vec<Value>,
    selected_track: Option<String>,
    selected_clip: Option<String>,
    markers:Vec<f64>,
    selected_clips:BTreeSet<String>,
    marquee:Option<Marquee>,
    start_seconds: f64,
    seconds_per_width: f64,
    scroll_tracks: usize,
    cc_drag:Option<CcDrag>,
    cc_selected:Option<(String,Value)>,
    cc3d_editor:Option<String>,
    trim_drag:Option<TrimDrag>,
    source_drag:Option<SourceDrag>,
    fade_drag:Option<FadeDrag>,
    warp_tools: bool,
    warp_drag:Option<WarpDrag>,
    drag: Option<Drag>,
    pending: Option<Drag>,
    track_drag: Option<TrackDrag>,
    pending_track: Option<TrackDrag>,
    pointer_capture: bool,
    previous: Input,
    pub(crate) notice: Option<String>,
    last_canvas: Option<Rect>,
    click_epoch: Instant,
    last_clip_click: Option<ClipClick>,
    plugin_press:Option<(String,String,[f64;2])>,
    plugin_click:Option<(String,String,f64)>,
    range:Option<TimeRange>,
    pub(crate) menu_time:f64,
    playhead:Option<f64>,
    timeline_zero_seconds:f64,
    musical_time:super::musical_time::Timing,
    bars:super::timeline_bars::Bars,
    bar_time:Option<f64>,
    transport_rate:f64,
    screen_height:f64,
    // Overview scales the shared time and lane coordinates before hit testing.
    overview_scale:f64,
    vertical_zoom:f64,
    vertical_offset:f64,
    vertical_rail:Option<Rect>,
    vertical_drag:Option<([f64;2],f64,f64)>,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self {
            viewports:Default::default(),mix_preview:Value::Null,all_track_ids:Vec::new(),lane_controls:[false;3],input_monitoring_visible:false,lane_fader:None,lane_recording:false,lane_record_tracks:Value::Null,
            waveform_key:None,
            waveform_pending:false,
            waveform_details:BTreeMap::new(),
            heights:BTreeMap::new(),lane_layout:0,free_tops:BTreeMap::new(),
            presentation_document:Arc::new(()),
            revision: None,
            ready: false,
            tracks: Vec::new(),
            clips: Vec::new(),
            selected_track: None,
            selected_clip: None,
            markers:Vec::new(),selected_clips:BTreeSet::new(),marquee:None,
            start_seconds: 0.,
            seconds_per_width: 16.,
            scroll_tracks: 0,
            cc_drag:None,cc_selected:None,
            cc3d_editor:None,
            trim_drag:None,source_drag:None,
            warp_tools: super::WARP_EDITOR_ENABLED,
            fade_drag:None,warp_drag:None,
            drag: None,
            pending: None,
            track_drag: None,
            pending_track: None,
            pointer_capture: false,
            previous: Input::default(),
            notice: None,
            last_canvas: None,
            click_epoch:Instant::now(),
            last_clip_click:None,
            plugin_press:None,plugin_click:None,
            range:None,
            menu_time:0.,playhead:None,timeline_zero_seconds:0.,musical_time:Default::default(),
            bars:Default::default(),bar_time:None,transport_rate:44100.,screen_height:1080.,overview_scale:1.,vertical_zoom:1.,vertical_offset:0.,vertical_rail:None,vertical_drag:None,
        }
    }
}

fn identity<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control))
        .ok_or_else(|| format!("arrangement: invalid {key}"))
}

fn number(value: &Value, key: &str, low: f64, high: f64) -> Result<f64, String> {
    value[key]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= low && *v <= high)
        .ok_or_else(|| format!("arrangement: invalid {key}"))
}

fn read_snapshot(snapshot: &Value) -> Result<(u64, Vec<Value>, Vec<Value>), String> {
    let revision = snapshot["revision"]
        .as_u64()
        .ok_or("arrangement: missing revision")?;
    let tracks = snapshot["tracks"]
        .as_array()
        .filter(|t| t.len() <= 64)
        .ok_or("arrangement: invalid track list")?;
    let clips = snapshot["clips"]
        .as_array()
        .filter(|c| c.len() <= super::limits::CLIPS)
        .ok_or("arrangement: invalid clip list")?;
    let mut track_ids = BTreeSet::new();
    for track in tracks {
        if !track_ids.insert(identity(track, "id")?) {
            return Err("arrangement: duplicate track identity".into());
        }
        identity(track, "name")?;
        match track["kind"].as_str() {
            Some("cc" | "cc3d" | "meter") => {}
            Some("audio" | "midi") => {
                number(track, "gain", 0., 16.)?;
                if !track["mute"].is_boolean() || !track["solo"].is_boolean() {
                    return Err("arrangement: invalid track mute/solo".into());
                }
            }
            _ => return Err("arrangement: unsupported track kind".into()),
        }
    }
    let mut clip_ids = BTreeSet::new();
    for clip in clips {
        if !clip_ids.insert(identity(clip, "id")?) {
            return Err("arrangement: duplicate clip identity".into());
        }
        if !(clip["track"]=="" && clip["kind"]=="audio") {
            let track_id=identity(clip,"track")?;
            let track=tracks.iter().find(|t|t["id"]==track_id).ok_or("arrangement: clip refers to an absent track")?;
            if clip["kind"]!=track["kind"]{return Err("arrangement: clip and track kinds differ".into());}
        }
        let start = number(clip, "start_seconds", 0., MAX_SECONDS)?;
        let duration = number(clip, "duration_seconds", f64::MIN_POSITIVE, MAX_SECONDS)?;
        if start + duration > MAX_SECONDS + 1e-9 {
            return Err("arrangement: clip exceeds the document duration limit".into());
        }
    }
    Ok((revision, tracks.clone(), clips.clone()))
}

fn valid_rect(rect: Rect) -> bool {
    [rect.left, rect.top, rect.width, rect.height]
        .iter()
        .all(|v| v.is_finite())
        && clip_body(rect).width > 0.
        && rect.height > RULER_HEIGHT
}

fn same_rect(a: Rect, b: Rect) -> bool {
    [a.left, a.top, a.width, a.height].into_iter().zip([b.left,b.top,b.width,b.height]).all(|(a,b)|(a-b).abs()<=0.25)
}

pub(crate) fn visible_rows(rect: Rect) -> usize {
    (((rect.height - RULER_HEIGHT) / LANE_HEIGHT).floor().max(0.) as usize).min(MAX_VISIBLE_TRACKS)
}

fn contains(rect: Rect, point: [f64; 2]) -> bool {
    point.iter().all(|v| v.is_finite())
        && point[0] >= rect.left
        && point[0] < rect.left + rect.width
        && point[1] >= rect.top
        && point[1] < rect.top + rect.height
}

impl Arrangement {
    pub(crate) fn clip_body(&self,mut canvas:Rect)->Rect {
        canvas.width -= super::timeline_controls::reserve(self.lane_controls) + if self.input_monitoring_visible {MONITOR_GUTTER_WIDTH} else {0.};
        let mut body=clip_body(canvas);
        if self.vertical_rail.is_some(){body.left+=32.;body.width=(body.width-32.).max(0.);}
        body
    }
    pub(crate) fn set_lane_controls(&mut self,flags:[bool;3]) {
        if self.lane_controls!=flags {self.cancel_interaction();self.lane_controls=flags;}
    }
    fn layout_scroll(&self)->usize {if self.lane_layout==2{0}else{self.scroll_tracks}}
    fn visible_rows(&self,rect:Rect)->usize {lane_count(&self.display_tracks(),self.layout_scroll(),self.clip_body(rect).height)}
    fn row_top(&self,row:usize)->f64 {lane_top(&self.display_tracks(),self.layout_scroll(),row)}
    fn height(&self,row:usize)->f64 {lane_height(&self.display_tracks()[row])}
    fn row_from_y(&self,y:f64)->usize {let tracks=self.display_tracks();let scroll=self.layout_scroll();if self.lane_layout!=0{return tracks.iter().enumerate().skip(scroll).rev().find(|(i,t)|{let top=lane_top(&tracks,scroll,*i);y>=top&&y<top+lane_height(t)}).map(|(i,_)|i).unwrap_or(tracks.len());}let mut top=-tracks.get(scroll).and_then(|t|t["vertical_remainder"].as_f64()).unwrap_or(0.);for (i,t) in tracks.iter().enumerate().skip(scroll){top+=lane_height(t);if y<top{return i;}}tracks.len()}

    pub(crate) fn cycle_lane_layout(&mut self){
        self.cancel_interaction();
        if (self.lane_layout+1)%3==2 {
            let tracks=self.display_tracks();
            for (i,t) in tracks.iter().enumerate(){if let Some(id)=t["id"].as_str(){let top=lane_top(&tracks,self.scroll_tracks,i)/self.vertical_zoom+self.vertical_origin();self.free_tops.entry(id.into()).or_insert(top);}}
        }
        self.lane_layout=(self.lane_layout+1)%3;
    }
    pub(crate) fn set_mix_preview(&mut self, preview:Value) { self.mix_preview=preview; }
    pub(crate) fn browser_midi_clips(&self)->Vec<Value>{
        self.clips.iter().filter(|v|v["kind"]=="midi" && v["pattern_bank"].is_null()).map(|v|{
            let mut v=v.clone();v["format"]=json!("MIDI");
            if !v["name"].is_string(){v["name"]=json!(format!("MIDI {}",v["id"].as_str().unwrap_or("CLIP")));}v
        }).collect()
    }
    pub(crate) fn sync(&mut self, snapshot: &Value) -> Result<(), String> {
        let incoming = read_snapshot(snapshot).and_then(|parsed| {
            if self.revision.is_some_and(|revision| parsed.0 < revision) {
                Err("arrangement: stale document snapshot".into())
            } else {
                Ok(parsed)
            }
        });
        let (revision, mut tracks, mut clips) = match incoming {
            Ok(parsed) => parsed,
            Err(error) => {
                self.cancel_interaction();
                self.pending = None;
                self.pending_track = None;
                self.ready = false;
                self.notice = Some(error.clone());
                return Err(error);
            }
        };
        for clip in &mut clips {
            if let Some(id)=clip["id"].as_str() {
                if snapshot["drum_rack"]["instances"][id].is_u64() {
                    let bank=snapshot["drum_rack"]["instance_pages"][id].as_u64().unwrap_or(0)+1;
                    clip["pattern_bank"]=json!(bank);
                    clip["name"]=json!(format!("Pattern {bank}"));
                }
            }
            if let Some(entry)=snapshot["warp"].as_array().and_then(|a|a.iter().find(|e|e["id"]==clip["id"])){
                let mut entry=entry.clone();entry.as_object_mut().unwrap().remove("status");entry.as_object_mut().unwrap().remove("error");clip["warp"]=entry;
            }
        }
        self.all_track_ids=tracks.iter().map(|t|t["id"].clone()).collect();
        if snapshot["buses"].as_array().is_some_and(|bs|bs.iter().any(|b|b["kind"]=="matrix" || b["kind"]=="mix")) {
            let id=super::mix_preview::ID;
            tracks.push(json!({"id":id,"name":match self.mix_preview["phase"].as_str(){Some("rendering"|"preparing")=>"Monitor (updating)",Some("failed")=>"Monitor (unavailable)",_=>"Monitor (preview)"},"kind":"audio","read_only":true,"gain":1.,"mute":false,"solo":false}));
            if self.mix_preview["revision"]==revision && self.mix_preview["phase"]=="ready" {
                clips.push(json!({"id":id,"track":id,"kind":"audio","read_only":true,"start_seconds":self.mix_preview["start_seconds"],"duration_seconds":self.mix_preview["duration_seconds"],"rainbow_waveform":self.mix_preview["rainbow_waveform"]}));
            }
        }
        self.viewports.sync_takes(snapshot);
        self.viewports.sync(&tracks);
        tracks.retain(|t|self.viewports.visible(t["cc_comp_parent"].as_str().or(t["id"].as_str()).unwrap_or("")));
        clips.retain(|c|c["track"]==""||tracks.iter().any(|t|t["id"]==c["track"]));
        super::cc_comp::project(&mut tracks, &mut clips);
        // View rows are attached to their real audio lane, never mixer tracks.
        let parents=tracks.clone();tracks.clear();
        for parent in parents {
            let id=parent["id"].as_str().unwrap();tracks.push(parent.clone());
            if let Some(state)=snapshot["audio_playlists"].as_array().and_then(|a|a.iter().find(|t|t["track"]==id&&t["expanded"]==true)) {
                if let Some(lanes)=state["lanes"].as_array(){for (i,lane) in lanes.iter().enumerate().skip(1){
                    let mut row=parent.clone();let mut key=format!("{id}::take:{i}");
                    while snapshot["tracks"].as_array().unwrap().iter().any(|t|t["id"]==key){key.push(':');}
                    row["id"]=json!(key);row["comp_parent"]=json!(id);row["comp_index"]=json!(i);row["name"]=if lane["active"]==true{json!(format!("{} [playing]",lane["name"].as_str().unwrap_or("Take")))}else{lane["name"].clone()};tracks.push(row);
                    if let Some(takes)=lane["clips"].as_array(){for clip in takes {let mut clip=clip.clone();clip["track"]=json!(key);clip["comp_parent"]=json!(id);clip["comp_index"]=json!(i);clips.push(clip);}}
                }}
            }
        }

        self.musical_time=super::musical_time::Timing::from_snapshot(&snapshot["musical_time"]);
        // Storage frames are unsigned. When earlier material extends the
        // document, translate every retained cursor by the same amount as the
        // clips. The user sees the same signed times, including through undo.
        let zero = snapshot["timeline_zero_seconds"].as_f64().unwrap_or(0.);
        let delta = zero - self.timeline_zero_seconds;
        if delta != 0. && self.revision.is_some() {
            self.start_seconds += delta;
            self.playhead = self.playhead.map(|p| (p + delta).max(0.));
            if let Some(pending) = &mut self.pending { pending.preview_start += delta; }
            if let Some(r) = &mut self.range { r.anchor += delta; r.end += delta; }
            let mut interval = self.bars.range;
            interval.start = (interval.start + delta).max(0.);
            interval.end = (interval.end + delta).min(MAX_SECONDS);
            if interval.end <= interval.start {
                interval = super::timeline_bars::LoopRange::default();
                interval.start = zero;
                interval.end = (zero + interval.end).min(MAX_SECONDS);
            }
            self.bars.rebased(delta, interval);
        }
        self.timeline_zero_seconds = zero;
        let changed = self.revision.is_some_and(|old| old != revision)
            || self.tracks != tracks
            || self.clips != clips;
        if self.tracks.iter().map(|t|&t["id"]).ne(tracks.iter().map(|t|&t["id"])) {self.range=None;}
        if changed {self.waveform_key=None;self.waveform_details.clear();self.plugin_press=None;self.plugin_click=None;self.presentation_document=Arc::new(());self.last_clip_click=None;}
        let own_fader_ack=self.lane_fader.as_ref().is_some_and(|(id,_,_,_,gain)| {
            let mut expected=self.tracks.clone();
            for t in &mut expected {if t["id"]==*id||t["comp_parent"]==*id{t["gain"]=json!(gain);}}
            expected==tracks && self.clips==clips
        });
        if own_fader_ack {if let Some(d)=&mut self.lane_fader {d.2=revision;}}
        if self.is_interacting() && changed && !own_fader_ack {
            self.cancel_interaction();
            self.notice =
                Some("Arrangement gesture cancelled because the document changed.".into());
        }
        if let Some(pending) = self.pending.take() {
            let accepted = revision > pending.revision
                && clips.iter().any(|clip| {
                    clip["id"] == pending.id
                        && clip["start_seconds"]
                            .as_f64()
                            .is_some_and(|start| (start - pending.preview_start).abs() <= 1e-9)
                });
            self.notice = if accepted {
                None
            } else {
                Some(
                    "The clip move was rejected or superseded; the document position was restored."
                        .into(),
                )
            };
        }
        if let Some(pending) = self.pending_track.take() {
            let expected = reordered_tracks(&self.tracks, &pending);
            let accepted = revision > pending.revision
                && tracks.len() == expected.len()
                && tracks
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| a["id"] == b["id"]);
            self.notice = if accepted {
                None
            } else {
                Some("The track reorder was rejected or superseded; the document order was restored.".into())
            };
        }
        self.markers=serde_json::from_value(snapshot["markers"].clone()).unwrap_or_default();
        self.revision = Some(revision);
        self.ready = true;
        self.tracks = tracks;
        self.clips = clips;
        self.selected_clips.retain(|id|self.clips.iter().any(|c|c["id"]==*id));
        if self
            .selected_track
            .as_ref()
            .is_some_and(|id| !self.tracks.iter().any(|t| t["id"] == *id))
        {
            self.selected_track = None;
        }
        if self
            .selected_clip
            .as_ref()
            .is_some_and(|id| !self.clips.iter().any(|c| c["id"] == *id))
        {
            self.selected_clip = None;
        }
        if self.cc3d_editor.as_ref().is_some_and(|id|!self.clips.iter().any(|c|c["id"]==*id&&c["kind"]=="cc3d")){self.cc3d_editor=None;}
        self.scroll_tracks = self.scroll_tracks.min(self.tracks.len());
        Ok(())
    }

    /// Cardinal's ordered-lane insertion, projected through our current packed rows.
    /// The ruler, track handles, monitor gutter and hidden canvas are not targets.
    pub(crate) fn drum_pattern_drop(&self,rect:Rect,point:[f64;2])->Result<(String,f64),String>{
        if !self.ready||!valid_rect(rect)||!contains(self.clip_body(rect),point){return Err("Drop the pattern onto its linked MIDI lane".into());}
        // Empty space is a valid target, with the pad providing the lane.
        let Some(row)=self.row_at(point,rect) else {
            return Ok((String::new(),self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS)));
        };
        let track=&self.tracks[row];
        if track["kind"]!="midi"{return Err("Drum patterns require their MIDI lane".into());}
        Ok((track["id"].as_str().ok_or("MIDI identity missing")?.into(),self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS)))
    }
    pub(crate) fn loopback_drop(&self,rect:Rect,point:[f64;2])->Result<(String,f64,f64),String>{
        let target=self.audio_drop(rect,point)?;if target.0.is_empty(){return Err("Loopback copies require an audio lane".into());}Ok(target)
    }
    pub(crate) fn audio_drop(&self,rect:Rect,point:[f64;2])->Result<(String,f64,f64),String>{
        if !self.ready||!valid_rect(rect)||!contains(self.clip_body(rect),point){return Err("Drop copied audio onto an audio lane.".into())}
        let Some(row)=self.row_at(point,rect)else{return Ok((String::new(),self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS),self.seconds_per_width));};
        let track=&self.tracks[row];if track["read_only"]==true||track["kind"]!="audio"{return Err("Loopback copies require an audio lane.".into())}
        if track["frozen"]==true||track["freeze_state"]=="frozen"{return Err("Frozen lanes cannot accept copied audio.".into())}
        Ok((if track["trackless"]==true{String::new()}else{track["comp_parent"].as_str().or(track["id"].as_str()).ok_or("audio lane identity missing")?.into()},self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS),self.seconds_per_width))
    }
    pub(crate) fn comp_drop_slot(&self,rect:Rect,point:[f64;2])->Option<usize>{
        let row=self.row_at(point,rect)?;
        (self.tracks[row]["read_only"]!=true&&self.tracks[row]["trackless"]!=true&&matches!(self.tracks[row]["kind"].as_str(),Some("audio"|"cc"))).then_some(row)
    }
    pub(crate) fn free_lane_at(&self,rect:Rect,point:[f64;2])->f64 {
        ((self.vertical_origin()+(point[1]-self.clip_body(rect).top)/self.vertical_zoom)/96.).clamp(0.,511.)
    }
    fn vertical_origin(&self)->f64 {
        self.tracks.iter().take(self.scroll_tracks).map(|t|self.heights.get(t["id"].as_str().unwrap_or("")).copied().unwrap_or_else(||lane_height(t))).sum::<f64>()+self.vertical_offset
    }
    pub(crate) fn set_vertical_rail(&mut self,rect:Rect){self.vertical_rail=Some(rect);}
    fn free_bounds(&self,clip:&Value,rect:Rect)->(f64,f64) {
        let lane=self.drag.as_ref().or(self.pending.as_ref()).filter(|d|d.id==clip["id"]).and_then(|d|d.free_lane).unwrap_or_else(||clip["lane"].as_f64().unwrap_or(0.));
        (self.clip_body(rect).top+(lane*96.-self.vertical_origin())*self.vertical_zoom,96.*self.vertical_zoom)
    }
    fn hit_free(&self,point:[f64;2],rect:Rect)->Option<usize>{
        if !contains(self.clip_body(rect),point) || self.row_at(point,rect).is_some_and(|row|self.track_handle_hit(row,rect,point)){return None;}
        self.visible_clip_indices(rect).0.into_iter().rev().find(|i|{
            let c=&self.clips[*i];if c["track"]!=""{return false;}
            let (top,h)=self.free_bounds(c,rect);let margin=CLIP_MARGIN*self.vertical_zoom;
            let x=self.clip_body(rect).left+(self.displayed_clip_start(c)-self.start_seconds)/self.seconds_per_width*self.clip_body(rect).width;
            let w=(c["duration_seconds"].as_f64().unwrap()/self.seconds_per_width*self.clip_body(rect).width).max(MIN_CLIP_WIDTH);
            point[0]>=x&&point[0]<x+w&&point[1]>=top+margin&&point[1]<top+h-margin
        })
    }
    pub(crate) fn comp_lane_at(&self,rect:Rect,point:[f64;2])->usize{self.row_at(point,rect).and_then(|row|self.tracks[row]["comp_index"].as_u64()).unwrap_or(0)as usize}
    pub(crate) fn create_comp_at(&self,row:usize)->Result<Action,String>{
        let t=self.tracks.get(row).filter(|t|t["read_only"]!=true&&t["trackless"]!=true&&matches!(t["kind"].as_str(),Some("audio"|"cc"))).ok_or("Drop a Comp Lane onto an audio or CC track")?;
        let parent=t["comp_parent"].as_str().or(t["id"].as_str()).unwrap();
        Ok(self.edit("WorkstationDataSystem.AudioPlaylist",json!({"id":parent,"action":"new"})))
    }
    pub(crate) fn selected_insertion_row(&self)->usize {
        self.tracks.iter().position(|t|t["id"].as_str()==self.selected_track()).unwrap_or(self.tracks.len())
    }
    pub(crate) fn parent_insertion_index(&self,index:usize)->usize {
        let Some(track)=self.tracks.get(index) else{return self.all_track_ids.len();};
        let parent=track["comp_parent"].as_str();
        let id=parent.map(Value::from).unwrap_or_else(||track["id"].clone());
        self.all_track_ids.iter().position(|v|*v==id)
            .map(|i|i+usize::from(parent.is_some())).unwrap_or(self.all_track_ids.len())
    }
    pub(crate) fn browser_drop_slot(&self,rect:Rect,point:[f64;2])->Option<usize>{
        if !self.ready || !valid_rect(rect) {return None;}
        let body=self.clip_body(rect);if !contains(body,point){return None;}
        if self.tracks.is_empty(){return Some(0);}
        // Preserve a usable upper insertion gap in the current packed-row layout.
        let scroll=self.layout_scroll();
        let row=if point[1]<body.top+CLIP_MARGIN {0}else{self.row_from_y(point[1]-body.top).saturating_sub(scroll)+1};
        Some((scroll+row).min(self.tracks.len()))
    }

    fn track_handle_hit(&self,row:usize,rect:Rect,point:[f64;2])->bool {
        let tracks=self.display_tracks();
        super::track_handles::face(&tracks[row],lane_height(&tracks[row])).contains([
            point[0]-rect.left,point[1]-rect.top-RULER_HEIGHT-lane_top(&tracks,self.layout_scroll(),row)])
    }

    /// Hosted plug-ins attach to an existing timeline lane, not an insertion gap.
    pub(crate) fn browser_plugin_target(&self,rect:Rect,point:[f64;2])->Option<&Value>{
        if !self.ready||!valid_rect(rect)||!point.iter().all(|v|v.is_finite()){return None;}
        let body=self.clip_body(rect);
        // The handle and the tape are two ways to hit the same lane.
        let lane=Rect{left:rect.left,width:body.left+body.width-rect.left,..body};
        if !contains(lane,point){return None;}
        let index=self.row_from_y(point[1]-body.top);
        let target=self.tracks.get(index).or_else(||{
            if !contains(body,point){return None;}
            let selected=self.selected_track.as_deref().or_else(||self.selected_clip.as_deref().and_then(|id|
                self.clips.iter().find(|c|c["id"]==id).and_then(|c|c["track"].as_str())));
            self.tracks.iter().find(|t|t["id"].as_str()==selected)
        });
        target.and_then(|t|t["comp_parent"].as_str().and_then(|id|self.tracks.iter().find(|p|p["id"]==id)).or(Some(t))).filter(|t|t["read_only"]!=true&&t["trackless"]!=true&&(t["kind"]=="audio"||t["kind"]=="midi"))
    }

    /// Cardinal's stock-specific release falls back to the selected lane even
    /// outside the timeline; hosted formats require a release over the timeline.
    pub(crate) fn browser_stock_target(&self,rect:Rect,point:[f64;2])->Option<&Value>{
        if !self.ready||!valid_rect(rect)||!point.iter().all(|v|v.is_finite()){return None;}
        let body=self.clip_body(rect);
        let direct=if contains(body,point){self.tracks.get(self.row_from_y(point[1]-body.top))}else{None};
        direct.or_else(||self.tracks.iter().find(|t|t["id"].as_str()==self.selected_track.as_deref()))
            .and_then(|t|t["comp_parent"].as_str().and_then(|id|self.tracks.iter().find(|p|p["id"]==id)).or(Some(t)))
            .filter(|t|t["read_only"]!=true&&t["trackless"]!=true&&(t["kind"]=="audio"||t["kind"]=="midi"))
    }

    pub(crate) fn rewind_view(&mut self) { self.start_seconds=self.timeline_zero_seconds;self.last_clip_click=None; }
    /// Explicit finite graphics fixture only; normal input still owns all zoom.
    pub(crate) fn diagnostic_sample_view(&mut self){self.seconds_per_width=0.0005;}
    pub(crate) fn diagnostic_waveform_view(&mut self, close:bool) {
        if std::env::var_os("WORMWOOD_WORKSTATION_FFT_CHECK").is_none(){return;}
        self.start_seconds=if close{if std::env::var_os("WORMWOOD_WORKSTATION_ROYGBIV_CHECK").is_some(){2.98}else{1.98}}else{0.};
        self.seconds_per_width=if close{0.04}else{6.};
        self.waveform_key=None;
    }


    /// Visible-source detail is computed only on the serialized control side.
    /// Keep a fixed-size GPU packet and resample the visible range at every zoom.
    pub(crate) fn refresh_waveforms(&mut self,host:&mut crate::host::Host,canvas:Rect,spectral:bool,palette:&str)->Result<(),String>{
        let requests=self.visible_clip_indices(canvas).0.into_iter().filter_map(|i|{
            let clip=&self.clips[i];if clip["read_only"]==true || clip["kind"]!="audio"{return None;}
            let start=self.displayed_clip_start(clip);let duration=clip["duration_seconds"].as_f64()?;
            if duration<=0.{return None;}
            let lo=((self.time_at(canvas.left,canvas)-start)/duration).clamp(0.,1.);
            let hi=((self.time_at(canvas.left+canvas.width,canvas)-start)/duration).clamp(0.,1.);
            // Keep analysis bins fixed to the clip as Follow Playhead pans.
            // A moving viewport must translate the envelope, not resample it
            // at a different phase each frame. Dyadic bins also divide [0,1].
            let view_span=self.seconds_per_width/self.clip_body(canvas).width*canvas.width/duration;
            let quantum=2f64.powf((view_span.max(1e-15)/384.).log2().ceil()).min(1.);
            let lo=(lo/quantum).floor()*quantum;
            let hi=((hi/quantum).ceil()*quantum).min(1.);
            let columns=((hi-lo)/quantum).round().clamp(1.,512.) as usize;
            let entry=&clip["warp"];let warped=entry["enabled"]==true;
            let source_view=if warped {
                let offset=entry["source_offset"].as_f64().unwrap_or(0.)*entry["sample_rate"].as_f64().unwrap_or(48000.);
                let end=entry["markers"].as_array().and_then(|a|a.last()).and_then(|m|m["source_frame"].as_f64()).unwrap_or(offset+1.);
                let span=(end-offset).max(1.);
                let a=((super::warp_grid::source_at(entry,lo*duration).unwrap_or(offset)-offset)/span).clamp(0.,1.);
                let b=((super::warp_grid::source_at(entry,hi*duration).unwrap_or(end)-offset)/span).clamp(0.,1.);
                if b>a{[a,b]}else{[0.,1.]}
            }else{[lo,hi]};
            (hi>lo).then(||json!({"document_revision":self.revision,"defer_analysis":true,"warp_view":warped,"timeline_view":[lo,hi],"id":clip["id"],"columns":if spectral{128}else{columns},"bins":32,"spectrogram":spectral,"fft_waveform":!spectral&&palette!="pcm24-rgb","pcm24_rgb":!spectral&&palette=="pcm24-rgb","cardinal_fft":!spectral&&matches!(palette,"cardinal"|"liquid-ink"),"wave_view":if spectral{[0.,1.]}else{source_view}}))
        }).collect::<Vec<_>>();
        let key=json!(requests);
        let same=self.waveform_key.as_ref()==Some(&key);
        if same && !self.waveform_pending{return Ok(());}
        if !same{self.waveform_details.clear();}
        self.waveform_pending=false;
        for request in &requests{
            let id=request["id"].as_str().unwrap();
            if self.waveform_details.contains_key(id){continue;}
            let mut preview=host.invoke("WorkstationDataSystem.ClipEditorPreview",request.clone())?;
            preview["timeline_view"]=request["timeline_view"].clone();
            if preview["waveform_pending"]==true{self.waveform_pending=true;continue;}
            self.waveform_details.insert(id.into(),preview);
        }
        self.waveform_key=Some(key);Ok(())
    }

    pub(crate) fn selected_track(&self) -> Option<&str> {
        let id=self.selected_track.as_deref()?;
        self.tracks.iter().find(|t|t["id"]==id && t["kind"]!="cc").and_then(|t|t["comp_parent"].as_str()).or(Some(id))
    }
    pub(crate) fn selected_clip(&self) -> Option<&str> {
        self.selected_clip.as_deref()
    }
    // An open 3D editor captures pointer input but is not a timeline drag.
    // Its revisioned edits must survive sync so the next control remains usable.
    pub(crate) fn is_interacting(&self) -> bool {
        self.source_drag.is_some() || self.marquee.is_some() || self.warp_drag.is_some() || self.trim_drag.is_some() || self.vertical_drag.is_some() || self.lane_fader.is_some() || self.cc_drag.is_some() || self.fade_drag.is_some() || self.bars.active() || self.drag.is_some() || self.track_drag.is_some() || self.range.as_ref().is_some_and(|r|r.dragging)
    }
    pub(crate) fn consumes_pointer(&self) -> bool {
        self.cc3d_editor.is_some() || self.pointer_capture
    }

    pub(crate) fn automation_span(&self)->[f64;2] {
        self.audio_punch_range().filter(|[a,b]| b-a>=0.000001).unwrap_or_else(||{
            let start=self.playhead.unwrap_or(0.);
            [start,start+4.]
        })
    }
    pub(crate) fn audio_punch_range(&self)->Option<[f64;2]>{
        self.range.as_ref().filter(|r|!r.dragging).map(|r|[r.anchor.min(r.end),r.anchor.max(r.end)])
    }
    pub(crate) fn selection_ids(&self)->&BTreeSet<String>{&self.selected_clips}
    pub(crate) fn time_choices(&self,t:f64,punch:Option<[f64;2]>)->Vec<Value>{
        let exists=self.markers.contains(&t);
        let signed=|v:f64| v-self.timeline_zero_seconds;
        let mut rows=vec![json!({"label":format!("{} marker at {:.3} s",if exists{"Remove"}else{"Add"},signed(t)),"edit":{"action":"marker","seconds":t}})];
        if let Some(&m)=self.markers.iter().rev().find(|&&m|m<t-1e-6) {
            rows.push(json!({"label":format!("Previous marker  {:.3} s",signed(m)),"seek_marker":m}));
        }
        if let Some(&m)=self.markers.iter().find(|&&m|m>t+1e-6) {
            rows.push(json!({"label":format!("Next marker  {:.3} s",signed(m)),"seek_marker":m}));
        }
        if let Some([a,b])=punch {
            rows.push(json!({"label":format!("Disable audio punch  {:.3} – {:.3} s",signed(a),signed(b)),"audio_punch":null}));
        }
        if let Some(range)=self.audio_punch_range().filter(|[a,b]|b>a){
            if punch!=Some(range) {
                let action=if punch.is_some(){"Move"}else{"Set"};
                rows.push(json!({"label":format!("{action} audio punch  {:.3} – {:.3} s",signed(range[0]),signed(range[1])),"audio_punch":range}));
            }
            rows.push(json!({"label":format!("Insert {:.3} s on all lanes",range[1]-range[0]),"edit":{"action":"insert_time","range":range}}));
            rows.push(json!({"label":format!("Ripple delete {:.3} s on all lanes",range[1]-range[0]),"edit":{"action":"delete_time","range":range}}));
        }
        rows
    }
    pub(crate) fn reveal_marker(&mut self,t:f64) {
        self.set_playhead(Some(t));
        if t<self.start_seconds || t>=self.start_seconds+self.seconds_per_width {
            self.start_seconds=(t-self.seconds_per_width/4.).clamp(-MAX_SECONDS, (MAX_SECONDS-self.seconds_per_width).max(0.));
        }
    }
    pub(crate) fn has_range(&self)->bool{self.range.is_some()}
    pub(crate) fn set_playhead(&mut self,time:Option<f64>){self.playhead=time.filter(|t|t.is_finite()&&*t>=0.&&*t<=MAX_SECONDS);}
    /// View-only tracking; never seeks transport or changes the document.
    pub(crate) fn follow_playhead(&mut self,time:Option<f64>,playing:bool) {
        if !playing || self.is_interacting() || self.cc3d_editor_open() {return;}
        if let Some(time)=time.filter(|t|t.is_finite()&&*t>=0.&&*t<=MAX_SECONDS) {
            // Follow the recorded frame clock, which may already contain
            // an intro before musical zero. Manual panning has no such stop.
            self.start_seconds=(time-self.seconds_per_width*0.25).clamp(0.,MAX_SECONDS-self.seconds_per_width);
        }
    }
    pub(crate) fn range_action(&self)->Result<Action,String>{
        let r=self.range.as_ref().filter(|r|!r.dragging&&r.anchor!=r.end).ok_or("Drag an empty timeline area to select a time-and-track range first")?;
        if self.tracks[r.first]["read_only"]==true || self.tracks[r.last]["read_only"]==true {return Err("Master mix preview is read-only".into());}
        Ok(self.edit("WorkstationDataSystem.CreateRangeClips",json!({"first_track":self.tracks[r.first]["id"],"last_track":self.tracks[r.last]["id"],"start_seconds":r.anchor,"end_seconds":r.end})))
    }
    /// Wire only to Cardinal's existing loop_toggle managed control; dragging
    /// the range itself does not toggle playback looping.
    pub(crate) fn accept_rebase(&mut self,snapshot:&Value,request:super::timeline_bars::Rebase)->Result<(),String>{
        // The known rebase revision is the continuation of this captured gesture.
        // Other document changes still cancel capture through ordinary sync.
        let mut bars=std::mem::take(&mut self.bars);let range=self.range.take();
        self.sync(snapshot)?;
        bars.rebased(request.shift,request.range);self.bars=bars;
        self.range=range.map(|mut r|{r.anchor+=request.shift;r.end+=request.shift;r});
        self.playhead=request.seek.or(self.playhead);
        self.pointer_capture=self.bars.active();self.notice=None;Ok(())
    }
    pub(crate) fn timeline_zero(&self)->f64{self.timeline_zero_seconds}
    pub(crate) fn loop_enabled(&self)->bool{self.bars.range.enabled}
    pub(crate) fn loop_toggle_action(&mut self)->Action {
        self.bars.range.enabled=!self.bars.range.enabled;
        Action::SetLoop(self.bars.range)
    }
    pub(crate) fn set_overview_scale(&mut self,scale:f64) {
        if self.overview_scale==scale || !scale.is_finite() || scale<=0. {return;}
        // Apply only the change in camera scale. A manual zoom while pulled
        // back must still be there when we return to the normal view.
        let ratio=scale/self.overview_scale;
        self.seconds_per_width/=ratio;
        self.vertical_zoom*=ratio;
        self.overview_scale=scale;
    }
    pub(crate) fn set_screen_height(&mut self,height:f64){if height.is_finite()&&height>0.{self.screen_height=height;}}
    pub(crate) fn set_loop_from_transport(&mut self, transport:&Value) {
        if let Some(rate)=transport["sample_rate"].as_f64().filter(|r|r.is_finite()&&*r>0.) {
            self.transport_rate=rate;
            if !self.bars.active() {
                if let (Some(a),Some(b),Some(enabled))=(transport["loop_start_frame"].as_f64(),transport["loop_end_frame"].as_f64(),transport["loop_enabled"].as_bool()) {
                    if a>=0.&&b>a&&b/rate<=MAX_SECONDS {self.bars.range=super::timeline_bars::LoopRange{start:a/rate,end:b/rate,enabled};}
                }
            }
        }
    }
    pub(crate) fn wants_bar_shift(&self, pointer:Option<[f64;2]>)->bool {
        self.vertical_drag.is_some() || self.vertical_rail.zip(pointer).is_some_and(|(r,p)|contains(r,p)) || self.bars.active() || self.last_canvas.zip(pointer).is_some_and(|(canvas,p)|
            self.bars.over_zoom(canvas,self.clip_body(canvas),self.start_seconds,self.seconds_per_width,p))
    }
    fn bar_presentation(&self,canvas:Rect)->Value {
        let mut bars=self.bars.clone();let extent=super::clip_overview::arrangement_extent(&self.clips,self.timeline_zero_seconds);
        bars.set_arrangement_overview_range(extent[0],extent[1]);
        let g=bars.geometry(canvas,self.clip_body(canvas),self.start_seconds,self.seconds_per_width,self.playhead);
        let rect=|r:Rect|[r.left,r.top,r.width,r.height];
        json!({"zoom":rect(g.zoom),"overview":rect(g.overview),"overview_window":rect(g.overview_window),"view_start_seconds":self.start_seconds-self.timeline_zero_seconds,"view_span_seconds":self.seconds_per_width,"overview_start_seconds":g.overview_start,"overview_end_seconds":g.overview_end,"playhead_seconds":self.playhead,"loop":rect(g.loop_face),"playhead_handle":g.playhead.map(rect),
            "vertical":self.vertical_rail.map(rect),"vertical_zoom":self.vertical_zoom,"vertical_offset":self.vertical_origin(),"offset_y":self.bars.offset_y,"loop_start_seconds":self.bars.range.start,
            "loop_end_seconds":self.bars.range.end,"loop_enabled":self.bars.range.enabled})
    }
    pub(crate) fn overview_surface(&self,canvas:Rect)->Value {
        super::clip_overview::surface(&self.bar_presentation(canvas),&self.clips,&self.tracks)
    }
    pub(crate) fn set_notice(&mut self,text:Option<String>){self.notice=text;}
    pub(crate) fn cancel_interaction(&mut self) {
        if self.marquee.take().is_some(){self.selected_clips.clear();self.selected_clip=None;}self.lane_fader=None;self.vertical_drag=None;
        self.bars.cancel();self.bar_time=None;
        if self.range.as_ref().is_some_and(|r|r.dragging){self.range=None;}
        self.last_clip_click=None;
        self.plugin_press=None;self.plugin_click=None;
        self.cc_drag=None;
        self.trim_drag=None;self.source_drag=None;
        self.fade_drag=None;self.warp_drag=None;
        self.drag = None;
        if let Some(d)=self.track_drag.take(){if d.resize{self.heights.insert(d.id,d.original_height);}}
        self.pointer_capture = false;
    }

    pub(crate) fn deselect(&mut self) {self.cancel_interaction();self.selected_clip=None;self.selected_clips.clear();self.selected_track=None;self.range=None;}

    pub(crate) fn select_track(&mut self, id: &str) {
        self.selected_clips.clear();
        self.cancel_interaction();
        self.selected_clip = None;
        self.selected_track = self
            .tracks
            .iter()
            .find(|t| t["id"] == id)
            .map(|_| id.to_owned());
        if self.selected_track.is_some() {
            self.notice = None;
        }
    }

    pub(crate) fn select_copies(&mut self, ids:&[Value]) {
        self.deselect();
        self.selected_clips=ids.iter().filter_map(|id|id.as_str().map(str::to_owned)).collect();
    }
    pub(crate) fn select_clip(&mut self, id: &str) {
        self.selected_clips.clear();
        self.cancel_interaction();
        self.range=None;
        if let Some(clip) = self.clips.iter().find(|c| c["id"] == id) {
            self.selected_clip = Some(id.to_owned());
            self.selected_track = clip["track"].as_str().map(str::to_owned);
            self.notice = None;
        } else {
            self.selected_clip = None;
        }
    }

    /// Reveal once after an explicit browser selection or creation. Ordinary
    /// updates deliberately preserve the user's manual vertical scroll.
    pub(crate) fn reveal_selected(&mut self, rect: Rect) {
        if !valid_rect(rect) {
            return;
        }
        self.last_canvas = Some(rect);
        let Some(index) = self
            .tracks
            .iter()
            .position(|track| track["id"].as_str() == self.selected_track())
        else {
            return;
        };
        // Free lanes have arbitrary (possibly non-monotonic) positions. Move
        // the vertical camera by the minimum distance to expose the selection.
        // Row counts only make sense for the packed layouts below.
        if self.lane_layout == 2 {
            let body = self.clip_body(rect);
            let top = self.row_top(index);
            let height = self.height(index);
            let delta = if top < 0. || height > body.height {
                top
            } else {
                (top + height - body.height).max(0.)
            };
            if delta != 0. && body.height > 0. {
                let origin = self.vertical_origin() + delta / self.vertical_zoom;
                self.cancel_interaction();
                self.scroll_tracks = 0;
                self.vertical_offset = origin.clamp(0., 49056.);
            }
            return;
        }
        let count = self.visible_rows(rect);
        if count == 0 {
            return;
        }
        let old = self.scroll_tracks;
        if index < self.scroll_tracks {
            self.scroll_tracks = index;
        } else if index >= self.scroll_tracks.saturating_add(count) {
            self.scroll_tracks = index + 1 - count;
        }
        self.scroll_tracks = self
            .scroll_tracks
            .min(self.tracks.len().saturating_sub(count));
        if old != self.scroll_tracks {
            self.cancel_interaction();
        }
    }

    fn row_at(&self, point: [f64; 2], rect: Rect) -> Option<usize> {
        if !contains(rect, point) || point[1] < rect.top + RULER_HEIGHT {
            return None;
        }
        let row=self.row_from_y(point[1]-rect.top-RULER_HEIGHT);
        if self.lane_layout==2 {
            let y=point[1]-rect.top-RULER_HEIGHT;let top=self.row_top(row);
            (row<self.tracks.len()&&y>=top&&y<top+self.height(row)).then_some(row)
        }else{(row<self.scroll_tracks+self.visible_rows(rect)).then_some(row)}
    }

    fn time_at(&self, x: f64, rect: Rect) -> f64 {
        let body = self.clip_body(rect);
        self.start_seconds + (x - body.left) / body.width * self.seconds_per_width
    }

    fn display_tracks(&self) -> Vec<Value> {
        let mut tracks=self.track_drag.as_ref().or(self.pending_track.as_ref()).map_or_else(||self.tracks.clone(),|d|reordered_tracks(&self.tracks,d));
        for t in &mut tracks {if let Some(h)=t["id"].as_str().and_then(|id|self.heights.get(id)){t["lane_height"]=json!(h);}}
        for t in &mut tracks {t["display_height"]=json!(lane_height(t)*self.vertical_zoom);if self.overview_scale!=1.{t["overview_scale"]=json!(self.overview_scale);}if self.vertical_rail.is_some()||self.vertical_offset!=0.||self.vertical_zoom!=1.{t["vertical_remainder"]=json!(self.vertical_offset*self.vertical_zoom);}}
        if self.lane_layout!=0 {
            let scroll=self.layout_scroll();
            let total: f64=tracks.iter().skip(scroll).map(lane_height).sum();
            let available=self.last_canvas.map(|r|self.clip_body(r).height).unwrap_or(0.);
            let mut top=(available-total).max(0.)-tracks.iter().take(scroll).map(lane_height).sum::<f64>();
            let mut fallback=0.;
            let mut parent_delta=0.;
            for t in &mut tracks {
                let h=lane_height(t);
                let position=if self.lane_layout==1{let p=top;top+=h;p}else{
                    let id=t["id"].as_str().unwrap_or("");
                    let p=self.free_tops.get(id).copied().unwrap_or(fallback);
                    let p=if t["comp_parent"].is_string(){p+parent_delta}else{parent_delta=p-fallback;p};
                    fallback+=h/self.vertical_zoom;
                    (p-self.vertical_origin())*self.vertical_zoom
                };
                t["layout_top"]=json!(position);
            }
        }
        tracks
    }

    fn displayed_clip_start(&self, clip: &Value) -> f64 {
        self.drag
            .as_ref()
            .or(self.pending.as_ref())
            .filter(|drag| clip["id"] == drag.id)
            .map_or_else(
                || clip["start_seconds"].as_f64().unwrap(),
                |drag| drag.preview_start,
            )
    }

    /// Keep the last eligible document clips: later clips own overlap priority.
    /// The same bounded set drives tape presentation and pointer picking.
    // Build bounds once per pass. The full track documents may contain
    // automation and plugin data, so never clone them per lane or per clip.
    fn lane_geometry(&self,tracks:&[Value])->Vec<(f64,f64)> {
        let scroll=self.layout_scroll();
        let remainder=tracks.get(scroll).and_then(|t|t["vertical_remainder"].as_f64()).unwrap_or(0.);
        let mut y=0.;
        tracks.iter().enumerate().map(|(i,track)|{
            let top=track["layout_top"].as_f64().unwrap_or(y-remainder);
            let height=lane_height(track);
            if i>=scroll {y+=height;}
            (top,height)
        }).collect()
    }
    fn visible_clip_indices(&self, rect: Rect) -> (Vec<usize>, usize) {
        if !valid_rect(rect) || self.clips.is_empty(){return (Vec::new(),0);}
        let tracks=self.display_tracks();
        self.visible_in(rect,&tracks)
    }
    fn visible_in(&self,rect:Rect,tracks:&[Value])->(Vec<usize>,usize){
        let body=self.clip_body(rect);
        let begin=self.time_at(rect.left,rect);
        let finish=self.time_at(rect.left+rect.width,rect);
        let track_ids = tracks.iter().enumerate().skip(self.layout_scroll()).filter(|(index,track)|{
            let top=lane_top(tracks,self.layout_scroll(),*index);
            let height=lane_height(track);
            top+height>0.&&top<body.height
        }).take(MAX_VISIBLE_TRACKS).map(|(_,track)|track["id"].as_str().unwrap()).collect::<BTreeSet<_>>();
        let mut eligible = self
            .clips
            .iter()
            .enumerate()
            .filter_map(|(index, clip)| {
                if clip["track"]=="" {let (y,h)=self.free_bounds(clip,rect);let body=self.clip_body(rect);if y+h<=body.top||y>=body.top+body.height{return None;}} else if !track_ids.contains(clip["track"].as_str().unwrap()) {
                    return None;
                }
                let start = self.displayed_clip_start(clip);
                let end = start + clip["duration_seconds"].as_f64().unwrap();
                (end>begin && start<finish)
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        let hidden = eligible.len().saturating_sub(MAX_VISIBLE_CLIPS);
        eligible.drain(..hidden);
        (eligible, hidden)
    }

    fn display_notice(&self, hidden: usize) -> Option<String> {
        self.notice.clone().or_else(|| {
            (self.selected_clip.is_none() && self.tracks.iter().any(|t|t["id"].as_str()==self.selected_track.as_deref() && t["frozen"]==true)).then(||"Frozen track — press F to flatten.".into())
        }).or_else(|| {
            (hidden > 0)
                .then(|| format!("{hidden} clips hidden; zoom in to inspect a smaller time range."))
        })
    }

    fn hit_clip(&self, row: usize, point: [f64; 2], rect: Rect) -> Option<usize> {
        if self.track_handle_hit(row,rect,point){return None;}
        let y = rect.top + RULER_HEIGHT + self.row_top(row);
        let margin=CLIP_MARGIN.min(self.height(row)*0.25);
        let upper_margin=if self.tracks[row]["kind"]=="cc"{(margin-8.).max(0.)}else{margin};
        if point[1] < y + upper_margin || point[1] >= y + self.height(row) - upper_margin {
            return None;
        }
        let body = self.clip_body(rect);
        let left = body.left;
        let width = body.width;
        self.visible_clip_indices(rect)
            .0
            .into_iter()
            .rev()
            .filter_map(|index| {
                let clip = &self.clips[index];
                if clip["track"] != self.tracks[row]["id"] {
                    return None;
                }
                let start = clip["start_seconds"].as_f64()?;
                let end = start + clip["duration_seconds"].as_f64()?;
                if end <= self.time_at(rect.left,rect) || start >= self.time_at(rect.left+rect.width,rect)
                {
                    return None;
                }
                let x = (left + (start - self.start_seconds) / self.seconds_per_width * width)
                    .max(rect.left);
                let end_x = (left + (end - self.start_seconds) / self.seconds_per_width * width)
                    .max(x + MIN_CLIP_WIDTH)
                    .min(rect.left + rect.width);
                let outside=point[0]<x || point[0]>=end_x;
                let tolerance=match clip["kind"].as_str(){Some("meter")=>7.,Some("cc")=>10.,_=>0.};
                if outside && (tolerance==0. || point[0]<x-tolerance || point[0]>end_x+tolerance) {return None;}
                let distance=if clip["kind"]=="cc" {
                    let time=self.time_at(point[0],rect)-start;
                    let mut points=clip["points"].as_array().cloned().unwrap_or_default();
                    points.sort_by(|a,b|a["offset_seconds"].as_f64().unwrap_or(0.).total_cmp(&b["offset_seconds"].as_f64().unwrap_or(0.)));
                    let first=points.first().and_then(|p|p["value"].as_f64()).unwrap_or(0.5);
                    let last=points.last().and_then(|p|p["value"].as_f64()).unwrap_or(0.5);
                    let mut curve=vec![[0.,first]];
                    curve.extend(points.iter().map(|p|[p["offset_seconds"].as_f64().unwrap(),p["value"].as_f64().unwrap()]));
                    curve.push([clip["duration_seconds"].as_f64().unwrap(),last]);
                    let value=super::cc_comp::display_value(&curve,time);
                    let top=y+CLIP_MARGIN+10.+clip["cc_display_offset"].as_f64().unwrap_or(0.);let h=(self.height(row)-2.*CLIP_MARGIN-10.).max(1.);
                    let curve_distance=(point[1]-(top+h*(1.-value))).abs();
                    let handle_distance=points.iter().map(|p|{
                        let x=left+(start+p["offset_seconds"].as_f64().unwrap()-self.start_seconds)/self.seconds_per_width*width;
                        let y=top+h*(1.-p["value"].as_f64().unwrap());
                        (point[0]-x).hypot(point[1]-(y-6.)).min((point[0]-x).hypot(point[1]-y))
                    }).fold(f64::INFINITY,f64::min);
                    if handle_distance<=10. {-20.+handle_distance}else if outside{return None;}else{curve_distance}
                }else{0.};
                Some((index,distance))
            }).min_by(|a,b|a.1.total_cmp(&b.1)).map(|p|p.0)
    }

    fn edit(&self, hook: &'static str, mut request: Value) -> Action {
        if let Some(clip)=request["id"].as_str().and_then(|id|self.clips.iter().find(|c|c["id"]==id)) {
            let action=match hook {"WorkstationDataSystem.SplitClip" if clip["comp_parent"].is_string()=>Some("split_clip"),"WorkstationDataSystem.MoveClip" if clip["comp_parent"].is_string()||(clip["trackless"]!=true&&request["track"]!=""&&request["lane"].as_u64().unwrap_or(0)>0)=>Some("move_clip"),"WorkstationDataSystem.RemoveClip" if clip["comp_parent"].is_string()=>Some("remove_clip"),"WorkstationDataSystem.SetClipFades" if clip["comp_parent"].is_string()=>Some("fade_clip"),_=>None};
            if let Some(action)=action {
                if clip["kind"]=="audio" {
                    request["clip_id"]=clip["id"].clone();request["id"]=clip["comp_parent"].as_str().map_or_else(||clip["track"].clone(),|p|json!(p));request["action"]=json!(action);
                    if action=="split_clip"{request["at_seconds"]=request["time_seconds"].clone();}
                    request["document_revision"]=json!(self.revision);
                    return Action::Document{hook:"WorkstationDataSystem.AudioPlaylist",request};
                }
            }
        }
        if hook=="WorkstationDataSystem.MoveClip" && request["track"]!="" && !self.clips.iter().any(|c|c["id"]==request["id"]&&c["trackless"]==true){request.as_object_mut().unwrap().remove("lane");}
        request["document_revision"] = json!(self.revision);
        Action::Document { hook, request }
    }

    fn begin_marquee(&mut self,point:[f64;2],canvas:Rect){
        self.selected_clips.clear();self.selected_clip=None;self.selected_track=None;self.range=None;
        self.marquee=Some(Marquee{origin:point,end:point,canvas,revision:self.revision.unwrap()});self.pointer_capture=true;
    }
    pub(crate) fn extension_before(&self,time:f64)->Option<Action>{
        if time >= 0. {return None;}
        let shift=super::timeline_bars::rebase_shift(time,self.transport_rate.max(1.),self.musical_time.quantum());
        let mut range=self.bars.range;
        range.start+=shift;
        range.end+=shift;
        let request=super::timeline_bars::Rebase{shift,seek:None,range};
        Some(Action::Rebase{revision:self.revision?,request})
    }
    fn seek_at(&self,x:f64,canvas:Rect)->Action{
        let time=self.time_at(x,canvas).clamp(-MAX_SECONDS,MAX_SECONDS);
        if let Some(Action::Rebase{revision,mut request})=self.extension_before(time) {
            request.seek=Some(time+request.shift);
            return Action::Rebase{revision,request};
        }
        Action::Seek(time)
    }

    /// Inputs contain held keys/buttons and wheel deltas. Release commits one
    /// move; pointer loss, Escape and any document revision cancel its preview.
    pub(crate) fn update(&mut self,input:&Input,rect:Rect)->Vec<Action>{
        let now=self.click_epoch.elapsed().as_secs_f64();
        #[cfg(test)]let now=TEST_CLICK_CLOCK.with(|c|c.get()).unwrap_or(now);
        self.update_at(input,rect,now)
    }
    fn update_at(&mut self, input: &Input, rect: Rect, now:f64) -> Vec<Action> {
        let pressed = input.left && !self.previous.left;
        let right_pressed=input.right&&!self.previous.right;
        if pressed || right_pressed || input.escape || input.undo || input.redo {self.cc_selected=None;}
        let released = !input.left && self.previous.left;
        let delete = input.delete && !self.previous.delete;
        let home = input.home && !self.previous.home;
        let undo=input.undo&&!self.previous.undo;let redo=input.redo&&!self.previous.redo;
        self.previous = input.clone();
        let mut actions = Vec::new();
        let point = input.pointer.filter(|p| p.iter().all(|v| v.is_finite()));
        if point.is_none() {
            self.cancel_interaction();
        }
        if self.cc3d_editor.is_some() {
            if input.escape || input.deselect_pressed {self.cc3d_editor=None;self.pointer_capture=false;return actions;}
            if !valid_rect(rect) {return actions;}
            if let Some(action)=self.update_cc3d_editor(input,rect,pressed) {actions.push(action);}
            return actions;
        }
        if input.deselect_pressed {self.deselect();return actions;}
        if input.escape {self.range=None;}
        if !self.ready || !valid_rect(rect) || input.escape || !now.is_finite() || now<0. {
            self.cancel_interaction();
            return actions;
        }
        if self.last_canvas.is_some_and(|old|!same_rect(old,rect)){
            self.last_clip_click=None;self.plugin_press=None;self.plugin_click=None;
            if self.range.as_ref().is_some_and(|r|r.dragging){self.cancel_interaction();return actions;}
        }
        self.last_canvas = Some(rect);
        if let Some((id, offset, revision, original,previous_gain))=self.lane_fader.clone() {
            if !same_rect(original,rect)||input.pointer.is_none(){self.cancel_interaction();return actions;}
            let p=input.pointer.unwrap();
            if let Some(row)=self.tracks.iter().position(|t|t["id"]==id) {
                let y=rect.top+RULER_HEIGHT+self.row_top(row)+4.;
                let gain=super::timeline_controls::drag_gain(p[1]-offset,y,self.height(row)-8.);
                if (gain-previous_gain).abs()>1e-10 {
                    self.lane_fader.as_mut().unwrap().4=gain;
                    actions.push(Action::Document{hook:"WorkstationDataSystem.SetTrackMix",request:json!({"document_revision":revision,"id":id,"gain":gain})});
                }
            }
            if released {self.lane_fader=None;self.pointer_capture=false;}
            return actions;
        }
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| !same_rect(drag.canvas, rect))
            || self
                .track_drag
                .as_ref()
                .is_some_and(|drag| !same_rect(drag.canvas, rect))
        {
            self.cancel_interaction();
            self.notice =
                Some("Arrangement gesture cancelled because the panel layout changed.".into());
            return actions;
        }
        self.scroll_tracks = self
            .scroll_tracks
            .min(self.tracks.len());
        if self.pending.is_some() || self.pending_track.is_some() {
            return actions;
        }
        if !self.is_interacting()&&(undo||redo) {
            actions.push(self.edit(if undo{"WorkstationDataSystem.Undo"}else{"WorkstationDataSystem.Redo"},json!({})));return actions;
        }
        if home && !self.is_interacting() {
            self.start_seconds = self.timeline_zero_seconds;
        }
        if !self.is_interacting() && delete {
            if let Some((id,selected))=self.cc_selected.take().filter(|(id,_)|self.selected_clip.as_ref()==Some(id)) {
                // A stale point selection must never delete the containing clip.
                if let Some(mut request)=self.clips.iter().find(|c|c["id"]==id && c["kind"]=="cc").cloned() {
                    if let Some(points)=request["points"].as_array_mut(){
                        if let Some(i)=points.iter().position(|p|p==&selected){
                            points.remove(i);
                            if request["cc_owner"].is_string(){request["track"]=request["cc_owner"].clone();}
                            request["document_revision"]=json!(self.revision.unwrap());
                            actions.push(Action::Document{hook:"WorkstationDataSystem.PutClip",request});
                        }
                    }
                }
                return actions;
            }
            if !self.selected_clips.is_empty(){actions.push(self.edit("WorkstationDataSystem.RemoveClip",json!({"ids":self.selected_clips})));return actions;}
            if let Some(id) = &self.selected_clip {
                actions.push(self.edit("WorkstationDataSystem.RemoveClip", json!({"id":id})));
                return actions;
            } else if let Some(id)=&self.selected_track {
                actions.push(self.edit("WorkstationDataSystem.RemoveTrack",json!({"id":id})));
                return actions;
            }
        }
        // Cardinal DawLaneShortcutSystem.cpp:838: creation is a timeline
        // selection command. Never turn it into a fixed clip or a browser button.
        if input.split_clip_pressed && !self.is_interacting() {
            if let (Some(id),Some(time))=(&self.selected_clip,self.range.as_ref().map(|r|r.anchor).or(self.playhead)) {
                actions.push(self.edit("WorkstationDataSystem.SplitClip",json!({"id":id,"time_seconds":time})));
            } else {self.notice=Some("Select an audio clip and place the edit cursor before splitting.".into());}
            return actions;
        }
        if input.create_range_pressed && !self.is_interacting() {
            match self.range_action() {
                Ok(action)=>{self.notice=None;actions.push(action);},
                Err(error)=>self.notice=Some(error),
            }
            return actions;
        }
        if input.loop_range_pressed && !self.is_interacting() {
            let selection=self.range.as_ref().map(|r|(r.anchor.min(r.end),r.anchor.max(r.end)))
                .or_else(||self.clips.iter().filter(|clip| {
                    let id=clip["id"].as_str().unwrap_or("");
                    self.selected_clip.as_deref()==Some(id) || self.selected_clips.contains(id)
                }).filter_map(|clip| {
                    let start=clip["start_seconds"].as_f64()?;
                    Some((start,start+clip["duration_seconds"].as_f64()?))
                }).reduce(|a,b|(a.0.min(b.0),a.1.max(b.1))));
            if let Some((start,end))=selection.filter(|(a,b)|b>a) {
                let range=self.bars.range;
                if range.enabled && (range.start-start).abs()<1./self.transport_rate.max(1.)
                    && (range.end-end).abs()<1./self.transport_rate.max(1.) {
                    self.bars.range.enabled=false;
                    actions.push(Action::SetLoop(self.bars.range));
                } else if let Some(Action::Rebase{revision,mut request})=self.extension_before(start) {
                    request.range=super::timeline_bars::LoopRange{start:start+request.shift,end:end+request.shift,enabled:true};
                    actions.push(Action::Rebase{revision,request});
                } else if self.bars.select_loop(start,end) {
                    actions.push(Action::SetLoop(self.bars.range));
                }
            } else {
                actions.push(self.loop_toggle_action());
            }
            return actions;
        }
        let Some(point) = point else {
            return actions;
        };
        let source_drag_scale=self.seconds_per_width/self.clip_body(rect).width;
        if let Some(d)=&mut self.source_drag{
            if !same_rect(d.canvas,rect)||self.revision!=Some(d.revision){self.cancel_interaction();return actions;}
            d.value=(d.start-(point[0]-d.origin)*source_drag_scale).max(0.);
            self.notice=Some(format!("SOURCE START {:.6}s",d.value));
            if released{let d=self.source_drag.take().unwrap();self.pointer_capture=false;actions.push(self.edit("WorkstationDataSystem.EditClip",json!({"id":d.id,"action":"source_start","seconds":d.value})));}return actions;
        }
        if pressed&&input.command&&input.alt&&!self.is_interacting(){
            if let Some(i)=self.hit_free(point,rect).or_else(||self.row_at(point,rect).and_then(|r|self.hit_clip(r,point,rect))){let c=&self.clips[i];if matches!(c["kind"].as_str(),Some("audio"|"midi")){let id=c["id"].as_str().unwrap().to_owned();let start=if c["kind"]=="audio"{c["source_offset_seconds"].as_f64().unwrap_or(0.)}else{c["clip_window"]["offset"].as_f64().unwrap_or(0.)};self.source_drag=Some(SourceDrag{id:id.clone(),revision:self.revision.unwrap(),origin:point[0],start,value:start,canvas:rect});self.selected_clip=Some(id);self.pointer_capture=true;return actions;}}
        }
        if let Some(m)=&self.marquee {
            if !same_rect(m.canvas,rect)||self.revision!=Some(m.revision)||input.escape {self.cancel_interaction();return actions;}
            let origin=m.origin;let body=self.clip_body(rect);let end=[point[0].clamp(body.left,body.left+body.width),point[1].clamp(body.top,body.top+body.height)];
            self.marquee.as_mut().unwrap().end=end;
            let (left,right)=(origin[0].min(end[0]),origin[0].max(end[0]));let (top,bottom)=(origin[1].min(end[1]),origin[1].max(end[1]));
            self.selected_clips=self.visible_clip_indices(rect).0.into_iter().map(|i|&self.clips[i]).filter(|c|{
                let x=body.left+(self.displayed_clip_start(c)-self.start_seconds)/self.seconds_per_width*body.width;
                let width=c["duration_seconds"].as_f64().unwrap_or(0.)/self.seconds_per_width*body.width;
                let bounds=if c["track"]==""{Some(self.free_bounds(c,rect))}else{self.tracks.iter().position(|t|t["id"]==c["track"]).map(|r|(body.top+self.row_top(r)+CLIP_MARGIN,self.height(r)-2.*CLIP_MARGIN))};
                bounds.is_some_and(|(y,h)|x<right&&x+width>left&&y<bottom&&y+h>top)
            }).filter_map(|c|c["id"].as_str().map(str::to_owned)).collect();
            if released{
                let stationary=(end[0]-origin[0]).hypot(end[1]-origin[1])<4.;
                if stationary {if let Some(id)=self.selected_clip.clone(){
                    self.selected_clips.insert(id.clone());
                    if let Some(c)=self.clips.iter().find(|c|c["id"]==id&&c["kind"]=="audio"){
                        let track=c["track"].as_str().unwrap_or("").to_owned();
                        let open=self.last_clip_click.as_ref().is_some_and(|last|last.id==id&&last.track==track&&now>=last.time&&now-last.time<0.35);
                        self.last_clip_click=Some(ClipClick{point,id:id.clone(),track,time:now});if open{actions.push(Action::OpenWaveform(id));self.last_clip_click=None;}
                    }
                }}else{self.last_clip_click=None;}
                self.marquee=None;self.pointer_capture=false;self.selected_clip=if self.selected_clips.len()==1{self.selected_clips.first().cloned()}else{None};
            }
            return actions;
        }
        if self.vertical_drag.is_some() || (pressed&&self.vertical_rail.is_some_and(|r|contains(r,point))) {
            if pressed {self.vertical_drag=Some((point,self.vertical_zoom,self.vertical_origin()));self.pointer_capture=true;}
            if let Some((origin,zoom,offset))=self.vertical_drag {
                let body=self.clip_body(rect);let anchor=(origin[1]-body.top)/zoom+offset;
                self.vertical_zoom=(zoom*((point[0]-origin[0])*0.01).exp()).clamp(0.05*self.overview_scale,8.*self.overview_scale);
                let next=(anchor-(point[1]-body.top)/self.vertical_zoom).clamp(-49056.,49056.);
                self.scroll_tracks=0;self.vertical_offset=next;
                // Skip fully hidden real rows; the free canvas keeps its continuous origin.
                while self.scroll_tracks<self.tracks.len() {let t=&self.tracks[self.scroll_tracks];let h=self.heights.get(t["id"].as_str().unwrap_or("")).copied().unwrap_or_else(||lane_height(t));if self.vertical_offset<h{break;}self.vertical_offset-=h;self.scroll_tracks+=1;}
            }
            if released{self.vertical_drag=None;self.pointer_capture=false;}
            return actions;
        }
        if self.warp_drag.is_some(){
            let body=self.clip_body(rect);let local=self.time_at(point[0],rect);
            let d=self.warp_drag.as_mut().unwrap();
            if !same_rect(d.canvas,rect)||self.revision!=Some(d.revision)||body.width<=0.{self.cancel_interaction();return actions;}
            let markers=d.entry["markers"].as_array_mut().unwrap();
            let low=markers[d.index-1]["destination_seconds"].as_f64().unwrap()+1./192000.;
            let high=markers[d.index+1]["destination_seconds"].as_f64().unwrap()-1./192000.;
            if low<=high {let value=(local-d.start).clamp(low,high);d.changed|=(value-markers[d.index]["destination_seconds"].as_f64().unwrap()).abs()>1e-9;markers[d.index]["destination_seconds"]=json!(value);markers[d.index]["manual"]=json!(true);}
            if released {let d=self.warp_drag.take().unwrap();self.pointer_capture=false;
                if d.changed{actions.push(Action::Document{hook:"WorkstationDataSystem.SetWarpMap",request:json!({"document_revision":d.revision,"id":d.id,"markers":d.entry["markers"]})});}
            }
            return actions;
        }
        if pressed&&!self.is_interacting(){
            if let Some(index)=self.hit_free(point,rect).or_else(||self.row_at(point,rect).and_then(|r|self.hit_clip(r,point,rect))){
                let c=&self.clips[index];let entry=&c["warp"];
                if self.warp_tools && entry["enabled"]==true&&c["comp_parent"].is_null() {
                    if let Some((_,top,_,_))=self.warp_bounds(c,rect){
                        if (point[1]-(top+16.)).abs()<=9. {
                            if let Some(markers)=entry["markers"].as_array(){
                                let start=self.displayed_clip_start(c);let body=self.clip_body(rect);
                                let nearest=markers.iter().enumerate().skip(1).take(markers.len().saturating_sub(2)).filter_map(|(i,m)|{
                                    let x=body.left+(start+m["destination_seconds"].as_f64()?-self.start_seconds)/self.seconds_per_width*body.width;
                                    let distance=(point[0]-x).abs();(distance<=8.).then_some((i,distance))
                                }).min_by(|a,b|a.1.total_cmp(&b.1));
                                if let Some((index,_))=nearest {
                                    let id=c["id"].as_str().unwrap().to_owned();let entry=entry.clone();self.selected_clip=Some(id.clone());
                                    self.warp_drag=Some(WarpDrag{id,index,revision:self.revision.unwrap(),entry,start,canvas:rect,changed:false});
                                    self.pointer_capture=true;self.last_clip_click=None;self.plugin_press=None;self.plugin_click=None;return actions;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Display-only master rows never acquire edit, drag, record or plugin focus.
        if !self.is_interacting() && self.hit_free(point,rect).is_none() && self.row_at(point,rect).is_some_and(|row|self.tracks[row]["read_only"]==true) && input.wheel==[0.,0.] { if released {self.cancel_interaction();} return actions; }
        if !self.is_interacting() && self.row_at(point,rect).is_some_and(|r|self.tracks[r]["trackless"]==true)&&point[0]<rect.left+body_offset(){return actions;}
        // Release-based double-clicks share lane/clip picking with the arrangement.
        // A drag, modifier, focus loss or document/layout change breaks the pair.
        let plugin_target=self.hit_free(point,rect).map(|i|(String::new(),format!("clip:{}",self.clips[i]["id"].as_str().unwrap()))).or_else(||self.row_at(point,rect).filter(|_|point[0]<self.clip_body(rect).left+self.clip_body(rect).width).and_then(|row|{
            let track=self.tracks[row]["comp_parent"].as_str().or(self.tracks[row]["id"].as_str()).unwrap().to_owned();
            let target=if self.track_handle_hit(row,rect,point) {"handle".to_owned()}
                else if point[0]<rect.left+super::track_handles::LEFT_INSET{return None;}
                else if let Some(clip)=self.hit_clip(row,point,rect){format!("clip:{}",self.clips[clip]["id"].as_str().unwrap())}
                else {"lane".to_owned()};
            Some((track,target))
        }));
        if right_pressed || input.command || input.shift || input.alt || input.wheel!=[0.,0.] {
            self.plugin_press=None;self.plugin_click=None;
        } else {
            if pressed {
                self.plugin_press=plugin_target.clone().map(|(track,target)|(track,target,point));
                if self.plugin_press.is_none(){self.plugin_click=None;}
            }
            if self.plugin_press.as_ref().is_some_and(|(_,_,origin)|(point[0]-origin[0]).abs()>3.||(point[1]-origin[1]).abs()>3.) {
                self.plugin_press=None;self.plugin_click=None;
            }
            if released {
                if let Some((track,target,_))=self.plugin_press.take().filter(|(track,target,_)|plugin_target.as_ref()==Some(&(track.clone(),target.clone()))) {
                    let open=self.plugin_click.as_ref().is_some_and(|(t,k,time)|*t==track&&*k==target&&now>=*time&&now-*time<0.35);
                    if open {
                        self.cancel_interaction();self.select_track(&track);
                        if let Some(id)=target.strip_prefix("clip:").filter(|id|self.clips.iter().any(|c|c["id"]==*id&&c["kind"]=="audio")) {
                            let id=id.to_owned();self.select_clip(&id);actions.push(Action::OpenWaveform(id));
                        } else if let Some(id)=target.strip_prefix("clip:").filter(|id|self.clips.iter().any(|c|c["id"]==*id&&c["kind"]=="cc3d")) {
                            let id=id.to_owned();self.select_clip(&id);self.cc3d_editor=Some(id);
                         } else if let Some(id)=target.strip_prefix("clip:").filter(|id|self.clips.iter().any(|c|c["id"]==*id&&c["kind"]=="meter")) {
                            actions.push(Action::MeterClipMenu(id.to_owned()));
                        } else if target=="lane" && self.tracks.iter().any(|t|t["id"]==track&&t["kind"]=="meter") {
                            let snapshot=json!({"revision":self.revision,"tracks":self.tracks,"clips":self.clips});
                            match create_clip(&snapshot,&track,self.time_at(point[0],rect)){Ok(action)=>actions.push(action),Err(error)=>self.notice=Some(error)}
                        } else if target=="lane" && self.tracks.iter().any(|t|t["id"]==track&&t["mida"]==true) {
                            let snapshot=json!({"revision":self.revision,"tracks":self.tracks,"clips":self.clips});
                            match create_clip(&snapshot,&track,self.time_at(point[0],rect)) {
                                Ok(action)=>{let id=if let Action::Document{request,..}=&action{request["id"].as_str().map(str::to_owned)}else{None};actions.push(action);if let Some(id)=id{actions.push(Action::OpenMida(id));}},
                                Err(error)=>self.notice=Some(error),
                            }
                        } else if target=="lane" && self.tracks.iter().any(|t|t["id"]==track&&t["kind"]=="cc3d") {
                            let snapshot=json!({"revision":self.revision,"tracks":self.tracks,"clips":self.clips});
                            match create_clip(&snapshot,&track,self.time_at(point[0],rect)) {
                                Ok(action)=>{if let Action::Document{request,..}=&action {self.cc3d_editor=request["id"].as_str().map(str::to_owned);}actions.push(action);},
                                Err(error)=>self.notice=Some(error),
                            }
                        } else if let Some(id)=target.strip_prefix("clip:").filter(|id|self.clips.iter().any(|c|c["id"]==*id&&(c["mida_source"].is_string()||self.tracks.iter().any(|t|t["id"]==c["track"]&&t["mida"]==true)))) {
                            let id=id.to_owned();self.select_clip(&id);actions.push(Action::OpenMida(id));
                        } else if let Some(id)=target.strip_prefix("clip:").filter(|id|self.clips.iter().any(|c|c["id"]==*id&&(c["kind"]=="midi"||c["kind"]=="cc"))) {
                            let id=id.to_owned();self.select_clip(&id);actions.push(Action::OpenPianoRoll(id));
                        } else if self.tracks.iter().any(|t|t["id"]==track&&t["kind"]=="meter") {
                            self.notice=Some("Double-click the lane to add a ruler; drag its edge to resize. Right-click a ruler for time signature.".into());
                        } else if !track.starts_with('\u{1f}') {actions.push(Action::OpenTrackPlugins(track));}return actions;
                    }
                    self.plugin_click=Some((track,target,now));
                } else {self.plugin_click=None;}
            }
        }
        let cc_body=self.clip_body(rect);
        if let Some(d)=&mut self.cc_drag {
            if !same_rect(d.canvas,rect){self.cancel_interaction();return actions;}
            d.moved |= (point[0]-d.origin[0]).hypot(point[1]-d.origin[1])>=3.;
            if !d.moved {
                if released {self.cc_drag=None;self.pointer_capture=false;}
                return actions;
            }
            let body=cc_body;
            let start=d.clip["start_seconds"].as_f64().unwrap();
            let duration=d.clip["duration_seconds"].as_f64().unwrap();
            let time=(self.start_seconds+(point[0]-d.grab_offset[0]-body.left)/body.width*self.seconds_per_width-start).clamp(0.,duration);
            d.clip["points"][d.index]=json!({"offset_seconds":time,"value":(1.-(point[1]-d.grab_offset[1]-d.top)/d.height).clamp(0.,1.)});
            self.cc_selected=Some((d.clip["id"].as_str().unwrap().into(),d.clip["points"][d.index].clone()));
            if released {let d=self.cc_drag.take().unwrap();self.pointer_capture=false;
                let mut request=d.clip;if request["cc_owner"].is_string(){request["track"]=request["cc_owner"].clone();}request["document_revision"]=json!(d.revision);
                actions.push(Action::Document{hook:"WorkstationDataSystem.PutClip",request});}
            return actions;
        }
        let trim_scale=self.seconds_per_width/self.clip_body(rect).width;
        if let Some(d)=&mut self.trim_drag {
            if !same_rect(d.canvas,rect){self.cancel_interaction();return actions;}
            let edge_time=d.start+d.edge as f64*d.duration;
            let raw=edge_time+(point[0]-d.origin)*trim_scale;
            let time=if input.command {raw} else {super::meter_track::snap(&self.clips,raw,trim_scale,Some(&d.id))};
            let delta=(time-edge_time)/d.duration;
            let min=(0.000001/d.duration).max(0.000001).min(1.);
            let clip=self.clips.iter().find(|c|c["id"]==d.id).unwrap();let looping=clip["loop_range"].is_array();
            let extend=looping||d.stretch||matches!(clip["kind"].as_str(),Some("midi"|"meter"))||clip["warp_enabled"]==true;
            let max=if extend{(MAX_SECONDS-d.start)/d.duration}else if clip["kind"]=="audio"{(clip["source_duration_seconds"].as_f64().unwrap_or(d.duration)-clip["source_offset_seconds"].as_f64().unwrap_or(0.))/d.duration}else{1.};
            let source_start=if clip["kind"]=="audio"{clip["source_offset_seconds"].as_f64().unwrap_or(0.)}else{clip["clip_window"]["offset"].as_f64().unwrap_or(0.)};
            let low=if clip["kind"]=="meter" {-d.start/d.duration} else if looping{-MAX_SECONDS/d.duration}else{-source_start/d.duration};
            d.fraction=if d.edge==0 {delta.clamp(low,1.-min)}else{(1.+delta).clamp(min,max.max(1.))};
            if released {let d=self.trim_drag.take().unwrap();self.pointer_capture=false;
                if (d.fraction-if d.edge==0{0.}else{1.}).abs()>1e-9 {
                    actions.push(if d.stretch{Action::Document{hook:"WorkstationDataSystem.EditClip",request:json!({"id":d.id,"document_revision":d.revision,"action":"stretch","duration_seconds":d.duration*d.fraction})}}else{Action::Document{hook:"WorkstationDataSystem.TrimClip",request:json!({"id":d.id,"document_revision":d.revision,"start_fraction":if d.edge==0{d.fraction}else{0.},"end_fraction":if d.edge==1{d.fraction}else{1.}})}});
                }
            }
            return actions;
        }
        let seek_body=self.clip_body(rect);
        if let Some(d)=&mut self.fade_drag {
            if !same_rect(d.canvas,rect){self.cancel_interaction();return actions;}
            let time=self.start_seconds+(point[0]-seek_body.left)/seek_body.width*self.seconds_per_width;
            d.values[d.edge]=if d.edge==0{time-d.start}else{d.start+d.duration-time}.clamp(0.,d.duration);
            if released {let d=self.fade_drag.take().unwrap();self.pointer_capture=false;
                actions.push(self.edit("WorkstationDataSystem.SetClipFades",json!({"id":d.id,"fade_in_seconds":d.values[0],"fade_out_seconds":d.values[1]})));}
            return actions;
        }
        if !self.drag.is_some() && !self.track_drag.is_some() && !self.range.as_ref().is_some_and(|r|r.dragging) {
            let dt=self.bar_time.map_or(0.,|last|(now-last).max(0.));self.bar_time=Some(now);
            let seconds_per_point=self.seconds_per_width/self.clip_body(rect).width;
            let clips=&self.clips;
            let extent=super::clip_overview::arrangement_extent(&self.clips,self.timeline_zero_seconds);
            self.bars.set_arrangement_overview_range(extent[0],extent[1]);
            self.bars.rebase_quantum_seconds=self.musical_time.quantum();
            let update=self.bars.update(input,pressed,rect,self.clip_body(rect),&mut self.start_seconds,
                &mut self.seconds_per_width,self.playhead,self.transport_rate,dt,
                self.screen_height,|time|super::meter_track::snap(clips,time,seconds_per_point,None));
            if update.consumed {
                self.pointer_capture=self.bars.active();self.last_clip_click=None;
                if let Some(request)=update.rebase {
                    actions.push(Action::Rebase{request,revision:self.revision.unwrap()});return actions;
                }
                if let Some(time)=update.seek {actions.push(Action::Seek(time));}
                if update.loop_changed {actions.push(Action::SetLoop(self.bars.range));}
                return actions;
            }
        }
        let over_handle=self.row_at(point,rect).is_some_and(|row|self.track_handle_hit(row,rect,point));
        // Shift-click always seeks. Keep right-click seek on the ruler,
        // negative pre-roll and the free canvas outside real track lanes.
        let seek_only=point[1]<seek_body.top || self.time_at(point[0],rect)<0. || self.row_at(point,rect).is_none();
        if !over_handle && !self.is_interacting() && (right_pressed&&!input.alt&&seek_only || pressed&&input.shift) && point[0]>=seek_body.left && point[0]<seek_body.left+seek_body.width && point[1]>=rect.top && point[1]<=rect.top+rect.height {
            actions.push(self.seek_at(point[0],rect));self.pointer_capture=input.left;self.last_clip_click=None;return actions;
        }
        if self.range.as_ref().is_some_and(|r|r.dragging){
            let body=self.clip_body(rect);
            let raw=self.time_at(point[0].clamp(body.left,body.left+body.width),rect).clamp(-MAX_SECONDS,MAX_SECONDS);
            let time=if input.command {raw} else {super::meter_track::snap(&self.clips,raw,self.seconds_per_width/body.width,None)};
            let row=self.row_from_y(point[1]-body.top).min(self.tracks.len().saturating_sub(1));
            let r=self.range.as_mut().unwrap();r.end=time;r.last=row;
            if released {r.dragging=false;self.pointer_capture=false;if r.anchor==r.end&&r.first==r.last{self.range=None;}}
            return actions;
        }
        let target_row=self.row_from_y(point[1]-rect.top-RULER_HEIGHT).min(self.tracks.len().saturating_sub(1));
        let free_drag_top=self.track_drag.as_ref().filter(|_|self.lane_layout==2).map(|d|self.free_tops.get(&d.id).copied().unwrap_or_else(||self.row_top(d.original_index)/self.vertical_zoom+self.vertical_origin()));
        if let Some(drag) = &mut self.track_drag {
            let frame_dx=point[0]-drag.last_x;
            if frame_dx.abs()>0.001 {drag.edge_direction=frame_dx.signum();}
            
            drag.last_x=point[0];drag.last_time=now;
            let dx=point[0]-drag.origin_x;let dy=point[1]-drag.origin_y;
            let child=self.tracks[drag.original_index]["comp_parent"].is_string();
            if !drag.moved&&!drag.resize {if dx.abs()>4.&&dx.abs()>dy.abs(){drag.resize=true;}else if dy.abs()>4.&&!child{drag.moved=true;}}
            if drag.resize {
                // Native virtual pointer coordinates already continue beyond every
                // screen edge. Do not add synthetic movement while it is stationary.
                let minimum=if super::track_handles::square(){(super::track_handles::side()/self.vertical_zoom).min(256.)}else{32.};
                let height=(drag.original_height+dx/self.vertical_zoom).clamp(minimum.min(256.),256.);
                self.heights.insert(drag.id.clone(),height);
                // Discard overshoot at a limit so reversing responds immediately.
                drag.origin_x=point[0]-(height-drag.original_height)*self.vertical_zoom;
            }
            if drag.moved {
                if let Some(top)=free_drag_top {
                    self.free_tops.insert(drag.id.clone(),(top+dy/self.vertical_zoom).max(0.));
                    drag.origin_y=point[1];
                }else{drag.preview_index=target_row;}
            }
            if released {
                let drag = self.track_drag.take().unwrap();
                self.pointer_capture = false;
                if drag.moved && drag.preview_index != drag.original_index {
                    let visible_ids = reordered_tracks(&self.tracks, &drag)
                        .iter()
                        .filter(|track|track["read_only"]!=true&&track["trackless"]!=true&&!track["comp_parent"].is_string())
                        .flat_map(|track| std::iter::once(track["id"].clone()).chain(track["cc_comp_children"].as_array().cloned().unwrap_or_default()))
                        .collect::<Vec<_>>();
                    let visible_set=visible_ids.iter().filter_map(|id|id.as_str().map(str::to_owned)).collect::<BTreeSet<_>>();
                    let mut visible=visible_ids.into_iter();
                    let ids=self.all_track_ids.iter().map(|id|if visible_set.contains(id.as_str().unwrap_or("")){visible.next().unwrap_or_else(||id.clone())}else{id.clone()}).collect::<Vec<_>>();
                    actions.push(Action::Document {
                        hook: "WorkstationDataSystem.ReorderTracks",
                        request: json!({"document_revision":drag.revision,"ids":ids}),
                    });
                    self.pending_track = Some(drag);
                }
            }
            return actions;
        }
        let drop_target=self.row_at(point,rect).filter(|row|{
            let Some(d)=&self.drag else{return false;};let Some(c)=self.clips.iter().find(|c|c["id"]==d.id)else{return false;};
            
            if c["kind"]=="cc" || c["kind"]=="meter"{return false;}
            let parent=c["comp_parent"].as_str().or(c["track"].as_str());let t=&self.tracks[*row];
            t["kind"]=="audio"&&(t["read_only"]!=true)&&((t["trackless"]==true&&!c["comp_parent"].is_string())||t["comp_parent"].as_str().or(t["id"].as_str())==parent||c["trackless"]==true)
        });
        let free_position=self.free_lane_at(rect,point);
        let vertical_zoom=self.vertical_zoom;
        if let Some(drag) = &mut self.drag {
            drag.target_row=drop_target;
            if let Some(lane)=&mut drag.free_lane {let original=self.clips.iter().find(|c|c["id"]==drag.id).unwrap();*lane=(original["lane"].as_f64().unwrap_or(0.)+(point[1]-drag.origin_y)/vertical_zoom/96.).clamp(0.,511.);}
            let delta = point[0] - drag.origin_x;
            // Cardinal MidiLaneSystem: movement >3 points in either axis is
            // not a click. Preserve our existing horizontal move threshold.
            if delta.abs()>3. || (point[1]-drag.origin_y).abs()>3. {drag.click_moved=true;}
            if delta.abs() >= 3. || (point[1]-drag.origin_y).abs()>3. {
                drag.moved = true;
            }
            if drag.moved {
                let raw=drag.original_start+delta*drag.seconds_per_point;
                let start=if input.command {raw} else {
                    let snap=|time|super::meter_track::snap(&self.clips,time,drag.seconds_per_point,Some(&drag.id));
                    let left=snap(raw)-raw;
                    let right=snap(raw+drag.duration)-(raw+drag.duration);
                    raw+if left==0. || right!=0. && right.abs()<left.abs(){right}else{left}
                };
                drag.preview_start=start.clamp(-MAX_SECONDS,MAX_SECONDS-drag.duration);
            }
            if released {
                let drag = self.drag.take().unwrap();
                self.pointer_capture = false;
                if drag.moved {
                    self.last_clip_click=None;
                    let original=self.clips.iter().find(|c|c["id"]==drag.id).unwrap();
                    let target=drag.target_row.map(|row|&self.tracks[row]);
                    let free=original["kind"]!="cc" && original["kind"]!="meter" && target.is_none() && (original["track"]==""||(!original["comp_parent"].is_string()&&self.row_at(point,rect).is_none()));
                    let lane=if free{drag.free_lane.unwrap_or(free_position)}else{target.map(|t|t["comp_index"].as_u64().unwrap_or(0)as f64).unwrap_or(original["comp_index"].as_u64().unwrap_or(0)as f64)};
                    let track=if free{""}else{target.and_then(|t|t["comp_parent"].as_str().or(t["id"].as_str())).unwrap_or(original["track"].as_str().unwrap_or(""))};
                    if (drag.preview_start-drag.original_start).abs()>1e-9 || (lane-original[if free{"lane"}else{"comp_index"}].as_f64().unwrap_or(0.)).abs()>1e-9 || track!=original["track"].as_str().unwrap_or("") {
                        let mut request=json!({"id":drag.id,"start_seconds":drag.preview_start,"lane":if free{json!(lane)}else{json!(lane as u64)}});
                        if track!=original["track"].as_str().unwrap_or("")||free {request["track"]=json!(track);}
                        actions.push(self.edit("WorkstationDataSystem.MoveClip",request));
                        self.pending=Some(drag);
                    }
                }else if !drag.click_moved {
                    if let Some(clip)=self.clips.iter().find(|c|c["id"]==drag.id && (c["kind"]=="midi"||c["kind"]=="cc")) {
                        let track=clip["track"].as_str().unwrap().to_owned();
                        // Cardinal compares release times, same track and clip,
                        // with a strict <0.35s window (not an OS preference).
                        let open=self.last_clip_click.as_ref().is_some_and(|last|last.id==drag.id && last.track==track && now>=last.time && now-last.time<0.35);
                        self.last_clip_click=Some(ClipClick{point,id:drag.id.clone(),track,time:now});
                        if open && input.alt {actions.push(Action::OpenPianoRoll(drag.id));}
                    }else{self.last_clip_click=None;}
                }else{self.last_clip_click=None;}
            }
            return actions;
        }
        if released {
            self.pointer_capture = false;
        }
        if !contains(rect, point) {
            if pressed{self.last_clip_click=None;}
            return actions;
        }
        let body = self.clip_body(rect);
        if point[0] >= body.left + body.width && self.hit_free(point,rect).is_none() {
            if pressed {
                if let Some(row)=self.row_at(point,rect) {
                    let track=&self.tracks[row];
                    if track["trackless"]!=true && !track["comp_parent"].is_string() && matches!(track["kind"].as_str(),Some("audio"|"midi")) {
                        let y=rect.top+RULER_HEIGHT+self.row_top(row)+4.;
                        let h=self.height(row)-8.;
                        let (fader,arm)=super::timeline_controls::columns(rect.left+rect.width-super::timeline_controls::reserve(self.lane_controls),y,h,self.lane_controls);
                        if self.lane_controls[2] && super::track_io::contains(arm,point) {
                            actions.push(self.edit("WorkstationDataSystem.SetTrackMix",json!({"id":track["id"],"arm_mode":super::track_io::next_arm(track["arm_mode"].as_u64().unwrap_or(0) as u8)})));
                            self.pointer_capture=true;return actions;
                        }
                        if self.lane_controls[1] && super::track_io::contains(fader,point) {
                            let knob=super::timeline_controls::knob(fader,track["gain"].as_f64().unwrap_or(1.));
                            let offset=if super::track_io::contains(knob,point){point[1]-knob[1]-knob[3]*0.5}else{0.};
                            self.lane_fader=Some((track["id"].as_str().unwrap().into(),offset,self.revision.unwrap(),rect,track["gain"].as_f64().unwrap_or(1.)));
                            self.pointer_capture=true;return actions;
                        }
                    }
                }
            }
            if pressed && self.input_monitoring_visible {
                self.last_clip_click=None;
                if let Some(row)=self.row_at(point,rect) {
                    let track=&self.tracks[row];
                    if track["trackless"]!=true&&!track["comp_parent"].is_string()&&matches!(track["kind"].as_str(),Some("audio"|"midi")) {
                        let center=rect.top+RULER_HEIGHT+self.row_top(row)+self.height(row)*0.5;
                        if let Some(mode)=super::input_monitor::hit_mode(body.left+body.width,center,self.height(row),point) {
                            actions.push(self.edit("WorkstationDataSystem.SetTrackMix",json!({"id":track["id"],"input_monitor_mode":mode})));
                            self.pointer_capture=true;
                        }
                    }
                }
            }
            return actions;
        }
        let row = self.row_at(point, rect);
        let handle_hit=over_handle;
        // DawLaneInputSystem opens the track context menu from the lane header.
        if right_pressed&&!self.is_interacting()&&handle_hit {
            if let Some(row)=row.filter(|row|self.tracks[*row]["read_only"]!=true&&self.tracks[*row]["trackless"]!=true) {
                let id=self.tracks[row]["comp_parent"].as_str().or(self.tracks[row]["cc_comp_parent"].as_str()).or(self.tracks[row]["id"].as_str()).unwrap().to_owned();
                self.select_track(&id);self.last_clip_click=None;
                actions.push(Action::TrackMenu(id));
                return actions;
            }
        }
        let wheel = input.wheel.map(|delta| {
            if delta.is_finite() {
                delta.clamp(-100., 100.)
            } else {
                0.
            }
        });
        if wheel != [0., 0.] && point[1] >= body.top {
            self.last_clip_click=None;
            if !handle_hit && input.command && wheel[1] != 0. {
                self.bars.remember_view(self.start_seconds, self.seconds_per_width);
                let anchor = self.time_at(point[0], rect);
                let fraction = (point[0] - body.left) / body.width;
                self.seconds_per_width =
                    (self.seconds_per_width * 1.18f64.powf(wheel[1])).clamp(super::timeline_bars::MIN_SECONDS, super::timeline_bars::MAX_SECONDS);
                self.start_seconds = anchor - fraction * self.seconds_per_width;
            } else {
                // Scroll the same continuous vertical canvas over handles and clips,
                // including unassigned clips when there are no track rows.
                if wheel[1] != 0. {
                    let next=(self.vertical_origin()+wheel[1]*40./self.vertical_zoom).clamp(0.,49056.);
                    self.scroll_tracks=0;
                    self.vertical_offset=next;
                    while self.scroll_tracks<self.tracks.len() {
                        let track=&self.tracks[self.scroll_tracks];
                        let height=self.heights.get(track["id"].as_str().unwrap_or("")).copied().unwrap_or_else(||lane_height(track));
                        if self.vertical_offset<height {break;}
                        self.vertical_offset-=height;
                        self.scroll_tracks+=1;
                    }
                }
                if !handle_hit {
                    self.start_seconds += wheel[0]*40./body.width*self.seconds_per_width;
                }
            }
            self.start_seconds = self.start_seconds
                .clamp(-MAX_SECONDS, MAX_SECONDS - self.seconds_per_width);
        }
        // Both plain and Option/Alt-right-click open timeline actions.
        // A lane handle always owns its track menu.
        if right_pressed && !self.is_interacting() && !handle_hit {
            self.last_clip_click=None;
            self.menu_time=self.time_at(point[0],rect).clamp(0.,MAX_SECONDS);
            if let Some(index) = self.hit_free(point,rect).or_else(||row.and_then(|row| self.hit_clip(row, point, rect))) {
                if self.clips[index]["kind"]=="meter" {
                    let id=self.clips[index]["id"].as_str().unwrap().to_owned();self.select_clip(&id);actions.push(Action::MeterClipMenu(id));
                }else {
                    let id=self.clips[index]["id"].as_str().unwrap().to_owned();
                    let take=self.clips[index]["comp_parent"].is_string();
                    if !self.selected_clips.contains(&id){self.select_clip(&id);}
                    if take{self.notice=Some("Option-click to slice a take; drag pieces to the main lane to use them.".into());}else{actions.push(Action::ClipMenu(id));}
                }
            }else if contains(body,point){
                let t=self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS);
                let t=self.markers.iter().copied().find(|m|(m-t).abs()<6.*self.seconds_per_width/body.width).unwrap_or(t);
                let target=row.and_then(|i|self.tracks.get(i)).filter(|t|t["read_only"]!=true && t["trackless"]!=true && !t["comp_parent"].is_string() && !t["cc_comp_parent"].is_string()).and_then(|t|t["id"].as_str()).map(str::to_owned);
                actions.push(Action::TimeMenu(t,target));
            }
            return actions;
        }
        if !pressed {
            return actions;
        }
        self.notice = None;
        self.range=None;
        if row.and_then(|r|self.hit_clip(r,point,rect)).is_none(){self.last_clip_click=None;}
        self.pointer_capture = true;
        if point[1] < rect.top + RULER_HEIGHT {return actions;}
        let hit=self.hit_free(point,rect).or_else(||row.and_then(|r|self.hit_clip(r,point,rect)));
        // Empty lane interiors own ordinary press/drag. Reserve box selection
        // for the gutters, free canvas and Alt-drag, so release still reaches
        // the lane's double-click detector and Cmd/Ctrl-Shift-M has a range.
        let in_lane = row.is_some_and(|i|{
            let y=point[1]-body.top-self.row_top(i);
            (CLIP_MARGIN..self.height(i)-CLIP_MARGIN).contains(&y)
        });
        if !handle_hit && !input.command && point[0]>=body.left && hit.is_none() && (!in_lane || input.alt){
            self.begin_marquee(point,rect);return actions;
        }
        self.selected_clips.clear();
        self.range=None;
        if let Some(index)=self.hit_free(point,rect).filter(|_|!handle_hit) {
            let c=&self.clips[index];let id=c["id"].as_str().unwrap().to_owned();
            self.selected_track=None;self.selected_clip=Some(id.clone());
            let (top,_)=self.free_bounds(c,rect);let start=c["start_seconds"].as_f64().unwrap();let duration=c["duration_seconds"].as_f64().unwrap();
            let values=[c["fade_in_seconds"].as_f64().unwrap_or(0.),c["fade_out_seconds"].as_f64().unwrap_or(0.)];
            let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
            let sides=[x(start),x(start+duration)];
            if point[1]>top+CLIP_MARGIN*self.vertical_zoom+10. && ((point[0]-sides[0]).abs()<=7. || (point[0]-sides[1]).abs()<=7.) {
                let edge=if (point[0]-sides[0]).abs()<=(point[0]-sides[1]).abs(){0}else{1};
                self.trim_drag=Some(TrimDrag{stretch:self.warp_tools && input.alt && edge==1,id,revision:self.revision.unwrap(),edge,start,duration,origin:point[0],fraction:edge as f64,canvas:rect});
                self.plugin_press=None;self.plugin_click=None;return actions;
            }
            let handles=[x(start+values[0]),x(start+duration-values[1])];
            let edge=if (point[0]-handles[0]).abs()<=(point[0]-handles[1]).abs(){0}else{1};
            if (point[1]-top-CLIP_MARGIN*self.vertical_zoom).abs()<=6.&&(point[0]-handles[edge]).abs()<=6. {
                self.fade_drag=Some(FadeDrag{id,revision:self.revision.unwrap(),edge,start,duration,values,canvas:rect});return actions;
            }
            self.drag=Some(Drag{id,revision:self.revision.unwrap(),origin_x:point[0],origin_y:point[1],click_moved:false,original_start:start,duration,preview_start:start,seconds_per_point:self.seconds_per_width/body.width,moved:false,target_row:None,free_lane:Some(c["lane"].as_f64().unwrap_or(0.)),canvas:rect});
            return actions;
        }
        let Some(row) = row else {
            self.selected_clip = None;

            return actions;
        };
        let id = self.tracks[row]["id"].as_str().unwrap().to_owned();
        if handle_hit {
            let press=self.plugin_press.take();let click=self.plugin_click.take();
            self.select_track(&id);
            self.plugin_press=press;self.plugin_click=click;
            self.pointer_capture = true;
            self.track_drag = Some(TrackDrag {
                id: id.clone(),
                revision: self.revision.unwrap(),
                origin_y: point[1],
                origin_x:point[0],original_height:self.height(row)/self.vertical_zoom,last_x:point[0],last_time:now,edge_direction:0.,resize:false,
                original_index: row,
                preview_index: row,
                moved: false,
                canvas: rect,
            });
        } else {
            if let Some(index) = self.hit_clip(row, point, rect) {
                let clip = &self.clips[index];
                let id = clip["id"].as_str().unwrap().to_owned();
                let start = clip["start_seconds"].as_f64().unwrap();
                self.selected_track = Some(clip["track"].as_str().unwrap().into());
                self.selected_clip = Some(id.clone());
                let duration=clip["duration_seconds"].as_f64().unwrap();
                let left=body.left+(start-self.start_seconds)/self.seconds_per_width*body.width;
                let right=left+duration/self.seconds_per_width*body.width;
                let top=body.top+self.row_top(row)+CLIP_MARGIN;
                if clip["kind"]=="cc" {
                    let top=body.top+self.row_top(row)+CLIP_MARGIN+10.+clip["cc_display_offset"].as_f64().unwrap_or(0.);
                    let height=(self.height(row)-2.*CLIP_MARGIN-10.).max(1.);
                    if point[1]>=top-9. {
                        let mut draft=clip.clone();
                        if !draft["points"].is_array(){draft["points"]=json!([]);}
                        let points=draft["points"].as_array_mut().unwrap();
                        let nearest=points.iter().enumerate().filter_map(|(i,p)|{
                            let x=body.left+(start+p["offset_seconds"].as_f64()? - self.start_seconds)/self.seconds_per_width*body.width;
                            let y=top+height*(1.-p["value"].as_f64()?);
                            let distance=(x-point[0]).hypot(y-point[1]).min((x-point[0]).hypot(y-6.-point[1]));
                            (distance<=10.).then_some((i,distance))
                        }).min_by(|a,b|a.1.total_cmp(&b.1)).map(|p|p.0);
                        let add=!input.alt && point[1]>=top && self.last_clip_click.as_ref().is_some_and(|last|
                            last.id==id && now>=last.time && now-last.time<0.35 &&
                            (point[0]-last.point[0]).hypot(point[1]-last.point[1])<=5.);
                        if nearest.is_some() || add {
                        self.plugin_press=None;self.plugin_click=None;self.last_clip_click=None;
                        self.selected_clips.clear();
                        if input.alt {
                            if let Some(i)=nearest {points.remove(i);if draft["cc_owner"].is_string(){draft["track"]=draft["cc_owner"].clone();}draft["document_revision"]=json!(self.revision.unwrap());
                                actions.push(Action::Document{hook:"WorkstationDataSystem.PutClip",request:draft});}
                            self.pointer_capture=false;return actions;
                        }
                        let index=if let Some(i)=nearest{i}else{
                            if points.len()>=2048{self.notice=Some("CC clip point limit reached.".into());self.pointer_capture=false;return actions;}
                            points.push(json!({"offset_seconds":(self.time_at(point[0],rect)-start).clamp(0.,clip["duration_seconds"].as_f64().unwrap()),"value":(1.-(point[1]-top)/height).clamp(0.,1.)}));points.len()-1
                        };
                        let grab_offset=if nearest.is_some(){
                            let p=&draft["points"][index];
                            let x=body.left+(start+p["offset_seconds"].as_f64().unwrap()-self.start_seconds)/self.seconds_per_width*body.width;
                            let y=top+height*(1.-p["value"].as_f64().unwrap());
                            [point[0]-x,point[1]-y]
                        }else{[0.,0.]};
                        self.cc_selected=Some((id,draft["points"][index].clone()));
                        self.cc_drag=Some(CcDrag{origin:point,moved:nearest.is_none(),clip:draft,index,revision:self.revision.unwrap(),canvas:rect,top,height,grab_offset});return actions;
                        }
                    }
                }
                // Keep the upper fade handles available; the side face trims.
                if (clip["kind"]=="meter" || point[1]>top+10.) && ((point[0]-left).abs()<=7. || (point[0]-right).abs()<=7.) {
                    let edge=if (point[0]-left).abs()<=(point[0]-right).abs(){0}else{1};
                    self.trim_drag=Some(TrimDrag{stretch:input.alt && edge==1 && (self.warp_tools || clip["kind"]=="midi"),id,revision:self.revision.unwrap(),edge,start,duration,origin:point[0],fraction:edge as f64,canvas:rect});
                    self.plugin_press=None;self.plugin_click=None;return actions;
                }
                if clip["kind"]=="audio" {
                    if input.alt {
                        let parent=clip["comp_parent"].as_str().or(clip["track"].as_str()).unwrap();
                        actions.push(self.edit("WorkstationDataSystem.AudioPlaylist",json!({"id":parent,"clip_id":id,"action":"split_clip","at_seconds":self.time_at(point[0],rect)})));
                        self.pointer_capture=false;return actions;
                    }
                    let duration=clip["duration_seconds"].as_f64().unwrap();
                    let values=[clip["fade_in_seconds"].as_f64().unwrap_or(0.),clip["fade_out_seconds"].as_f64().unwrap_or(0.)];
                    let top=body.top+self.row_top(row)+CLIP_MARGIN;
                    let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
                    let handles=[x(start+values[0]),x(start+duration-values[1])];
                    if (point[1]-top).abs()<=9. {
                        let edge=if (point[0]-handles[0]).abs()<=(point[0]-handles[1]).abs(){0}else{1};
                        if (point[0]-handles[edge]).abs()<=9. {
                            self.fade_drag=Some(FadeDrag{id,revision:self.revision.unwrap(),edge,start,duration,values,canvas:rect});return actions;
                        }
                    }
                }
                if clip["kind"]=="audio" {
                    let y=point[1]-(body.top+self.row_top(row)+CLIP_MARGIN);
                    let height=self.height(row)-2.*CLIP_MARGIN;
                    let lip=12f64.min(height*0.25);
                    if y>lip && y<height-lip {
                        self.begin_marquee(point,rect);self.selected_clip=Some(id);
                        return actions;
                    }
                }
                self.drag = Some(Drag {
                    id,
                    revision: self.revision.unwrap(),
                    origin_x: point[0],
                    origin_y: point[1],
                    click_moved:false,
                    original_start: start,
                    duration: clip["duration_seconds"].as_f64().unwrap(),
                    preview_start: start,
                    seconds_per_point: self.seconds_per_width / body.width,
                    moved: false,
                    target_row:Some(row),free_lane:None,
                    canvas: rect,
                });
            } else {
                self.selected_track = Some(id);
                self.selected_clip = None;
                // Existing tape/handle/ruler picking wins. Only the empty lane
                // body (within its current tape body) starts Cardinal range selection.
                let local_y=point[1]-rect.top-RULER_HEIGHT-self.row_top(row);
                if (CLIP_MARGIN..self.height(row)-CLIP_MARGIN).contains(&local_y){
                    let raw=self.time_at(point[0],rect).clamp(-MAX_SECONDS,MAX_SECONDS);
                    let snapped=super::meter_track::snap(&self.clips,raw,self.seconds_per_width/body.width,None);
                    let anchor=if input.command{self.playhead.unwrap_or(self.timeline_zero_seconds)}else{snapped};
                    self.range=Some(TimeRange{anchor,end:if input.command{raw}else{snapped},first:row,last:row,dragging:true});

                }
            }
        }
        actions
    }

    pub(crate) fn status(&self) -> Value {
        let hidden = self
            .last_canvas
            .map_or(0, |rect| self.visible_clip_indices(rect).1);
        json!({"ready":self.ready,"revision":self.revision,
            "selected_track":self.selected_track,"cc_selected":self.cc_selected,"selected_clip":self.selected_clip,"selected_clips":self.selected_clips,"marquee":self.marquee.as_ref().map(|m|(m.origin,m.end)),"cc3d_editor":self.cc3d_editor,
            "gesture_active":self.is_interacting(),"pending_commit":self.pending.is_some() || self.pending_track.is_some(),
            "start_seconds":self.start_seconds,"timeline_zero_seconds":self.timeline_zero_seconds,"seconds_per_width":self.seconds_per_width,
            "timeline_bars":self.last_canvas.map(|canvas|self.bar_presentation(canvas)),
            "scroll_tracks":self.layout_scroll(),"hidden_clip_count":hidden,"notice":self.display_notice(hidden),
            "range":self.range.as_ref().map(|r|json!({"start_seconds":r.anchor.min(r.end),"end_seconds":r.anchor.max(r.end),"first_track":self.tracks[r.first]["id"],"last_track":self.tracks[r.last]["id"],"dragging":r.dragging}))})
    }

    #[cfg(any(target_os = "ios", test))]
    pub(crate) fn desktop_insert_surface(&self, canvas: Rect, plugins: &Value) -> Value {
        if plugins["desktop_host_required"] != true || !self.ready || !valid_rect(canvas) {
            return Value::Null;
        }
        let mut unavailable = BTreeMap::<&str, (bool, bool)>::new();
        for row in plugins["inserts"].as_array().into_iter().flatten() {
            if row["available"] == false && row["bypassed"] != true {
                if let Some(track) = row["track"].as_str() {
                    let (playback, preamp) = unavailable.entry(track).or_default();
                    if row["chain"] == "preamp" { *preamp = true } else { *playback = true }
                }
            }
        }
        if unavailable.is_empty() {
            return Value::Null;
        }

        let body = self.clip_body(canvas);
        let scale = super::settings::font_scale();
        let width = (156. * scale).min(body.width - 12.);
        let height = 20. * scale;
        if width < 88. * scale || body.height < height {
            return Value::Null;
        }
        let tracks = self.display_tracks();
        let scroll=self.layout_scroll();
        let count = lane_count(&tracks, scroll, body.height);
        let mut labels = Vec::new();
        let mut faces = Vec::new();
        for (index, track) in tracks.iter().enumerate().skip(scroll).take(count) {
            let Some(&(playback, preamp)) = track["comp_parent"].as_str().or(track["id"].as_str())
                .and_then(|id| unavailable.get(id)) else { continue };
            let playback = playback && track["frozen"] != true;
            if !playback && !preamp {
                continue;
            }
            let top = body.top + lane_top(&tracks, scroll, index);
            let visible_top = top.max(body.top);
            let visible_bottom = (top + lane_height(track)).min(body.top + body.height);
            if visible_bottom - visible_top < height {
                continue;
            }
            let rect = [body.left + body.width - width - 6.,
                visible_top + (visible_bottom - visible_top - height).min(4.), width, height];
            let text = if !playback { "Record FX: offline" } else if width >= 132. * scale {
                "Desktop plug-ins offline"
            } else {
                "Needs desktop"
            };
            faces.push(json!({"rect":rect,"radius":3.,"alpha":0.9,"color":[33.,24.,17.]}));
            labels.push(json!({"rect":rect,"text":text,"size":12.,"center":true,"color":[255.,222.,171.]}));
        }
        if labels.is_empty() {
            Value::Null
        } else {
            json!({"clip":[body.left,body.top,body.width,body.height],"labels":labels,"browser_faces":faces})
        }
    }

    fn warp_bounds(&self,c:&Value,canvas:Rect)->Option<(f64,f64,f64,f64)>{
        let body=self.clip_body(canvas);let start=self.displayed_clip_start(c);let duration=c["duration_seconds"].as_f64()?;
        let (top,height)=if c["track"]==""{self.free_bounds(c,canvas)}else{let row=self.tracks.iter().position(|t|t["id"]==c["track"])?;(body.top+self.row_top(row),self.height(row))};
        let margin=if c["track"]==""{CLIP_MARGIN*self.vertical_zoom}else{CLIP_MARGIN};
        Some((body.left+(start-self.start_seconds)/self.seconds_per_width*body.width,top+margin,duration/self.seconds_per_width*body.width,height-2.*margin))
    }
    pub(crate) fn warp_surface(&self,canvas:Rect,punch:&Value)->Value{
        if !self.ready||!valid_rect(canvas){return Value::Null;}
        let body=self.clip_body(canvas);let mut faces=Vec::new();let mut labels=Vec::new();
        // The selected range and the armed recording range are independent.
        // Use the timeline transform for both edges and clip at the viewport,
        // without intercepting clicks or drawing a false edge while panning.
        if let (Some(start),Some(end))=(punch[0].as_f64(),punch[1].as_f64()) {
            let [a,b]=[start,end].map(|t|body.left+(t-self.start_seconds)*body.width/self.seconds_per_width);
            let left=a.max(body.left);
            let right=b.min(body.left+body.width);
            if right>left {
                faces.push(json!({"rect":[left,body.top,right-left,body.height],"color":[255,50,58],"alpha":0.065,"radius":0.}));
                faces.push(json!({"rect":[left,body.top,right-left,2.],"color":[255,65,65],"alpha":0.98,"radius":0.}));
            }
            let mut previous_end=body.left;
            for (x,name,label_x) in [(a,"IN",a-34.),(b,"OUT",b+2.)] {
                if x<body.left || x>body.left+body.width {continue;}
                faces.push(json!({"rect":[x-1.,body.top,2.,body.height],"color":[255,70,70],"alpha":0.95,"radius":0.}));
                let label_x=label_x.min(body.left+body.width-32.).max(previous_end);
                if body.height>=36. && label_x+32.<=body.left+body.width {
                    faces.push(json!({"rect":[label_x,body.top+20.,32.,16.],"color":[164,18,32],"alpha":0.98,"radius":2.}));
                    labels.push(json!({"text":name,"rect":[label_x,body.top+20.,32.,16.],"color":[255,255,255],"size":11.,"center":true}));
                    previous_end=label_x+34.;
                }
            }
            // Keep punch discoverable even after scrolling both ends out of
            // view. No false in/out lines at the edges of the viewport.
            if labels.is_empty() && body.width>=74. && body.height>=36. {
                let (x,text)=if a>body.left+body.width {(body.left+body.width-72.,"PUNCH >")}
                    else if b<body.left {(body.left+2.,"< PUNCH")}
                    else {(body.left+2.,"PUNCH")};
                let badge=[x,body.top+20.,70.,16.];
                faces.push(json!({"rect":badge,"color":[164,18,32],"alpha":0.98,"radius":2.}));
                labels.push(json!({"text":text,"rect":badge,"color":[255,255,255],"size":11.,"center":true}));
            }
        }
        let mut next_label=body.left;
        for (i,t) in self.markers.iter().enumerate(){
            let x=body.left+(t-self.start_seconds)*body.width/self.seconds_per_width;
            if x<body.left||x>=body.left+body.width{continue}
            faces.push(json!({"rect":[x,body.top,1.,body.height],"color":[255,194,71],"alpha":0.62,"radius":0.}));
            if labels.len()<256 && x>=next_label&&x+40.<body.left+body.width{
                faces.push(json!({"rect":[x,body.top,38.,18.],"color":[255,194,71],"alpha":0.95,"radius":2.}));
                labels.push(json!({"text":format!("M{}",i+1),"rect":[x,body.top,38.,18.],"color":[30,23,12],"size":11.,"center":true}));
                next_label=x+41.;
            }
        }
        for index in self.visible_clip_indices(canvas).0 {
            let c=&self.clips[index];if c["kind"]!="audio"{continue;}
            let entry=self.warp_drag.as_ref().filter(|d|c["id"]==d.id).map_or(&c["warp"],|d|&d.entry);
            if !self.warp_tools || entry["clip_local"]!=true{continue;}
            let Some((left,top,width,height))=self.warp_bounds(c,canvas)else{continue;};if width<=0.||height<=0.{continue;}
            let x0=left.max(body.left);let x1=(left+width).min(body.left+body.width);let y0=top.max(body.top);let y1=(top+height).min(body.top+body.height);
            if x1<=x0||y1<=y0{continue;}
            let duration=c["duration_seconds"].as_f64().unwrap();let lo=(x0-left)/width*duration;let hi=(x1-left)/width*duration;
            for (time,beat) in super::warp_grid::lines(entry,lo,hi,x1-x0){
                if faces.len()>=8000{break;}
                let x=left+time/duration*width;
                faces.push(json!({"rect":[x,y0,if beat==0{1.7}else{0.8},y1-y0],"radius":0.,"alpha":if beat==0{0.85}else{0.24},"color":[167.,218.,242.]}));
                if beat==0&&labels.len()<128&&x+45.<x1{labels.push(json!({"text":"1","rect":[x+3.,y1-14.,20.,12.],"size":10.,"color":[220.,243.,255.],"center":false}));}
            }
            if entry["enabled"]==true {
                if let Some(markers)=entry["markers"].as_array(){for (i,m) in markers.iter().enumerate(){
                    let Some(t)=m["destination_seconds"].as_f64()else{continue;};let x=left+t/duration*width;
                    if x<x0+6.||x>x1-6.||top+22.>y1||faces.len()>=8000{continue;}
                    let selected=self.warp_drag.as_ref().is_some_and(|d|c["id"]==d.id&&d.index==i);
                    faces.push(json!({"rect":[x-6.,top+10.,12.,12.],"radius":0.,"alpha":if i==0||i+1==markers.len(){0.45}else{1.},"color":if selected{[255.,255.,255.]}else{[244.,195.,88.]},"chevron":true}));
                }}
            }
        }
        if faces.is_empty(){Value::Null}else{json!({"clip":[body.left,body.top,body.width,body.height],"browser_faces":faces,"labels":labels})}
    }
    /// Clear treatment belongs only to existing track rows, beneath clips.
    /// Empty timeline space has no wash, container border or rounded frame.
    pub(crate) fn lane_glass_surface(&self,canvas:Rect)->Value{
        if !self.ready||!valid_rect(canvas){return Value::Null;}
        let body=self.clip_body(canvas);let mut faces=Vec::new();
        for (y,height) in self.lane_geometry(&self.display_tracks()).into_iter().skip(self.layout_scroll()){
            let top=(body.top+y).max(body.top);
            let bottom=(body.top+y+height).min(body.top+body.height);
            if bottom<=top{continue;}
            faces.push(json!({"rect":[body.left,top,body.width,bottom-top],"color":[230.,247.,255.],"alpha":20./255.,"radius":0.}));
            faces.push(json!({"rect":[body.left,bottom-0.5,body.width,0.5],"color":[255.,255.,255.],"alpha":65./255.,"radius":0.}));
        }
        if faces.is_empty(){Value::Null}else{json!({"clip":[body.left,body.top,body.width,body.height],"browser_faces":faces,"labels":[]})}
    }

    #[cfg(test)]
    fn range_overlay(&self,canvas:Rect)->Value{
        self.range_overlay_with_ribbons(canvas,false)
    }
    pub(crate) fn range_overlay_with_ribbons(&self,canvas:Rect,shared_path:bool)->Value{
        let mut overlay=self.selection_overlay(canvas);
        if self.clips.is_empty()||!valid_rect(canvas)||!self.ready{return overlay;}
        let body=self.clip_body(canvas);let mut fades=Vec::new();
        let tracks=self.display_tracks();
        let visible=self.visible_in(canvas,&tracks).0;
        if visible.is_empty(){return overlay;}
        let lanes=self.lane_geometry(&tracks);
        let fade_color=super::cardinal_theme::indicator_color(3).unwrap_or([1.,40./255.,48./255.,1.]);
        for &index in &visible {
            let c=&self.clips[index];if c["read_only"]==true||c["kind"]!="audio"{continue;}
            let bounds=if c["track"]=="" {self.free_bounds(c,canvas)}else{let Some(row)=self.tracks.iter().position(|t|t["id"]==c["track"])else{continue;};(body.top+lanes[row].0,lanes[row].1)};
            let start=self.displayed_clip_start(c);let duration=c["duration_seconds"].as_f64().unwrap();
            let mut values=[c["fade_in_seconds"].as_f64().unwrap_or(0.),c["fade_out_seconds"].as_f64().unwrap_or(0.)];
            if let Some(d)=self.fade_drag.as_ref().filter(|d|c["id"]==d.id){values=d.values;}
            let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
            let margin=if c["track"]==""{CLIP_MARGIN*self.vertical_zoom}else{CLIP_MARGIN};let top=bounds.0+margin;
            let left=x(start).max(body.left);let right=x(start+duration).min(body.left+body.width);
            if right<=left{continue;}
            let h=bounds.1-2.*margin;
            let handles=[x(start+values[0]),x(start+duration-values[1])];
            let mut points=Vec::new();
            if values!=[0.,0.] {
                // Include fade knees exactly, then sample overlapping ramps.
                let mut times=(0..=32).map(|i|duration*i as f64/32.).collect::<Vec<_>>();
                times.extend([values[0],duration-values[1]]);times.sort_by(f64::total_cmp);
                for t in times {let a=if values[0]>0.{(t/values[0]).min(1.)}else{1.};let b=if values[1]>0.{((duration-t)/values[1]).min(1.)}else{1.};
                    points.push(json!([x(start+t).clamp(-32768.,32768.),top+h*(1.-super::clip_fades::shaped(a,b,c["clip_style"]["curve"].as_u64().unwrap_or(0) as u8,c["clip_style"]["out_curve"].as_u64().map(|v|v as u8))as f64)]));}
            }
            fades.push(json!({"color":[fade_color[0],fade_color[1],fade_color[2]],"line_width":1.,"clip":[left,top,right-left,h],"points":points,"handles":handles.into_iter().filter(|x|*x>=left&&*x<=right).map(|x|json!([x,top])).collect::<Vec<_>>()}));
        }
        for &index in &visible {
            let original=&self.clips[index];if original["kind"]!="cc"{continue;}
            let c=self.cc_drag.as_ref().filter(|d|d.clip["id"]==original["id"]).map_or(original,|d|&d.clip);
            let Some(row)=self.tracks.iter().position(|t|t["id"]==c["track"])else{continue;};
            let start=self.displayed_clip_start(c);let duration=c["duration_seconds"].as_f64().unwrap();
            let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
            let left=x(start).max(body.left);let right=x(start+duration).min(body.left+body.width);if right<=left{continue;}
            let top=body.top+lanes[row].0+CLIP_MARGIN+10.+c["cc_display_offset"].as_f64().unwrap_or(0.);let h=(lanes[row].1-2.*CLIP_MARGIN-10.).max(1.);
            let mut values=c["points"].as_array().into_iter().flatten().collect::<Vec<_>>();
            values.sort_by(|a,b|a["offset_seconds"].as_f64().unwrap().total_cmp(&b["offset_seconds"].as_f64().unwrap()));
            let first=values.first().and_then(|p|p["value"].as_f64()).unwrap_or(0.5);
            let last=values.last().and_then(|p|p["value"].as_f64()).unwrap_or(0.5);
            let mut points=Vec::with_capacity(values.len()+2);
            points.push([x(start).clamp(-32768.,32768.),top+h*(1.-first)]);
            points.extend(values.iter().map(|p|[x(start+p["offset_seconds"].as_f64().unwrap()).clamp(-32768.,32768.),top+h*(1.-p["value"].as_f64().unwrap())]));
            let handles=points[1..].iter().copied().filter(|p|p[0]>=left&&p[0]<=right).collect::<Vec<_>>();
            points.push([x(start+duration).clamp(-32768.,32768.),top+h*(1.-last)]);
            let ribbon=!c["cc_color"].is_array();
            let width=if ribbon{1.5}else{c["cc_line_width"].as_f64().unwrap_or(10.5)};
            let varispeed=self.tracks[row]["cc_target_lane"]["kind"]=="varispeed";
            let colors=&super::cc_comp::COLORS;
            let offset=|i:usize|(i as f64-3.)*1.5;
            // Keep the segment crossing each clip boundary, a neighbor for each
            // Hermite tangent and a margin for the widest stroke's round caps.
            let bleed=width*0.5+6.;
            let lo=points.partition_point(|p|p[0]<left-bleed).saturating_sub(2);
            let hi=(points.partition_point(|p|p[0]<=right+bleed)+2).min(points.len());
            let points=&points[lo..hi];
            if shared_path && ribbon && !varispeed {
                // Every band is a translation of the same curve. Keep offsets
                // and colors in the shared presentation, handles on the center.
                fades.push(super::automation_workspace::ribbon(points,&handles,[left,top,right-left,h]));
            } else {
                for band in 0..if ribbon{colors.len()}else{1}{
                    let color=if ribbon{json!(colors[band])}else{c["cc_color"].clone()};
                    let dy=if ribbon{offset(band)}else{0.};
                    let band_points=points.iter().map(|p|[p[0],p[1]+dy]).collect::<Vec<_>>();
                    let curves=super::cc_comp::display_curves(&band_points);
                    fades.push(json!({"varispeed":varispeed,"kind":"cc","color":color,"line_width":width,"clip":[left,top,right-left,h],"points":band_points,"curves":curves,"handles":if band==0{&handles[..]}else{&[]}}));
                }
            }
            if let Some((_,p))=self.cc_selected.as_ref().filter(|(id,p)|c["id"]==*id && self.selected_clip.as_ref()==Some(id) && values.contains(&p)) {
                let px=x(start+p["offset_seconds"].as_f64().unwrap());
                let py=top+h*(1.-p["value"].as_f64().unwrap());
                if px>=left && px<=right {
                    let marker=[[px-4.,py],[px+4.,py]];
                    fades.push(json!({"kind":"cc","color":[1.,1.,1.,1.],"line_width":6.,"clip":[left,top-4.,right-left,h+8.],"points":marker,"curves":super::cc_comp::display_curves(&marker),"handles":[]}));
                }
            }
        }
        for &index in &visible {
            let c=&self.clips[index];if c["kind"]!="cc3d"{continue;}
            let Some(row)=self.tracks.iter().position(|t|t["id"]==c["track"])else{continue;};
            let duration=c["duration_seconds"].as_f64().unwrap_or(4.);
            let Ok(generator)=super::automation_3d::parse(&c["generator"],duration)else{continue;};
            let start=self.displayed_clip_start(c);
            let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
            let left=x(start).max(body.left);let right=x(start+duration).min(body.left+body.width);if right<=left{continue;}
            let top=body.top+lanes[row].0+CLIP_MARGIN+6.;let h=(lanes[row].1-2.*CLIP_MARGIN-6.).max(1.);
            let mesh=cc3d_mesh(&generator,duration,[x(start),top,x(start+duration)-x(start),h]);
            fades.push(json!({"kind":"cc3d","clip":[left,top,right-left,h],"mesh":mesh}));
        }
        for &index in &visible {
            let c=&self.clips[index];if c["kind"]!="meter"{continue;}
            let Some(row)=self.tracks.iter().position(|t|t["id"]==c["track"])else{continue;};
            let mut start=self.displayed_clip_start(c);let mut duration=c["duration_seconds"].as_f64().unwrap();
            if let Some(d)=self.trim_drag.as_ref().filter(|d|c["id"]==d.id){let a=if d.edge==0{d.fraction}else{0.};let b=if d.edge==1{d.fraction}else{1.};start+=duration*a;duration*=b-a;}
            let x=|t:f64|body.left+(t-self.start_seconds)/self.seconds_per_width*body.width;
            let left=x(start).max(body.left);let right=x(start+duration).min(body.left+body.width);if right<=left{continue;}
            let top=body.top+lanes[row].0+CLIP_MARGIN+6.;let h=(lanes[row].1-2.*CLIP_MARGIN-6.).max(1.);
            fades.push(super::meter_track::overlay(c,start,duration,[left,top,right-left,h],x(start),body.width/self.seconds_per_width));
        }
        if !fades.is_empty(){if overlay.is_null(){overlay=json!({});}overlay["fades"]=Value::Array(fades);}
        overlay
    }
    fn selection_overlay(&self,canvas:Rect)->Value{
        if let Some(m)=&self.marquee{return json!({"rect":[m.origin[0].min(m.end[0]),m.origin[1].min(m.end[1]),(m.end[0]-m.origin[0]).abs(),(m.end[1]-m.origin[1]).abs()],"holes":[]});}
        let Some(r)=&self.range else{return Value::Null;};
        if !valid_rect(canvas)||r.anchor==r.end||self.tracks.is_empty(){return Value::Null;}
        let body=self.clip_body(canvas);let row0=r.first.min(r.last);let row1=r.first.max(r.last);
        // Free lanes are positioned independently of document order. Build the
        // selected vertical extent from their visible positions instead of
        // treating scroll_tracks as a contiguous packed-row window.
        let visible=(row0..=row1.min(self.tracks.len().saturating_sub(1)))
            .filter(|row|{
                let top=self.row_top(*row);
                top+self.height(*row)>0.&&top<body.height
            })
            .collect::<Vec<_>>();
        let (Some(first),Some(last))=(visible.iter().min().copied(),visible.iter().max().copied()) else{return Value::Null;};
        let x=|t:f64|(body.left+(t-self.start_seconds)/self.seconds_per_width*body.width).clamp(body.left,body.left+body.width);
        let left=x(r.anchor.min(r.end));let right=x(r.anchor.max(r.end));if right<=left{return Value::Null;}
        let top=(body.top+visible.iter().map(|row|self.row_top(*row)).fold(f64::INFINITY,f64::min)+CLIP_MARGIN).max(body.top);
        let bottom=(body.top+visible.iter().map(|row|self.row_top(*row)+self.height(*row)).fold(f64::NEG_INFINITY,f64::max)-CLIP_MARGIN).min(body.top+body.height);
        let mut holes=Vec::new();
        for index in self.visible_clip_indices(canvas).0{let c=&self.clips[index];let Some(row)=self.tracks.iter().position(|t|t["id"]==c["track"])else{continue;};
            if row<first||row>last{continue;}
            if c["kind"]=="audio" && self.selected_clip.as_deref()==c["id"].as_str(){continue;}
            let start=self.displayed_clip_start(c);let l=x(start);let end=x(start+c["duration_seconds"].as_f64().unwrap()).max(l+MIN_CLIP_WIDTH).min(body.left+body.width);
            holes.push(json!([l,body.top+self.row_top(row)+CLIP_MARGIN,end-l,self.height(row)-2.*CLIP_MARGIN]));
        }
        if let Some(t)=self.playhead.filter(|t|*t>=self.start_seconds&&*t<=self.start_seconds+self.seconds_per_width){
            // Keep the live foreground playhead readable through the range.
            holes.push(json!([x(t)-2.,top,4.,bottom-top]));
        }
        json!({"rect":[left,top,right-left,bottom-top],"holes":holes})
    }
    pub(crate) fn presentation_key(&self,canvas:Rect,playhead_seconds:Option<f64>)->PresentationKey {
        let preview=self.drag.as_ref().or(self.pending.as_ref());
        let track_preview=self.track_drag.as_ref().or(self.pending_track.as_ref());
        PresentationKey {document:self.presentation_document.clone(),state:json!({
            "canvas":[canvas.left,canvas.top,canvas.width,canvas.height],
            "revision":self.revision,"ready":self.ready,
            "start_seconds":self.start_seconds,"timeline_zero_seconds":self.timeline_zero_seconds,"seconds_per_width":self.seconds_per_width,
            "bar_body":[self.clip_body(canvas).left,self.clip_body(canvas).top,self.clip_body(canvas).width,self.clip_body(canvas).height],"timeline_bars":self.bar_presentation(canvas),
            "input_monitoring_visible":self.input_monitoring_visible,"lane_recording":self.lane_recording,"lane_record_tracks":self.lane_record_tracks,"lane_controls":self.lane_controls,"lane_fader":self.lane_fader.as_ref().map(|d|(&d.0,d.1,self.previous.pointer)),"lane_layout":self.lane_layout,"free_tops":self.free_tops,"lane_heights":self.heights,"scroll_tracks":self.scroll_tracks,"selected_track":self.selected_track,
            "cc_selected":self.cc_selected,"selected_clip":self.selected_clip,"selected_clips":self.selected_clips,"marquee":self.marquee.as_ref().map(|m|(m.origin,m.end)),"warp_preview":self.warp_drag.as_ref().map(|d|(&d.id,&d.entry)),"cc3d_editor":self.cc3d_editor,"notice":self.notice,"trim_preview":self.trim_drag.as_ref().map(|d|(&d.id,d.edge,d.fraction)),
            "playhead_seconds":playhead_seconds.filter(|t|t.is_finite()&&*t>=0.),
            "vertical_view":[self.vertical_zoom,self.vertical_origin()],"vertical_rail":self.vertical_rail.map(|r|[r.left,r.top,r.width,r.height]),"clip_preview":preview.map(|d|(&d.id,d.preview_start,d.moved,d.target_row,d.free_lane)),
            "track_preview":track_preview.map(|d|(&d.id,d.original_index,d.preview_index,d.moved))
        })}
    }

    pub(crate) fn presentation(
        &self,
        canvas: Rect,
        playhead_seconds: Option<f64>,
        browser: Value,
    ) -> Value {
        let preview = self.drag.as_ref().or(self.pending.as_ref());
        let track_preview = self.track_drag.as_ref().or(self.pending_track.as_ref());
        let mut tracks = self.display_tracks();
        if let Some((id,offset,_,_,_))=&self.lane_fader {
            if let (Some(row),Some(p))=(tracks.iter().position(|t|t["id"]==*id),self.previous.pointer) {
                let y=canvas.top+RULER_HEIGHT+self.row_top(row)+4.;
                tracks[row]["gain"]=json!(super::timeline_controls::drag_gain(p[1]-offset,y,self.height(row)-8.));
            }
        }
        let (visible, hidden) = self.visible_clip_indices(canvas);
        let mut clips = visible
            .into_iter()
            .map(|index| self.clips[index].clone())
            .collect::<Vec<_>>();
        if let Some(drag) = preview {
            if let Some(clip) = clips.iter_mut().find(|c| c["id"] == drag.id) {
                clip["start_seconds"] = json!(drag.preview_start);
                clip["preview"] = json!(drag.moved);
                if let Some(row)=drag.target_row {clip["track"]=self.tracks[row]["id"].clone();clip["trackless"]=json!(false);}else if let Some(lane)=drag.free_lane{clip["lane"]=json!(lane);}
            }
        }
        if let Some(d)=&self.trim_drag {
            if let Some(c)=clips.iter_mut().find(|c|c["id"]==d.id){
                let a=if d.edge==0{d.fraction}else{0.};let b=if d.edge==1{d.fraction}else{1.};
                c["start_seconds"]=json!(d.start+d.duration*a);c["duration_seconds"]=json!(d.duration*(b-a));c["preview"]=json!(true);
                if let Some(offset)=c["source_offset_seconds"].as_f64(){c["source_offset_seconds"]=json!(offset+d.duration*a);}
            }
        }
        for clip in &mut clips {super::clip_editing::display_notes(clip,self.start_seconds,self.start_seconds+self.seconds_per_width);if clip["track"]=="" {let (y,h)=self.free_bounds(clip,canvas);clip["free_top"]=json!(y);clip["free_height"]=json!(h);}
        if let Some(detail)=clip["id"].as_str().and_then(|id|self.waveform_details.get(id)){
            clip["clip_spectrogram"]=detail["spectrogram"].clone();
            clip["waveform_detail"]=detail["stereo_waveform"].clone();
            clip["fft_waveform"]=detail["fft_waveform"].clone();
            clip["pcm_rgb_waveform"]=detail["pcm_rgb_waveform"].clone();
            clip["pcm_rgb_smooth"]=detail["pcm_rgb_smooth"].clone();
            clip["waveform_view"]=detail["wave_view"].clone();
            let entry=self.warp_drag.as_ref().filter(|d|clip["id"]==d.id).map_or(&clip["warp"],|d|&d.entry).clone();
            if entry["enabled"]==true {
                let source_view=[detail["wave_view"][0].as_f64().unwrap_or(0.),detail["wave_view"][1].as_f64().unwrap_or(1.)];
                let view=[detail["timeline_view"][0].as_f64().unwrap_or(0.),detail["timeline_view"][1].as_f64().unwrap_or(1.)];
                let duration=clip["duration_seconds"].as_f64().unwrap_or(1.);
                for key in ["fft_waveform","pcm_rgb_waveform","waveform_detail"]{clip[key]=super::warp_grid::remap_wave(&entry,&clip[key],source_view,view,duration);}
                clip["waveform_view"]=json!(view);
            }
        }}
        json!({"canvas":{"left":canvas.left,"top":canvas.top,"width":canvas.width,"height":canvas.height},
            "revision":self.revision,"start_seconds":self.start_seconds,"timeline_zero_seconds":self.timeline_zero_seconds,"seconds_per_width":self.seconds_per_width,
            "bar_body":[self.clip_body(canvas).left,self.clip_body(canvas).top,self.clip_body(canvas).width,self.clip_body(canvas).height],"timeline_bars":self.bar_presentation(canvas),
            "input_monitoring_visible":self.input_monitoring_visible,"lane_recording":self.lane_recording,"lane_record_tracks":self.lane_record_tracks,"lane_controls":self.lane_controls,"lane_fader":self.lane_fader.as_ref().map(|d|(&d.0,d.1,self.previous.pointer)),"lane_layout":self.lane_layout,"free_tops":self.free_tops,"lane_heights":self.heights,"scroll_tracks":self.layout_scroll(),"selected_track":self.selected_track,"cc_selected":self.cc_selected,"selected_clip":self.selected_clip,"selected_clips":self.selected_clips,"marquee":self.marquee.as_ref().map(|m|(m.origin,m.end)),
            "tracks":tracks,"clips":clips,"playhead_seconds":playhead_seconds.filter(|t| t.is_finite() && *t >= 0.),
            "preview_clip":preview.filter(|d| d.moved).map(|d| &d.id),
            "preview_track":track_preview.filter(|d| d.moved).map(|d| &d.id),"browser":browser,
            "hidden_clip_count":hidden,"notice":self.display_notice(hidden)})
    }
}

// A projected solid rainbow tube shared by the lane and editor. Fixed vertex
// illumination is inexpensive display content: no scene captures or live optics.
fn cc3d_mesh(generator:&super::automation_3d::Generator,duration:f64,r:[f64;4])->Vec<Value>{
    let count=256usize;let sides=14usize;
    let radius=r[3]*0.31;let tube=(r[3]*0.085).min(9.);
    let center=|u:f64|{
        let angle=generator.evaluate(duration*u).continuous*std::f64::consts::TAU;
        [r[2]*u, -radius*angle.sin(),radius*angle.cos()]
    };
    let normalize=|v:[f64;3]|{let n=(v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt().max(1e-9);[v[0]/n,v[1]/n,v[2]/n]};
    let vertex=|u:f64,side:usize|{
        let c=center(u);let lo=center((u-0.00001).max(0.));let hi=center((u+0.00001).min(1.));
        let tangent=normalize([hi[0]-lo[0],hi[1]-lo[1],hi[2]-lo[2]]);
        let radial=normalize([0.,c[1],c[2]]);
        let cross=normalize([tangent[1]*radial[2]-tangent[2]*radial[1],tangent[2]*radial[0],-tangent[0]*radial[1]]);
        let a=side as f64/sides as f64*std::f64::consts::TAU;
        let n=[radial[0]*a.cos()+cross[0]*a.sin(),radial[1]*a.cos()+cross[1]*a.sin(),radial[2]*a.cos()+cross[2]*a.sin()];
        let v=[c[0]+tube*n[0],c[1]+tube*n[1],c[2]+tube*n[2]];
        // Oblique projection exposes the front/back separation of every coil.
        ([r[0]+v[0]+v[2]*0.48,r[1]+r[3]*0.5+v[1]+v[2]*0.20],v[2],n)
    };
    let mut quads=Vec::with_capacity(count*sides);
    for i in 0..count {for side in 0..sides {
        let a=vertex(i as f64/count as f64,side);let b=vertex((i+1) as f64/count as f64,side);
        let c=vertex((i+1) as f64/count as f64,side+1);let d=vertex(i as f64/count as f64,side+1);
        let n=normalize([a.2[0]+b.2[0]+c.2[0]+d.2[0],a.2[1]+b.2[1]+c.2[1]+d.2[1],a.2[2]+b.2[2]+c.2[2]+d.2[2]]);
        let light=(-0.3*n[0]-0.6*n[1]+0.74*n[2]).max(0.);
        let shade=0.30+0.70*light;let shine=0.3*light.powi(24);
        let color=super::cc_comp::COLORS[side%7].map(|v|255.*(v*shade+shine).min(1.));
        let points=[a.0,b.0,c.0,d.0];
        let x=points.iter().map(|p|p[0]).fold(f64::INFINITY,f64::min);let y=points.iter().map(|p|p[1]).fold(f64::INFINITY,f64::min);
        let right=points.iter().map(|p|p[0]).fold(f64::NEG_INFINITY,f64::max);let bottom=points.iter().map(|p|p[1]).fold(f64::NEG_INFINITY,f64::max);
        quads.push(((a.1+b.1+c.1+d.1)*0.25,json!({"rect":[x,y,right-x,bottom-y],"polygon":points,"color":color,"radius":0.,"alpha":1.})));
    }}
    quads.sort_by(|a,b|a.0.total_cmp(&b.0));quads.into_iter().map(|q|q.1).collect()
}
#[derive(Clone,Copy)]
struct Cc3dControl {key:&'static str,label:&'static str,step:f64,low:f64,high:f64}
const CC3D_CONTROLS:[Cc3dControl;4]=[
    Cc3dControl{key:"position_turns",label:"Position / turns",step:0.125,low:-1e9,high:1e9},
    Cc3dControl{key:"speed_turns_per_second",label:"Speed / turns per second",step:0.125,low:-64.,high:64.},
    Cc3dControl{key:"depth",label:"Depth",step:0.1,low:-16.,high:16.},
    Cc3dControl{key:"offset",label:"Offset",step:0.1,low:-16.,high:16.},
];
struct Cc3dLayout {rect:[f64;4],plot:[f64;4],close:[f64;4],output:[f64;4],rows:Vec<([f64;4],[f64;4],[f64;4])>,ramps:Vec<[f64;4]>,ends:Vec<([f64;4],[f64;4],[f64;4])>,scale:f64}
fn cc3d_layout(canvas:Rect)->Cc3dLayout {
    let body=clip_body(canvas);
    let scale=(body.width/680.).min(body.height/430.).min(1.).max(0.1);
    let w=660.*scale;let h=410.*scale;
    let x=body.left+(body.width-w)*0.5;let y=body.top+(body.height-h)*0.5;
    let r=|a:f64,b:f64,c:f64,d:f64|[x+a*scale,y+b*scale,c*scale,d*scale];
    Cc3dLayout{rect:[x,y,w,h],plot:r(22.,44.,616.,122.),close:r(607.,10.,38.,26.),output:r(22.,345.,616.,26.),
        rows:(0..4).map(|i|(r(22.,190.+i as f64*35.,264.,26.),r(290.,190.+i as f64*35.,30.,26.),r(327.,190.+i as f64*35.,30.,26.))).collect(),
        ramps:(0..4).map(|i|r(368.,190.+i as f64*35.,72.,26.)).collect(),
        ends:(0..4).map(|i|(r(485.,190.+i as f64*35.,100.,26.),r(448.,190.+i as f64*35.,30.,26.),r(592.,190.+i as f64*35.,30.,26.))).collect(),scale}
}

fn in_cc3d_rect(r:[f64;4],p:[f64;2])->bool {p[0]>=r[0]&&p[0]<=r[0]+r[2]&&p[1]>=r[1]&&p[1]<=r[1]+r[3]}
impl Arrangement {
    pub(crate) fn cc3d_editor_open(&self)->bool {self.cc3d_editor.is_some()}
    pub(crate) fn close_cc3d_editor(&mut self) {self.cc3d_editor=None;self.cancel_interaction();}
    fn update_cc3d_editor(&mut self,input:&Input,canvas:Rect,pressed:bool)->Option<Action>{
        let id=self.cc3d_editor.clone()?;
        let Some(original)=self.clips.iter().find(|c|c["id"]==id&&c["kind"]=="cc3d").cloned() else {self.cc3d_editor=None;return None;};
        let p=input.pointer?;let layout=cc3d_layout(canvas);
        if pressed&&in_cc3d_rect(layout.close,p){self.cc3d_editor=None;self.pointer_capture=false;return None;}
        if !pressed&&input.wheel==[0.,0.]{return None;}
        let mut request=original;
        if pressed&&in_cc3d_rect(layout.output,p){
            request["generator"]["output"]=json!(if request["generator"]["output"]=="continuous"{"wrapped"}else{"continuous"});
        }else{
            let mut changed=false;
            for (index,control) in CC3D_CONTROLS.iter().enumerate(){
                let (value,minus,plus)=layout.rows[index];let (end_value,end_minus,end_plus)=layout.ends[index];
                let scalar=request["generator"][control.key].as_f64().unwrap_or(if control.key=="depth"{1.}else{0.});
                let ramp=request["generator"]["controls"][control.key].is_array();
                if pressed&&in_cc3d_rect(layout.ramps[index],p){
                    if ramp {
                        // Preserve the audible start when turning an envelope off.
                        let start=request["generator"]["controls"][control.key].as_array().and_then(|a|a.first()).and_then(|p|p["value"].as_f64()).unwrap_or(scalar);
                        request["generator"][control.key]=json!(start);
                        request["generator"]["controls"].as_object_mut().unwrap().remove(control.key);
                    }else{
                        if !request["generator"]["controls"].is_object(){request["generator"]["controls"]=json!({});}
                        let duration=request["duration_seconds"].as_f64().unwrap_or(4.);
                        request["generator"]["controls"][control.key]=json!([
                            {"offset_seconds":0.,"value":scalar},
                            {"offset_seconds":duration,"value":(scalar+control.step*4.).clamp(control.low,control.high)}]);
                    }
                    changed=true;break;
                }
                let start_direction=if pressed&&in_cc3d_rect(minus,p){-1.}else if pressed&&in_cc3d_rect(plus,p){1.}
                    else if in_cc3d_rect(value,p)&&input.wheel[1]!=0.{-input.wheel[1].signum()}else{0.};
                let end_direction=if ramp&&pressed&&in_cc3d_rect(end_minus,p){-1.}else if ramp&&pressed&&in_cc3d_rect(end_plus,p){1.}
                    else if ramp&&in_cc3d_rect(end_value,p)&&input.wheel[1]!=0.{-input.wheel[1].signum()}else{0.};
                if start_direction==0.&&end_direction==0.{continue;}
                let delta=(start_direction+end_direction)*control.step*if input.shift{0.1}else{1.};
                if ramp {
                    // Keep interior points and timing untouched; start and end
                    // are independently editable even for imported curves.
                    let points=request["generator"]["controls"][control.key].as_array_mut().unwrap();
                    let point=if end_direction!=0.{points.last_mut()}else{points.first_mut()};
                    if let Some(point)=point {let old=point["value"].as_f64().unwrap_or(scalar);point["value"]=json!((old+delta).clamp(control.low,control.high));}
                    if start_direction!=0.{let value=points.first().and_then(|p|p["value"].as_f64()).unwrap_or(scalar);request["generator"][control.key]=json!(value);}
                }else{request["generator"][control.key]=json!((scalar+delta).clamp(control.low,control.high));}
                changed=true;break;
            }
            if !changed{return None;}
        }
        Some(self.edit("WorkstationDataSystem.PutClip",request))
    }
    pub(crate) fn cc3d_editor_surface(&self,canvas:Rect)->Value {
        let Some(c)=self.cc3d_editor.as_deref().and_then(|id|self.clips.iter().find(|c|c["id"]==id&&c["kind"]=="cc3d"))else{return Value::Null;};
        let duration=c["duration_seconds"].as_f64().unwrap_or(4.);
        let Ok(generator)=super::automation_3d::parse(&c["generator"],duration)else{return Value::Null;};
        let l=cc3d_layout(canvas);let s=l.scale;
        let mut labels=Vec::new();let mut faces=Vec::new();
        let label=|rect:[f64;4],text:String,size:f64|json!({"rect":rect,"text":text,"size":size*s,"color":[237,242,247]});
        let face=|rect:[f64;4],color:[f64;3],radius:f64|json!({"rect":rect,"color":color,"radius":radius*s,"alpha":1.});
        faces.push(face(l.rect,[23.,29.,40.],8.));
        faces.push(face(l.plot,[12.,17.,25.],3.));
        labels.push(label([l.rect[0]+22.*s,l.rect[1]+10.*s,380.*s,26.*s],"3D CC — CYCLIC MOTION".into(),16.));
        faces.push(face(l.close,[48.,58.,73.],3.));labels.push(label(l.close,"×".into(),20.));
        faces.extend(cc3d_mesh(&generator,duration,[l.plot[0]+14.*s,l.plot[1]+8.*s,l.plot[2]-28.*s,l.plot[3]-16.*s]));
        labels.push(label([l.rect[0]+22.*s,l.rect[1]+170.*s,338.*s,17.*s],"Start value".into(),11.));
        labels.push(label([l.rect[0]+448.*s,l.rect[1]+170.*s,174.*s,17.*s],"End value".into(),11.));
        for (index,control) in CC3D_CONTROLS.iter().enumerate(){
            let (value,minus,plus)=l.rows[index];let (end_value,end_minus,end_plus)=l.ends[index];
            let scalar=c["generator"][control.key].as_f64().unwrap_or(0.);
            let points=c["generator"]["controls"][control.key].as_array();
            let automated=points.is_some();
            let start=points.and_then(|p|p.first()).and_then(|p|p["value"].as_f64()).unwrap_or(scalar);
            let end=points.and_then(|p|p.last()).and_then(|p|p["value"].as_f64()).unwrap_or(scalar);
            labels.push(label(value,format!("{}: {:.3}",control.label,start),12.));
            for (r,text) in [(minus,"−"),(plus,"+")]{faces.push(face(r,[48.,58.,73.],3.));labels.push(label(r,text.into(),18.));}
            faces.push(face(l.ramps[index],if automated{[53.,92.,98.]}else{[48.,58.,73.]},3.));
            labels.push(label(l.ramps[index],if automated{"RAMP ON"}else{"RAMP OFF"}.into(),10.));
            labels.push(label(end_value,if automated{format!("{:.3}",end)}else{"—".into()},12.));
            for (r,text) in [(end_minus,"−"),(end_plus,"+")]{faces.push(face(r,if automated{[48.,58.,73.]}else{[30.,36.,45.]},3.));labels.push(label(r,text.into(),18.));}
        }
        faces.push(face(l.output,[41.,51.,65.],3.));
        labels.push(label(l.output,format!("Output preference: {}",if c["generator"]["output"]=="continuous"{"continuous turns"}else{"wrapped 0–1"}),13.));
        let cyclic=self.tracks.iter().find(|t|t["id"]==c["track"]).is_some_and(|t|t["cc_continuous_supported"]==true);
        let target=if cyclic && c["generator"]["output"]=="continuous" {"Native cyclic target: continuous turns"}else{"Current target: wrapped 0–1"};
        labels.push(label([l.rect[0]+22.*s,l.rect[1]+382.*s,616.*s,20.*s],format!("{target}. Shift = fine."),11.));
        json!({"clip":l.rect,"labels":labels,"browser_faces":faces})
    }
}

fn next_identity(items: &[Value], prefix: &str) -> String {
    // Among N+1 candidates at least one is absent from an N-item document.
    (1..=items.len() + 1)
        .map(|n| format!("{prefix}-{n}"))
        .find(|id| !items.iter().any(|item| item["id"] == *id))
        .unwrap()
}

pub(crate) fn create_track(snapshot: &Value, kind: &str) -> Result<Action, String> {
    let (revision, tracks, _) = read_snapshot(snapshot)?;
    let label = match kind {
        "audio" => "Audio",
        "midi" => "MIDI",
        "mida" => "Mida",
        "cc" => "CC",
        "cc3d" => "3D CC",
        "varispeed" => "Varispeed",
        "meter" => "Meter",
        _ => return Err("Choose an audio, MIDI or CC track.".into()),
    };
    if tracks.len() >= 64 {
        return Err("The document already has 64 tracks.".into());
    }
    let id = next_identity(&tracks, &format!("arrangement-{kind}"));
    let count = tracks.iter().filter(|t| if kind=="varispeed" {t["cc_target_lane"]["kind"]=="varispeed"}else{t["kind"]==kind}).count() + 1;
    Ok(Action::Document {
        hook: "WorkstationDataSystem.PutTrack",
        request: json!({"document_revision":revision,"id":id,"name":format!("{label} {count}"),"kind":kind}),
    })
}

pub(crate) fn create_track_at(snapshot:&Value,kind:&str,index:usize)->Result<Action,String>{
    if index>snapshot["tracks"].as_array().ok_or("missing track list")?.len(){return Err("Track insertion position changed".into());}
    let mut action=create_track(snapshot,kind)?;
    if let Action::Document{request,..}=&mut action {request["insert_index"]=json!(index);}
    Ok(action)
}

pub(crate) fn create_clip(snapshot: &Value, track: &str, start: f64) -> Result<Action, String> {
    let (revision, tracks, clips) = read_snapshot(snapshot)?;
    let selected = tracks
        .iter()
        .find(|t| t["id"] == track)
        .ok_or("Select a track first.")?;
    if clips.len() >= super::limits::CLIPS {
        return Err("The project clip limit has been reached.".into());
    }
    let mut request = json!({"document_revision":revision,"id":next_identity(&clips,"arrangement-clip"),
        "track":track,"kind":selected["kind"],"start_seconds":start});
    let duration = match selected["kind"].as_str() {
        Some("meter")=>{request["duration_seconds"]=json!(8.);request["meter"]=json!({"numerator":4,"denominator":4});8.},
        Some("midi") => {
            request["bpm"] = json!(120.);
            request["length_quarters"] = json!(16.);
            request["meter"] = json!({"numerator":4,"denominator":4});
            request["notes"] = json!([]);
            if selected["mida"]==true {request["mida_source"]=json!(super::mida::DEFAULT_SOURCE);}
            8.
        }
        Some("cc3d") => {
            request["duration_seconds"]=json!(4.);
            request["generator"]=json!({"position_turns":0.,"speed_turns_per_second":0.25,"depth":1.,"offset":0.,"output":"wrapped"});
            4.
        }
        Some("cc") => {
            request["duration_seconds"] = json!(4.);
            request["points"] = json!([{"offset_seconds":0.,"value":0.5},
                {"offset_seconds":4.,"value":0.5}]);
            4.
        }
        _ => {
            return Err(
                "Audio clips require a decoded source; file import is not connected yet.".into(),
            );
        }
    };
    if !start.is_finite() || start < -MAX_SECONDS || start + duration > MAX_SECONDS {
        return Err("The new clip must fit within the document's 24-hour duration.".into());
    }
    Ok(Action::Document {
        hook: "WorkstationDataSystem.PutClip",
        request,
    })
}

pub(crate) fn create_midi_clip(
    snapshot: &Value,
    track: &str,
    start: f64,
) -> Result<Action, String> {
    if !snapshot["tracks"].as_array().is_some_and(|tracks| {
        tracks
            .iter()
            .any(|t| t["id"] == track && t["kind"] == "midi")
    }) {
        return Err("Select a MIDI lane first.".into());
    }
    create_clip(snapshot, track, start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Value {
        json!({"revision":7,"tracks":[
            {"id":"midi","name":"Piano","kind":"midi","gain":1.,"mute":false,"solo":false},
            {"id":"cc","name":"Automation","kind":"cc","target":null}],
            "clips":[{"id":"clip","track":"midi","kind":"midi","start_seconds":2.,
                "duration_seconds":4.,"bpm":120.,"length_quarters":8.,"notes":[]}]})
    }
    fn rect() -> Rect {
        Rect {
            // Keep an 800 px body at x138 so elapsed-time fixtures stay exact.
            left: 138.,
            top: 20. - (RULER_HEIGHT - 32.),
            width: 800.,
            height: 288. + (RULER_HEIGHT - 32.),
        }
    }
    fn input(x: f64, y: f64, left: bool) -> Input {
        Input {
            pointer: Some([x, y]),
            left,
            ..Input::default()
        }
    }
    #[test]
    fn command_l_loops_the_selected_clip_without_a_pointer() {
        let mut a=ready();
        a.select_clip("clip");
        let actions=a.update(&Input{loop_range_pressed:true,..Default::default()},rect());
        assert!(matches!(actions.as_slice(),[Action::SetLoop(r)] if r.enabled && r.start==2. && r.end==6.));
    }
    fn ready() -> Arrangement {
        let mut state = Arrangement::default();
        state.sync(&snapshot()).unwrap();
        state
    }
    #[test]
    fn before_zero_overview_range_drag_and_seek_share_one_ruler() {
        let mut a = ready();
        let r = rect();
        let y = r.top + 10.;
        // The overview starts completely filled. Drag it left by 4 s.
        a.update(&input(538., y, true), r);
        a.update(&input(338., y, true), r);
        a.update(&input(338., y, false), r);
        assert_eq!(a.start_seconds, -4.);
        assert_eq!(a.seconds_per_width, 16.);
        assert_eq!(a.bar_presentation(r)["overview_window"][2],640.);
        let labels = a.overview_surface(r)["labels"].clone();
        assert!(labels.as_array().unwrap().iter().any(|l|l["text"]=="-2s"));
        assert_eq!(a.drum_pattern_drop(r,[238.,76.]).unwrap().1,-2.);
        assert_eq!(a.audio_drop(r,[238.,r.top+r.height-2.]).unwrap().1,-2.);
        a.update(&input(238.,76.,true),r);
        a.update(&input(338.,76.,false),r);
        let Action::Document{request,..}=a.range_action().unwrap() else {panic!()};
        assert_eq!(request["start_seconds"],-2.);
        assert_eq!(request["end_seconds"],0.);
        let menu=a.time_choices(-2.,None);
        assert!(menu.iter().any(|v|v["audio_punch"]==json!([-2.,0.])));
        let actions=a.update(&Input{loop_range_pressed:true,..input(338.,76.,false)},r);
        let [Action::Rebase{request,..}]=actions.as_slice() else {panic!("missing signed loop")};
        assert_eq!(request.range.start-request.shift,-2.);
        assert_eq!(request.range.end-request.shift,0.);
        assert!(request.range.enabled);
        let Action::Rebase{request,..}=a.seek_at(238.,r) else {panic!()};
        let mut next = snapshot();
        next["revision"]=json!(8);
        next["timeline_zero_seconds"]=json!(request.shift);
        next["clips"][0]["start_seconds"]=json!(2.+request.shift);
        a.accept_rebase(&next,request).unwrap();
        assert_eq!(a.overview_surface(r)["labels"],labels);
        assert_eq!(a.playhead.unwrap()-a.timeline_zero(),-2.);
        assert_eq!(a.audio_punch_range(),Some([request.shift-2.,request.shift]));
        assert!(matches!(a.seek_at(238.,r),Action::Seek(t) if t==request.shift-2.));
    }
    #[test]
    fn before_zero_horizontal_scroll_and_clip_release_keep_signed_time() {
        let mut a=ready();
        let r=rect();
        a.update(&Input{wheel:[-5.,0.],..input(538.,r.top+42.,false)},r);
        assert_eq!(a.start_seconds,-4.);
        a.update(&input(448.,76.,true),r);
        a.update(&input(248.,76.,true),r);
        let actions=a.update(&input(248.,76.,false),r);
        assert!(matches!(actions.as_slice(),[Action::Document{hook:"WorkstationDataSystem.MoveClip",request}] if request["start_seconds"]==-2.));
        let mut next=snapshot();
        next["revision"]=json!(8);
        next["timeline_zero_seconds"]=json!(4.);
        next["clips"][0]["start_seconds"]=json!(2.);
        a.sync(&next).unwrap();
        assert!(a.notice.is_none());
        assert_eq!(a.bar_presentation(r)["view_start_seconds"],-4.);
    }
    #[test]
    fn punch_flags_follow_visible_boundaries_and_disappear_when_disarmed() {
        let mut a = ready();
        let punch = json!([0.,6.]);
        let layer = a.warp_surface(rect(),&punch);
        assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[layer]})));
        assert_eq!(layer["labels"][0]["text"],"IN");
        assert_eq!(layer["labels"][1]["text"],"OUT");
        a.start_seconds=4.;
        let layer = a.warp_surface(rect(),&punch);
        assert_eq!(layer["labels"][0]["text"],"OUT");
        assert_eq!(layer["labels"].as_array().unwrap().len(),1);
        a.start_seconds=8.;
        let layer=a.warp_surface(rect(),&punch);
        assert_eq!(layer["labels"][0]["text"],"< PUNCH");
        assert_eq!(layer["browser_faces"].as_array().unwrap().len(),1);
        assert!(a.warp_surface(rect(),&Value::Null).is_null());
    }
    #[test]
    fn punch_menu_uses_ordered_range_and_allows_disarming_without_selection() {
        let mut a=ready();
        let choices=|a:&Arrangement,armed|a.time_choices(1.,armed).into_iter()
            .filter_map(|row|row.get("audio_punch").cloned()).collect::<Vec<_>>();
        assert!(choices(&a,None).is_empty());
        assert_eq!(choices(&a,Some([1.,3.])),[Value::Null]);
        a.range=Some(TimeRange{anchor:4.,end:2.,first:0,last:0,dragging:false});
        assert_eq!(choices(&a,None),[json!([2.,4.])]);
        assert_eq!(choices(&a,Some([1.,3.])),[Value::Null,json!([2.,4.])]);
        assert_eq!(choices(&a,Some([2.,4.])),[Value::Null]);
    }
    #[test]
    fn desktop_insert_badges_label_only_active_visible_lanes() {
        let mut state = Arrangement::default();
        state.sync(&json!({"revision":1,"tracks":[
            {"id":"play","name":"Synth","kind":"midi","lane_height":40.,"gain":1.,"mute":false,"solo":false},
            {"id":"record","name":"Guitar","kind":"audio","lane_height":40.,"gain":1.,"mute":false,"solo":false},
            {"id":"bypassed","name":"Voice","kind":"audio","lane_height":40.,"gain":1.,"mute":false,"solo":false},
            {"id":"clean","name":"Drums","kind":"audio","lane_height":40.,"gain":1.,"mute":false,"solo":false},
            {"id":"frozen","name":"Frozen track","kind":"audio","lane_height":40.,"gain":1.,"mute":false,"solo":false,"frozen":true},
            {"id":"below","name":"Bass","kind":"midi","lane_height":200.,"gain":1.,"mute":false,"solo":false}],"clips":[]})).unwrap();
        let mut plugins = json!({"desktop_host_required":true,"inserts":[
            {"track":"play","available":false},
            {"track":"record","chain":"preamp","available":false},
            {"track":"bypassed","available":false,"bypassed":true},
            {"track":"clean","available":true},
            {"track":"frozen","available":false},
            {"track":"below","available":false}]});
        let canvas = Rect { height: RULER_HEIGHT + 200., ..rect() };
        let status = state.desktop_insert_surface(canvas, &plugins);
        assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[status.clone()]})));
        let labels = status["labels"].as_array().unwrap();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0]["text"], "Desktop plug-ins offline");
        assert_eq!(labels[1]["text"], "Record FX: offline");
        let body = state.clip_body(canvas);
        assert!(labels[0]["rect"][1].as_f64().unwrap() < body.top + 40.);
        assert!(labels[1]["rect"][1].as_f64().unwrap() >= body.top + 40.);
        plugins["desktop_host_required"] = json!(false);
        assert!(state.desktop_insert_surface(canvas, &plugins).is_null());
    }
    fn document(action: &Action) -> (&str, &Value) {
        match action {
            Action::Document { hook, request } => (hook, request),
            _ => panic!("expected document edit"),
        }
    }

    fn key_covers_change(state:&mut Arrangement,change:impl FnOnce(&mut Arrangement)) {
        let before=state.presentation(rect(),Some(1.),Value::Null);
        let key=state.presentation_key(rect(),Some(1.));
        change(state);
        let after=state.presentation(rect(),Some(1.),Value::Null);
        if key==state.presentation_key(rect(),Some(1.)){assert_eq!(before,after);}
    }
    #[test]
    fn horizontal_handle_resize_preserves_order_and_updates_picking() {
        let mut s=ready();let r=rect();let y=r.top+RULER_HEIGHT+20.;let x=r.left+crate::workstation::track_handles::LEFT_INSET+6.;
        let before=s.presentation_key(r,None);
        assert!(s.update(&input(x,y,true),r).is_empty());
        assert!(s.update(&input(x+48.,y,true),r).is_empty());
        assert_eq!(s.height(0),112.);
        assert_eq!(s.row_at([x,y+64.],r),Some(0));
        assert_ne!(before,s.presentation_key(r,None));
        assert!(s.update(&input(x+48.,y,false),r).is_empty());
        assert_eq!(s.height(0),112.);
        assert_eq!(s.display_tracks()[0]["id"],snapshot()["tracks"][0]["id"]);
        s.sync(&snapshot()).unwrap();assert_eq!(s.height(0),112.);
    }
    #[test]
    fn selected_handle_shrinks_at_left_edge_and_reverses_without_regrabbing() {
        let mut s=ready();let mut r=rect();r.left=0.;let y=r.top+RULER_HEIGHT+20.;
        s.update_at(&input(r.left+crate::workstation::track_handles::LEFT_INSET+6.,y,true),r,1.);
        assert_eq!(s.selected_track(),Some("midi"));
        s.update_at(&input(0.,y,true),r,1.02);
        let first=s.height(0);
        s.update_at(&input(0.,y,true),r,1.04);
        assert_eq!(s.height(0),first,"a stationary pointer must not synthesize resizing");
        for i in 3..10 {s.update_at(&input(-(i as f64)*6.,y,true),r,1.+i as f64*0.02);}
        assert_eq!(s.height(0),32.);
        s.update_at(&input(-44.,y,true),r,1.2);
        assert_eq!(s.height(0),42.);
        s.update_at(&input(-44.,y,false),r,1.21);
        assert_eq!(s.height(0),42.);
        assert!(!s.is_interacting());
        assert_eq!(s.selected_track(),Some("midi"));
    }

    #[test]
    fn handle_resize_cancels_and_clamps() {
        let mut s=ready();let r=rect();let y=r.top+RULER_HEIGHT+20.;let x=r.left+crate::workstation::track_handles::LEFT_INSET+6.;
        s.update(&input(x,y,true),r);s.update(&input(x+1000.,y,true),r);
        assert_eq!(s.height(0),256.);
        s.update(&Input{escape:true,..Default::default()},r);
        assert_eq!(s.height(0),LANE_HEIGHT);
        s.update(&input(x,y,true),r);s.update(&input(x-1000.,y,true),r);
        assert_eq!(s.height(0),32.);
        s.update(&Input::default(),r);assert_eq!(s.height(0),LANE_HEIGHT);
    }
    #[test]fn original_audio_header_right_click_opens_track_menu_once(){let mut s=ready();let mut doc=snapshot();doc["tracks"][0]["kind"]=json!("audio");doc["clips"]=json!([]);s.sync(&doc).unwrap();let mut click=input(rect().left+crate::workstation::track_handles::LEFT_INSET+6.5,76.,false);click.right=true;let a=s.update(&click,rect());assert!(matches!(a.as_slice(),[Action::TrackMenu(id)] if id=="midi"));assert!(s.update(&click,rect()).is_empty());}
    #[test]
    fn presentation_key_reuses_document_identity_but_detects_same_revision_edits() {
        let mut state=ready();let mut doc=snapshot();
        let before=state.presentation_key(rect(),None);
        state.sync(&doc).unwrap();assert_eq!(before,state.presentation_key(rect(),None));
        doc["visualization"]=json!({"sequence":9});state.sync(&doc).unwrap();
        assert_eq!(before,state.presentation_key(rect(),None));
        for (field,value) in [("notes",json!([{"id":"n","quarter":0.}])),("duration_seconds",json!(6.))] {
            let before=state.presentation_key(rect(),None);doc["clips"][0][field]=value;
            state.sync(&doc).unwrap();assert_ne!(before,state.presentation_key(rect(),None));
        }
        let before=state.presentation_key(rect(),None);doc["tracks"][0]["gain"]=json!(0.5);
        state.sync(&doc).unwrap();assert_ne!(before,state.presentation_key(rect(),None));
    }
    #[test]
    fn presentation_key_covers_selection_pan_zoom_and_viewport_clock() {
        let mut state=ready();
        key_covers_change(&mut state,|s|s.select_clip("clip"));
        key_covers_change(&mut state,|s|s.select_track("cc"));
        key_covers_change(&mut state,|s|s.start_seconds=2.);
        key_covers_change(&mut state,|s|s.seconds_per_width=32.);
        key_covers_change(&mut state,|s|s.scroll_tracks=1);
        key_covers_change(&mut state,|s|s.notice=Some("notice".into()));
        let base=state.presentation_key(rect(),Some(1.));let mut resized=rect();resized.width-=20.;
        assert_ne!(base,state.presentation_key(resized,Some(1.)));
        assert_ne!(base,state.presentation_key(rect(),Some(2.)));
        assert_eq!(state.presentation_key(rect(),None),state.presentation_key(rect(),Some(f64::NAN)));
    }
    #[test]
    fn presentation_key_covers_drag_pending_rejection_and_track_order() {
        let mut state=ready();
        for (x,left) in [(248.,true),(348.,true),(348.,false)] {
            key_covers_change(&mut state,|s|{s.update(&input(x,76.,left),rect());});
        }
        key_covers_change(&mut state,|s|s.sync(&snapshot()).unwrap());
        key_covers_change(&mut state,|s|{
            s.track_drag=Some(TrackDrag{id:"midi".into(),revision:7,origin_y:40.,origin_x:0.,original_height:64.,last_x:0.,last_time:0.,edge_direction:0.,resize:false,original_index:0,
                preview_index:1,moved:true,canvas:rect()});
        });
        key_covers_change(&mut state,|s|{s.pending_track=s.track_drag.take();});
        key_covers_change(&mut state,|s|{let mut doc=snapshot();doc["revision"]=json!(8);
            doc["tracks"].as_array_mut().unwrap().reverse();s.sync(&doc).unwrap();});
        key_covers_change(&mut state,|s|{assert!(s.sync(&Value::Null).is_err());});
    }

    fn click_at(s:&mut Arrangement,x:f64,y:f64,release:f64)->Vec<Action>{
        assert!(s.update_at(&input(x,y,true),rect(),release-0.01).is_empty());
        s.update_at(&input(x,y,false),rect(),release)
    }
    #[test]
    fn cardinal_double_click_opens_only_on_second_release_inside_time_window(){
        for (delay,opens) in [(0.349,true),(0.35,false),(0.351,false)]{
            let mut s=ready();assert!(click_at(&mut s,248.,76.,1.).is_empty());
            assert_eq!(s.selected_clip(),Some("clip"));
            let actions=click_at(&mut s,248.,76.,1.+delay);
            assert_eq!(actions.iter().any(|a|matches!(a,Action::OpenPianoRoll(id)if id=="clip")),opens);
        }
    }
    #[test]
    fn cardinal_double_click_excludes_movement_and_other_clip_kinds(){
        for (dx,dy) in [(4.,0.),(0.,3.01)]{
            let mut s=ready();click_at(&mut s,248.,76.,1.);
            s.update_at(&input(248.,76.,true),rect(),1.1);
            s.update_at(&input(248.+dx,76.+dy,true),rect(),1.15);
            assert!(!s.update_at(&input(248.+dx,76.+dy,false),rect(),1.2).iter().any(|a|matches!(a,Action::OpenPianoRoll(_))));
        }
        for kind in ["audio"]{let mut d=snapshot();d["tracks"][0]["kind"]=json!(kind);d["clips"][0]["kind"]=json!(kind);let mut s=Arrangement::default();s.sync(&d).unwrap();click_at(&mut s,248.,62.,1.);assert!(!click_at(&mut s,248.,62.,1.2).iter().any(|a|matches!(a,Action::OpenPianoRoll(_))));}
        let mut s=ready();click_at(&mut s,248.,76.,1.);s.update_at(&input(248.,76.,true),rect(),1.1);
        assert!(matches!(s.update_at(&input(248.,79.,false),rect(),1.2).first(),Some(Action::OpenPianoRoll(_))));
    }
    #[test]
    fn track_plugins_double_click_lane_handle_and_each_clip_kind(){
        for kind in ["midi","audio","cc"] {
            for x in [rect().left+crate::workstation::track_handles::LEFT_INSET+6.,rect().left+HANDLE_WIDTH+1.,248.,800.] {
                let mut d=snapshot();d["tracks"][0]["kind"]=json!(kind);d["clips"][0]["kind"]=json!(kind);
                let mut s=Arrangement::default();s.sync(&d).unwrap();
                click_at(&mut s,x,62.,1.);
                let actions=click_at(&mut s,x,62.,1.2);
                assert!(actions.iter().any(|a|if kind=="audio"&&x==248. {matches!(a,Action::OpenWaveform(id) if id=="clip")}else if (kind=="midi"||kind=="cc")&&x==248. {matches!(a,Action::OpenPianoRoll(id) if id=="clip")}else{matches!(a,Action::OpenTrackPlugins(id) if id=="midi")}),"{kind} at {x}: {actions:?}");
            }
        }
    }
    #[test]
    fn cardinal_double_click_cancellation_and_document_changes_reset_candidate(){
        for mode in 0..4{let mut s=ready();click_at(&mut s,248.,76.,1.);match mode{
            0=>{s.update_at(&Input{escape:true,..input(248.,76.,false)},rect(),1.1);},
            1=>{s.update_at(&Input::default(),rect(),1.1);},
            2=>{let mut d=snapshot();d["revision"]=json!(8);s.sync(&d).unwrap();},
            _=>{let mut r=rect();r.width-=20.;s.update_at(&input(248.,76.,false),r,1.1);}
        }assert!(click_at(&mut s,248.,76.,1.2).is_empty());}
    }
    #[test]
    fn cardinal_double_click_requires_same_identity_and_ignores_timeline_enter(){
        let mut s=ready();let mut d=snapshot();d["clips"].as_array_mut().unwrap().push(json!({"id":"other","track":"midi","kind":"midi","start_seconds":6.,"duration_seconds":2.}));s.sync(&d).unwrap();
        click_at(&mut s,248.,76.,1.);assert!(click_at(&mut s,448.,76.,1.2).is_empty());
        assert_eq!(s.selected_clip(),Some("other"));
        let a=s.update_at(&Input{enter:true,..input(448.,76.,false)},rect(),1.3);assert!(a.is_empty());
    }

    #[test]
    fn drag_previews_elapsed_seconds_and_commits_once_on_release() {
        let mut state = ready();
        assert!(state.update(&input(248., 76., true), rect()).is_empty());
        assert!(state.update(&input(348., 76., true), rect()).is_empty());
        assert_eq!(
            state.presentation(rect(), None, Value::Null)["clips"][0]["start_seconds"],
            4.
        );
        let actions = state.update(&input(348., 76., false), rect());
        let (hook, request) = document(&actions[0]);
        assert_eq!(hook, "WorkstationDataSystem.MoveClip");
        assert_eq!(
            request,
            &json!({"document_revision":7,"id":"clip","start_seconds":4.})
        );
        assert!(state.update(&input(348., 76., false), rect()).is_empty());
        let mut accepted = snapshot();
        accepted["revision"] = json!(8);
        accepted["clips"][0]["start_seconds"] = json!(4.);
        state.sync(&accepted).unwrap();
        assert_eq!(state.status()["pending_commit"], false);
        assert!(state.status()["notice"].is_null());
    }

    #[test]
    fn pointer_loss_escape_and_external_revision_cancel_uncommitted_move() {
        for mode in 0..3 {
            let mut state = ready();
            state.update(&input(248., 76., true), rect());
            state.update(&input(348., 76., true), rect());
            match mode {
                0 => {
                    state.update(
                        &Input {
                            left: true,
                            ..Input::default()
                        },
                        rect(),
                    );
                }
                1 => {
                    state.update(
                        &Input {
                            escape: true,
                            ..input(348., 76., true)
                        },
                        rect(),
                    );
                }
                _ => {
                    let mut changed = snapshot();
                    changed["revision"] = json!(8);
                    state.sync(&changed).unwrap();
                }
            }
            assert!(!state.is_interacting());
            assert!(state.update(&input(348., 76., false), rect()).is_empty());
            assert_eq!(
                state.presentation(rect(), None, Value::Null)["clips"][0]["start_seconds"],
                2.
            );
        }
    }

    #[test]
    fn rejected_move_restores_authoritative_position_and_stale_snapshots_gate_edits() {
        let mut state = ready();
        state.update(&input(248., 76., true), rect());
        state.update(&input(348., 76., false), rect());
        state.sync(&snapshot()).unwrap();
        assert_eq!(
            state.presentation(rect(), None, Value::Null)["clips"][0]["start_seconds"],
            2.
        );
        assert!(state.status()["notice"].is_string());
        let mut stale = snapshot();
        stale["revision"] = json!(6);
        assert!(state.sync(&stale).is_err());
        assert!(state.update(&input(30., 96., true), rect()).is_empty());
        assert_eq!(state.status()["ready"], false);
    }

    #[test]
    fn selection_overlap_controls_and_keyboard_use_document_identities() {
        let mut state = ready();
        // Former M/S/gain positions cannot dispatch track mix edits.
        for x in [30., 58., 90.] {
            let mut empty = ready();
            empty.clips.clear();
            assert!(empty.update(&input(rect().left + x, 96., true), rect()).iter().all(|a|
                !matches!(a, Action::Document { hook: "WorkstationDataSystem.SetTrackMix", .. })));
        }
        let mut empty = ready();
        empty.clips.clear();
        let actions = empty.update(&Input {
            wheel: [0., 1.],
            ..input(rect().left + 90., 96., false)
        }, rect());
        assert!(actions.iter().all(|a| !matches!(a,
            Action::Document { hook: "WorkstationDataSystem.SetTrackMix", .. })));
        state.select_clip("clip");
        let open = state.update(
            &Input {
                enter: true,
                ..input(500., 100., false)
            },
            rect(),
        );
        assert!(open.is_empty());
        let delete = state.update(
            &Input {
                delete: true,
                ..input(500., 100., false)
            },
            rect(),
        );
        assert_eq!(document(&delete[0]).0, "WorkstationDataSystem.RemoveClip");
        assert!(
            state
                .update(
                    &Input {
                        delete: true,
                        ..input(500., 100., false)
                    },
                    rect()
                )
                .is_empty()
        );
        let mut overlap = snapshot();
        overlap["clips"].as_array_mut().unwrap().push(json!({
            "id":"top","track":"midi","kind":"midi","start_seconds":3.,"duration_seconds":2.}));
        overlap["revision"] = json!(8);
        state.sync(&overlap).unwrap();
        state.update(&input(313., 76., true), rect());
        assert_eq!(state.selected_clip(), Some("top"));
    }

    #[test]
    fn shift_overview_overlay_matches_lane_hit_testing(){
        let mut a=ready();
        for scale in [1.,0.6,0.8]{
            a.set_overview_scale(scale);
            a.vertical_offset=8.;
            for layout in 0..3{
                a.lane_layout=layout;
                let tracks=a.display_tracks();
                for (row,(top,height)) in a.lane_geometry(&tracks).into_iter().enumerate(){
                    assert_eq!(top,a.row_top(row));
                    assert_eq!(height,a.height(row));
                }
            }
        }
    }
    #[test]
    fn shift_overview_scales_time_lane_and_hit_test_together() {
        let mut a=ready();let r=rect();let b=a.clip_body(r);
        let old=a.seconds_per_width;let height=a.height(0);
        let time=a.time_at(b.left+b.width*0.5,r);
        for scale in [0.83,0.61,0.61,0.73,1.] {
            a.set_overview_scale(scale);
            assert!((a.height(0)-height*scale).abs()<1e-6);
            assert!((a.time_at(b.left+b.width*0.5*scale,r)-time).abs()<1e-6);
        }
        assert!((old-a.seconds_per_width).abs()<1e-9);
    }
    #[test]
    fn short_clip_overview_keeps_its_scale_after_release_and_a_second_drag() {
        // The only clip covers 2..6s inside a 16s view. Previously the overview
        // shrank to the visible interval as soon as the pointer was released.
        let mut state = ready();
        let canvas = rect();
        let y = canvas.top + 12.;
        let x = canvas.left + canvas.width / 2.;
        let initial = state.bar_presentation(canvas);
        assert_eq!(initial["overview_end_seconds"], 16.);
        let drag = 120. * 2_f64.ln();
        for (px, py, held) in [(x, y, true), (x, y + drag, true)] {
            assert!(state.update(&input(px, py, held), canvas).is_empty());
        }
        let held = state.bar_presentation(canvas);
        assert!((state.seconds_per_width - 8.).abs() < 1e-9);
        assert!((state.start_seconds - 4.).abs() < 1e-9);
        let miniature = state.overview_surface(canvas)["browser_faces"][1]["rect"].clone();
        for _ in 0..3 {
            assert!(state.update(&input(x, y + drag, false), canvas).is_empty());
            let released = state.bar_presentation(canvas);
            assert_eq!(released["overview_window"], held["overview_window"]);
            assert_eq!(state.overview_surface(canvas)["browser_faces"][1]["rect"], miniature);
        }
        let right = x + canvas.width / 8.;
        for (px, held) in [(x, true), (right, true), (right, false)] {
            assert!(state.update(&input(px, y, held), canvas).is_empty());
        }
        assert!((state.start_seconds - 6.).abs() < 1e-9);
        assert!((state.seconds_per_width - 8.).abs() < 1e-9);
        assert_eq!(state.bar_presentation(canvas)["overview_end_seconds"], 16.);
    }
    #[test]
    fn zoom_bar_grab_does_not_seek_and_wheel_preserves_pointer_time() {
        let mut state = ready();
        let zoom=&state.bar_presentation(rect())["zoom"];
        let y=zoom[1].as_f64().unwrap()+zoom[3].as_f64().unwrap()*0.5;
        let actions = state.update(&input(538., y, true), rect());
        assert!(actions.is_empty());
        assert_eq!(state.start_seconds,0.);assert_eq!(state.seconds_per_width,16.);
        state.update(&input(538., y, false), rect());
        state.update(
            &Input {
                command: true,
                wheel: [0., -1.],
                ..input(538., 100., false)
            },
            rect(),
        );
        let view = state.status();
        assert!(
            (view["start_seconds"].as_f64().unwrap()
                + view["seconds_per_width"].as_f64().unwrap() * 0.5
                - 8.)
                .abs()
                < 1e-9
        );
        assert!(view["seconds_per_width"].as_f64().unwrap() < 16.);
    }

    #[test]
    fn hidden_input_monitors_are_not_clickable_and_invalidate_presentation() {
        let mut state=ready();let canvas=rect();
        assert!(!state.input_monitoring_visible);
        let before=state.presentation_key(canvas,None);
        let packet=state.presentation(canvas,None,Value::Null);
        assert_eq!(packet["input_monitoring_visible"],false);
        let x=canvas.left+canvas.width-MONITOR_GUTTER_WIDTH*0.5;
        assert!(state.update(&input(x,76.,true),canvas).is_empty());
        assert!(state.consumes_pointer()); // The exposed lane accepts the selection gesture.
        state.cancel_interaction();
        state.input_monitoring_visible=true;
        assert_ne!(before,state.presentation_key(canvas,None));
    }

    #[test]
    fn monitor_gutter_does_not_seek_select_or_zoom_the_arrangement() {
        let canvas = rect();
        let gutter_x = canvas.left + canvas.width - MONITOR_GUTTER_WIDTH * 0.5;
        for y in [36., 76.] {
            let mut state = ready();
            state.input_monitoring_visible=true;
            state.select_clip("clip");
            let before = state.status();
            let actions=state.update(&input(gutter_x, y, true), canvas);
            if y==76. {
                assert_eq!(actions.len(),1);
                assert!(matches!(&actions[0],Action::Document{hook:"WorkstationDataSystem.SetTrackMix",request} if request["input_monitor_mode"]==0));
                assert!(state.consumes_pointer());
            }else{assert!(actions.is_empty());assert!(!state.consumes_pointer());}
            assert_eq!(state.selected_clip(), Some("clip"));
            state.update(&input(gutter_x, y, false), canvas);
            for command in [false, true] {
                assert!(
                    state
                        .update(
                            &Input {
                                command,
                                wheel: [0., 1.],
                                ..input(gutter_x, y, false)
                            },
                            canvas,
                        )
                        .is_empty()
                );
            }
            assert_eq!(state.status()["start_seconds"], before["start_seconds"]);
            assert_eq!(
                state.status()["seconds_per_width"],
                before["seconds_per_width"]
            );
        }
    }

    #[test]
    fn vertical_handle_drag_reorders_mixed_tracks_with_clips_attached_and_revision_guard() {
        let mut state = ready();
        state.lane_layout=0; // Packed rows. Free layout moves handles without reordering.
        state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 64., true), rect());
        assert!(state.is_interacting());
        assert!(state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 140., true), rect()).is_empty());
        let preview = state.presentation(rect(), None, Value::Null);
        assert_eq!(preview["tracks"][0]["id"], "cc");
        assert_eq!(preview["tracks"][1]["id"], "midi");
        assert_eq!(preview["clips"][0]["track"], "midi");
        let actions = state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 140., false), rect());
        let (hook, request) = document(&actions[0]);
        assert_eq!(hook, "WorkstationDataSystem.ReorderTracks");
        assert_eq!(request, &json!({"document_revision":7,"ids":["cc","midi"]}));
        let mut accepted = snapshot();
        accepted["revision"] = json!(8);
        accepted["tracks"].as_array_mut().unwrap().swap(0, 1);
        state.sync(&accepted).unwrap();
        assert_eq!(state.selected_track(), Some("midi"));
        assert_eq!(state.status()["pending_commit"], false);
        assert!(state.status()["notice"].is_null());

        state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 140., true), rect());
        state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 64., true), rect());
        accepted["revision"] = json!(9);
        state.sync(&accepted).unwrap();
        assert!(!state.is_interacting());
        assert!(state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 64., false), rect()).is_empty());
        assert_eq!(
            state.presentation(rect(), None, Value::Null)["tracks"][0]["id"],
            "cc"
        );
    }

    #[test]
    fn selected_clip_enter_does_not_replace_cardinal_double_click() {
        let mut state = ready();
        state.select_clip("clip");
        let actions = state.update(
            &Input {
                enter: true,
                ..Input::default()
            },
            rect(),
        );
        assert!(actions.is_empty());
    }

    #[test]
    fn explicit_reveal_fits_appended_track_using_whole_rows_and_preserves_manual_scroll() {
        let mut document = snapshot();
        for index in 0..6 {
            document["tracks"].as_array_mut().unwrap().push(json!({
                "id":format!("extra-{index}"),"name":format!("Extra {index}"),"kind":"cc","target":null}));
        }
        let mut state = Arrangement::default();
        state.lane_layout=0; // Packed rows. Free layout moves handles without reordering.
        state.sync(&document).unwrap();
        state.select_track("extra-5");
        let short = Rect {
            height: RULER_HEIGHT + LANE_HEIGHT * 2. + 31.,
            ..rect()
        };
        state.reveal_selected(short);
        assert_eq!(state.status()["scroll_tracks"], 6);
        let selected_row = 7 - state.scroll_tracks;
        assert!(RULER_HEIGHT + (selected_row + 1) as f64 * LANE_HEIGHT <= short.height);

        state.update(
            &Input {
                wheel: [0., -1.],
                ..input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 72., false)
            },
            short,
        );
        assert_eq!(state.status()["scroll_tracks"], 5);
        state.update(&input(rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 72., false), short);
        assert_eq!(state.status()["scroll_tracks"], 5);
        state.select_track("midi");
        state.reveal_selected(short);
        assert_eq!(state.status()["scroll_tracks"], 0);
    }

    #[test]
    fn panel_layout_changes_cancel_clip_and_track_drags_without_committing() {
        for title_drag in [false, true] {
            let mut state = ready();
            let (begin, moved) = if title_drag {
                ([rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 64.], [rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, 140.])
            } else {
                ([248., 76.], [348., 76.])
            };
            state.update(&input(begin[0], begin[1], true), rect());
            state.update(&input(moved[0], moved[1], true), rect());
            assert!(state.is_interacting());
            let resized = Rect {
                left: rect().left + 10.,
                width: rect().width - 20.,
                ..rect()
            };
            assert!(
                state
                    .update(&input(moved[0], moved[1], true), resized)
                    .is_empty()
            );
            assert!(!state.is_interacting());
            assert!(
                state
                    .update(&input(moved[0], moved[1], false), resized)
                    .is_empty()
            );
            let presentation = state.presentation(resized, None, Value::Null);
            assert_eq!(presentation["tracks"][0]["id"], "midi");
            assert_eq!(presentation["clips"][0]["start_seconds"], 2.);
        }
    }

    #[test]
    fn reveal_free_lane_uses_its_position_without_moving_other_lanes() {
        let mut state = ready();
        state.lane_layout = 2;
        state.free_tops.insert("cc".into(), 1200.);
        state.select_track("cc");
        state.reveal_selected(rect());
        let body = state.clip_body(rect());
        assert_eq!(state.row_top(1) + state.height(1), body.height);
        assert_eq!(state.row_at([body.left+90.,body.top+body.height-8.],rect()),Some(1));
        state.select_track("midi");
        state.reveal_selected(rect());
        assert_eq!(state.vertical_origin(), 0.);
        assert_eq!(state.row_top(1), 1200.);
    }

    #[test]
    fn unusually_tall_viewports_keep_picking_and_reveal_within_scene_capacity() {
        let mut document = snapshot();
        for index in 0..62 {
            document["tracks"].as_array_mut().unwrap().push(json!({
                "id":format!("extra-{index}"),"name":format!("Extra {index}"),"kind":"cc","target":null}));
        }
        let mut state = Arrangement::default();
        state.lane_layout=0; // Packed rows. Free layout moves handles without reordering.
        state.sync(&document).unwrap();
        let tall = Rect {
            height: 5000.,
            ..rect()
        };
        state.select_track("extra-61");
        state.reveal_selected(tall);
        assert_eq!(state.status()["scroll_tracks"], 32);
        assert_eq!(
            state.row_at(
                [rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, tall.top + RULER_HEIGHT + 31. * LANE_HEIGHT + 8.],
                tall
            ),
            Some(63)
        );
        state.scroll_tracks = 0;
        assert!(
            state
                .row_at(
                    [rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, tall.top + RULER_HEIGHT + 32. * LANE_HEIGHT + 8.],
                    tall
                )
                .is_none()
        );
        state.scroll_tracks = 1;
        assert_eq!(
            state.row_at(
                [rect().left + crate::workstation::track_handles::LEFT_INSET + 6.5, tall.top + RULER_HEIGHT + 31. * LANE_HEIGHT + 8.],
                tall
            ),
            Some(32)
        );
    }

    #[test]
    fn bounded_visible_tapes_keep_late_overlap_priority_and_hidden_tapes_cannot_be_picked() {
        let mut document = snapshot();
        document["clips"] = json!(
            (0..130)
                .map(|index| json!({
                    "id":format!("clip-{index}"),"track":"midi","kind":"midi",
                    "start_seconds":if index<2 {1.} else {3.},"duration_seconds":1.
                }))
                .collect::<Vec<_>>()
        );
        let mut state = Arrangement::default();
        state.sync(&document).unwrap();
        state.update(&input(500., 200., false), rect());
        let presentation = state.presentation(rect(), None, Value::Null);
        assert_eq!(presentation["clips"].as_array().unwrap().len(), 128);
        assert_eq!(presentation["clips"][0]["id"], "clip-2");
        assert_eq!(presentation["clips"][127]["id"], "clip-129");
        assert_eq!(presentation["hidden_clip_count"], 2);
        assert_eq!(state.status()["hidden_clip_count"], 2);
        assert!(
            state.status()["notice"]
                .as_str()
                .unwrap()
                .contains("zoom in")
        );
        let body = clip_body(rect());
        let hidden_x = body.left + body.width * 1.5 / 16.;
        assert!(state.update(&input(hidden_x, 76., true), rect()).is_empty());
        assert_eq!(state.selected_clip(), None);
        // Empty visible space can start a range, but hidden tapes are never
        // selected, dragged or committed through that range gesture.
        assert!(state.drag.is_none());
        assert!(state.range.as_ref().is_some_and(|r|r.dragging));
        assert!(state.update(&input(hidden_x, 76., false), rect()).is_empty());
        let visible_x = body.left + body.width * 3.5 / 16.;
        state.update(&input(visible_x, 76., true), rect());
        assert_eq!(state.selected_clip(), Some("clip-129"));
        state.cancel_interaction();
        state.start_seconds = 0.;
        state.seconds_per_width = 2.;
        let smaller = state.presentation(rect(), None, Value::Null);
        assert_eq!(smaller["clips"].as_array().unwrap().len(), 2);
        assert_eq!(smaller["hidden_clip_count"], 0);
        assert!(
            state
                .hit_clip(0, [body.left + body.width * 0.75, 76.], rect())
                .is_some()
        );
        assert_eq!(document["clips"].as_array().unwrap().len(), 130);
    }

    #[test]
    fn partial_rows_are_not_displayed_or_picked_and_successful_selection_clears_old_notice() {
        let mut state = ready();
        let short = Rect {
            height: RULER_HEIGHT + LANE_HEIGHT + 20.,
            ..rect()
        };
        assert!(
            state
                .row_at([30., short.top + RULER_HEIGHT + LANE_HEIGHT + 8.], short)
                .is_none()
        );
        state.notice = Some("outdated rejection".into());
        state.select_track("midi");
        assert!(state.status()["notice"].is_null());
        state.notice = Some("outdated rejection".into());
        state.select_clip("clip");
        assert!(state.status()["notice"].is_null());
    }

    #[test]
    fn browser_drop_slot_is_body_only_and_scroll_aware(){
        let mut s=ready();s.lane_layout=0;let r=rect();let b=clip_body(r);let x=b.left+10.;
        assert_eq!(s.browser_drop_slot(r,[x,b.top]),Some(0));
        assert_eq!(s.browser_drop_slot(r,[x,b.top+1.]),Some(0));
        assert_eq!(s.browser_drop_slot(r,[x,b.top+CLIP_MARGIN-0.1]),Some(0));
        assert_eq!(s.browser_drop_slot(r,[x,b.top+CLIP_MARGIN]),Some(1));
        assert_eq!(s.browser_drop_slot(r,[x,b.top+LANE_HEIGHT]),Some(2));
        assert_eq!(s.browser_drop_slot(r,[r.left+5.,b.top+10.]),Some(1)); // Full-width canvas.
        for p in [[r.left-1.,b.top+10.],[x,r.top+5.],[b.left+b.width+1.,b.top+10.],[x,b.top+b.height],[f64::NAN,b.top]]{assert_eq!(s.browser_drop_slot(r,p),None);}
        s.scroll_tracks=1;assert_eq!(s.browser_drop_slot(r,[x,b.top]),Some(1));
        s.tracks.clear();s.scroll_tracks=0;assert_eq!(s.browser_drop_slot(r,[x,b.top+10.]),Some(0));
        let a=create_track_at(&snapshot(),"cc",1).unwrap();assert_eq!(document(&a).1["insert_index"],1);assert!(create_track_at(&snapshot(),"cc",99).is_err());
    }

    #[test]
    fn creation_is_revision_checked_and_source_requirements_are_explicit() {
        let action = create_track(&snapshot(), "midi").unwrap();
        let (_, request) = document(&action);
        assert_eq!(request["document_revision"], 7);
        assert_eq!(request["kind"], "midi");
        let midi = create_midi_clip(&snapshot(), "midi", 5.).unwrap();
        assert_eq!(document(&midi).1["length_quarters"], 16.);
        let cc = create_clip(&snapshot(), "cc", 5.).unwrap();
        assert_eq!(document(&cc).1["points"][1]["offset_seconds"], 4.);
        assert!(create_clip(&snapshot(), "midi", 86_397.).is_err());
        let mut audio = snapshot();
        audio["tracks"][0]["kind"] = json!("audio");
        audio["clips"] = json!([]);
        assert!(
            create_clip(&audio, "midi", 0.)
                .unwrap_err()
                .contains("decoded source")
        );
    }
}

#[cfg(test)]mod range_tests{
 use super::*;
 fn rect()->Rect{Rect{left:128.,top:-(RULER_HEIGHT-32.),width:800.,height:288.+(RULER_HEIGHT-32.)}}
 fn input(x:f64,y:f64,left:bool)->Input{Input{pointer:Some([x,y]),left,..Default::default()}}
 fn ready()->Arrangement{let mut s=Arrangement::default();s.sync(&json!({"revision":1,"tracks":[{"id":"m","name":"M","kind":"midi","gain":1.,"mute":false,"solo":false},{"id":"c","name":"C","kind":"cc"}],"clips":[]})).unwrap();s}
 #[test]fn range_reverse_drag_normalizes_and_does_not_edit_document(){let mut s=ready();s.set_playhead(Some(0.));let a=s.update(&input(728.,128.,true),rect());assert!(a.is_empty());assert!(s.update(&input(228.,64.,true),rect()).is_empty());assert!(s.update(&input(228.,64.,false),rect()).is_empty());let Action::Document{request,..}=s.range_action().unwrap()else{panic!()};assert_eq!(request["start_seconds"],12.);assert_eq!(request["end_seconds"],2.);assert_eq!(request["first_track"],"c");assert_eq!(request["last_track"],"m");assert_eq!(s.status()["range"]["start_seconds"],2.);}
 #[test]fn range_command_uses_playhead_and_free_time(){let mut s=ready();s.set_playhead(Some(3.25));let mut i=input(300.,64.,true);i.command=true;assert!(s.update(&i,rect()).is_empty());i.left=false;s.update(&i,rect());let r=s.range.unwrap();assert_eq!(r.anchor,3.25);assert!((r.end-3.44).abs()<1e-12);}
 #[test]fn range_cancellation_release_and_outside_bounds_are_safe(){for cancel in 0..3{let mut s=ready();s.update(&input(228.,64.,true),rect());s.update(&input(328.,128.,true),rect());match cancel{0=>{let mut i=input(328.,128.,true);i.escape=true;s.update(&i,rect());},1=>{s.update(&Input{left:true,..Default::default()},rect());},_=>{let mut r=rect();r.width-=10.;s.update(&input(328.,128.,true),r);}}assert!(s.range_action().is_err());s.update(&input(328.,128.,false),rect());assert!(s.range_action().is_err());}
 let mut s=ready();s.update(&input(228.,64.,true),rect());s.update(&input(5000.,-100.,false),rect());assert_eq!(s.status()["range"]["end_seconds"],16.);assert!(!s.is_interacting());s.update(&Input::default(),rect());assert!(s.range_action().is_ok());}
 #[test]fn range_visual_is_clipped_and_has_tape_holes_without_optical_packet_changes(){let mut s=ready();s.update(&input(228.,64.,true),rect());let key=s.presentation_key(rect(),Some(2.));s.update(&input(728.,128.,true),rect());assert_eq!(key,s.presentation_key(rect(),Some(2.)));let o=s.range_overlay(rect());assert_eq!(o["rect"],json!([228.,40.,500.,112.]));assert_eq!(o["holes"],json!([]));s.update(&input(728.,128.,false),rect());s.clips.push(json!({"id":"x","track":"m","start_seconds":4.,"duration_seconds":2.}));assert_eq!(s.range_overlay(rect())["holes"][0],json!([328.,40.,100.,48.]));}
}

#[cfg(test)]mod timeline_bar_integration_tests {
 use super::*;
 fn ready()->Arrangement {let mut s=Arrangement::default();s.sync(&json!({"revision":1,"tracks":[{"id":"m","name":"M","kind":"midi","gain":1.,"mute":false,"solo":false}],"clips":[]})).unwrap();s}
 fn rect()->Rect {Rect{left:128.,top:0.,width:800.,height:400.}}
 #[test]fn command_l_enables_exact_selected_range_without_creating_a_clip(){
  let mut s=ready();let y=RULER_HEIGHT+32.;
  for(x,left)in[(228.,true),(428.,true),(428.,false)] {s.update(&Input{pointer:Some([x,y]),left,..Default::default()},rect());}
  let actions=s.update(&Input{pointer:Some([428.,y]),loop_range_pressed:true,..Default::default()},rect());
  assert!(matches!(actions.as_slice(),[Action::SetLoop(r)]if r.start==2.&&r.end==6.&&r.enabled));assert!(s.clips.is_empty());
 }
 #[test]fn bar_geometry_changes_invalidate_presentation_and_owns_shift_without_overview(){
  let mut s=ready();s.update(&Input{pointer:Some([400.,13.]),..Default::default()},rect());assert!(s.wants_bar_shift(Some([400.,13.])));
  let before=s.presentation_key(rect(),None);s.update(&Input{pointer:Some([400.,13.]),left:true,shift:true,..Default::default()},rect());
  s.update(&Input{pointer:Some([400.,78.]),left:true,shift:true,..Default::default()},rect());assert_ne!(before,s.presentation_key(rect(),None));assert!(s.consumes_pointer());
  let p=s.presentation(rect(),None,Value::Null);assert_eq!(p["timeline_bars"]["offset_y"],65.);
 }
 #[test]fn command_l_toggles_looping_without_a_selection(){
  let mut s=ready();
  assert!(matches!(s.update(&Input{pointer:Some([400.,100.]),loop_range_pressed:true,..Default::default()},rect()).as_slice(),[Action::SetLoop(r)]if r.enabled));
  assert!(matches!(s.update(&Input{pointer:Some([400.,100.]),loop_range_pressed:true,..Default::default()},rect()).as_slice(),[Action::SetLoop(r)]if !r.enabled));
  assert!(s.clips.is_empty());
 }
}

#[cfg(test)]mod timeline_controller_regressions {
 use super::*;
 fn rect()->Rect{Rect{left:128.,top:0.,width:800.,height:400.}}
 fn ready()->Arrangement{let mut s=Arrangement::default();s.sync(&json!({"revision":1,"tracks":[],"clips":[]})).unwrap();s}
 #[test]fn lane_zoom_and_pan_share_bar_limits_and_preserve_negative_start(){
  let mut s=ready();s.start_seconds=-10.;s.seconds_per_width=super::super::timeline_bars::MIN_SECONDS;
  let p=[528.,100.];s.update(&Input{pointer:Some(p),command:true,wheel:[0.,-100.],..Default::default()},rect());
  assert_eq!(s.seconds_per_width,super::super::timeline_bars::MIN_SECONDS);assert_eq!(s.start_seconds,-10.);
  s.seconds_per_width=super::super::timeline_bars::MAX_SECONDS;
  s.update(&Input{pointer:Some(p),command:true,wheel:[0.,100.],..Default::default()},rect());
  assert_eq!(s.seconds_per_width,super::super::timeline_bars::MAX_SECONDS);assert_eq!(s.start_seconds,-10.);
  s.seconds_per_width=16.;s.update(&Input{pointer:Some(p),wheel:[-1.,0.],..Default::default()},rect());
  assert_eq!(s.start_seconds,-10.8);
 }
 #[test]fn masked_held_input_cancels_capture_and_requires_release_before_new_grab(){
  let mut s=ready();let held=Input{pointer:Some([400.,13.]),left:true,..Default::default()};
  s.update(&held,rect());assert!(s.is_interacting());
  s.update(&Input{left:true,..Default::default()},rect());assert!(!s.is_interacting());
  s.update(&held,rect());assert!(!s.is_interacting());assert_eq!(s.start_seconds,0.);
  s.update(&Input{left:false,..held.clone()},rect());s.update(&held,rect());assert!(s.is_interacting());
 }
 #[test]fn loop_strip_wheel_does_not_pan_lane_even_beyond_visible_loop(){
  let mut s=ready();s.start_seconds=-4.;let before=s.seconds_per_width;
  let g=s.bars.geometry(rect(),s.clip_body(rect()),s.start_seconds,s.seconds_per_width,None);
  for wheel in [[1.,0.],[0.,1.]] {s.update(&Input{pointer:Some([900.,g.loop_face.top+g.loop_face.height*0.5]),wheel,..Default::default()},rect());}
  assert_eq!(s.start_seconds,-4.);assert_eq!(s.seconds_per_width,before);
 }
}

#[cfg(test)]mod audio_editor_context_tests{
 use super::*;
 fn ready(kind:&str)->Arrangement{let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"t","kind":kind,"name":"Track","gain":1.,"mute":false,"solo":false}],"clips":[{"id":"c","track":"t","kind":kind,"start_seconds":0.,"duration_seconds":8.,"source":"s"}]})).unwrap();a}
 #[test]fn original_track_handle_opens_track_menu_not_selected_clip_editor(){let rect=Rect{left:0.,top:0.,width:900.,height:300.};let mut a=ready("audio");a.select_clip("c");let input=Input{pointer:Some([crate::workstation::track_handles::LEFT_INSET+6.5,RULER_HEIGHT+32.]),right:true,..Default::default()};assert!(matches!(a.update(&input,rect).as_slice(),[Action::TrackMenu(id)]if id=="t"));assert!(a.update(&input,rect).is_empty());}
 #[test]fn option_right_press_requests_the_clip_menu_once(){let mut a=ready("audio");let rect=Rect{left:0.,top:0.,width:900.,height:300.};let input=Input{pointer:Some([200.,RULER_HEIGHT+32.]),right:true,alt:true,..Default::default()};assert!(matches!(a.update(&input,rect).as_slice(),[Action::ClipMenu(id)]if id=="c"));assert!(a.update(&input,rect).is_empty());let mut midi=ready("midi");assert!(matches!(midi.update(&input,rect).as_slice(),[Action::ClipMenu(id)]if id=="c"));}
}

#[cfg(test)]mod fade_tests{
 use super::*;
 fn setup()->(Arrangement,Rect){let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"a","name":"Audio","kind":"audio","gain":1.,"mute":false,"solo":false}],"clips":[{"id":"c","track":"a","kind":"audio","start_seconds":2.,"duration_seconds":4.,"fade_in_seconds":0.,"fade_out_seconds":0.}]})).unwrap();(a,Rect{left:0.,top:0.,width:882.,height:300.})}
 fn pointer(x:f64,y:f64,left:bool)->Input{Input{pointer:Some([x,y]),left,..Default::default()}}
 #[test]fn fade_handles_preview_without_moving_clip_then_commit_once(){let(mut a,r)=setup();let b=clip_body(r);let x=b.left+2./16.*b.width;let y=b.top+CLIP_MARGIN+1.;
 assert!(a.update(&pointer(x+1.,y,true),r).is_empty());assert!(a.fade_drag.is_some());
 a.update(&pointer(x+b.width/16.,y,true),r);let overlay=a.range_overlay(r);assert!(!overlay["fades"][0]["points"].as_array().unwrap().is_empty());assert_eq!(a.clips[0]["start_seconds"],2.);
 let actions=a.update(&pointer(x+b.width/16.,y,false),r);assert_eq!(actions.len(),1);let Action::Document{hook,request}=&actions[0]else{panic!()};assert_eq!(*hook,"WorkstationDataSystem.SetClipFades");assert!((request["fade_in_seconds"].as_f64().unwrap()-1.).abs()<1e-9);assert_eq!(request["fade_out_seconds"],0.);assert!(a.update(&pointer(x,y,false),r).is_empty());}
 #[test]fn fade_drag_escape_pointer_loss_and_resize_cancel(){for mode in 0..3{let(mut a,r)=setup();let b=clip_body(r);let x=b.left+2./16.*b.width+1.;let y=b.top+CLIP_MARGIN+1.;a.update(&pointer(x,y,true),r);assert!(a.fade_drag.is_some());let mut next=pointer(x+30.,y,true);let mut size=r;if mode==0{next.escape=true;}if mode==1{next.pointer=None;}if mode==2{size.width+=1.;}assert!(a.update(&next,size).is_empty());assert!(a.fade_drag.is_none());}}
}

#[cfg(test)]mod cc_editor_tests {
 use super::*;
 fn setup()->(Arrangement,Rect){let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"cc","name":"CC","kind":"cc"}],"clips":[{"id":"c","track":"cc","kind":"cc","start_seconds":2.,"duration_seconds":4.,"points":[]}]})).unwrap();(a,Rect{left:0.,top:0.,width:882.,height:300.})}
 fn pointer(x:f64,y:f64,left:bool)->Input{Input{pointer:Some([x,y]),left,..Default::default()}}
 #[test]fn add_drag_preview_and_release_preserve_clip_and_commit_points_once(){
  let(mut a,r)=setup();let b=clip_body(r);let x=b.left+3./16.*b.width;let top=b.top+CLIP_MARGIN+10.;let h=LANE_HEIGHT-2.*CLIP_MARGIN-10.;
  a.update(&pointer(x,top+h*0.5,true),r);a.update(&pointer(x,top+h*0.5,false),r);
  assert!(a.update(&pointer(x,top+h*0.5,true),r).is_empty());assert!(a.cc_drag.is_some());
  assert!(a.update(&pointer(x+b.width/16.,top,true),r).is_empty());assert_eq!(a.clips[0]["points"],json!([]));
  assert_eq!(a.range_overlay(r)["fades"][0]["handles"].as_array().unwrap().len(),1);
  let actions=a.update(&pointer(x+b.width/16.,top,false),r);let [Action::Document{hook,request}]=actions.as_slice()else{panic!()};
  assert_eq!(*hook,"WorkstationDataSystem.PutClip");assert_eq!(request["start_seconds"],2.);assert_eq!(request["points"][0],json!({"offset_seconds":2.,"value":1.}));
  assert!(a.update(&pointer(x,top,false),r).is_empty());
 }
 #[test]fn cc_comp_chevron_grab_keeps_the_point_under_the_offset_handle(){
  let(mut a,r)=setup();a.clips[0]["points"]=json!([{"offset_seconds":1.,"value":1.}]);
  let b=clip_body(r);let x=b.left+3./16.*b.width;let top=b.top+CLIP_MARGIN+10.;
  let grab=pointer(x,top-6.,true);
  a.update(&grab,r);assert!(a.cc_drag.is_some());
  a.update(&grab,r);assert_eq!(a.cc_drag.as_ref().unwrap().clip["points"][0]["value"],1.);
  let actions=a.update(&pointer(x,top-6.,false),r);
  assert!(actions.is_empty());
  let mut key=pointer(x,top,false);key.delete=true;
  assert!(matches!(a.update(&key,r).as_slice(),[Action::Document{hook:"WorkstationDataSystem.PutClip",request}] if request["points"]==json!([])));
 }
 #[test]fn cc_body_drag_moves_without_drawing(){
  let(mut a,r)=setup();let b=clip_body(r);let x=b.left+3./16.*b.width;let y=b.top+CLIP_MARGIN+29.;
  a.update(&pointer(x,y,true),r);
  a.update(&pointer(x+b.width/16.,y,true),r);
  assert!(matches!(a.update(&pointer(x+b.width/16.,y,false),r).as_slice(),[Action::Document{hook:"WorkstationDataSystem.MoveClip",request}] if request["start_seconds"]==3.));
 }
 #[test]fn cancellation_never_commits_and_option_removes_only_nearby_point(){
  for mode in 0..4{let(mut a,r)=setup();let b=clip_body(r);let x=b.left+3./16.*b.width;let y=b.top+CLIP_MARGIN+29.;a.update(&pointer(x,y,true),r);let mut p=pointer(x,y,true);let mut next=r;
   match mode{0=>p.escape=true,1=>p.pointer=None,2=>next.width+=1.,_=>{a.sync(&json!({"revision":2,"tracks":[{"id":"cc","name":"CC","kind":"cc"}],"clips":[]})).unwrap();p.left=false;}}
   assert!(a.update(&p,next).is_empty());assert!(a.cc_drag.is_none());
  }
  let(mut a,r)=setup();a.clips[0]["points"]=json!([{"offset_seconds":1.,"value":0.5},{"offset_seconds":2.,"value":1.}]);let b=clip_body(r);
  let mut p=pointer(b.left+3./16.*b.width,b.top+CLIP_MARGIN+29.,true);p.alt=true;
  let actions=a.update(&p,r);let [Action::Document{request,..}]=actions.as_slice()else{panic!()};assert_eq!(request["points"],json!([{"offset_seconds":2.,"value":1.}]));
 }
}

#[cfg(test)]mod comp_lane_tests{
 use super::*;
 fn fixture()->Value{json!({"revision":1,"tracks":[{"id":"a","name":"Audio","kind":"audio","lane_height":64.,"gain":1.,"mute":false,"solo":false},{"id":"b","name":"Other","kind":"audio","lane_height":64.,"gain":1.,"mute":false,"solo":false}],"clips":[],"audio_playlists":[{"track":"a","expanded":true,"lanes":[{"name":"Main","clips":[]},{"name":"Take 1","clips":[{"id":"take","track":"a","kind":"audio","start_seconds":0.,"duration_seconds":2.,"source":"s","source_offset_seconds":0.}]}]}]})}
 fn rect()->Rect{Rect{left:0.,top:0.,width:900.,height:400.}}
 #[test]fn comp_lane_is_attached_resizes_independently_and_opens_parent_menu_once(){let mut a=Arrangement::default();a.sync(&fixture()).unwrap();assert_eq!(a.tracks.len(),3);assert_eq!(a.tracks[1]["comp_parent"],"a");assert_eq!(a.clips[0]["track"],a.tracks[1]["id"]);
  let y=RULER_HEIGHT+LANE_HEIGHT+32.;a.update(&Input{pointer:Some([crate::workstation::track_handles::LEFT_INSET+6.,y]),left:true,..Default::default()},rect());a.update(&Input{pointer:Some([crate::workstation::track_handles::LEFT_INSET+38.,y]),left:true,..Default::default()},rect());a.update(&Input{pointer:Some([crate::workstation::track_handles::LEFT_INSET+38.,y]),..Default::default()},rect());assert_eq!(a.height(1),96.);assert_eq!(a.height(0),64.);
  let click=Input{pointer:Some([crate::workstation::track_handles::LEFT_INSET+6.,RULER_HEIGHT+32.]),right:true,..Default::default()};let actions=a.update(&click,rect());assert!(matches!(actions.as_slice(),[Action::TrackMenu(id)]if id=="a"));assert!(a.update(&click,rect()).is_empty());
 }
 #[test]fn selected_handle_lane_and_gutter_target_same_comp_parent(){
  for x in [crate::workstation::track_handles::LEFT_INSET+6.,HANDLE_WIDTH+1.,500.] {
   let mut a=Arrangement::default();a.sync(&fixture()).unwrap();a.select_clip("take");
   a.update(&Input{pointer:Some([x,RULER_HEIGHT+32.]),left:true,..Default::default()},rect());
   assert_eq!(a.selected_track(),Some("a"));assert_eq!(a.selected_clip(),None);
   assert!(matches!(a.create_comp_at(a.selected_insertion_row()).unwrap(),Action::Document{hook:"WorkstationDataSystem.AudioPlaylist",request} if request["id"]=="a"&&request["action"]=="new"));
  }
  let mut a=Arrangement::default();a.sync(&fixture()).unwrap();
  assert!(a.create_comp_at(a.selected_insertion_row()).is_err());
  a.tracks[0]["kind"]=json!("midi");a.select_track("a");
  assert!(a.create_comp_at(a.selected_insertion_row()).is_err());
 }
 #[test]fn comp_lane_group_reorder_stays_attached_and_drop_requires_audio_row(){let mut a=Arrangement::default();a.sync(&fixture()).unwrap();let d=TrackDrag{id:"a".into(),revision:1,origin_y:0.,origin_x:0.,original_height:64.,last_x:0.,last_time:0.,edge_direction:0.,resize:false,original_index:0,preview_index:2,moved:true,canvas:rect()};let ordered=reordered_tracks(&a.tracks,&d);assert_eq!(ordered[0]["id"],"b");assert_eq!(ordered[1]["id"],"a");assert_eq!(ordered[2]["comp_parent"],"a");assert!(a.comp_drop_slot(rect(),[50.,RULER_HEIGHT+10.]).is_some());assert!(a.comp_drop_slot(rect(),[50.,350.]).is_none());}
}

#[cfg(test)]mod comp_lane_drag_tests{
 use super::*;
 #[test]fn comp_lane_clip_drag_and_slice_emit_revisioned_manual_edits(){
  let mut a=Arrangement::default();a.sync(&json!({"revision":4,"tracks":[{"id":"a","name":"Audio","kind":"audio","lane_height":64.,"gain":1.,"mute":false,"solo":false}],"clips":[],"audio_playlists":[{"track":"a","expanded":true,"lanes":[{"name":"Main","clips":[]},{"name":"Take 1","clips":[{"id":"take","track":"a","kind":"audio","start_seconds":0.,"duration_seconds":8.}]}]}]})).unwrap();
  let r=Rect{left:0.,top:0.,width:900.,height:400.};let y=RULER_HEIGHT+LANE_HEIGHT+CLIP_MARGIN+2.;
  a.update(&Input{pointer:Some([200.,y]),left:true,..Default::default()},r);
  a.update(&Input{pointer:Some([200.,y-LANE_HEIGHT]),left:true,..Default::default()},r);
  let actions=a.update(&Input{pointer:Some([200.,y-LANE_HEIGHT]),..Default::default()},r);
  assert!(matches!(actions.as_slice(),[Action::Document{hook:"WorkstationDataSystem.AudioPlaylist",request}]if request["action"]=="move_clip"&&request["clip_id"]=="take"&&request["lane"]==0&&request["document_revision"]==4));
 }
}

#[cfg(test)]mod audio_clip_editing {
 use super::*;
 fn setup()->(Arrangement,Rect){let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"a","name":"Audio","kind":"audio","gain":1.,"mute":false,"solo":false}],"clips":[{"id":"c","track":"a","kind":"audio","start_seconds":2.,"duration_seconds":8.}]})).unwrap();(a,Rect{left:0.,top:0.,width:882.,height:400.})}
 fn input(x:f64,y:f64,left:bool)->Input{Input{pointer:Some([x,y]),left,command:true,..Default::default()}}
 #[test]fn middle_selects_and_right_click_opens_menu_without_moving_audio(){let(mut a,r)=setup();let b=clip_body(r);let x=b.left+b.width*4./16.;let y=b.top+a.height(0)/2.;assert!(a.update(&input(x,y,true),r).is_empty());assert_eq!(a.selected_clip(),Some("c"));assert!(a.drag.is_none());a.update(&input(x+50.,y,true),r);assert!(a.update(&input(x+50.,y,false),r).is_empty());assert_eq!(a.clips[0]["start_seconds"],2.);assert!(matches!(a.update(&Input{right:true,..input(x,y,false)},r).as_slice(),[Action::ClipMenu(id)]if id=="c"));a.set_playhead(Some(4.));let actions=a.update(&Input{pointer:Some([x,y]),split_clip_pressed:true,..Default::default()},r);assert!(matches!(&actions[0],Action::Document{hook,request}if *hook=="WorkstationDataSystem.SplitClip"&&request["time_seconds"]==4.));}
 #[test]fn both_audio_lips_move_once_on_release(){for bottom in [false,true]{let(mut a,r)=setup();let b=clip_body(r);let x=b.left+b.width*4./16.;let y=b.top+if bottom{a.height(0)-CLIP_MARGIN-2.}else{CLIP_MARGIN+2.};a.update(&input(x,y,true),r);assert!(a.drag.is_some());assert!(a.update(&input(x+50.,y,true),r).is_empty());let actions=a.update(&input(x+50.,y,false),r);assert!(matches!(&actions[0],Action::Document{hook,..}if *hook=="WorkstationDataSystem.MoveClip"));assert!(a.update(&input(x+50.,y,false),r).is_empty());}}
}
#[cfg(test)]mod lane_control_tests{
 use super::*;
 fn setup()->(Arrangement,Value,Rect){let d=json!({"revision":1,"tracks":[{"id":"a","kind":"audio","name":"Audio","gain":1.,"arm_mode":0,"mute":false,"solo":false},{"id":"m","kind":"midi","name":"MIDI","gain":1.,"arm_mode":3,"mute":false,"solo":false}],"clips":[]});let mut a=Arrangement::default();a.sync(&d).unwrap();a.set_lane_controls([true;3]);(a,d,Rect{left:0.,top:0.,width:900.,height:400.})}
 fn pointer(p:[f64;2],left:bool)->Input{Input{pointer:Some(p),left,..Default::default()}}
 #[test]fn lane_fader_edits_live_and_retains_capture_through_own_ack(){let(mut a,mut d,r)=setup();let b=a.clip_body(r);let(h,_)=super::super::timeline_controls::columns(b.left+b.width,b.top+4.,88.,[true;3]);let k=super::super::timeline_controls::knob(h,1.);let p=[k[0]+k[2]*0.5,k[1]+k[3]*0.5];assert!(a.update(&pointer(p,true),r).is_empty());let q=[p[0],p[1]+20.];let edits=a.update(&pointer(q,true),r);let Action::Document{hook,request}=&edits[0]else{panic!()};assert_eq!(*hook,"WorkstationDataSystem.SetTrackMix");assert_eq!(request["id"],"a");assert!(request["gain"].as_f64().unwrap()<1.);d["revision"]=json!(2);d["tracks"][0]["gain"]=request["gain"].clone();a.sync(&d).unwrap();assert!(a.lane_fader.is_some());assert!(a.update(&pointer(q,false),r).is_empty());assert!(!a.is_interacting());}
 #[test]fn crosswalk_targets_lane_identity_and_does_not_seek(){let(mut a,_,r)=setup();let b=a.clip_body(r);let(_,arm)=super::super::timeline_controls::columns(b.left+b.width,b.top+96.+4.,56.,[true;3]);let edits=a.update(&pointer([arm[0]+arm[2]*0.5,arm[1]+arm[3]*0.5],true),r);assert!(matches!(edits.as_slice(),[Action::Document{hook,request}]if *hook=="WorkstationDataSystem.SetTrackMix"&&request["id"]=="m"&&request["arm_mode"]==1));}
 #[test]fn fader_cancels_on_escape_resize_missing_pointer_or_external_edit(){for mode in 0..4{let(mut a,mut d,r)=setup();let b=a.clip_body(r);let(h,_)=super::super::timeline_controls::columns(b.left+b.width,b.top+4.,88.,[true;3]);let p=[h[0]+12.,h[1]+10.];a.update(&pointer(p,true),r);assert!(a.lane_fader.is_some());let mut input=pointer(p,true);let mut size=r;match mode{0=>input.escape=true,1=>size.width+=1.,2=>input.pointer=None,_=>{d["revision"]=json!(2);d["tracks"][0]["mute"]=json!(true);a.sync(&d).unwrap();}}assert!(a.update(&input,size).is_empty());assert!(a.lane_fader.is_none());}}
}

#[cfg(test)]mod free_audio_tests {
 use super::*;
 #[test]fn plugin_drop_hits_the_track_handle_and_tape_but_not_the_ruler(){
  let mut a=Arrangement::default();
  a.sync(&json!({"revision":1,"tracks":[{"id":"midi","name":"MIDI","kind":"midi","gain":1.,"mute":false,"solo":false}],"clips":[]})).unwrap();
  let rect=Rect{left:100.,top:100.,width:800.,height:500.};
  let body=a.clip_body(rect);
  for x in [rect.left+crate::workstation::track_handles::LEFT_INSET+2.,body.left+2.] {
   assert_eq!(a.browser_plugin_target(rect,[x,body.top+12.]).unwrap()["id"],"midi");
  }
  assert!(a.browser_plugin_target(rect,[rect.left+2.,body.top-1.]).is_none());
  assert!(a.browser_plugin_target(rect,[rect.left+2.,rect.top+rect.height-1.]).is_none());
 }
 #[test]fn empty_arrangement_accepts_audio_drop_without_creating_a_track(){
  let mut a=Arrangement::default();a.sync(&json!({"revision":0,"tracks":[],"clips":[]})).unwrap();
  let r=Rect{left:0.,top:0.,width:1000.,height:500.};let b=a.clip_body(r);
  let (id,time,_)=a.audio_drop(r,[b.left+b.width*0.5,b.top+30.]).unwrap();assert_eq!(id,"");assert!(time>0.);
  assert!(a.tracks.iter().all(|t|t["trackless"]==true));assert!(a.all_track_ids.is_empty());
 }
 #[test]fn free_lane_moves_are_document_edits_not_comp_edits(){
  let mut a=Arrangement::default();a.sync(&json!({"revision":7,"tracks":[],"clips":[{"id":"c","track":"","trackless":true,"lane":2,"kind":"audio","start_seconds":0.,"duration_seconds":1.}]})).unwrap();
  let action=a.edit("WorkstationDataSystem.MoveClip",json!({"id":"c","track":"","lane":3,"start_seconds":2.}));
  assert!(matches!(action,Action::Document{hook:"WorkstationDataSystem.MoveClip",request}if request["lane"]==3&&request["track"]==""));
  assert!(a.browser_plugin_target(Rect{left:0.,top:0.,width:1000.,height:500.},[200.,250.]).is_none());
 }
}

#[cfg(test)] mod free_canvas_tests {
 use super::*;
 fn rect()->Rect{Rect{left:100.,top:0.,width:900.,height:600.}}
 fn setup()->Arrangement{let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"real","name":"Real track","kind":"audio","gain":1.,"mute":false,"solo":false}],"clips":[{"id":"free","track":"","trackless":true,"lane":1.3125,"kind":"audio","start_seconds":2.,"duration_seconds":3.}]})).unwrap();a}
 fn input(p:[f64;2],left:bool)->Input{Input{pointer:Some(p),left,..Default::default()}}
 #[test] fn free_canvas_drag_retains_fractional_position_without_rows_or_monitors(){
  let mut a=setup();let r=rect();let b=a.clip_body(r);let p=[b.left+3./16.*b.width,b.top+126.+40.];
  assert_eq!(a.tracks.len(),1);assert_eq!(a.tracks[0]["id"],"real");assert_eq!(a.hit_free(p,r),Some(0));
  assert!(a.update(&input(p,true),r).is_empty());
  let q=[p[0]+19.,p[1]+117.25];a.update(&input(q,true),r);
  let preview=a.presentation(r,None,Value::Null);assert_eq!(preview["tracks"].as_array().unwrap().len(),1);assert_eq!(preview["clips"][0]["track"],"");
  assert!((preview["clips"][0]["free_top"].as_f64().unwrap()-(b.top+243.25)).abs()<1e-9);
  let actions=a.update(&input(q,false),r);let Action::Document{hook,request}=&actions[0]else{panic!("missing move")};
  assert_eq!(*hook,"WorkstationDataSystem.MoveClip");assert_eq!(request["track"],"");assert!((request["lane"].as_f64().unwrap()-243.25/96.).abs()<1e-9);
 }
 #[test] fn free_clip_drops_onto_audio_track_and_previews_assignment(){
  let mut a=setup();let r=rect();let b=a.clip_body(r);
  let p=[b.left+3./16.*b.width,b.top+166.];let q=[p[0]+19.,b.top+40.];
  a.update(&input(p,true),r);a.update(&input(q,true),r);
  assert_eq!(a.presentation(r,None,Value::Null)["clips"][0]["track"],"real");
  let actions=a.update(&input(q,false),r);
  assert!(matches!(&actions[0],Action::Document{hook:"WorkstationDataSystem.MoveClip",request} if request["track"]=="real"));
 }
 #[test] fn free_clip_double_click_opens_waveform(){
  let mut a=setup();let r=rect();let b=a.clip_body(r);let p=[b.left+3./16.*b.width,b.top+166.];
  a.update_at(&input(p,true),r,1.);a.update_at(&input(p,false),r,1.05);
  a.update_at(&input(p,true),r,1.15);
  assert!(a.update_at(&input(p,false),r,1.2).iter().any(|x|matches!(x,Action::OpenWaveform(id) if id=="free")));
 }
 #[test] fn empty_free_canvas_right_click_seeks_transport(){
  let mut a=setup();let r=rect();let b=a.clip_body(r);let p=[b.left+b.width*0.5,b.top+400.];
  assert!(a.update(&Input{right:true,..input(p,false)},r).iter().any(|x|matches!(x,Action::Seek(t) if (*t-8.).abs()<1e-9)));
 }
 #[test] fn vertical_bar_anchors_zoom_and_pans_free_positions_without_editing_document(){
  let mut a=setup();let r=rect();let rail=Rect{left:65.,top:80.,width:26.,height:420.};a.set_vertical_rail(rail);
  let p=[78.,210.];let origin=a.free_lane_at(r,p);a.update(&input(p,true),r);
  let q=[p[0]-69.31471805599453,p[1]-35.];assert!(a.update(&input(q,true),r).is_empty());
  assert!((a.vertical_zoom-0.5).abs()<1e-9);assert!((a.free_lane_at(r,q)-origin).abs()<1e-9);
  a.update(&input(q,false),r);assert!(!a.is_interacting());assert_eq!(a.revision,Some(1));
  let view=a.presentation(r,None,Value::Null);assert_eq!(view["timeline_bars"]["vertical"][2],26.);assert_eq!(a.clips[0]["lane"],1.3125);
 }
 #[test]fn empty_canvas_drop_preserves_pointer_position_and_scroll(){let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[],"clips":[]})).unwrap();a.vertical_zoom=0.5;a.vertical_offset=500.;let r=rect();let b=a.clip_body(r);assert!((a.free_lane_at(r,[b.left+20.,b.top+37.25])-(500.+74.5)/96.).abs()<1e-9);}
}

#[cfg(test)] mod requested_track_layout_tests {
 use super::*;
 fn document()->Value{json!({"revision":1,"tracks":[{"id":"a","kind":"audio","name":"A","gain":1.,"mute":false,"solo":false},{"id":"b","kind":"audio","name":"B","gain":1.,"mute":false,"solo":false}],"clips":[]})}
 fn canvas()->Rect{Rect{left:0.,top:0.,width:800.,height:600.}}
 #[test]fn settling_panel_does_not_cancel_edge_resize_and_reversal(){
  let mut a=Arrangement::default();a.sync(&document()).unwrap();let r=canvas();
  let input=|x,left|Input{pointer:Some([x,RULER_HEIGHT+20.]),left,..Default::default()};
  a.update_at(&input(crate::workstation::track_handles::LEFT_INSET+5.,true),r,0.);
  let eased=Rect{left:0.00001,..r};
  a.update_at(&input(crate::workstation::track_handles::LEFT_INSET-12.,true),eased,0.01);
  assert!(a.track_drag.as_ref().unwrap().resize);assert_eq!(a.heights["a"],79.);
  a.update_at(&input(crate::workstation::track_handles::LEFT_INSET-7.,true),eased,0.02);assert_eq!(a.heights["a"],84.);
  a.update_at(&input(crate::workstation::track_handles::LEFT_INSET-7.,false),eased,0.03);assert!(a.track_drag.is_none());
 }
 #[test]fn top_bottom_free_share_render_and_pick_positions(){
  let mut a=Arrangement::default();a.sync(&document()).unwrap();a.last_canvas=Some(canvas());
  assert_eq!(a.lane_layout,0);
  assert_eq!(a.row_top(0),0.);a.cycle_lane_layout();
  assert_eq!(a.row_top(1)+a.height(1),a.clip_body(canvas()).height);
  a.cycle_lane_layout();let original=a.row_top(0);a.free_tops.insert("a".into(),original+30.);
  assert_eq!(a.row_top(0),original+30.);assert_eq!(a.row_from_y(original+35.),0);
  let packet=a.presentation(canvas(),None,Value::Null);assert_eq!(packet["tracks"][0]["layout_top"],original+30.);
  a.cycle_lane_layout();assert_eq!(a.row_top(0),0.);
 }
}

#[cfg(test)] mod follow_playhead_tests {
 use super::*;
 #[test] fn follows_forward_and_loop_return_without_changing_zoom_or_stopped_view(){
  let mut s=Arrangement::default();
  s.seconds_per_width=16.;
  s.follow_playhead(Some(20.),false);assert_eq!(s.start_seconds,0.);
  s.follow_playhead(Some(20.),true);assert_eq!(s.start_seconds,16.);assert_eq!(s.seconds_per_width,16.);
  s.follow_playhead(Some(2.),true);assert_eq!(s.start_seconds,0.);
  s.follow_playhead(Some(f64::NAN),true);assert_eq!(s.start_seconds,0.);
 }
}

#[cfg(test)]
mod cc_comp_tests {
    use super::*;
    fn fixture(expanded: bool) -> Value {
        json!({"revision":1,"tracks":[
            {"id":"red","name":"CC","kind":"cc","cc_comp_parent":"red","cc_comp_index":0,"cc_comp_expanded":expanded,"cc_comp_children":["orange"],"cc_color":[1.,0.12,0.1]},
            {"id":"orange","name":"Orange","kind":"cc","cc_comp_parent":"red","cc_comp_index":1,"cc_comp_expanded":expanded,"cc_color":[1.,0.46,0.04]}
        ],"clips":[
            {"id":"r","track":"red","kind":"cc","start_seconds":0.,"duration_seconds":8.,"points":[{"offset_seconds":0.,"value":0.2}]},
            {"id":"o","track":"orange","kind":"cc","start_seconds":0.,"duration_seconds":8.,"points":[{"offset_seconds":0.,"value":0.8}]}
        ]})
    }
    fn rect()->Rect{Rect{left:0.,top:0.,width:900.,height:300.}}
    #[test]
    fn cc_comp_collapsed_displays_both_and_edits_the_picked_owner() {
        let mut a=Arrangement::default();a.sync(&fixture(false)).unwrap();
        a.start_seconds=-2.; // Expose the editable point beside the overlaid track handle.
        assert_eq!(a.tracks.len(),1);assert_eq!(a.clips.len(),2);
        let r=rect();let overlay=a.range_overlay(r);
        assert_eq!(overlay["fades"].as_array().unwrap().len(),2);
        assert_ne!(overlay["fades"][0]["color"],overlay["fades"][1]["color"]);
        assert_eq!(a.clips[0]["cc_display_offset"],-2.625);
        assert_eq!(a.clips[0]["cc_line_width"],5.25);
        assert_eq!(a.clips[1]["cc_display_offset"],2.625);
        let b=a.clip_body(r);let top=b.top+CLIP_MARGIN+10.;let h=LANE_HEIGHT-2.*CLIP_MARGIN-10.;
        let p=[b.left+(1.-a.start_seconds)*b.width/16.,top+h*0.8];
        a.update(&Input{pointer:Some(p),left:true,..Default::default()},r);
        assert!(a.update(&Input{pointer:Some(p),..Default::default()},r).is_empty());
        a.update(&Input{pointer:Some(p),left:true,..Default::default()},r);
        let actions=a.update(&Input{pointer:Some(p),..Default::default()},r);
        assert!(matches!(actions.as_slice(),[Action::Document{hook:"WorkstationDataSystem.PutClip",request}] if request["track"]=="red" && request["id"]=="r"));
        a.sync(&fixture(true)).unwrap();assert_eq!(a.tracks.len(),2);
        assert_eq!(a.tracks[1]["comp_parent"],"red");
        assert_eq!(a.range_overlay(r)["fades"][1]["line_width"],10.5);
        a.select_track("orange");assert_eq!(a.selected_track(),Some("orange"));
        assert!(a.create_comp_at(1).is_ok());
    }
    #[test]
    fn cc_rainbow_has_seven_parallel_bands_and_comp_drop_accepts_cc() {
        let mut a=Arrangement::default();let mut v=fixture(false);
        v["tracks"]=json!([{"id":"red","name":"CC","kind":"cc"}]);
        v["clips"].as_array_mut().unwrap().truncate(1);a.sync(&v).unwrap();
        let overlay=a.range_overlay(rect());let bands=overlay["fades"].as_array().unwrap();
        assert_eq!(bands.len(),7);assert_eq!(bands[0]["color"],json!(super::super::cc_comp::COLORS[0]));
        assert_eq!(bands[6]["color"],json!(super::super::cc_comp::COLORS[6]));
        let shared=a.range_overlay_with_ribbons(rect(),true);
        assert_eq!(shared["fades"].as_array().unwrap().len(),1);
        let ribbon=&shared["fades"][0];
        assert_eq!(ribbon["handles"],bands[0]["handles"]);
        assert_eq!(ribbon["curves"],bands[3]["curves"]);
        for (i,band) in bands.iter().enumerate() {
            let style=&ribbon["bands"][i];
            assert_eq!(style["color"],band["color"]);
            for (p,q) in ribbon["points"].as_array().unwrap().iter().zip(band["points"].as_array().unwrap()) {
                assert_eq!(p[0],q[0]);
                assert_eq!(p[1].as_f64().unwrap()+style["dy"].as_f64().unwrap(),q[1].as_f64().unwrap());
            }
        }
        assert!(a.comp_drop_slot(rect(),[50.,RULER_HEIGHT+20.]).is_some());
    }
}

#[cfg(test)] mod edge_trim_tests {
 use super::*;
 #[test] fn both_edges_trim_and_deselect_cancels() {
  for kind in ["audio","midi","cc"] {for edge in 0..2 {
   let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"t","name":"T","kind":kind,"gain":1.,"mute":false,"solo":false}],"clips":[{"id":"c","track":"t","kind":kind,"start_seconds":2.,"duration_seconds":4.,"points":[]}]})).unwrap();
   let r=Rect{left:0.,top:0.,width:882.,height:300.};let b=a.clip_body(r);let x=b.left+(if edge==0{2.}else{6.})/16.*b.width-if edge==1{1.}else{0.};let y=b.top+32.;
   let pointer=|x,left|Input{pointer:Some([x,y]),left,..Default::default()};
   a.update(&pointer(x,true),r);assert!(a.trim_drag.is_some(),"{kind} {edge}");
   let end=x+(if edge==0{1.}else{-1.})/16.*b.width;
   a.update(&pointer(end,true),r);let actions=a.update(&pointer(end,false),r);
   assert!(matches!(&actions[0],Action::Document{hook:"WorkstationDataSystem.TrimClip",request} if request[if edge==0{"start_fraction"}else{"end_fraction"}]==if edge==0{0.25}else{0.75}));
   a.update(&pointer(x,true),r);a.update(&Input{deselect_pressed:true,..Default::default()},r);assert!(!a.is_interacting());assert!(a.selected_clip.is_none());
  }}
 }
}

#[cfg(test)]
mod cc3d_editor_tests {
    use super::*;
    fn canvas()->Rect{Rect{left:0.,top:0.,width:1000.,height:600.}}
    fn snapshot()->Value{json!({"revision":1,"tracks":[{"id":"three","name":"3D CC","kind":"cc3d"}],
        "clips":[{"id":"coil","track":"three","kind":"cc3d","start_seconds":0.,"duration_seconds":4.,
            "generator":{"position_turns":0.,"speed_turns_per_second":0.25,"depth":1.,"offset":0.,"output":"wrapped"}}]})}
    #[test]
    fn separate_component_creates_a_generator_and_valid_surface(){
        let empty=json!({"revision":0,"tracks":[],"clips":[]});
        let Action::Document{request,..}=create_track(&empty,"cc3d").unwrap()else{panic!()};
        assert_eq!(request["kind"],"cc3d");assert_eq!(request["name"],"3D CC 1");
        let snapshot=snapshot();
        let Action::Document{request,..}=create_clip(&snapshot,"three",8.).unwrap()else{panic!()};
        assert_eq!(request["kind"],"cc3d");assert_eq!(request["generator"]["speed_turns_per_second"],0.25);
        assert!(request["points"].is_null());
        let mut a=Arrangement::default();a.sync(&snapshot).unwrap();a.cc3d_editor=Some("coil".into());
        assert!(super::super::plugin_surface::valid(&json!({"groups":[a.cc3d_editor_surface(canvas())]})));
        assert_eq!(a.range_overlay(canvas())["fades"][0]["mesh"].as_array().unwrap().len(),3584);
    }
    #[test]
    fn controls_commit_revisioned_edits_without_changing_original(){
        let mut a=Arrangement::default();a.sync(&snapshot()).unwrap();a.cc3d_editor=Some("coil".into());
        let layout=cc3d_layout(canvas());let plus=layout.rows[1].2;
        let input=Input{pointer:Some([plus[0]+plus[2]*0.5,plus[1]+plus[3]*0.5]),left:true,..Default::default()};
        let actions=a.update(&input,canvas());assert_eq!(actions.len(),1);
        let Action::Document{hook,request}=&actions[0]else{panic!()};
        assert_eq!(*hook,"WorkstationDataSystem.PutClip");assert_eq!(request["document_revision"],1);
        assert_eq!(request["generator"]["speed_turns_per_second"],0.375);
        assert_eq!(a.clips[0]["generator"]["speed_turns_per_second"],0.25);
        a.update(&Input{escape:true,..Default::default()},canvas());assert!(!a.cc3d_editor_open());
    }
    #[test]
    fn editor_survives_accepted_revision_and_uses_latest_generator(){
        let mut a=Arrangement::default();let mut data=snapshot();a.sync(&data).unwrap();a.cc3d_editor=Some("coil".into());
        let plus=cc3d_layout(canvas()).rows[1].2;
        let pointer=Some([plus[0]+plus[2]*0.5,plus[1]+plus[3]*0.5]);
        let actions=a.update(&Input{pointer,left:true,..Default::default()},canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        data["revision"]=json!(2);data["clips"][0]=request.clone();
        a.sync(&data).unwrap();assert!(a.cc3d_editor_open());
        a.update(&Input{pointer,left:false,..Default::default()},canvas());
        let actions=a.update(&Input{pointer,left:true,..Default::default()},canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        assert_eq!(request["document_revision"],2);
        assert_eq!(request["generator"]["speed_turns_per_second"],0.5);
    }
    #[test]
    fn speed_ramp_and_end_control_change_playback_and_helix(){
        let mut a=Arrangement::default();let mut data=snapshot();a.sync(&data).unwrap();a.cc3d_editor=Some("coil".into());
        let before=a.range_overlay(canvas())["fades"][0]["mesh"].clone();
        let press=|rect:[f64;4]|Input{pointer:Some([rect[0]+rect[2]*0.5,rect[1]+rect[3]*0.5]),left:true,..Default::default()};
        let actions=a.update(&press(cc3d_layout(canvas()).ramps[1]),canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        assert_eq!(request["generator"]["controls"]["speed_turns_per_second"][0]["value"],0.25);
        assert_eq!(request["generator"]["controls"]["speed_turns_per_second"][1]["value"],0.75);
        data["revision"]=json!(2);data["clips"][0]=request.clone();a.sync(&data).unwrap();
        assert_ne!(before,a.range_overlay(canvas())["fades"][0]["mesh"]);
        a.update(&Input::default(),canvas());
        let actions=a.update(&press(cc3d_layout(canvas()).ends[1].2),canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        assert_eq!(request["generator"]["controls"]["speed_turns_per_second"][0]["value"],0.25);
        assert_eq!(request["generator"]["controls"]["speed_turns_per_second"][1]["value"],0.875);
        let g=super::super::automation_3d::parse(&request["generator"],4.).unwrap();
        assert!((g.evaluate(4.).phase_turns-2.25).abs()<1e-9);
        data["revision"]=json!(3);data["clips"][0]=request.clone();a.sync(&data).unwrap();a.update(&Input::default(),canvas());
        let actions=a.update(&press(cc3d_layout(canvas()).ramps[1]),canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        assert!(request["generator"]["controls"]["speed_turns_per_second"].is_null());
        assert_eq!(request["generator"]["speed_turns_per_second"],0.25);
    }
    #[test]
    fn ramp_endpoint_edits_preserve_existing_interior_points(){
        let mut data=snapshot();data["clips"][0]["generator"]["controls"]=json!({"depth":[
            {"offset_seconds":0.,"value":1.},{"offset_seconds":2.,"value":0.7},{"offset_seconds":4.,"value":0.5}]});
        let mut a=Arrangement::default();a.sync(&data).unwrap();a.cc3d_editor=Some("coil".into());
        let r=cc3d_layout(canvas()).ends[2].2;
        let actions=a.update(&Input{pointer:Some([r[0]+r[2]*0.5,r[1]+r[3]*0.5]),left:true,..Default::default()},canvas());
        let Action::Document{request,..}=&actions[0]else{panic!()};
        let points=&request["generator"]["controls"]["depth"];
        assert_eq!(points[0],data["clips"][0]["generator"]["controls"]["depth"][0]);
        assert_eq!(points[1],data["clips"][0]["generator"]["controls"]["depth"][1]);
        assert_eq!(points[2]["offset_seconds"],4.);assert_eq!(points[2]["value"],0.6);
    }
    #[test]
    fn double_click_on_empty_3d_lane_proposes_a_new_clip(){
        let mut a=Arrangement::default();let mut data=snapshot();data["clips"]=json!([]);a.sync(&data).unwrap();
        let top=a.clip_body(canvas()).top;let input=|left|Input{pointer:Some([200.,top+30.]),left,..Default::default()};
        a.update_at(&input(true),canvas(),0.);a.update_at(&input(false),canvas(),0.05);
        a.update_at(&input(true),canvas(),0.1);let actions=a.update_at(&input(false),canvas(),0.15);
        assert!(actions.iter().any(|a|matches!(a,Action::Document{hook:"WorkstationDataSystem.PutClip",request} if request["kind"]=="cc3d")));
    }
}


#[cfg(test)] mod shifted_handle_tests {
    use super::*;
    fn ready()->Arrangement {
        let mut state=Arrangement::default();
        state.sync(&json!({"revision":1,"tracks":[{"id":"audio","name":"Audio","kind":"audio","gain":1.,"mute":false,"solo":false}],"clips":[]})).unwrap();
        state
    }
    fn canvas()->Rect{Rect{left:40.,top:20.,width:900.,height:400.}}
    fn point(state:&Arrangement,x:f64)->[f64;2]{[canvas().left+x,canvas().top+RULER_HEIGHT+state.height(0)*0.5]}
    fn click(state:&mut Arrangement,p:[f64;2],at:f64)->Vec<Action>{
        let first=state.update_at(&Input{pointer:Some(p),left:true,..Default::default()},canvas(),at);
        assert!(first.is_empty());
        state.update_at(&Input{pointer:Some(p),..Default::default()},canvas(),at+0.02)
    }
    #[test]fn lane_extends_to_left_edge_outside_handle(){
        for x in [0.,crate::workstation::track_handles::LEFT_INSET-0.01] {
            let mut state=ready();let p=point(&state,x);
            assert!(!state.track_handle_hit(0,canvas(),p));
            assert_eq!(state.browser_plugin_target(canvas(),p).unwrap()["id"],"audio");
            let action=state.update_at(&Input{pointer:Some(p),right:true,..Default::default()},canvas(),1.);
            assert!(matches!(action.as_slice(),[Action::TimeMenu(_,_)|Action::ClipMenu(_)]));
            assert!(state.track_drag.is_none());
        }
    }
    #[test]fn shifted_handle_keeps_menu_drag_and_plugin_target(){
        let mut state=ready();let p=point(&state,crate::workstation::track_handles::LEFT_INSET+6.);
        assert!(state.track_handle_hit(0,canvas(),p));
        assert_eq!(state.browser_plugin_target(canvas(),p).unwrap()["id"],"audio");
        assert!(state.update_at(&Input{pointer:Some(p),left:true,..Default::default()},canvas(),1.).is_empty());
        assert!(state.track_drag.is_some());
        state.cancel_interaction();
        state.update_at(&Input{pointer:Some(p),..Default::default()},canvas(),1.1);
        assert!(matches!(state.update_at(&Input{pointer:Some(p),right:true,..Default::default()},canvas(),1.2).as_slice(),[Action::TrackMenu(id)] if id=="audio"));
    }
    #[test]fn shifted_handle_and_lane_body_keep_double_click_actions(){
        for x in [crate::workstation::track_handles::LEFT_INSET+6.,handle_width()+1.,body_offset()+24.] {
            let mut state=ready();let p=point(&state,x);
            assert!(click(&mut state,p,1.).is_empty());
            assert!(matches!(click(&mut state,p,1.1).as_slice(),[Action::OpenTrackPlugins(id)] if id=="audio"));
        }
    }
}

#[cfg(test)]mod meter_track_interaction_tests{
    use super::*;
    fn snapshot()->Value{json!({"revision":1,"tracks":[{"id":"m","name":"Meter","kind":"meter"}],"clips":[{"id":"r","track":"m","kind":"meter","start_seconds":1.,"duration_seconds":4.,"sample_rate":48000,"span_frames":192000,"meter":{"numerator":4,"denominator":4}}]})}
    #[test]fn meter_track_component_resize_and_signature_gestures(){
        let Action::Document{request,..}=create_track(&json!({"revision":0,"tracks":[],"clips":[]}),"meter").unwrap()else{panic!()};assert_eq!(request["kind"],"meter");
        let Action::Document{request,..}=create_clip(&snapshot(),"m",8.).unwrap()else{panic!()};assert_eq!(request["duration_seconds"],8.);
        let mut a=Arrangement::default();a.sync(&snapshot()).unwrap();let r=Rect{left:0.,top:0.,width:1000.,height:400.};let b=a.clip_body(r);
        let x=b.left+5./16.*b.width-1.;let y=b.top+32.;
        let pointer=|x,left|Input{pointer:Some([x,y]),left,..Default::default()};
        a.update(&pointer(x,true),r);assert!(a.trim_drag.is_some());
        let end=x+4./16.*b.width;a.update(&pointer(end,true),r);
        let preview=a.range_overlay(r);assert!(preview["fades"].as_array().unwrap().iter().any(|f|f["kind"]=="meter"&&f["reading"]=="120.000 BPM · 4/4"));
        let actions=a.update(&pointer(end,false),r);assert!(matches!(&actions[0],Action::Document{hook:"WorkstationDataSystem.TrimClip",request}if request["end_fraction"]==2.));
        let mut a=Arrangement::default();a.sync(&snapshot()).unwrap();let p=[b.left+2./16.*b.width,y];
        let actions=a.update(&Input{pointer:Some(p),right:true,alt:true,..Default::default()},r);assert!(matches!(actions.as_slice(),[Action::MeterClipMenu(id)] if id=="r"));
        let mut a=Arrangement::default();let mut empty=snapshot();empty["clips"]=json!([]);a.sync(&empty).unwrap();
        let click=|left|Input{pointer:Some([200.,b.top+30.]),left,..Default::default()};
        a.update_at(&click(true),r,0.);a.update_at(&click(false),r,0.05);a.update_at(&click(true),r,0.1);
        let actions=a.update_at(&click(false),r,0.15);
        assert!(actions.iter().any(|a|matches!(a,Action::Document{hook:"WorkstationDataSystem.PutClip",request}if request["kind"]=="meter")));

    }
}

#[cfg(test)]mod desktop_marquee_tests{
 use super::*;
 fn setup()->(Arrangement,Rect){let mut a=Arrangement::default();a.sync(&json!({"revision":1,"tracks":[{"id":"a","name":"A","kind":"midi","gain":1.,"mute":false,"solo":false},{"id":"b","name":"B","kind":"midi","gain":1.,"mute":false,"solo":false}],"clips":[{"id":"one","track":"a","kind":"midi","start_seconds":2.,"duration_seconds":2.},{"id":"two","track":"b","kind":"midi","start_seconds":3.,"duration_seconds":2.}]})).unwrap();(a,Rect{left:0.,top:0.,width:1000.,height:400.})}
 fn pointer(p:[f64;2],left:bool)->Input{Input{pointer:Some(p),left,..Default::default()}}
 #[test]fn box_selects_intersected_clips_without_seeking_or_document_edits(){let(mut a,r)=setup();let b=a.clip_body(r);let p=[b.left+b.width/16.,b.top+2.];assert!(a.update(&pointer(p,true),r).is_empty());assert!(a.marquee.is_some());let end=[b.left+b.width*6./16.,b.top+170.];assert!(a.update(&pointer(end,true),r).is_empty());assert_eq!(a.selected_clips.len(),2);assert!(a.selection_overlay(r)["rect"].is_array());assert!(a.update(&pointer(end,false),r).is_empty());assert_eq!(a.selected_clips.len(),2);assert!(a.marquee.is_none());let edits=a.update(&Input{delete:true,..Default::default()},r);assert!(matches!(edits.as_slice(),[Action::Document{hook:"WorkstationDataSystem.RemoveClip",request}]if request["ids"]==json!(["one","two"])));}
 #[test]fn audio_center_click_selects_and_double_click_opens_without_seek(){let(mut a,r)=setup();a.tracks[0]["kind"]=json!("audio");a.clips[0]["kind"]=json!("audio");let b=a.clip_body(r);let p=[b.left+b.width*3./16.,b.top+a.height(0)*0.5];assert!(a.update_at(&pointer(p,true),r,1.).is_empty());assert!(a.update_at(&pointer(p,false),r,1.01).is_empty());assert_eq!(a.selected_clip(),Some("one"));assert!(a.update_at(&pointer(p,true),r,1.1).is_empty());assert!(matches!(a.update_at(&pointer(p,false),r,1.11).as_slice(),[Action::OpenWaveform(id)]if id=="one"));}
 #[test]fn clear_lanes_cover_tracks_only(){let(a,r)=setup();let before=a.clips.clone();let glass=a.lane_glass_surface(r);assert!(super::super::plugin_surface::valid(&json!({"groups":[glass.clone()]})));let faces=glass["browser_faces"].as_array().unwrap();let body=a.clip_body(r);assert!(!faces.is_empty());for f in faces{assert_eq!(f["radius"],json!(0.));assert!(f["polygon"].is_null());let top=f["rect"][1].as_f64().unwrap();let bottom=top+f["rect"][3].as_f64().unwrap();assert!((0..a.tracks.len()).any(|row|top>=body.top+a.row_top(row)-1e-8&&bottom<=body.top+a.row_top(row)+a.height(row)+1e-8));}assert_eq!(faces[0]["alpha"],json!(20./255.));assert_eq!(a.clips,before);assert!(glass["grid"].is_null());let mut empty=a;empty.tracks.clear();assert!(empty.lane_glass_surface(r).is_null());}
 #[test]fn clip_window_gestures_separate_extension_stretch_and_source_start(){let(mut a,r)=setup();let b=a.clip_body(r);let y=b.top+a.height(0)*0.5;let end=[b.left+b.width*4./16.-1.,y];a.update(&pointer(end,true),r);let out=a.update(&pointer([end[0]+b.width/16.,y],false),r);assert!(matches!(out.as_slice(),[Action::Document{hook:"WorkstationDataSystem.TrimClip",request}]if request["end_fraction"].as_f64().unwrap()>1.));let(mut a,r)=setup();a.warp_tools=true;let mut input=pointer(end,true);input.alt=true;a.update(&input,r);input.left=false;input.pointer=Some([end[0]+b.width/16.,y]);assert!(matches!(a.update(&input,r).as_slice(),[Action::Document{hook:"WorkstationDataSystem.EditClip",request}]if request["action"]=="stretch"));let(mut a,r)=setup();let p=[b.left+b.width*3./16.,y];let mut input=pointer(p,true);input.command=true;input.alt=true;a.update(&input,r);input.left=false;input.pointer=Some([p[0]-b.width/32.,y]);assert!(matches!(a.update(&input,r).as_slice(),[Action::Document{hook:"WorkstationDataSystem.EditClip",request}]if request["action"]=="source_start"&&request["seconds"].as_f64().unwrap()>0.));}
 #[test]fn reverse_box_and_escape_are_view_only(){let(mut a,r)=setup();let b=a.clip_body(r);let end=[b.left+b.width/16.,b.top+2.];let p=[b.left+b.width*6./16.,b.top+170.];a.update(&pointer(p,true),r);a.update(&pointer(end,true),r);assert_eq!(a.selected_clips.len(),2);a.update(&Input{escape:true,..pointer(end,true)},r);assert!(a.marquee.is_none());assert_eq!(a.revision,Some(1));}
 #[test]fn right_click_menu_shift_seek_and_negative_time_rebase(){for right in [true,false]{let(mut a,r)=setup();let b=a.clip_body(r);let p=[b.left+b.width/2.,b.top+25.];let actions=a.update(&Input{right,left:!right,shift:!right,..pointer(p,false)},r);if right {assert!(matches!(actions.as_slice(),[Action::TimeMenu(t,_)]if *t==8.));}else{assert!(matches!(actions.as_slice(),[Action::Seek(t)]if *t==8.));}assert!(a.marquee.is_none());}
 let(mut a,r)=setup();a.start_seconds=-4.;let b=a.clip_body(r);let actions=a.update(&Input{right:true,..pointer([b.left+b.width/16.,b.top+2.],false)},r);assert!(matches!(actions.as_slice(),[Action::Rebase{request,..}]if request.shift>0.&&request.seek==Some(request.shift-3.)));}
}
