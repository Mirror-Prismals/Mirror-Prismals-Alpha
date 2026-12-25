//! Application-worker recording. The native callback supplies bounded timestamped
//! input blocks; it never calls this module or edits the document.
//! Source: DawTransportSystem startRecording, DawClipSystem mergePendingRecords,
//! and Host/DawAudioPlaylists::Trim in the preserved Cardinal tree.
use super::{
    document::{Clip, Content, State as Document, Track},
    playback::Source,
    track_io::TrackIo,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
#[cfg(test)]
const FORMER_MAX_VALUES: usize = 16_777_216;
use super::limits::{CLIPS as MAX_CLIPS, SOURCES as MAX_SOURCES};

// Native capture is limited by available disk and the timeline bounds.
// Only the browser's memory-backed filesystem shares a resident PCM budget.
fn check_pcm_capacity(stored:usize,pending:usize,incoming:usize)->Result<(),String> {
    let total=stored.checked_add(pending).and_then(|n|n.checked_add(incoming)).ok_or("PCM length overflow")?;
    if !crate::platform_runtime::pcm_file::AVAILABLE && total>super::drum_sample::MAX_TIMELINE_VALUES {
        return Err("capture would exceed this host's in-memory PCM capacity".into());
    }
    Ok(())
}

#[derive(Clone)]
struct Take {
    track: String,
    playlist:usize,
    start: u64,
    frames: usize,
    channels: usize,
    route: TrackIo,
    loop_range: Option<[u64; 2]>,
    writer: Arc<std::sync::Mutex<super::pcm::Spool>>,
}
impl Take {
    fn continues(&self,route:TrackIo,channels:usize,position:u64,range:Option<[u64;2]>)->bool {
        if self.route!=route || self.channels!=channels || self.loop_range!=range {return false;}
        let expected=self.start+self.frames as u64;
        let mapped=match range {
            Some([a,b]) if expected>=b=> a+(expected-a)%(b-a),
            _=>expected,
        };
        mapped==position
    }
}
#[derive(Clone, Default)]
pub(super) struct State {
    rate: u32,
    next_capture: Option<u64>,
    recording: bool,
    punch: Option<[f64;2]>,
    playing: bool,
    enabled: BTreeSet<String>,
    captured_audio: BTreeSet<String>,
    destinations:BTreeMap<String,usize>,
    pending: Vec<Take>,
    serial: u64,
    midi_events: Vec<Value>,
    pub(super) midi:super::midi_capture::State,
    pub(super) automation:super::automation_capture::Recorder,
}
impl State {
    pub fn status(&self) -> Value {
        json!({"punch_seconds":self.punch,"recording":self.recording,"playing":self.playing,"sample_rate":self.rate,
            "active_record_tracks":self.captured_audio.iter().cloned().chain(self.midi.enabled()).chain(self.automation.enabled()).collect::<BTreeSet<_>>(),
            "next_capture_frame":self.next_capture,"record_enabled_tracks":self.enabled.iter().cloned().chain(self.midi.enabled()).chain(self.automation.enabled()).collect::<BTreeSet<_>>(),
            "pending_frames":self.pending.iter().map(|t|t.frames).sum::<usize>(),
            "pending_samples":self.pending.iter().map(|t|t.frames*t.channels).sum::<usize>(),
            "sequence":self.serial,"midi_events":self.midi_events,
            "midi_recording_supported":true,"midi":self.midi.status()})
    }
    pub(super) fn can_rebase(&self) -> bool {
        !self.recording && self.pending.is_empty() && !self.midi.pending()
    }
    pub(super) fn pending_commit(&self) -> bool {
        !self.pending.is_empty() || self.midi.pending() || self.automation.pending()
    }
    pub(super) fn shift_punch(&mut self, delta: f64) {
        self.punch = self.punch.and_then(|[a, b]| {
            let start = (a + delta).max(0.);
            let end = (b + delta).min(86400.);
            (end > start).then_some([start, end])
        });
    }
    pub fn busy(&self,id:&str)->bool {self.automation.owns(id)||self.midi.owns(id)||(self.recording&&self.enabled.contains(id))||self.pending.iter().any(|take|take.track==id)}
    pub fn enabled(&self, id: &str) -> bool {
        self.enabled.contains(id)
    }
    pub fn disarm(&mut self, id: &str) {
        self.captured_audio.remove(id);self.enabled.remove(id);self.midi.disarm(id);self.automation.disarm(id);
    }
}
impl Document {
    // Transient transport state, never an edit or an undo-history barrier.
    pub(crate) fn audio_punch(&self)->Option<[f64;2]> { self.recording.punch }
    pub(crate) fn toggle_audio_punch(&mut self, range:Option<[f64;2]>)->Result<String,String>{
        if self.audio_punch().is_some() {return self.set_audio_punch(None);}
        let range=range.ok_or("Select a time range on the timeline for audio punch")?;
        self.set_audio_punch(Some(range))
    }
    pub(crate) fn set_audio_punch(&mut self, range:Option<[f64;2]>)->Result<String,String>{
        if self.recording.recording{return Err("Stop recording before changing audio punch".into());}
        let Some([a,b])=range else {
            self.recording.punch=None;
            return Ok("Audio punch off".into());
        };
        if !(a>=0. && b<=86400. && b>a) {
            return Err("Select a time range on the timeline for audio punch".into());
        }
        self.recording.punch=Some([a,b]);
        Ok(format!("Audio punch {:.3}–{:.3} s on armed lanes",a-self.timeline_zero_seconds,b-self.timeline_zero_seconds))
    }
}

// Session clips have fractional-second boundaries. Rounding an exact sample
// boundary through two additions must not produce a microscopic third clip.
const EDGE_EPSILON: f64 = 1e-9;
pub(super) fn overlaps(c: &Clip, a: f64, b: f64) -> bool {
    c.start < b - EDGE_EPSILON && c.start + c.duration() > a + EDGE_EPSILON
}

// Use the same edit for the audible playlist and the silent comp lanes.
// If both pieces survive, reserve the second ID across *all* playlists.
pub(super) fn punch_remainders(
    old: &Clip,
    a: f64,
    b: f64,
    reserved: &mut BTreeSet<String>,
) -> Result<(Option<Clip>, Option<Clip>), String> {
    if !matches!(old.content, Content::Audio { .. }) {
        return Err("Audio recording cannot replace non-audio content".into());
    }
    let end = old.start + old.duration();
    let left = (old.start < a - EDGE_EPSILON)
        .then(|| super::timeline_edits::slice_unwarped(old, old.start, a))
        .transpose()?;
    let mut right = (end > b + EDGE_EPSILON)
        .then(|| super::timeline_edits::slice_unwarped(old, b, end))
        .transpose()?;
    if let (Some(_), Some(c)) = (&left, &mut right) {
        c.id = identity("record-split", reserved);
        reserved.insert(c.id.clone());
    }
    Ok((left, right))
}

fn check_warp_span(doc: &Document, rec: &State, start: u64, end: u64) -> Result<(), String> {
    let a = start as f64 / rec.rate as f64;
    let b = end as f64 / rec.rate as f64;
    for (id, entry) in &doc.warp.entries {
        if !entry.map.enabled { continue; }
        let Some(c) = doc.clips.get(id) else { continue };
        if rec.enabled.contains(&c.track)
            && rec.destinations.get(&c.track) == Some(&0)
            && overlaps(c, a, b)
        {
            return Err("Recording overlaps warped audio. Disable Warp or record to a comp lane.".into());
        }
    }
    Ok(())
}

// A Record command can be a zero-frame packet. Reject an impossible punch
// there, before the count-in or the first preamp/PCM write. The commit still
// rechecks the exact result for sessions edited during a take.
fn preflight(doc: &Document, rec: &State, position: u64, range: Option<[u64; 2]>) -> Result<(), String> {
    if rec.enabled.is_empty() { return Ok(()); }
    if doc.sources.len() + rec.enabled.len() > MAX_SOURCES {
        return Err("Not enough free audio sources for all armed lanes".into());
    }
    let (start, end) = if let Some(punch) = rec.punch {
        let [from, to] = punch.map(|t| (t * rec.rate as f64).round() as u64);
        let earliest = range.map_or(position, |[a, _]| a.min(position));
        let start = earliest.max(from);
        let end = range.map_or(to, |[_, b]| b.min(to));
        if start >= end {
            return Err("Punch range is outside the recording path. Adjust the cursor, loop or punch range.".into());
        }
        (start, end)
    } else {
        (position, position + 1)
    };
    check_warp_span(doc, rec, start, end)?;
    // The first write can be partway through the loop. Only reserve the
    // later loop start here when we must wrap before reaching punch-in.
    let cursor = match range {
        Some([a,b]) if position>=b => a+(position-a)%(b-a),
        _=>position,
    };
    let at = (if cursor<end { cursor.max(start) } else { start }) as f64 / rec.rate as f64;
    let divides = |c: &Clip| c.start + EDGE_EPSILON < at && at + EDGE_EPSILON < c.start + c.duration();
    let mut splits = doc.clips.values().filter(|c| {
        rec.destinations.get(&c.track) == Some(&0) && divides(c)
    }).count();
    for (track,&lane) in &rec.destinations {
        if lane!=0 {
            splits += doc.audio_playlists.comp_clips(track,lane).iter().filter(|c|divides(c)).count();
        }
    }
    if doc.clips.len() + doc.audio_playlists.extra_count() + rec.enabled.len() + splits > MAX_CLIPS {
        return Err("Not enough free clips to record and keep both sides of the punch".into());
    }
    Ok(())
}

// Return only samples inside the punch window, in timeline order even when
// the capture packet wraps around the transport loop. Compress that loop to
// the retained interval so comp lane pass numbers still advance once per lap.
fn punch_segments(timeline:u64,frames:usize,range:Option<[u64;2]>,punch:[u64;2])
    ->Vec<(u64,std::ops::Range<usize>,Option<[u64;2]>)>{
    let [start,end]=punch;
    let mut out=Vec::new();
    let mut cursor=timeline;
    let mut consumed=0;
    while consumed<frames{
        let mut count=(frames-consumed)as u64;
        if let Some([a,b])=range{
            if cursor>=b {cursor=a+(cursor-a)%(b-a);}
            count=count.min(b-cursor);
        }
        let from=cursor.max(start);
        let to=(cursor+count).min(end);
        if from<to{
            let keep_loop=range.map(|[a,b]|[a.max(start),b.min(end)]).filter(|[a,b]|b>a);
            out.push((from,consumed+(from-cursor)as usize..consumed+(to-cursor)as usize,keep_loop));
        }
        cursor+=count;
        consumed+=count as usize;
    }
    out
}

fn unsigned(input: &Value, key: &str) -> Result<u64, String> {
    input[key]
        .as_u64()
        .ok_or_else(|| format!("{key} must be an unsigned sample-frame integer"))
}
fn flag(input: &Value, key: &str) -> Result<bool, String> {
    input[key]
        .as_bool()
        .ok_or_else(|| format!("{key} must be boolean"))
}
fn scalar(value: &Value) -> Result<f32, String> {
    value
        .as_f64()
        .filter(|v| v.is_finite() && v.abs() <= 64.)
        .map(|v| v as f32)
        .ok_or_else(|| "input PCM must be finite within +/-64".into())
}
struct Inputs {
    physical: Vec<Vec<f32>>,
    virtual_mic: Option<Vec<f32>>,
    desktop: Option<Vec<Vec<f32>>>,
}
impl Inputs {
    fn parse(v: &Value, frames: usize) -> Result<Self, String> {
        if frames == 0 && v.is_null() {
            return Ok(Self {
                physical: vec![],
                virtual_mic: None,desktop:None,
            });
        }
        let channel = |v: &Value| {
            v.as_array()
                .filter(|a| a.len() == frames)
                .ok_or("capture channels must match frames")?
                .iter()
                .map(scalar)
                .collect::<Result<Vec<_>, String>>()
        };
        let physical = v["physical"]
            .as_array()
            .filter(|a| a.len() <= 256)
            .ok_or("capture requires bounded physical channels")?
            .iter()
            .map(channel)
            .collect::<Result<Vec<_>, _>>()?;
        let virtual_mic = v
            .get("virtual_mic")
            .filter(|v| !v.is_null())
            .map(channel)
            .transpose()?;
        let desktop=v.get("desktop_audio").filter(|v|!v.is_null()).map(|v|{let a=v.as_array().filter(|a|a.len()==2).ok_or("desktop audio requires stereo")?;a.iter().map(channel).collect::<Result<Vec<_>,String>>()}).transpose()?;
        Ok(Self {
            desktop,physical,
            virtual_mic,
        })
    }
    fn select(&self, io: TrackIo, frames: usize) -> Option<(usize, Arc<[f32]>)> {
        if io.desktop_audio {return self.desktop.as_ref().map(|d|(2,(0..frames).flat_map(|i|[d[0][i],d[1][i]]).collect::<Vec<_>>().into()));}
        if io.use_virtual_input {
            return self
                .virtual_mic
                .as_ref()
                .map(|v| (1, Arc::from(v.as_slice())));
        }
        if io.stereo_input_pair_12 || io.stereo_pair.is_some() {
            let [left,right]=io.stereo_pair.unwrap_or([0,1]);
            let l=self.physical.get(left)?;
            let r=if io.stereo_pair.is_some(){self.physical.get(right)?}else{self.physical.get(right).unwrap_or(l)};
            Some((
                2,
                (0..frames)
                    .flat_map(|i| [l[i], r[i]])
                    .collect::<Vec<_>>()
                    .into(),
            ))
        } else {
            self.physical
                .get(io.physical_input_index)
                .map(|v| (1, Arc::from(v.as_slice())))
        }
    }
}
fn loop_range(input: &Value) -> Result<Option<[u64; 2]>, String> {
    if input.get("loop_start_frame").is_none() && input.get("loop_end_frame").is_none() {
        return Ok(None);
    }
    let a = unsigned(input, "loop_start_frame")?;
    let b = unsigned(input, "loop_end_frame")?;
    if b <= a {
        return Err("recording loop end must follow its start".into());
    }
    Ok(Some([a, b]))
}
fn validate_midi(
    input: &Value,
    capture_start: u64,
    frames: usize,
    tracks: &BTreeMap<String, Track>,
) -> Result<Vec<Value>, String> {
    let Some(events) = input.get("midi_events") else {
        return Ok(vec![]);
    };
    let events = events
        .as_array()
        .filter(|a| a.len() <= 4096)
        .ok_or("midi_events must be a bounded timestamped event array")?;
    let mut previous = capture_start;
    for event in events {
        let at = unsigned(event, "capture_frame")?;
        if at < previous || at < capture_start || at >= capture_start + frames as u64 {
            return Err("MIDI events must be ordered inside their capture block".into());
        }
        previous = at;
        let id = event["track"]
            .as_str()
            .ok_or("MIDI capture track required")?;
        if !tracks.get(id).is_some_and(|t| t.kind == "midi") {
            return Err("MIDI capture track must name a MIDI lane".into());
        }
        if super::midi_capture::controller(event)?.is_some() { continue; }
        if !event["pitch"].as_u64().is_some_and(|v| v <= 127) {
            return Err("MIDI pitch must be 0..127".into());
        }
        if !event["velocity"]
            .as_f64()
            .is_some_and(|v| v.is_finite() && (0. ..=1.).contains(&v))
        {
            return Err("MIDI velocity must be 0..1 (zero is note off)".into());
        }
        if let Some(v) = event.get("tuning_cents") {
            if !v.as_f64().is_some_and(|v| v.is_finite()) {
                return Err("MIDI tuning must be finite".into());
            }
        }
    }
    Ok(events.clone())
}
/// Every validation and capacity check completes before publishing the staged
/// recorder or document. A rejected block can be retried without duplicate PCM.
pub(super) fn capture(document: &mut Document, input: &Value) -> Result<Value, String> {
    let rate = unsigned(input, "sample_rate")?;
    if !(8000..=192000).contains(&rate) {
        return Err("capture sample rate must be 8000..192000".into());
    }
    let frames = unsigned(input, "frames")? as usize;
    if frames > 4096 {
        return Err("capture blocks are limited to 4096 frames".into());
    }
    let capture_start = unsigned(input, "capture_start_frame")?;
    let capture_end = capture_start
        .checked_add(frames as u64)
        .ok_or("capture clock overflow")?;
    let timeline = unsigned(input, "timeline_start_frame")?;
    if timeline
        .checked_add(frames as u64)
        .is_none_or(|v| v > rate * 86_400)
    {
        return Err("capture exceeds the document's one-day timeline".into());
    }
    let playing = flag(input, "playing")?;
    let recording = flag(input, "recording")?;
    if recording && !playing {
        return Err("recording requires playing transport".into());
    }
    let loop_range = loop_range(input)?;
    if loop_range.is_some_and(|r| r[1] > rate * 86_400) {
        return Err("recording loop exceeds the document timeline".into());
    }
    let pcm = Inputs::parse(&input["live_inputs"], frames)?;
    if let Some(player) = input.get("player_audio") {
        let channels = player
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or("player_audio requires two planar channels")?;
        for values in channels {
            let values = values
                .as_array()
                .filter(|v| v.len() == frames)
                .ok_or("player_audio channels must match capture frames")?;
            for value in values {
                scalar(value)?;
            }
        }
    }
    let midi = validate_midi(input, capture_start, frames, &document.tracks)?;
    let mut next = document.recording.clone();
    if frames > 0 && next.next_capture.is_some_and(|n| n != capture_start) {
        return Err(
            "capture discontinuity: stop and commit before accepting a new capture clock".into(),
        );
    }
    if next.rate != 0 && next.rate != rate as u32 && !next.pending.is_empty() {
        return Err("stop and commit before changing capture sample rate".into());
    }
    next.rate = rate as u32;
    let starting = recording && !next.recording;
    if starting {
        if !next.pending.is_empty() || next.automation.pending() {
            return Err(
                "previous recording must be committed while stopped before starting another".into(),
            );
        }
        next.automation.start(document)?;
        next.enabled = document
            .tracks
            .values()
            .filter(|t| t.kind == "audio" && t.io.records())
            .map(|t| t.id.clone())
            .collect();
    }
    if starting {
        next.destinations=next.enabled.iter().map(|id|(id.clone(),document.audio_playlists.first_record_lane(id))).collect();
        preflight(document, &next, timeline, loop_range)?;
    }
    // Cardinal latches recordEnabled at the beginning of the take. Arming an
    // additional lane during a take does not silently join that recording.
    next.enabled
        .retain(|id| recording && document.tracks.get(id).is_some_and(|t| t.io.records()));
    next.automation.advance(&document.tracks,recording,timeline,frames as u64,loop_range);
    next.recording = recording;
    next.playing = playing;
    // Validate the entire block before advancing any stateful native preamp.
    next.midi.advance(&document.tracks,input,rate as u32)?;
    let next_serial=next.serial.checked_add(1).ok_or("capture sequence exhausted")?;
    next.captured_audio.clear();
    let mut selected=Vec::new();
    let mut unavailable = vec![];
    if frames>0 && recording {
        for id in &next.enabled {
            if document.plugins.has_unavailable_desktop_inserts(id,"preamp") {
                unavailable.push(id.clone());
                continue;
            }
            if let Some((channels,samples))=pcm.select(document.tracks[id].io,frames) {selected.push((id.clone(),channels,samples));}
            else {unavailable.push(id.clone());}
        }
    }
    let segments=if selected.is_empty() {
        Vec::new()
    }else if let Some(range)=next.punch {
        punch_segments(timeline,frames,loop_range,range.map(|s|(s*rate as f64).round()as u64))
    }else{vec![(timeline,0..frames,loop_range)]};
    if !document.warp.entries.is_empty() && !segments.is_empty() {
        // Split continuous recording at a wrap for accurate overlap checks.
        // The first partial and next lap cover all later laps in this packet.
        let full;
        let spans = if next.punch.is_none() && loop_range.is_some() {
            full=punch_segments(timeline,frames,loop_range,[0,rate*86_400]);
            &full
        } else {&segments};
        for (at, span, _) in spans.iter().take(2) {
            check_warp_span(document, &next, *at, *at + span.len() as u64)?;
        }
    }
    // A changed input or a seek can start a new source on multiple lanes.
    // Check all of them before the first preamp advances or file is touched.
    if let Some((at,_,range))=segments.first() {
        let extra=selected.iter().filter(|(id,channels,_)| {
            !next.pending.iter().rev().find(|t| &t.track==id)
                .is_some_and(|t|t.continues(document.tracks[id].io,*channels,*at,*range))
        }).count();
        if document.sources.len()+next.pending.len()+extra>MAX_SOURCES {
            return Err("No free audio sources for another recording segment".into());
        }
    }
    let pending_values=next.pending.iter().map(|take|take.frames*take.channels).sum::<usize>();
    let kept=segments.iter().map(|(_,span,_)|span.len()).sum::<usize>();
    let incoming_values=selected.iter().map(|(_,channels,_)|kept*channels).sum::<usize>();
    let stored_values=document.sources.values().map(|source|source.samples.len()).sum::<usize>();
    check_pcm_capacity(stored_values,pending_values,incoming_values)?;
    if frames > 0 && recording {
        for (id,channels,mut samples) in selected {
            let track = &document.tracks[&id];
            if document.plugins.has_preamp(&id) {
                let mut stereo=samples.chunks_exact(channels).map(|p|[p[0],p[if channels==2 {1}else{0}]]).collect::<Vec<_>>();
                document.plugins.process_preamp(&id,&mut stereo,rate as u32,capture_start,timeline)?;
                // Cardinal drains the processed right recording ring only for
                // stereo IN 1/2. Mono/VM records the processed left channel.
                samples=stereo.iter().flat_map(|p|p[..channels].iter().copied()).collect::<Vec<_>>().into();
            }
            if let Some((timeline,span,loop_range))=segments.first().cloned(){
                // Adjacent retained spans form one continuous stream in the
                // compressed punch loop. Write once per lane per device block.
                let joined;
                let samples=if segments.len()==1 {
                    &samples[span.start*channels..span.end*channels]
                } else {
                    joined=segments.iter().flat_map(|(_,s,_)| &samples[s.start*channels..s.end*channels])
                        .copied().collect::<Vec<_>>();
                    joined.as_slice()
                };
                if kept > 0 { next.captured_audio.insert(id.clone()); }
                let frames=kept;
                let existing = next.pending.iter_mut().rev().find(|t| t.track == id);
                let append = existing.filter(|take|take.continues(track.io,channels,timeline,loop_range));
                if let Some(take) = append {
                    take.writer.lock().map_err(|_|"Recording file writer unavailable")?.append(take.frames*channels, samples)?;
                    take.frames += frames;
                } else {
                    let mut writer=super::pcm::Spool::recording(&track.name,timeline,rate as u32,channels)?;
                    writer.append(0,samples)?;
                    next.pending.push(Take {
                        track: id.clone(),
                        playlist:*next.destinations.get(&id).unwrap_or(&0),
                        start: timeline,
                        frames,
                        channels,
                        route: track.io,
                        loop_range,
                        writer: Arc::new(std::sync::Mutex::new(writer)),
                    });
                }
            }
        }
    }
    if frames > 0 {
        next.next_capture = Some(capture_end);
    } else {
        next.next_capture = None;
    }
    next.serial = next_serial;
    next.midi_events = midi;
    let created = if !playing {
        let created = commit(document, &mut next)?;
        next.next_capture = None;
        created
    } else {
        vec![]
    };
    document.recording = next;
    let mut result = document.recording.status();
    result["revision"] = json!(document.revision);
    result["created"] = json!(created);
    result["unavailable_inputs"] = json!(unavailable);
    Ok(result)
}
fn identity(prefix: &str, used: &BTreeSet<String>) -> String {
    (1..=used.len() + 1)
        .map(|n| format!("{prefix}-{n}"))
        .find(|id| !used.contains(id))
        .unwrap()
}
// A split carries the original source treatment to both pieces. Collect
// identities until every lane is checked so a failed commit alters no caches.
fn insert(
    clips: &mut BTreeMap<String, Clip>,
    order: &mut Vec<String>,
    incoming: Clip,
    reserved: &mut BTreeSet<String>,
    edits: &mut Vec<(String, Option<String>)>,
) -> Result<(), String> {
    let a = incoming.start;
    let b = a + incoming.duration();
    let affected = order.iter()
        .filter(|id| clips[*id].track == incoming.track && overlaps(&clips[*id], a, b))
        .cloned()
        .collect::<Vec<_>>();
    for id in affected {
        let old = clips.remove(&id).unwrap();
        order.retain(|v| v != &id);
        let (left, right) = punch_remainders(&old, a, b, reserved)?;
        let split = right.as_ref().filter(|c| c.id != old.id).map(|c| c.id.clone());
        edits.push((old.id, split));
        for c in left.into_iter().chain(right) {
            order.push(c.id.clone());
            clips.insert(c.id.clone(), c);
        }
    }
    order.push(incoming.id.clone());
    clips.insert(incoming.id.clone(), incoming);
    if clips.len() > MAX_CLIPS {
        return Err("recording commit exceeds clip capacity; pending audio retained".into());
    }
    Ok(())
}
fn commit(document: &mut Document, next: &mut State) -> Result<Vec<String>, String> {
    if !next.pending_commit() {
        return Ok(vec![]);
    }
    if document.sources.len() + next.pending.len() > MAX_SOURCES {
        return Err("recording commit exceeds source capacity; pending audio retained".into());
    }
    let mut edits = Vec::new();
    let mut playlists=document.audio_playlists.clone();
    let mut sources = document.sources.clone();
    let mut clips = document.clips.clone();
    let mut order = document.clip_order.clone();
    let mut created = next.midi.commit(&mut clips,&mut order,next.rate)?;
    created.extend(next.automation.commit(&mut clips,&mut order,next.rate,playlists.extra_count())?);
    let mut used_clip_ids = clips.keys().cloned().collect::<BTreeSet<_>>();
    let mut next_clip_id=1usize;
    used_clip_ids.extend(playlists.extra_ids());
    for take in &next.pending {
        if take.frames == 0 {
            continue;
        }
        let samples=take.writer.lock().map_err(|_|"Recording file writer unavailable")?.finish(take.frames*take.channels)?;
        let source_id=identity("record-source",&sources.keys().cloned().collect());
        sources.insert(source_id.clone(),Source {sample_rate:next.rate,channels:take.channels,samples});
        let mut consumed = 0;
        let last_lane=playlists.lane_count(&take.track);
        let grouped=playlists.grouped(&take.track);
        while consumed < take.frames {
            let raw = take.start + consumed as u64;
            let pass=take.loop_range.map_or(0,|[a,b]| (raw.saturating_sub(a)/(b-a)) as usize);
            let destination=if grouped{take.playlist}else if take.playlist==0{0}else{take.playlist.saturating_add(pass).min(last_lane)};
            // Once all manual comp destinations have received their passes,
            // earlier complete laps on the final destination are overwritten.
            // Leave their PCM in the original, but don't construct and split
            // thousands of throwaway clips when stopping a short loop.
            if let Some([a,b])=take.loop_range {
                let period=b-a;
                if raw>=a && (raw-a)%period==0 && (grouped||destination==0||destination==last_lane) {
                    let laps=(take.frames-consumed) as u64/period;
                    if laps>1 {
                        consumed+=((laps-1)*period) as usize;
                        continue;
                    }
                }
            }
            let (at, count) = match take.loop_range {
                Some([a, _b]) if raw < a => (raw, ((a - raw) as usize).min(take.frames - consumed)),
                Some([a, b]) => {
                    let position = (raw - a) % (b - a);
                    (
                        a + position,
                        ((b - a - position) as usize).min(take.frames - consumed),
                    )
                }
                None => (raw, take.frames - consumed),
            };
            let id=loop{let id=format!("record-clip-{next_clip_id}");next_clip_id+=1;if !used_clip_ids.contains(&id){break id;}};
            used_clip_ids.insert(id.clone());
            let clip = Clip { window:None, style:Default::default(), mida_source:None, loop_range:None, output:String::new(),lane:0., gain:1., fade_in:0., fade_out:0.,
                id: id.clone(),
                track: take.track.clone(),
                start: at as f64 / next.rate as f64,
                content: Content::Audio {
                    source: source_id.clone(),
                    offset: consumed as f64 / next.rate as f64,
                    duration: count as f64 / next.rate as f64,
                },
            };
            if destination == 0 {
                insert(&mut clips, &mut order, clip, &mut used_clip_ids, &mut edits)?;
            } else {
                let changed = playlists.insert_capture(&take.track, destination, clip, &used_clip_ids)?;
                used_clip_ids.extend(changed.iter().filter_map(|(_,new)|new.clone()));
                edits.extend(changed);
            }
            if clips.len()+playlists.extra_count()>MAX_CLIPS{return Err("recording exceeds combined playlist clip capacity".into());}
            created.push(id);
            consumed += count;
        }
    }
    // Preserve insertion grouping, but each recorded lane's clips are sorted by
    // elapsed time as the source's lane-local active playlist is.
    let targets = next
        .pending
        .iter()
        .map(|t| t.track.clone())
        .collect::<BTreeSet<_>>();
    for target in targets {
        let indices = order
            .iter()
            .enumerate()
            .filter_map(|(i, id)| (clips[id].track == target).then_some(i))
            .collect::<Vec<_>>();
        let mut ids = indices
            .iter()
            .map(|i| order[*i].clone())
            .collect::<Vec<_>>();
        ids.sort_by(|a, b| clips[a].start.total_cmp(&clips[b].start));
        for (i, id) in indices.into_iter().zip(ids) {
            order[i] = id;
        }
    }
    if edits.iter().any(|(id, _)| document.warp.entries.get(id).is_some_and(|e| e.map.enabled)) {
        return Err("Disable Warp on overlapping clips before committing the recording".into());
    }
    // A retained piece can itself be split or removed by a later loop pass.
    // Resolve each final ID back to its original before copying any treatment.
    let mut original = BTreeMap::new();
    for (id, split) in edits {
        let source = original.entry(id.clone()).or_insert(id).clone();
        if let Some(other) = split {
            original.insert(other,source);
        }
    }
    let marker_count:usize=clips.keys()
        .filter_map(|id|document.warp.entries.get(original.get(id).unwrap_or(id)))
        .map(|w|w.map.markers().len()).sum();
    if marker_count>super::warp_treatment::MAX_MARKERS {
        return Err("Splitting these clips exceeds the project warp marker limit".into());
    }
    for (key,id) in &original {
        if key==id || (!clips.contains_key(key) && !playlists.contains(key)) {continue;}
        if let Some(t) = document.clip_treatments.get(id).cloned() {
            document.clip_treatments.insert(key.clone(),t);
        }
        if let Some(w) = document.warp.entries.get(id).cloned() {
            document.warp.entries.insert(key.clone(),w);
        }
    }
    for key in original.keys() {
        if let Some(c) = clips.get(key) {
            if let (Some(w), Content::Audio {duration,..})=(document.warp.entries.get_mut(key),&c.content) {
                // The loop window can be longer or shorter than its source.
                w.set_unwarped_length(*duration);
            }
        } else if !playlists.contains(key) {
            document.clip_treatments.remove(key);
            document.warp.entries.remove(key);
        }
    }
    document.audio_playlists=playlists;
    document.sources = sources;
    document.clips = clips;
    document.clip_order = order;
    document.recording_changed();
    next.pending.clear();
    next.enabled.clear();next.captured_audio.clear();
    // Some earlier loop-pass clip IDs have been punched out by later passes.
    created.retain(|id| document.clips.contains_key(id)||document.audio_playlists.contains(id));
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_pcm_capacity_distinguishes_takes_from_imported_songs() {
        let document_limit=super::super::drum_sample::MAX_TIMELINE_VALUES;
        assert!(check_pcm_capacity(FORMER_MAX_VALUES+1,0,0).is_ok());
        assert!(check_pcm_capacity(document_limit,0,0).is_ok());
        assert!(check_pcm_capacity(FORMER_MAX_VALUES+1,0,2).is_ok());
        assert!(check_pcm_capacity(0,FORMER_MAX_VALUES,1).is_ok());
        assert_eq!(check_pcm_capacity(document_limit,0,1).is_ok(),crate::platform_runtime::pcm_file::AVAILABLE);
        assert!(check_pcm_capacity(usize::MAX,1,1).is_err());
    }
    #[test]
    fn large_import_keeps_monitoring_playback_and_recording_transitions_available() {
        let mut d=doc();
        d.sources.insert("song".into(),Source{sample_rate:8000,channels:1,samples:vec![0.;FORMER_MAX_VALUES+1].into()});
        let mut monitor=block(0,0,&[0.25,-0.25]);monitor["recording"]=json!(false);monitor["playing"]=json!(false);
        let status=capture(&mut d,&monitor).unwrap();assert_eq!(status["pending_samples"],0);
        let mut play=block(2,0,&[0.25,-0.25]);play["recording"]=json!(false);
        capture(&mut d,&play).unwrap();
        capture(&mut d,&block(4,2,&[0.5,-0.5])).unwrap();
        stop(&mut d,6);
        assert_eq!(d.sources.len(),2);assert_eq!(d.clips.len(),1);
    }
    fn doc() -> Document {
        let mut d = Document::default();
        d.tracks.insert("a".into(), track("a", 1));
        d.tracks.insert("tracking".into(), track("tracking", 3));
        d
    }
    fn track(id: &str, arm: u8) -> Track {
        Track {
            mida:false,
            color: crate::workstation::track_color::DEFAULT,
            output:String::new(),            id: id.into(),
            name: id.into(),
            kind: "audio".into(),
            gain: 1.,
            mute: false,
            solo: false,
                default_sound_muted: false,
            route: super::super::routing::Route::default(),
            io: TrackIo {
                arm_mode: arm,
                ..TrackIo::new("audio")
            },
            gain_target: None,
            cc_lane: super::super::track_io::CcLane::None,
            cc_device_slot:0,cc_parameter_slot:0,cc_comp_parent:None,cc_comp_expanded:false,cc_mod:false,
        }
    }
    fn block(start: u64, timeline: u64, values: &[f32]) -> Value {
        json!({"sample_rate":8000,"capture_start_frame":start,"timeline_start_frame":timeline,"frames":values.len(),"playing":true,"recording":true,"live_inputs":{"physical":[values]}})
    }
    fn stop(d: &mut Document, at: u64) -> Value {
        capture(d,&json!({"sample_rate":8000,"capture_start_frame":at,"timeline_start_frame":at,"frames":0,"playing":false,"recording":false})).unwrap()
    }
    fn rendered_source(d: &Document, clip: &Clip) -> Vec<f32> {
        let Content::Audio {
            source,
            offset,
            duration,
        } = &clip.content
        else {
            panic!("not audio")
        };
        let s = &d.sources[source];
        let a = (*offset * s.sample_rate as f64).round() as usize * s.channels;
        let b = a + (*duration * s.sample_rate as f64).round() as usize * s.channels;
        s.samples[a..b].to_vec()
    }
    #[test]
    fn tracking_follows_actual_punch_window_even_for_silence() {
        let mut d=doc();
        d.toggle_audio_punch(Some([2./8000.,4./8000.])).unwrap();
        for (start,active) in [(0,json!([])),(2,json!(["a"])),(4,json!([]))] {
            let result=capture(&mut d,&block(start,start,&[0.,0.])).unwrap();
            assert_eq!(result["record_enabled_tracks"],json!(["a"]));
            assert_eq!(result["active_record_tracks"],active);
        }
        stop(&mut d,6);
    }
    #[test]
    fn punch_crops_before_write_and_preserves_both_sides_of_existing_clip() {
        let mut d=doc();
        capture(&mut d,&block(0,0,&[9.;8])).unwrap();
        stop(&mut d,8);
        d.toggle_audio_punch(Some([2./8000.,6./8000.])).unwrap();
        capture(&mut d,&block(0,0,&[0.,1.,2.,3.])).unwrap();
        capture(&mut d,&block(4,4,&[4.,5.,6.,7.])).unwrap();
        assert_eq!(d.recording.status()["pending_frames"],4);
        stop(&mut d,8);
        let rows=d.clip_order.iter().map(|id|rendered_source(&d,&d.clips[id])).collect::<Vec<_>>();
        assert_eq!(rows,[vec![9.,9.],vec![2.,3.,4.,5.],vec![9.,9.]]);
        assert!(d.toggle_audio_punch(None).is_ok());
        assert!(d.recording.punch.is_none());
    }
    #[test]
    fn punch_clips_exactly_across_a_loop_boundary(){
        let parts=punch_segments(4,10,Some([2,8]),[3,6]);
        assert_eq!(parts,[(4,0..2,Some([3,6])),(3,5..8,Some([3,6]))]);
    }
    #[test]
    fn punch_preserves_window_loop_phase_routing_and_style_on_main_and_comp() {
        for alternate in [false, true] {
            let mut d = doc();
            if alternate {
                super::super::audio_playlists::command(&mut d,&json!({"action":"new","id":"a"})).unwrap();
            }
            capture(&mut d, &block(0, 0, &[1.; 8])).unwrap();
            stop(&mut d, 8);
            let id = if alternate {
                d.audio_playlists.extra_ids().into_iter().next().unwrap()
            } else {
                d.clip_order[0].clone()
            };
            let c = if alternate {
                d.audio_playlists.clip_mut(&id).unwrap()
            } else {
                d.clips.get_mut(&id).unwrap()
            };
            let frame = 1. / 8000.;
            c.window = Some(super::super::clip_editing::Window { offset:frame, duration:12.*frame });
            c.loop_range = Some([frame, 4.*frame]);
            c.gain = 0.65;
            c.output = "L".into();
            c.fade_in = frame;
            c.fade_out = 2.*frame;
            c.style.color = Some(0x123456);
            c.style.muted = true;
            c.style.curve = 3;
            c.style.out_curve = Some(2);
            d.toggle_audio_punch(Some([2.*frame,8.*frame])).unwrap();
            capture(&mut d, &block(0,0,&[2.;12])).unwrap();
            stop(&mut d,12);
            let mut clips = d.clips.values().chain(d.audio_playlists.extra_clips()).collect::<Vec<_>>();
            clips.sort_by(|a,b|a.start.total_cmp(&b.start));
            assert_eq!(clips.len(), 3);
            assert_eq!(d.clips.is_empty(), alternate);
            let (left, take, right) = (clips[0], clips[1], clips[2]);
            assert_eq!(left.id, id);
            assert_ne!(right.id, left.id);
            for (clip, offset, len) in [(left,1.,2.),(right,9.,4.)] {
                let window = clip.window.as_ref().unwrap();
                assert!((window.offset - offset*frame).abs() < 1e-10);
                assert!((window.duration - len*frame).abs() < 1e-10);
                assert_eq!(clip.loop_range, Some([frame,4.*frame]));
                assert_eq!(clip.output,"L");
                assert_eq!(clip.gain,0.65);
                assert!(clip.style.muted);
                assert_eq!(clip.style.color,Some(0x123456));
                assert_eq!((clip.style.curve,clip.style.out_curve),(3,Some(2)));
                assert_eq!(rendered_source(&d,clip),vec![1.;8]);
            }
            assert_eq!((left.fade_in,left.fade_out),(frame,0.));
            assert_eq!((right.fade_in,right.fade_out),(0.,2.*frame));
            assert_eq!(rendered_source(&d,take),vec![2.;6]);
            assert!(!take.style.muted && take.window.is_none() && take.loop_range.is_none());
        }
    }
    #[test]
    fn punch_preflights_warp_and_disabled_maps_follow_both_pieces() {
        let mut d = doc();
        capture(&mut d, &block(0,0,&[0.25;512])).unwrap();
        stop(&mut d,512);
        let id = d.clip_order[0].clone();
        let warp = |d:&mut Document, id:&str, enabled:bool| {
            super::super::warp_treatment::edit(d,"SetClipWarp",&json!({"id":id,"enabled":enabled})).unwrap();
        };
        warp(&mut d,&id,true);
        d.toggle_audio_punch(Some([128./8000.,256./8000.])).unwrap();
        let before = d.recording.status();
        assert!(capture(&mut d,&block(0,0,&[])).unwrap_err().contains("Warp"));
        assert_eq!(d.recording.status(),before);
        warp(&mut d,&id,false);
        capture(&mut d,&block(0,0,&[0.5;512])).unwrap();
        stop(&mut d,512);
        assert_eq!(d.warp.entries.len(),2);
        for key in [d.clip_order[0].clone(),d.clip_order[2].clone()] {
            assert!(!d.warp.entries[&key].map.enabled);
            let length = d.clips[&key].duration();
            warp(&mut d,&key,true);
            assert!((d.clips[&key].duration()-length).abs()<1e-9);
        }
    }
    #[test]
    fn punch_after_cursor_requires_a_loop_that_can_reach_the_selection() {
        let mut d = doc();
        d.toggle_audio_punch(Some([1./8000.,3./8000.])).unwrap();
        assert!(capture(&mut d,&block(0,4,&[])).unwrap_err().contains("outside"));
        let mut resume = block(0,4,&[0.,1.,2.,3.,4.,5.]);
        resume["loop_enabled"]=json!(true);
        resume["loop_start_frame"]=json!(0);
        resume["loop_end_frame"]=json!(6);
        capture(&mut d,&resume).unwrap();
        stop(&mut d,6);
        assert_eq!(rendered_source(&d,&d.clips[&d.clip_order[0]]),vec![3.,4.]);
    }
    #[test]
    fn punch_many_short_laps_keeps_only_last_pass_and_partial_tail_without_losing_pcm() {
        let mut d = doc();
        d.toggle_audio_punch(Some([1./8000.,3./8000.])).unwrap();
        let data=(0..4094).map(|i| (i%59) as f32).collect::<Vec<_>>();
        let mut input = block(0,0,&data);
        input["loop_start_frame"]=json!(0);
        input["loop_end_frame"]=json!(4);
        capture(&mut d,&input).unwrap();
        let expected=data.chunks(4).flat_map(|lap|lap.iter().skip(1).take(2).copied()).collect::<Vec<_>>();
        assert_eq!(d.recording.status()["pending_frames"],expected.len());
        let result=stop(&mut d,4094);
        assert_eq!(result["created"].as_array().unwrap().len(),2);
        assert_eq!(d.sources.len(),1);
        assert_eq!(&d.sources.values().next().unwrap().samples[..],expected.as_slice());
        assert_eq!(rendered_source(&d,&d.clips[&d.clip_order[0]]),vec![data[4093]]);
        assert_eq!(rendered_source(&d,&d.clips[&d.clip_order[1]]),vec![data[4090]]);
    }
    #[test]
    fn punch_checks_split_capacity_on_the_actual_comp_destination() {
        let mut d = doc();
        super::super::audio_playlists::command(&mut d,&json!({"action":"new","id":"a"})).unwrap();
        capture(&mut d,&block(0,0,&[0.5;8])).unwrap();
        stop(&mut d,8);
        let template=d.audio_playlists.extra_clips().next().unwrap().clone();
        for i in 0..MAX_CLIPS-2 {
            let mut c=template.clone();
            c.id=format!("existing-{i}");
            c.track="tracking".into();
            c.start=(i as f64)*c.duration();
            d.clip_order.push(c.id.clone());
            d.clips.insert(c.id.clone(),c);
        }
        d.toggle_audio_punch(Some([2./8000.,6./8000.])).unwrap();
        let before = d.recording.status();
        assert!(capture(&mut d,&block(0,0,&[])).unwrap_err().contains("clips"));
        assert_eq!(before,d.recording.status());
        assert_eq!(d.audio_playlists.extra_count(),1);
    }
    #[test]
    fn recording_latches_only_armed_tracks_and_commits_on_stop() {
        let mut d = doc();
        let result = capture(&mut d, &block(0, 80, &[1., 2., 3.])).unwrap();
        assert_eq!(result["record_enabled_tracks"], json!(["a"]));
        assert_eq!(result["active_record_tracks"], json!(["a"]));
        assert!(d.clips.is_empty());
        assert_eq!(d.revision, 0);
        d.tracks.get_mut("tracking").unwrap().io.arm_mode = 1;
        capture(&mut d, &block(3, 83, &[4.])).unwrap();
        stop(&mut d, 4);
        assert_eq!(d.clips.len(), 1);
        let clip = d.clips.values().next().unwrap();
        assert_eq!(clip.track, "a");
        assert_eq!(clip.start, 0.01);
        assert_eq!(rendered_source(&d, clip), [1., 2., 3., 4.]);
        assert_eq!(d.revision, 1);
        assert!(d.recording.enabled.is_empty());
        assert!(d.recording.captured_audio.is_empty());
    }
    #[test]
    fn offline_desktop_preamp_leaves_other_armed_tracks_recordable() {
        use crate::base_system::layer_one::plugin_connection_system::PreservedPluginMode;
        let mut d = doc();
        d.tracks.get_mut("tracking").unwrap().io.arm_mode = 1;
        d.plugins.restore_preserved_rows(vec![json!({"id":1,"track":"a","chain":"preamp","bypassed":false})],PreservedPluginMode::OfflineDesktop);
        let result = capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        assert_eq!(result["unavailable_inputs"], json!(["a"]));
        stop(&mut d, 2);
        assert_eq!(d.clips.len(), 1);
        let clip = d.clips.values().next().unwrap();
        assert_eq!(clip.track, "tracking");
        assert_eq!(rendered_source(&d, clip), [1., 2.]);
    }
    #[test]
    fn recording_disarm_retains_pending_without_accepting_more_audio() {
        let mut d = doc();
        capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        d.tracks.get_mut("a").unwrap().io.arm_mode = 0;
        d.recording.disarm("a");
        capture(&mut d, &block(2, 2, &[3., 4.])).unwrap();
        stop(&mut d, 4);
        assert_eq!(
            rendered_source(&d, d.clips.values().next().unwrap()),
            [1., 2.]
        );
    }
    #[test]
    fn recording_stereo_falls_back_to_one_physical_input_and_virtual_requires_source() {
        let mut d = doc();
        d.tracks.get_mut("a").unwrap().io.stereo_input_pair_12 = true;
        capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        stop(&mut d, 2);
        let c = d.clips.values().next().unwrap();
        assert_eq!(rendered_source(&d, c), [1., 1., 2., 2.]);
        let mut d = doc();
        d.tracks.get_mut("a").unwrap().io.use_virtual_input = true;
        let r = capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        assert_eq!(r["unavailable_inputs"], json!(["a"]));
        assert_eq!(r["active_record_tracks"],json!([]));
        stop(&mut d, 2);
        assert!(d.clips.is_empty());
        let mut b = block(0, 0, &[1., 2.]);
        b["live_inputs"]["virtual_mic"] = json!([7., 8.]);
        capture(&mut d, &b).unwrap();
        stop(&mut d, 2);
        assert_eq!(
            rendered_source(&d, d.clips.values().next().unwrap()),
            [7., 8.]
        );
    }
    #[test]
    fn desktop_audio_records_stereo_without_substituting_physical_input() {
        let mut d=doc();d.tracks.get_mut("a").unwrap().io.desktop_audio=true;
        let r=capture(&mut d,&block(0,0,&[9.,9.])).unwrap();
        assert_eq!(r["unavailable_inputs"],json!(["a"]));stop(&mut d,2);assert!(d.clips.is_empty());
        let mut b=block(2,2,&[9.,9.]);b["live_inputs"]["desktop_audio"]=json!([[0.2,0.3],[-0.4,-0.5]]);
        capture(&mut d,&b).unwrap();stop(&mut d,4);
        assert_eq!(rendered_source(&d,d.clips.values().next().unwrap()),[0.2,-0.4,0.3,-0.5]);
        b["live_inputs"]["desktop_audio"]=json!([[1.],[2.]]);assert!(capture(&mut d,&b).is_err());
    }
    #[test]
    fn recording_replaces_overlap_and_preserves_right_source_offset() {
        let mut d = doc();
        d.sources.insert(
            "old".into(),
            Source {
                sample_rate: 8000,
                channels: 1,
                samples: vec![9.; 8].into(),
            },
        );
        let old = Clip { window:None, style:Default::default(), mida_source:None, loop_range:None, output:String::new(),lane:0., gain:1., fade_in:0., fade_out:0.,
            id: "old".into(),
            track: "a".into(),
            start: 0.,
            content: Content::Audio {
                source: "old".into(),
                offset: 0.,
                duration: 8. / 8000.,
            },
        };
        d.clip_order.push(old.id.clone());
        d.clips.insert(old.id.clone(), old);
        capture(&mut d, &block(0, 2, &[1., 2., 3.])).unwrap();
        stop(&mut d, 3);
        let all = d
            .clip_order
            .iter()
            .map(|id| rendered_source(&d, &d.clips[id]))
            .collect::<Vec<_>>();
        assert_eq!(all, [vec![9., 9.], vec![1., 2., 3.], vec![9., 9., 9.]]);
        let last = &d.clips[d.clip_order.last().unwrap()];
        let Content::Audio { offset, .. } = last.content else {
            panic!()
        };
        assert_eq!(offset, 5. / 8000.);
    }
    #[test]
    fn recording_loop_later_pass_punches_previous_without_take_stack() {
        let mut d = doc();
        let mut b = block(0, 6, &[1., 2., 3., 4., 5., 6., 7., 8.]);
        b["loop_start_frame"] = json!(4);
        b["loop_end_frame"] = json!(8);
        capture(&mut d, &b).unwrap();
        stop(&mut d, 8);
        let all = d
            .clip_order
            .iter()
            .map(|id| rendered_source(&d, &d.clips[id]))
            .collect::<Vec<_>>();
        assert_eq!(all, [vec![7., 8.], vec![5., 6.]]);
        assert_eq!(d.clips[&d.clip_order[0]].start, 4. / 8000.);
        assert_eq!(d.clips[&d.clip_order[1]].start, 6. / 8000.);
    }
    #[test]
    fn recording_rejects_gap_and_invalid_payload_atomically_and_allows_reset_after_stop() {
        let mut d = doc();
        capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        let before = d.recording.status();
        assert!(capture(&mut d, &block(4, 4, &[8.])).is_err());
        assert_eq!(before, d.recording.status());
        let mut invalid = block(2, 2, &[3.]);
        invalid["player_audio"] = json!([[1.], []]);
        assert!(capture(&mut d, &invalid).is_err());
        assert_eq!(before, d.recording.status());
        capture(&mut d, &block(2, 2, &[3.])).unwrap();
        stop(&mut d, 3);
        capture(&mut d, &block(50, 80, &[4.])).unwrap();
        stop(&mut d, 51);
        assert_eq!(d.clips.len(), 2);
    }
    #[test]
    fn recording_preflights_all_armed_sources_before_recording() {
        let mut d = doc();
        d.tracks.get_mut("tracking").unwrap().io.arm_mode = 1;
        for i in 0..MAX_SOURCES-1 {
            d.sources.insert(format!("s{i}"),Source{sample_rate:8000,channels:1,samples:vec![0.].into()});
        }
        let before = d.recording.status();
        assert!(capture(&mut d,&block(0,0,&[])).unwrap_err().contains("sources"));
        assert_eq!(before,d.recording.status());
        assert!(d.clips.is_empty());
    }
    #[test]
    fn recording_commit_capacity_rejection_keeps_all_pending_and_document_unchanged() {
        let mut d = doc();
        capture(&mut d, &block(0, 0, &[1., 2.])).unwrap();
        // Simulate an unrelated import consuming the last free source during a take.
        for i in 0..MAX_SOURCES {
            d.sources.insert(
                format!("s{i}"),
                Source {
                    sample_rate: 8000,
                    channels: 1,
                    samples: vec![0.].into(),
                },
            );
        }
        let before = d.recording.status();
        let result = capture(
            &mut d,
            &json!({"sample_rate":8000,"capture_start_frame":2,"timeline_start_frame":2,"frames":0,"playing":false,"recording":false}),
        );
        assert!(result.is_err());
        assert_eq!(before, d.recording.status());
        assert_eq!(d.sources.len(), MAX_SOURCES);
        assert!(d.clips.is_empty());
        assert_eq!(d.revision, 0);
    }
}

#[cfg(test)]mod playlist_capture_tests {
 use super::*;
 fn setup()->Document {let mut d=Document::default();super::super::document::dispatch(&mut d,"PutTrack",&json!({"document_revision":0,"id":"a","name":"Audio","kind":"audio"})).unwrap();d.tracks.get_mut("a").unwrap().io.arm_mode=1;d}
 fn capture_block(d:&mut Document)->Value {capture(d,&json!({"sample_rate":8000,"capture_start_frame":0,"timeline_start_frame":0,"frames":2,"playing":true,"recording":true,"live_inputs":{"physical":[[0.1,0.2],[0.3,0.4]]}})).unwrap()}
 fn stop(d:&mut Document)->Value{capture(d,&json!({"sample_rate":8000,"capture_start_frame":2,"timeline_start_frame":2,"frames":0,"playing":false,"recording":false})).unwrap()}
 #[test]fn alternate_capture_is_silent_and_blocks_busy_lane_delete(){let mut d=setup();super::super::audio_playlists::command(&mut d,&json!({"id":"a","action":"new"})).unwrap();capture_block(&mut d);assert!(super::super::audio_playlists::command(&mut d,&json!({"id":"a","action":"delete","index":1})).is_err());let result=stop(&mut d);assert!(d.clips.is_empty());assert_eq!(d.audio_playlists.extra_count(),1);assert_eq!(result["created"].as_array().unwrap().len(),1);assert_eq!(d.audio_playlists.record_target("a"),1);}
}

#[cfg(test)]mod comp_lane_tests{
 use super::*;use super::super::document::dispatch;
 #[test]fn comp_lane_loop_advances_then_overwrites_last_and_keeps_main(){
  let mut d=Document::default();dispatch(&mut d,"PutTrack",&json!({"document_revision":0,"id":"a","name":"Audio","kind":"audio"})).unwrap();d.tracks.get_mut("a").unwrap().io.arm_mode=1;
  for _ in 0..2{super::super::audio_playlists::command(&mut d,&json!({"id":"a","action":"new"})).unwrap();}
  let input=|capture_start:u64,timeline:u64,values:Vec<f32>,recording:bool|json!({"sample_rate":8000,"capture_start_frame":capture_start,"timeline_start_frame":timeline,"frames":values.len(),"playing":recording,"recording":recording,"loop_start_frame":0,"loop_end_frame":2,"loop_enabled":true,"live_inputs":{"physical":[values]}});
  capture(&mut d,&input(0,0,vec![1.,2.,3.],true)).unwrap();capture(&mut d,&input(3,1,vec![4.,5.,6.,7.,8.,9.,10.],true)).unwrap();
  capture(&mut d,&input(10,0,vec![],false)).unwrap();assert!(d.clips.is_empty());
  let lanes=d.audio_playlists.snapshot(&d);let source_values=|lane:usize|{let c=&lanes[0]["lanes"][lane]["clips"][0];let s=&d.sources[c["source"].as_str().unwrap()];let offset=(c["source_offset_seconds"].as_f64().unwrap()*8000.).round()as usize;s.samples[offset..offset+2].to_vec()};
  assert_eq!(source_values(1),vec![1.,2.]);assert_eq!(source_values(2),vec![9.,10.]);assert_eq!(d.audio_playlists.extra_count(),2);
 }
}
