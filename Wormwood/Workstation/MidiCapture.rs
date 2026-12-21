//! Timestamped 12-EDO input adapter, live voices and original MIDI take capture.
//! Source: MidiTransportSystem recording/loop segmentation and AudioSystem held
//! keyboard-note merging. A real keyboard/CoreMIDI sender must supply events.
use super::document::{Clip, Content, Note, State as Document, Track};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone)]
pub(super) struct Voice {
    pub track: String,
    pub pitch: u8,
    pub tuning_cents:f64,
    pub velocity: f64,
    pub on: u64,
    pub off: Option<u64>,
    browser_off: Option<u64>,
    pub preview: bool,
}
#[derive(Clone)]
struct Captured {
    on: u64,
    off: u64,
    pitch: u8,
    tuning_cents:f64,
    velocity: f64,
}
#[derive(Clone)]
struct Session {
    start: u64,
    frames: u64,
    range: Option<[u64; 2]>,
    held: BTreeMap<u8, (u64, f64, f64)>,
    notes: Vec<Captured>,
    modulation: Vec<(u64,u8)>,
    enabled: bool,
}
#[derive(Clone, Default)]
struct Takes {
    clips: Vec<Clip>,
    active: usize,
}
#[derive(Clone, Default)]
pub(super) struct State {
    voices: Vec<Voice>,
    // Pedal down creates an entry. Released keys stay sounding until pedal up
    // or a fresh attack on that pitch. The recorded length is the sounding gate.
    sustained: BTreeMap<String, BTreeSet<u8>>,
    modulation: BTreeMap<String, Vec<(u64,u8)>>,
    sessions: BTreeMap<String, Session>,
    takes: BTreeMap<String, Takes>,
    recording: bool,
    block: Option<(u64, usize, u32)>,
}
fn release_frames(rate: u32) -> u64 { (f64::from(rate) * 0.12).ceil() as u64 }

/// Shared validation keeps GUI, external adapters and capture on one wire format.
pub(crate) fn controller(event:&Value) -> Result<Option<(u8,u8)>, String> {
    let Some(cc) = event.get("controller") else { return Ok(None); };
    if event["source"].as_str().is_some_and(|s| s!="keyboard") {
        return Err("Preview notes do not send MIDI controllers".into());
    }
    let cc = cc.as_u64().filter(|n|matches!(*n, 1 | 64)).ok_or("Expected CC1 (modulation) or CC64 (sustain)")?;
    let value = event["value"].as_u64().filter(|v|*v<=127).ok_or("MIDI controller value must be 0..127")?;
    Ok(Some((cc as u8,value as u8)))
}

fn clip_modulation(points:&[(u64,u8)], start:u64, end:u64, rate:u32) -> Vec<(f64,u8)> {
    let first=points.partition_point(|p|p.0<start);
    let mut out=Vec::new();
    if first>0 && points[first-1].1!=0 { out.push((0.,points[first-1].1)); }
    out.extend(points[first..].iter().take_while(|p|p.0<end)
        .map(|&(frame,v)|((frame-start) as f64/rate as f64*2.,v)));
    out
}

impl Voice {
    pub(super) fn sounds_in(&self, start: u64, end: u64, rate: u32) -> bool {
        self.on < end && self.off.is_none_or(|off| {
            off > self.on && off.saturating_add(release_frames(rate)) > start
        })
    }
}

impl State {
    pub(super) fn wheel(&self, track:&str) -> &[(u64,u8)] {
        self.modulation.get(track).map_or(&[],Vec::as_slice)
    }
    pub fn enabled(&self) -> Vec<String> {
        self.sessions
            .iter()
            .filter(|(_, s)| s.enabled)
            .map(|(id, _)| id.clone())
            .collect()
    }
    pub fn owns(&self,id:&str) -> bool {self.sessions.contains_key(id)}
    pub fn pending(&self) -> bool {
        !self.sessions.is_empty()
    }
    pub fn status(&self) -> Value {
        json!({"record_enabled_tracks":self.enabled(),"takes":self.takes.iter().map(|(track,t)|json!({"track":track,"active":t.active,"clips":t.clips.iter().map(Clip::snapshot).collect::<Vec<_>>()})).collect::<Vec<_>>(),"live_voices":self.voices.len(),"tuning_supported":true,"event_sender_connected":false})
    }
    pub fn disarm(&mut self, id: &str) {
        if let Some(s) = self.sessions.get_mut(id) {
            finish(s, s.start + s.frames);
            s.enabled = false;
        }
    }
    pub fn clear(&mut self, id: &str) {
        self.sessions.remove(id);
        self.takes.remove(id);
        self.voices.retain(|v| v.track != id);
        self.sustained.remove(id);
        self.modulation.remove(id);
    }
    /// Only an explicitly matching capture block may supply live notes to a render.
    /// Offline rendering/export never sees the user's held keyboard state.
    pub fn voices(&self, capture_start: u64, frames: usize, rate: u32) -> Result<&[Voice], String> {
        if self.block != Some((capture_start, frames, rate)) {
            return Err("live MIDI render must match the accepted CaptureInput block".into());
        }
        Ok(&self.voices)
    }
    /// The queued browser mixer replays an already accepted device-clock
    /// window after a fixed delay. Keep released voices so a short tap that
    /// begins and ends between two render ticks still reaches the plug-in.
    #[cfg(any(target_os = "wasi", test))]
    pub(super) fn browser_voices(&self, start: u64, frames: usize, rate: u32) -> Option<Vec<Voice>> {
        let (accepted, count, capture_rate) = self.block?;
        let end = start.checked_add(frames as u64)?;
        if capture_rate != rate || end > accepted.checked_add(count as u64)? {
            return None;
        }
        Some(self.voices.iter().filter_map(|voice| {
            // A stalled browser producer can timestamp both edges at the
            // same device frame. Preserve their order in preview playback
            // without changing the recorded timestamps.
            let off = voice.browser_off.or(voice.off).map(|off| off.max(voice.on.saturating_add(1)));
            if voice.on >= end || off.is_some_and(|off| off.saturating_add(release_frames(rate)) <= start) {
                return None;
            }
            Some(Voice { off, ..voice.clone() })
        }).collect())
    }
    pub fn advance(
        &mut self,
        tracks: &BTreeMap<String, Track>,
        input: &Value,
        rate: u32,
    ) -> Result<(), String> {
        let recording = input["recording"] == true;
        let playing = input["playing"] == true;
        let frames = input["frames"].as_u64().unwrap();
        let at = input["capture_start_frame"].as_u64().unwrap();
        let timeline = input["timeline_start_frame"].as_u64().unwrap();
        if recording && !self.recording {
            if !self.sessions.is_empty() {
                return Err("stop and commit pending MIDI recording before another take".into());
            }
            let range = input["loop_start_frame"]
                .as_u64()
                .zip(input["loop_end_frame"].as_u64())
                .map(|(a, b)| [a, b]);
            for track in tracks
                .values()
                .filter(|t| t.kind == "midi" && t.io.records())
            {
                self.sessions.insert(
                    track.id.clone(),
                    Session {
                        start: timeline,
                        frames: 0,
                        range,
                        held: BTreeMap::new(),
                        notes: vec![],
                        modulation: self.wheel(&track.id).last().filter(|p|p.1!=0)
                            .map(|p|vec![(timeline,p.1)]).unwrap_or_default(),
                        enabled: true,
                    },
                );
            }
        }
        for (id, s) in &mut self.sessions {
            if !recording || !tracks.get(id).is_some_and(|t| t.io.records()) {
                finish(s, s.start + s.frames);
                s.enabled = false;
            }
        }
        let history = release_frames(rate);
        #[cfg(target_os = "wasi")]
        let history = history + super::BROWSER_DEEP_LOOKAHEAD_FRAMES as u64 + 1024;
        self.voices.retain(|v| v.browser_off.or(v.off).is_none_or(|off| off.saturating_add(history) > at));
        // Preserve the value before this render window for late playback.
        for points in self.modulation.values_mut() {
            let remove=points.partition_point(|p|p.0 < at.saturating_sub(history)).saturating_sub(1);
            points.drain(..remove);
        }
        for e in input["midi_events"].as_array().into_iter().flatten() {
            let source = e["source"].as_str().unwrap_or("keyboard");
            if !matches!(source, "keyboard" | "preview") {
                return Err("MIDI source must be keyboard or preview".into());
            }
            let id = e["track"].as_str().unwrap();
            let when = e["capture_frame"].as_u64().unwrap();
            if let Some((cc,value)) = controller(e)? {
                if cc==1 {
                    let wheel=self.modulation.entry(id.into()).or_default();
                    if wheel.last().is_none_or(|p|p.1!=value) {
                        wheel.push((when,value));
                        if let Some(s)=self.sessions.get_mut(id).filter(|s|s.enabled) {
                            if s.modulation.len()>=65535 { return Err("MIDI recording exceeds 65535 modulation events".into()); }
                            s.modulation.push((s.start+s.frames+(when-at),value));
                        }
                    }
                } else if value>=64 {
                    self.sustained.entry(id.into()).or_default();
                } else if let Some(released)=self.sustained.remove(id) {
                    for pitch in released {
                        for v in self.voices.iter_mut().filter(|v| v.track==id && !v.preview && v.pitch==pitch && v.off.is_none()) {
                            v.off=Some(when);
                        }
                        if let Some(s)=self.sessions.get_mut(id).filter(|s|s.enabled) {
                            finish_key(s,pitch,s.start+s.frames+(when-at));
                        }
                    }
                }
                continue;
            }
            let pitch = e["pitch"].as_u64().unwrap() as u8;
            let tuning_cents=super::piano_tuning::cents(&e["tuning_cents"],pitch)?;
            let velocity = e["velocity"].as_f64().unwrap();
            let preview = source == "preview";
            if !preview {
                if let Some(released)=self.sustained.get_mut(id) {
                    if velocity==0. { released.insert(pitch); continue; }
                    released.remove(&pitch);
                }
            }
            for v in self.voices.iter_mut().filter(|v| {
                v.track == id && v.pitch == pitch && v.preview == preview
            }) {
                if v.off.is_none() {
                    v.off = Some(when);
                    if let Some(ms) = e["browser_gate_ms"].as_f64()
                        .filter(|ms| velocity == 0. && !preview && (0.0..=250.0).contains(ms))
                    {
                        let gate = (ms * f64::from(rate) / 1000.).round() as u64;
                        v.browser_off = Some(when.max(v.on.saturating_add(gate)));
                    }
                } else if velocity > 0. && v.browser_off.is_some_and(|off| off > when) {
                    v.browser_off = Some(when);
                }
            }
            if velocity > 0. {
                self.voices.push(Voice {
                    track: id.into(),
                    pitch, tuning_cents,
                    velocity: velocity.max(1. / 127.),
                    on: when,
                    off: None,
                    browser_off: None,
                    preview,
                });
            }
            if let Some(s) = self.sessions.get_mut(id).filter(|s| s.enabled) {
                let linear = s.start + s.frames + (when - at);
                finish_key(s,pitch,linear);
                if velocity > 0. {
                    s.held.insert(pitch, (linear, velocity.max(1. / 127.),tuning_cents));
                }
            }
        }
        if self.voices.len() > 8192 {
            return Err("live MIDI voice history capacity reached".into());
        }
        for s in self.sessions.values_mut() {
            if s.enabled {
                s.frames = s
                    .frames
                    .checked_add(frames)
                    .ok_or("MIDI capture clock overflow")?;
            }
            if s.notes.len() + s.held.len() > super::limits::DOCUMENT_NOTES {
                return Err("MIDI pending-note capacity reached".into());
            }
        }
        if frames==0 && !playing {
            for voice in self.voices.iter_mut().filter(|v|!v.preview && v.off.is_none()){voice.off=Some(at);}
        }
        if !playing {
            for s in self.sessions.values_mut() {
                finish(s, s.start + s.frames);
                s.enabled = false;
            }
        }
        self.recording = recording;
        self.block = (frames > 0).then_some((at, frames as usize, rate));
        Ok(())
    }
    pub fn commit(
        &mut self,
        clips: &mut BTreeMap<String, Clip>,
        order: &mut Vec<String>,
        rate: u32,
    ) -> Result<Vec<String>, String> {
        let mut created = vec![];
        let sessions = std::mem::take(&mut self.sessions);
        let mut used = clips.keys().cloned().collect::<BTreeSet<_>>();
        for (track, mut s) in sessions {
            let end = s.start + s.frames;
            finish(&mut s, end);
            if s.frames == 0 {
                continue;
            }
            let mut cursor = 0;
            let mut loop_takes = vec![];
            let mut regular = vec![];
            while cursor < s.frames {
                let raw = s.start + cursor;
                let (logical, count, is_loop) = match s.range {
                    Some([a, b]) if raw < a => (raw, (a - raw).min(s.frames - cursor), false),
                    Some([a, b]) => {
                        let p = (raw - a) % (b - a);
                        (a + p, (b - a - p).min(s.frames - cursor), true)
                    }
                    None => (raw, s.frames - cursor, false),
                };
                let id = identity("midi-record", &used);
                used.insert(id.clone());
                // An elapsed sample span is represented by this new clip's own120BPM
                // clock, matching the existing free-time empty-clip adapter, never project BPM.
                let notes = s
                    .notes
                    .iter()
                    .filter_map(|n| {
                        let on = n.on.max(raw);
                        let off = n.off.min(raw + count);
                        (off > on).then(|| Note { muted:false, bend:0.,
                            id: format!("record-note-{}", n.on),
                            quarter: (on - raw) as f64 / rate as f64 * 2.,
                            length: (off - on) as f64 / rate as f64 * 2.,
                            pitch: n.pitch, tuning_cents:n.tuning_cents,
                            velocity: n.velocity,
                        })
                    })
                    .enumerate()
                    .map(|(i, mut n)| {
                        n.id = format!("record-note-{i}");
                        n
                    })
                    .collect::<Vec<_>>();
                let clip = Clip { window:None, style:Default::default(), mida_source:None, loop_range:None, output:String::new(),lane:0.,gain:1., fade_in:0., fade_out:0.,
                    id,
                    track: track.clone(),
                    start: logical as f64 / rate as f64,
                    content: Content::Midi { edo:12,scale:0,root:0,
                        modulation:clip_modulation(&s.modulation,raw,raw+count,rate),
                        bpm: 120.,
                        quarters: count as f64 / rate as f64 * 2.,
                        numerator: 4,
                        denominator: 4,
                        notes,
                    },
                };
                if is_loop {
                    loop_takes.push(clip);
                } else {
                    regular.push(clip);
                }
                cursor += count;
            }
            for clip in regular {
                let takes = self.takes.entry(track.clone()).or_default();
                push_take(takes, clip.clone())?;
                insert(clips, order, clip.clone(), Some(takes))?;
                created.push(clip.id);
            }
            if !loop_takes.is_empty() {
                let takes = self.takes.entry(track.clone()).or_default();
                for clip in &loop_takes {
                    push_take(takes, clip.clone())?;
                }
                let active = loop_takes.last().unwrap().clone();
                insert(clips, order, active.clone(), Some(takes))?;
                created.push(active.id);
            }
        }
        validate_document(clips)?;
        let archive_clips = self.takes.values().map(|t| t.clips.len()).sum::<usize>();
        let archive_notes = self
            .takes
            .values()
            .flat_map(|t| &t.clips)
            .map(|c| match &c.content {
                Content::Midi { notes, .. } => notes.len(),
                _ => 0,
            })
            .sum::<usize>();
        if archive_clips > super::limits::CLIPS || archive_notes > super::limits::DOCUMENT_NOTES {
            return Err(
                "MIDI take archive exceeds document capacity; pending notes retained".into(),
            );
        }
        created.retain(|id| clips.contains_key(id));
        Ok(created)
    }
}
fn finish_key(s:&mut Session, pitch:u8, off:u64) {
    if let Some((on,velocity,tuning_cents))=s.held.remove(&pitch) {
        if off>on { s.notes.push(Captured{on,off,pitch,velocity,tuning_cents}); }
    }
}
fn finish(s: &mut Session, end: u64) {
    for (pitch, (on, velocity, tuning_cents)) in std::mem::take(&mut s.held) {
        if end > on {
            s.notes.push(Captured {
                on,
                off: end,
                pitch, tuning_cents,
                velocity,
            });
        }
    }
}
fn identity(prefix: &str, used: &BTreeSet<String>) -> String {
    (1..=used.len() + 1)
        .map(|n| format!("{prefix}-{n}"))
        .find(|s| !used.contains(s))
        .unwrap()
}
fn push_take(t: &mut Takes, clip: Clip) -> Result<(), String> {
    if t.clips.len() >= super::limits::CLIPS {
        return Err("MIDI take capacity reached; pending capture retained".into());
    }
    t.clips.push(clip);
    t.active = t.clips.len() - 1;
    Ok(())
}
fn portion(clip: &Clip, start: f64, end: f64, id: String) -> Clip {
    if clip.window.is_some() || clip.loop_range.is_some() {
        // Cropping the underlying note positions loses the loop phase.
        let mut part = super::timeline_edits::slice_unwarped(clip,start,end).expect("MIDI was validated");
        part.id=id;
        return part;
    }
    let Content::Midi {
        edo,scale,root,modulation,
        bpm,
        numerator,
        denominator,
        notes,
        ..
    } = &clip.content
    else {
        unreachable!()
    };
    let notes = notes
        .iter()
        .filter_map(|n| {
            let a = (clip.start + n.quarter * 60. / bpm).max(start);
            let b = (clip.start + (n.quarter + n.length) * 60. / bpm).min(end);
            (b > a).then(|| Note { muted:n.muted, bend:n.bend,
                id: n.id.clone(),
                quarter: (a - start) * bpm / 60.,
                length: (b - a) * bpm / 60.,
                pitch: n.pitch, tuning_cents:n.tuning_cents,
                velocity: n.velocity,
            })
        })
        .collect();
    Clip { window:None, style:clip.style, mida_source:clip.mida_source.clone(), loop_range:None, output:clip.output.clone(),lane:clip.lane,gain:clip.gain, fade_in:0., fade_out:0.,
        id,
        track: clip.track.clone(),
        start,
        content: Content::Midi { edo:*edo,scale:*scale,root:*root,
            modulation:{
                let from=(start-clip.start)*bpm/60.;
                let until=(end-clip.start)*bpm/60.;
                let first=modulation.partition_point(|p|p.0<from);
                let mut out=Vec::new();
                if first>0 && modulation[first-1].1!=0 { out.push((0.,modulation[first-1].1)); }
                out.extend(modulation[first..].iter().take_while(|p|p.0<until).map(|&(q,v)|(q-from,v)));
                out
            },
            bpm: *bpm,
            quarters: (end - start) * bpm / 60.,
            numerator: *numerator,
            denominator: *denominator,
            notes,
        },
    }
}
fn insert(
    clips: &mut BTreeMap<String, Clip>,
    order: &mut Vec<String>,
    clip: Clip,
    mut takes: Option<&mut Takes>,
) -> Result<(), String> {
    let a = clip.start;
    let b = a + clip.duration();
    let affected = order
        .iter()
        .filter(|id| {
            clips[*id].track == clip.track
                && clips[*id].start < b
                && clips[*id].start + clips[*id].duration() > a
        })
        .cloned()
        .collect::<Vec<_>>();
    for id in affected {
        let old = clips.remove(&id).unwrap();
        order.retain(|v| v != &id);
        let end = old.start + old.duration();
        if !matches!(old.content, Content::Midi { .. }) {
            return Err("MIDI recording found non-MIDI lane content".into());
        }
        if let Some(t) = takes.as_deref_mut() {
            push_take(
                t,
                portion(&old, a.max(old.start), b.min(end), old.id.clone()),
            )?;
        }
        if old.start < a {
            let left = portion(&old, old.start, a, old.id.clone());
            order.push(left.id.clone());
            clips.insert(left.id.clone(), left);
        }
        if end > b {
            let id = if old.start < a {
                identity("midi-split", &clips.keys().cloned().collect())
            } else {
                old.id.clone()
            };
            let right = portion(&old, b, end, id);
            order.push(right.id.clone());
            clips.insert(right.id.clone(), right);
        }
    }
    for part in editable_parts(clip,clips)? {
        order.push(part.id.clone());
        clips.insert(part.id.clone(), part);
    }
    validate_document(clips)
}

// A take remains one choice when cycling. Do the overwrite just once for the
// whole take, then publish editable rolls. Sustained notes can ring over the
// next roll's start without a second note-on or a destructive second punch.
fn editable_parts(mut clip:Clip,existing:&BTreeMap<String,Clip>)->Result<Vec<Clip>,String> {
    use super::limits::CLIP_NOTES;
    if clip.note_count()<=CLIP_NOTES {return Ok(vec![clip]);}
    if clip.window.is_some() || clip.loop_range.is_some() {return Err("Oversize windowed MIDI take".into());}
    let Content::Midi{notes,modulation,quarters,bpm,..}=&mut clip.content else{unreachable!()};
    let (mut notes,cc,length,tempo)=(std::mem::take(notes),std::mem::take(modulation),*quarters,*bpm);
    notes.sort_by(|a,b|a.quarter.total_cmp(&b.quarter));
    let mut parts=Vec::new();
    let mut used=existing.keys().cloned().collect::<BTreeSet<_>>();
    used.insert(clip.id.clone());
    let mut from=0;
    while from<notes.len() {
        let mut to=(from+CLIP_NOTES).min(notes.len());
        if to<notes.len(){
            while to>from && notes[to-1].quarter==notes[to].quarter {to-=1;}
            if to==from {return Err("Too many simultaneous notes for the piano roll".into());}
        }
        let base=if from==0 {0.}else{notes[from].quarter};
        let mut end=notes.get(to).map_or(length,|n|n.quarter);
        let mut part=clip.clone();
        if from!=0 {
            part.id=identity("midi-continuation",&used);
            used.insert(part.id.clone());
        }
        part.start+=base*60./tempo;
        let Content::Midi{notes:local,modulation,quarters,..}=&mut part.content else{unreachable!()};
        local.extend_from_slice(&notes[from..to]);
        for note in local {
            end=end.max(note.quarter+note.length);
            note.quarter-=base;
        }
        *quarters=end-base;
        let first=cc.partition_point(|p|p.0<base);
        if first>0 && cc.get(first).is_none_or(|p|p.0>base) {modulation.push((0.,cc[first-1].1));}
        modulation.extend(cc[first..].iter().take_while(|p|p.0<=end).map(|p|(p.0-base,p.1)));
        parts.push(part);
        from=to;
    }
    Ok(parts)
}
fn validate_document(clips: &BTreeMap<String, Clip>) -> Result<(), String> {
    if clips.len() > super::limits::CLIPS
        || clips
            .values()
            .map(|c| match &c.content {
                Content::Midi { notes, .. } => notes.len(),
                _ => 0,
            })
            .sum::<usize>()
            > super::limits::DOCUMENT_NOTES
    {
        return Err("MIDI commit exceeds document clip/note capacity".into());
    }
    Ok(())
}
pub(super) fn cycle(document: &mut Document, input: &Value) -> Result<Value, String> {
    let id = input["id"].as_str().ok_or("MIDI take track id required")?;
    let direction = input["direction"]
        .as_i64()
        .filter(|d| *d == 1 || *d == -1)
        .ok_or("take direction must be -1 or1")?;
    if document.recording.midi.pending() {
        return Err("stop MIDI recording before cycling takes".into());
    }
    let mut state = document.recording.midi.clone();
    let t = state
        .takes
        .get_mut(id)
        .filter(|t| t.clips.len() >= 2)
        .ok_or("MIDI lane requires at least two takes")?;
    t.active = (t.active as i64 + direction).rem_euclid(t.clips.len() as i64) as usize;
    let mut selected = t.clips[t.active].clone();
    // Archive identity can also name an active unaffected slice; issue a new
    // document identity when needed, preserving the archived take itself.
    if document.clips.contains_key(&selected.id) {
        selected.id = identity("midi-take", &document.clips.keys().cloned().collect());
    }
    let mut clips = document.clips.clone();
    let mut order = document.clip_order.clone();
    insert(&mut clips, &mut order, selected.clone(), None)?;
    document.clips = clips;
    document.clip_order = order;
    document.recording.midi = state;
    document.recording_changed();
    Ok(json!({"revision":document.revision,"selected_clip":selected.id}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document(arm: u8) -> Document {
        let mut d = Document::default();
        d.tracks.insert(
            "m".into(),
            Track { mida:false, color: crate::workstation::track_color::DEFAULT, output:String::new(),
                id: "m".into(),
                name: "Midi".into(),
                kind: "midi".into(),
                gain: 1.,
                mute: false,
                solo: false,
                default_sound_muted: false,
                route: super::super::routing::Route::default(),
                io: super::super::track_io::TrackIo {
                    arm_mode: arm,
                    ..super::super::track_io::TrackIo::new("midi")
                },
                gain_target: None,
                cc_lane:super::super::track_io::CcLane::None,
                cc_device_slot:0,cc_parameter_slot:0,cc_comp_parent:None,cc_comp_expanded:false,cc_mod:false,
            },
        );
        d
    }
    fn block(at: u64, timeline: u64, frames: usize, events: Value) -> Value {
        json!({"sample_rate":8000,"capture_start_frame":at,"timeline_start_frame":timeline,"frames":frames,"playing":true,"recording":true,"live_inputs":{"physical":[]},"midi_events":events})
    }
    fn event(at: u64, pitch: u8, velocity: f64) -> Value {
        json!({"capture_frame":at,"track":"m","pitch":pitch,"velocity":velocity})
    }
    fn send(d: &mut Document, v: Value) -> Value {
        super::super::recording::capture(d, &v).unwrap()
    }
    fn stop(d: &mut Document, at: u64) -> Value {
        let mut v = block(at, at, 0, json!([]));
        v["playing"] = json!(false);
        v["recording"] = json!(false);
        send(d, v)
    }
    #[test]
    fn pedal_extends_only_released_keys_and_modulation_survives_stop_and_mute() {
        let mut d=document(1);
        let cc=|t:u64,c:u8,v:u8|json!({"capture_frame":t,"track":"m","controller":c,"value":v});
        send(&mut d,block(0,0,8,json!([event(0,60,0.8),cc(1,64,127),event(2,60,0.),cc(4,1,71)])));
        assert_eq!(d.recording.midi.voices(0,8,8000).unwrap()[0].off,None);
        send(&mut d,block(8,8,8,json!([event(9,62,0.9),cc(11,64,0),cc(12,1,0)])));
        stop(&mut d,16);
        let c=d.clips.values_mut().next().unwrap();
        let Content::Midi{notes,modulation,..}=&mut c.content else {panic!()};
        assert_eq!(notes[0].length,11./4000.);
        assert_eq!(notes[1].length,7./4000.);
        assert_eq!(modulation,&vec![(4./4000.,71),(12./4000.,0)]);
        notes[0].muted=true;
        assert_eq!(c.snapshot()["notes"][0]["muted"],true);
        assert_eq!(c.midi_events(0.,1.).unwrap().len(),1);
    }
    #[test]
    fn midi_records_timestamped_gate_and_closes_held_note_at_stop() {
        let mut d = document(1);
        let r = send(&mut d, block(0, 80, 8, json!([event(2, 60, 0.5)])));
        assert_eq!(r["record_enabled_tracks"], json!(["m"]));
        send(&mut d, block(8, 88, 8, json!([])));
        assert!(d.clips.is_empty());
        stop(&mut d, 16);
        let c = d.clips.values().next().unwrap();
        assert_eq!(c.start, 80. / 8000.);
        let Content::Midi {
            notes, quarters, ..
        } = &c.content
        else {
            panic!()
        };
        assert_eq!(*quarters, 16. / 8000. * 2.);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].quarter, 2. / 8000. * 2.);
        assert_eq!(notes[0].length, 14. / 8000. * 2.);
        assert_eq!(d.recording.midi.takes["m"].clips.len(), 1);
    }
    #[test]
    fn long_recording_stays_one_take_with_editable_rolls_and_no_retrigger() {
        let mut state=State::default();
        let mut notes:Vec<_>=(0..2050).map(|i|Captured{on:i*10,off:i*10+6,pitch:60,tuning_cents:0.,velocity:0.75}).collect();
        notes[4].off=20499;
        notes[2048].on=20470;
        notes[2048].pitch=62;
        notes.reverse();
        state.sessions.insert("m".into(),Session{start:0,frames:20500,range:None,held:BTreeMap::new(),notes,
            modulation:vec![(3000,45),(20480,50)],enabled:false});
        let mut clips=BTreeMap::new();
        let mut order=Vec::new();
        state.commit(&mut clips,&mut order,8000).unwrap();
        assert_eq!(state.takes["m"].clips.len(),1);
        assert_eq!(order.len(),2);
        let (a,b)=(&clips[&order[0]],&clips[&order[1]]);
        assert_eq!((a.note_count(),b.note_count()),(2047,3));
        assert!(a.start+a.duration()>b.start);
        let Content::Midi{notes,modulation,..}=&b.content else{panic!()};
        assert_eq!((notes[0].quarter,notes[1].quarter),(0.,0.));
        assert_eq!(modulation[0],(0.,45));
        assert_eq!(modulation[1].1,50);
        assert_eq!(a.midi_events(0.,5.).unwrap().len()+b.midi_events(0.,5.).unwrap().len(),2050);
    }
    #[test]
    fn midi_tracking_keeps_live_voice_without_recorded_clip() {
        let mut d = document(3);
        send(&mut d, block(0, 0, 8, json!([event(0, 69, 1.)])));
        assert_eq!(d.recording.midi.voices(0, 8, 8000).unwrap().len(), 1);
        assert!(d.recording.midi.voices(1, 8, 8000).is_err());
        stop(&mut d, 8);
        assert!(d.clips.is_empty());
    }
    #[test]
    fn midi_queued_playback_preserves_coincident_edges_without_retiming_capture() {
        let mut d = document(0);
        let mut input = block(0, 0, 8, json!([event(3, 69, 1.), event(3, 69, 0.)]));
        input["recording"] = json!(false);
        input["midi_events"][1]["browser_gate_ms"] = json!(55.);
        send(&mut d, input);
        let midi = &d.recording.midi;
        assert_eq!(midi.voices(0, 8, 8000).unwrap()[0].off, Some(3));
        let projected = midi.browser_voices(0, 8, 8000).unwrap();
        assert_eq!((projected[0].on, projected[0].off), (3, Some(443)));
        assert!(midi.browser_voices(1, 8, 8000).is_none());
    }
    #[test]
    fn midi_loop_preserves_each_take_and_cycles_last_to_previous() {
        let mut d = document(1);
        let mut b = block(0, 6, 8, json!([event(0, 60, 1.), event(7, 60, 0.)]));
        b["loop_start_frame"] = json!(4);
        b["loop_end_frame"] = json!(8);
        send(&mut d, b);
        stop(&mut d, 8);
        assert_eq!(d.recording.midi.takes["m"].clips.len(), 3);
        assert_eq!(d.clips.len(), 1);
        let c = d.clips.values().next().unwrap();
        assert_eq!(c.start, 4. / 8000.);
        assert_eq!(c.duration(), 2. / 8000.);
        cycle(&mut d, &json!({"id":"m","direction":-1})).unwrap();
        assert_eq!(d.clips.len(), 1);
        assert_eq!(d.clips.values().next().unwrap().duration(), 4. / 8000.);
    }
    #[test]
    fn midi_overwrite_archives_overlap_and_keeps_clipped_outside_notes() {
        let mut d = document(1);
        let old = Clip { window:None, style:Default::default(), mida_source:None, loop_range:None, output:String::new(),lane:0.,gain:1., fade_in:0., fade_out:0.,
            id: "old".into(),
            track: "m".into(),
            start: 0.,
            content: Content::Midi { edo:12,scale:0,root:0,modulation:vec![],
                bpm: 120.,
                quarters: 8. / 8000. * 2.,
                numerator: 4,
                denominator: 4,
                notes: vec![Note { muted:false, bend:0.,tuning_cents:0.,
                    id: "oldnote".into(),
                    quarter: 0.,
                    length: 8. / 8000. * 2.,
                    pitch: 60,
                    velocity: 0.5,
                }],
            },
        };
        d.clip_order.push(old.id.clone());
        d.clips.insert(old.id.clone(), old);
        send(&mut d, block(0, 2, 3, json!([event(0, 64, 1.)])));
        stop(&mut d, 3);
        assert_eq!(d.clips.len(), 3);
        assert_eq!(d.recording.midi.takes["m"].clips.len(), 2);
        let total = d.clips.values().map(|c| c.duration()).sum::<f64>();
        assert!((total - 8. / 8000.).abs() < 1e-10);
        for c in d.clips.values() {
            let Content::Midi {
                notes, quarters, ..
            } = &c.content
            else {
                panic!()
            };
            assert!(
                notes
                    .iter()
                    .all(|n| n.quarter + n.length <= quarters + 1e-10)
            );
        }
    }
    #[test]
    fn midi_invalid_tuning_is_atomic_and_disarm_closes_gate() {
        let mut d = document(1);
        send(&mut d, block(0, 0, 8, json!([event(0, 60, 1.)])));
        let before = d.recording.status();
        let mut e = event(8, 64, 1.);
        e["tuning_cents"] = json!(100000.);
        assert!(super::super::recording::capture(&mut d, &block(8, 8, 8, json!([e]))).is_err());
        assert_eq!(before, d.recording.status());
        d.tracks.get_mut("m").unwrap().io.arm_mode = 0;
        d.recording.disarm("m");
        send(&mut d, block(8, 8, 8, json!([])));
        stop(&mut d, 16);
        let Content::Midi { notes, .. } = &d.clips.values().next().unwrap().content else {
            panic!()
        };
        assert_eq!(notes[0].length, 8. / 8000. * 2.);
    }
}
