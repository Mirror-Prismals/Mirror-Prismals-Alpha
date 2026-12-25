//! Cardinal DawUndoSystem's bounded journal, adapted to owned Rust document
//! checkpoints. Runs only under the serialized control-side document owner.
//! PCM and spectral/warp buffers remain shared immutable allocations.
use super::{
    document::{self, Clip, State, Track},
    playback::Source,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const MAX_ENTRIES: usize = 256;
#[derive(Clone)]
struct Checkpoint {
    tracks: BTreeMap<String, Track>,
    buses: super::buses::Buses,
    track_order: Vec<String>,
    clips: BTreeMap<String, Clip>,
    clip_order: Vec<String>,
    sources: BTreeMap<String, Source>,
    treatments: BTreeMap<String, super::clip_treatment::Treatment>,
    playlists: super::audio_playlists::State,
    timing: super::musical_time::Timing,
    markers: Vec<f64>,
    zero: f64,
    drums: super::drum_rack::Rack,
    warp: std::sync::Arc<super::warp_treatment::Engine>,
    frozen: BTreeMap<String, super::track_freeze::Frozen>,
}
impl Checkpoint {
    fn take(s: &State) -> Self {
        Self {
            tracks: s.tracks.clone(),
            buses:s.buses.clone(),
            track_order: s.track_order.clone(),
            clips: s.clips.clone(),
            clip_order: s.clip_order.clone(),
            sources: s.sources.clone(),
            treatments: s.clip_treatments.clone(),
            playlists: s.audio_playlists.clone(),
            timing: s.musical_time.clone(),
            markers:s.markers.clone(),
            zero: s.timeline_zero_seconds,
            drums: s.drum_rack.frozen(),
            warp: std::sync::Arc::new(s.warp.frozen()),
            frozen: s.freeze.frozen.clone(),
        }
    }
    fn apply(&self, s: &mut State) {
        s.tracks = self.tracks.clone();
        s.buses=self.buses.clone();
        s.track_order = self.track_order.clone();
        s.clips = self.clips.clone();
        s.clip_order = self.clip_order.clone();
        s.sources = self.sources.clone();
        s.clip_treatments = self.treatments.clone();
        s.audio_playlists = self.playlists.clone();
        s.musical_time = self.timing.clone();
        s.markers=self.markers.clone();
        s.recording.shift_punch(self.zero - s.timeline_zero_seconds);
        s.timeline_zero_seconds = self.zero;
        s.warp = self.warp.frozen();
        s.drum_rack = self.drums.frozen();
        s.freeze.frozen = self.frozen.clone();
        // Local histories cannot replay across a global document restoration.
        s.fade_history = Default::default();
    }
}
#[path="InsertUndo.rs"]
mod insert_undo;

enum Change {
    Document { before:Box<Checkpoint>, after:Box<Checkpoint> },
    Insert(insert_undo::Action),
}
struct Entry {
    change: Change,
    label: String,
    merge_key: String,
}
#[derive(Default)]
pub(super) struct Journal {
    undo: VecDeque<Entry>,
    redo: VecDeque<Entry>,
    transaction: Option<Entry>,
    depth: usize,
    label: String,
    merge_key: String,
    revision: Option<u64>,
    status: String,
}
impl Entry {
    fn extend(&mut self, next:Change) {
        if let (Change::Document{after,..},Change::Document{after:new,..})=(&mut self.change,next){
            *after=new;
        }
    }
    fn plugin_bytes(&self)->usize {
        match &self.change {
            Change::Insert(action)=>action.size(),
            Change::Document{..}=>0,
        }
    }
}
impl Journal {
    pub(super) fn status(&self) -> Value {
        json!({"undo_available":self.depth==0&&!self.undo.is_empty(),
            "redo_available":self.depth==0&&!self.redo.is_empty(),
            "undo_label":self.undo.back().map(|e|&e.label),
            "redo_label":self.redo.back().map(|e|&e.label),
            "undo_count":self.undo.len(),"redo_count":self.redo.len(),
            "transaction_depth":self.depth,"status":self.status,"capacity":MAX_ENTRIES,
            "domain":"content"})
    }
    fn push(&mut self, entry: Entry) {
        // Cardinal's explicit merge key denotes ONE gesture, never a timeout.
        if matches!(entry.change,Change::Document{..}) && !entry.merge_key.is_empty()
            && self.redo.is_empty()
            && self
                .undo
                .back()
                .is_some_and(|e| matches!(e.change,Change::Document{..}) && e.merge_key == entry.merge_key)
        {
            let old = self.undo.back_mut().unwrap();
            old.extend(entry.change);
            old.label = entry.label;
        } else {
            self.undo.push_back(entry);
        }
        self.redo.clear();
        self.bound_history();
    }
    fn bound_history(&mut self) {
        // Undoing an add captures fresh state in the redo direction. Bound
        // *both* branches, always trimming the farthest replay first.
        let mut bytes=self.undo.iter().chain(self.redo.iter()).map(Entry::plugin_bytes).sum::<usize>();
        while self.undo.len()+self.redo.len()>MAX_ENTRIES
            || (bytes>64*1024*1024 && self.undo.len()+self.redo.len()>1) {
            let branch=if self.undo.len()>=self.redo.len(){&mut self.undo}else{&mut self.redo};
            bytes-=branch.pop_front().unwrap().plugin_bytes();
        }
    }
    fn record(&mut self, mut entry: Entry) {
        if self.depth > 0 {
            if let Some(old) = &mut self.transaction {
                old.extend(entry.change);
            } else {
                entry.label = self.label.clone();
                entry.merge_key = self.merge_key.clone();
                self.transaction = Some(entry);
            }
        } else {
            self.push(entry);
        }
    }
}
fn editable(s: &State) -> Result<(), String> {
    if s.freeze.busy() {
        return Err("Finish or cancel track freeze before undo/redo".into());
    }
    if s.recording.status()["recording"] == true
        || s.recording.status()["pending_frames"].as_u64().unwrap_or(0) > 0
        || s.recording.midi.pending()
    {
        return Err("Stop recording before undo/redo".into());
    }
    Ok(())
}
fn text(v: &Value, key: &str, default: &str) -> Result<String, String> {
    match v.get(key) {
        None => Ok(default.into()),
        Some(Value::String(s)) if s.len() <= 128 && !s.chars().any(char::is_control) => {
            Ok(s.clone())
        }
        _ => Err(format!("{key} must be printable text of at most 128 bytes")),
    }
}
fn command(s: &mut State, hook: &str, v: &Value) -> Result<Value, String> {
    if v["domain"].as_str().is_some_and(|d| d != "content") {
        return Err(
            "This workstation has no editable style document; undo domain must be content".into(),
        );
    }
    if hook == "UndoStatus" {
        return Ok(s.undo.status());
    }
    s.require_revision(v)?;
    if hook == "ClearUndo" {
        s.undo = Box::default();
        s.undo.revision = Some(s.revision);
        return Ok(s.undo.status());
    }
    editable(s)?;
    match hook {
        "BeginUndoTransaction" => {
            let label = text(v, "label", "Edit")?;
            let key = text(v, "merge_key", "")?;
            if s.undo.depth == 0 {
                s.undo.label = label;
                s.undo.merge_key = key;
            }
            s.undo.depth = s
                .undo
                .depth
                .checked_add(1)
                .ok_or("undo transaction depth exhausted")?;
        }
        "CommitUndoTransaction" => {
            if s.undo.depth == 0 {
                return Err("no undo transaction is open".into());
            }
            s.undo.depth -= 1;
            if s.undo.depth == 0 {
                if let Some(entry) = s.undo.transaction.take() {
                    s.undo.push(entry);
                }
            }
        }
        // Like Cardinal, cancellation discards history bookkeeping, NOT edits.
        // Invalidate prior snapshots so they cannot overwrite cancelled edits.
        "CancelUndoTransaction" => {
            if s.undo.depth == 0 {
                return Err("no undo transaction is open".into());
            }
            if s.undo.transaction.is_some() {
                s.undo = Box::default();
            } else {
                s.undo.depth = 0;
            }
        }
        "Undo" | "Redo" => {
            if s.undo.depth != 0 {
                return Err("finish the undo transaction first".into());
            }
            s.revision
                .checked_add(1)
                .ok_or("document revision exhausted")?;
            let undo = hook == "Undo";
            let mut entry = if undo {
                s.undo.undo.pop_back()
            } else {
                s.undo.redo.pop_back()
            }
            .ok_or("nothing to undo or redo")?;
            match &mut entry.change {
                Change::Document{before,after}=>if undo {before.apply(s)} else {after.apply(s)},
                Change::Insert(action)=>if let Err(e)=action.flip(s) {
                    if undo {s.undo.undo.push_back(entry);} else {s.undo.redo.push_back(entry);}
                    return Err(e);
                },
            }
            s.changed();
            s.undo.status = format!("{} {}", if undo { "Undid" } else { "Redid" }, entry.label);
            if undo {
                s.undo.redo.push_back(entry);
            } else {
                s.undo.undo.push_back(entry);
            }
            s.undo.bound_history();
        }
        _ => unreachable!(),
    }
    s.undo.revision = Some(s.revision);
    Ok(json!({"revision":s.revision,"undo":s.undo.status()}))
}
/// Only absolute placement times can extend the document. In particular
/// never translate source offsets, durations, note times or CC points.
fn earlier_edit(s: &State, hook: &str, v: &Value) -> Option<(f64, Value)> {
    let start = || v["start_seconds"].as_f64();
    let first = match hook {
        "PutClip" | "MoveClip" | "ImportAudio" | "ImportMidi" => start()?,
        "DrumRack" if v["action"] == "place" => start()?,
        "AudioPlaylist" if v["action"] == "move_clip" => start()?,
        "CreateRangeClips" => start()?.min(v["end_seconds"].as_f64()?),
        "EditClip" if v["action"] == "marker" => v["seconds"].as_f64()?,
        "EditClip" if matches!(v["action"].as_str(), Some("insert_time" | "delete_time")) =>
            v["range"][0].as_f64()?,
        "TrimClip" => {
            let id = v["id"].as_str()?;
            let c = s.clips.get(id).or_else(|| s.audio_playlists.clip(id))?;
            c.start + v["start_fraction"].as_f64()? * c.duration()
        }
        _ => return None,
    };
    if first >= 0. { return None; }
    // Whole seconds are exact at every supported sample rate. Leave a
    // little headroom so the next small edit need not move the origin.
    let shift = (-first).ceil() + 2.;
    let mut edit = v.clone();
    match hook {
        "TrimClip" => {} // Fractions refer to the clip, which moves too.
        "EditClip" if v["action"] == "marker" => edit["seconds"] = json!(first + shift),
        "EditClip" => {
            for i in 0..2 { edit["range"][i] = json!(v["range"][i].as_f64()? + shift); }
        }
        _ => {
            edit["start_seconds"] = json!(start()? + shift);
            if hook == "CreateRangeClips" { edit["end_seconds"] = json!(v["end_seconds"].as_f64()? + shift); }
        }
    }
    Some((shift, edit))
}

pub(super) fn sync_revision(s: &mut State) {
    if s.undo.revision.is_some_and(|r| r != s.revision) {
        s.undo = Box::default();
    }
}

pub(super) fn dispatch(s: &mut State, hook: &str, v: &Value) -> Result<Value, String> {
    sync_revision(s);
    if matches!(
        hook,
        "Undo"
            | "Redo"
            | "UndoStatus"
            | "BeginUndoTransaction"
            | "CommitUndoTransaction"
            | "CancelUndoTransaction"
            | "ClearUndo"
    ) {
        return command(s, hook, v);
    }
    let record = ((hook == "DrumRack" && !matches!(v["action"].as_str(),Some("trigger"|"stop_sample")))
        || matches!(hook, "TrackFreezeAccept" | "TrackFreezeFlatten")
        || matches!(
            hook,
            "PutBus" | "SetBus" | "RemoveBus" | "PutTrack" | "RemoveTrack"
                | "PutClip"
                | "CreateRangeClips"
                | "RemoveClip"
                | "TrimAudioClip"
                | "EditClip" | "TrimClip"
                | "SetClipLoop" | "SetClipGain" | "ReverseAudioClip" | "SetClipRouting"
                | "SplitClip"
                | "SetClipFades"
                | "MoveClip"
                | "RebaseTimeline"
                | "SetMusicalTime"
                | "SetMidiTempo"
                | "SnapMidi"
                | "SnapClip"
                | "SetTrackMix"
                | "SetCcTarget"
                | "ReorderTracks"
                | "PutSource"
                | "ImportAudio" | "ImportMidi"
                | "SetClipWarp"
                | "SetWarpMap"
                | "AddSpectralMask"
                | "UndoSpectralMask"
                | "ClearSpectralMasks"
                | "AudioPlaylist"
                | "CycleMidiTake"
                | "CaptureInput"
                | "CommitRetrospectiveAudio"
                | "InsertRetrospectiveMidi"
        ))
        && (hook != "CaptureInput" || v["playing"] == false);
    // Parse journal metadata before any mutation; rejected edits never enter it.
    let label = if record {
        text(v, "undo_label", hook)?
    } else {
        String::new()
    };
    let key = if record {
        text(v, "merge_key", "")?
    } else {
        String::new()
    };
    // Stopped monitoring delivers CaptureInput on every device block. It
    // cannot create a take (recording requires playback). Only a pending
    // take can make the stop a document edit, so use commit's own predicate
    // before cloning the whole arrangement. Keep metadata validation above.
    let record = record && (hook != "CaptureInput" || s.recording.pending_commit());
    let before = record.then(|| Checkpoint::take(s));
    let revision = s.revision;
    let result = if let Some((shift, edit)) = record.then(|| earlier_edit(s, hook, v)).flatten() {
        // Publish one revision and one undo entry for the extension and
        // the edit. A rejected drop must not move the rest of the song.
        s.require_revision(v)?;
        let rollback_clock = s.warp.clock_rollback();
        let punch = s.audio_punch();
        document::prepend_time(s, shift)?;
        let result = document::dispatch_inner(s, hook, &edit);
        if result.is_err() || s.revision == revision {
            let old = before.as_ref().unwrap();
            s.clips = old.clips.clone();
            s.audio_playlists = old.playlists.clone();
            s.markers = old.markers.clone();
            s.musical_time = old.timing.clone();
            s.timeline_zero_seconds = old.zero;
            rollback_clock(&mut s.warp, &old.warp);
            let _ = s.set_audio_punch(punch);
        }
        result
    } else {
        document::dispatch_inner(s, hook, v)
    };
    if s.revision != revision {
        if result.is_ok() && record {
            let after = Checkpoint::take(s);
            s.undo.record(Entry {
                change: Change::Document {
                    before: Box::new(before.unwrap()),
                    after: Box::new(after),
                },
                label,
                merge_key: key,
            });
        } else if hook != "PumpWarp" {
            // Unsupported document owners form a history barrier, never silently
            // restore an incomplete plugin/drum/freeze/legacy editor snapshot.
            s.undo = Box::default();
        }
        s.undo.revision = Some(s.revision);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(s: &mut State, h: &str, mut v: Value) -> Result<Value, String> {
        v["document_revision"] = json!(s.revision);
        document::dispatch(s, h, &v)
    }
    fn track(s: &mut State, id: &str) {
        call(s, "PutTrack", json!({"id":id,"name":id,"kind":"audio"})).unwrap();
    }
    #[test]
    fn idle_capture_preserves_undo_and_stop_records_the_pending_take_once() {
        let mut s = State::default();
        track(&mut s, "a");
        call(&mut s, "SetTrackMix", json!({"id":"a","arm_mode":1})).unwrap();
        let before = s.undo.undo.len();
        let block = |playing, start| json!({"sample_rate":8000,"capture_start_frame":start,
            "timeline_start_frame":0,"frames":2,"playing":playing,"recording":playing,
            "live_inputs":{"physical":[[0.1,0.2]]}});
        call(&mut s, "CaptureInput", block(false, 0)).unwrap();
        assert!(!s.recording.pending_commit());
        assert_eq!(s.undo.undo.len(), before);
        call(&mut s, "CaptureInput", block(true, 2)).unwrap();
        assert!(s.recording.pending_commit());
        call(&mut s, "CaptureInput", block(false, 4)).unwrap();
        call(&mut s, "CaptureInput", block(false, 6)).unwrap();
        assert_eq!(s.clips.len(), 1);
        assert_eq!(s.undo.undo.len(), before + 1);
        call(&mut s, "Undo", json!({})).unwrap();
        assert!(s.clips.is_empty());
        call(&mut s, "Redo", json!({})).unwrap();
        assert_eq!(s.clips.len(), 1);
    }
    fn insert(s:&mut State, q:Value)->Result<Value,String>{
        let status=s.plugins.status();
        s.plugin_edit(&q,&status)
    }

    #[test]
    fn insert_history_joins_clip_history_and_keeps_the_instance_id_and_authored_controls() {
        let mut s=State::default();
        track(&mut s,"a");
        let added=insert(&mut s,json!({"op":"add","stock":"Metronome","track":"a","track_kind":"audio"})).unwrap();
        let id=added["inserts"][0]["id"].clone();
        let bpm=added["inserts"][0]["state"]["bpm"].clone();
        // A drag is one undo step. It survives a bypass and a full removal.
        for value in [91.,92.,93.] {
            insert(&mut s,json!({"op":"stock_parameter","id":id,"parameter":"bpm","value":value,"gesture":1})).unwrap();
        }
        insert(&mut s,json!({"op":"bypass","id":id,"value":true})).unwrap();
        insert(&mut s,json!({"op":"remove","id":id})).unwrap();
        assert_eq!(call(&mut s,"UndoStatus",json!({})).unwrap()["undo_count"],5);
        call(&mut s,"Undo",json!({})).unwrap();
        let status=s.plugins.status();
        assert_eq!(status["inserts"][0]["id"],id);
        assert_eq!(status["inserts"][0]["state"]["bpm"],93.);
        assert_eq!(status["inserts"][0]["bypassed"],true);
        call(&mut s,"Undo",json!({})).unwrap();
        assert_eq!(s.plugins.status()["inserts"][0]["bypassed"],false);
        call(&mut s,"Undo",json!({})).unwrap();
        assert_eq!(s.plugins.status()["inserts"][0]["state"]["bpm"],bpm);
        call(&mut s,"Undo",json!({})).unwrap();
        assert_eq!(s.plugins.status()["inserts"],json!([]));
        call(&mut s,"Undo",json!({})).unwrap();
        assert!(s.tracks.is_empty());
        for _ in 0..4 {call(&mut s,"Redo",json!({})).unwrap();}
        assert_eq!(s.plugins.status()["inserts"],status["inserts"]);
        assert!(insert(&mut s,json!({"op":"stock_parameter","id":id,"parameter":"count","value":99})).is_err());
        call(&mut s,"Redo",json!({})).unwrap();
        assert_eq!(s.plugins.status()["inserts"],json!([]));
    }

    #[test]
    fn insert_history_native_remove_returns_to_its_chain_slot(){
        let mut s=State::default();
        track(&mut s,"a");
        if !s.plugins.status()["catalog"].as_array().unwrap().iter().any(|r|r["stock"]=="LShaping"){return;}
        for key in ["Metronome","BalancePan","LShaping","Tuner"]{
            insert(&mut s,json!({"op":"add","track":"a","track_kind":"audio","stock":key,"sample_rate":48000})).unwrap();
        }
        let ids=|s:&State|s.plugins.status()["inserts"].as_array().unwrap().iter().map(|r|r["id"].clone()).collect::<Vec<_>>();
        let before=ids(&s);
        let id=before[2].clone();
        insert(&mut s,json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":3.})).unwrap();
        let saved=s.plugins.command(&json!({"op":"save","id":id})).unwrap();
        insert(&mut s,json!({"op":"remove","id":id})).unwrap();
        call(&mut s,"Undo",json!({})).unwrap();
        assert_eq!(ids(&s),before);
        assert_eq!(s.plugins.command(&json!({"op":"save","id":id})).unwrap(),saved);
        insert(&mut s,json!({"op":"reorder","id":id,"index":0})).unwrap();
        assert_eq!(ids(&s)[1],id);
        call(&mut s,"Undo",json!({})).unwrap();
        assert_eq!(ids(&s),before);
    }
    #[test]
    fn ordered_edits_redo_branch_and_stale_rejection() {
        let mut s = State::default();
        track(&mut s, "a");
        track(&mut s, "b");
        call(&mut s, "SetTrackMix", json!({"id":"a","gain":0.5})).unwrap();
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 1.);
        call(&mut s, "Undo", json!({})).unwrap();
        assert!(!s.tracks.contains_key("b"));
        call(&mut s, "Redo", json!({})).unwrap();
        assert!(s.tracks.contains_key("b"));
        let count = s.undo.undo.len();
        assert!(document::dispatch(&mut s, "Undo", &json!({"document_revision":0})).is_err());
        assert!(call(&mut s, "SetTrackMix", json!({"id":"a","gain":-1})).is_err());
        assert_eq!(count, s.undo.undo.len());
        track(&mut s, "c");
        assert!(s.undo.redo.is_empty());
    }
    #[test]
    fn nested_transaction_and_explicit_gesture_merge() {
        let mut s = State::default();
        track(&mut s, "a");
        for _ in 0..2 {
            call(
                &mut s,
                "BeginUndoTransaction",
                json!({"label":"Mix gesture"}),
            )
            .unwrap();
        }
        for gain in [0.25, 0.5] {
            call(&mut s, "SetTrackMix", json!({"id":"a","gain":gain})).unwrap();
        }
        assert!(call(&mut s, "Undo", json!({})).is_err());
        for _ in 0..2 {
            call(&mut s, "CommitUndoTransaction", json!({})).unwrap();
        }
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 1.);
        call(&mut s, "Redo", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 0.5);
        for gain in [0.3, 0.7] {
            call(
                &mut s,
                "SetTrackMix",
                json!({"id":"a","gain":gain,"merge_key":"drag-17"}),
            )
            .unwrap();
        }
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 0.5);
        call(&mut s, "Redo", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 0.7);
    }
    #[test]
    fn cancellation_and_capacity() {
        let mut s = State::default();
        track(&mut s, "a");
        call(&mut s, "BeginUndoTransaction", json!({})).unwrap();
        call(&mut s, "SetTrackMix", json!({"id":"a","gain":0.5})).unwrap();
        call(&mut s, "CancelUndoTransaction", json!({})).unwrap();
        assert_eq!(s.tracks["a"].gain, 0.5);
        assert!(s.undo.undo.is_empty());
        for i in 0..270 {
            call(
                &mut s,
                "SetTrackMix",
                json!({"id":"a","gain":i as f64/270.}),
            )
            .unwrap();
        }
        assert_eq!(s.undo.undo.len(), MAX_ENTRIES);
    }
    #[test]
    fn pcm_is_shared_and_split_gain_restore_in_order() {
        let mut s = State::default();
        track(&mut s, "a");
        call(
            &mut s,
            "PutSource",
            json!({"id":"src","sample_rate":8000,"channels":1,"samples":vec![0.5;64]}),
        )
        .unwrap();
        call(&mut s,"PutClip",json!({"id":"c","track":"a","kind":"audio","source":"src","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.008})).unwrap();
        let pcm = s.sources["src"].samples.clone();
        call(&mut s, "SetClipGain", json!({"id":"c","gain":0.5})).unwrap();
        call(&mut s, "SplitClip", json!({"id":"c","time_seconds":0.004})).unwrap();
        assert_eq!(s.clips.len(), 2);
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.clips.len(), 1);
        assert_eq!(s.clips["c"].gain, 0.5);
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.clips["c"].gain, 1.);
        call(&mut s, "Redo", json!({})).unwrap();
        call(&mut s, "Redo", json!({})).unwrap();
        assert_eq!(s.clips.len(), 2);
        assert!(std::sync::Arc::ptr_eq(&pcm, &s.sources["src"].samples));
    }
}
