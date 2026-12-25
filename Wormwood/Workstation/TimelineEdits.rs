//! Whole edits are staged under the existing EditClip undo transaction.
//! In particular no source is removed while a consolidated clip is rendered.
use super::document::{Clip, Content, State};
use serde_json::{Value, json};

// Undo holds the previous immutable sources. The new document releases only
// unreferenced IDs. Protect silent playlists, sample pads and freeze originals
// as well as audible clips. No file outside the document is removed.
fn unused(s: &State) -> std::collections::BTreeSet<String> {
    let mut ids: std::collections::BTreeSet<_> = s.sources.keys().cloned().collect();
    let mut keep = |clip: &Clip| {
        if let Content::Audio { source, .. } = &clip.content {
            ids.remove(source);
        }
    };
    for c in s.clips.values() {
        keep(c);
    }
    for saved in &s.clip_board { keep(&saved.clip); }
    for c in s.audio_playlists.extra_clips() {
        keep(c);
    }
    for f in s.freeze.frozen.values() {
        for c in &f.originals {
            keep(c);
        }
    }
    for f in s.freeze.frozen.values() {
        ids.remove(&f.source);
    }
    for pad in &s.drum_rack.channels {
        if let Some(key) = &pad.source {
            ids.remove(key);
        }
    }
    for entry in s.warp.entries.values() {
        ids.remove(&entry.source_id);
    }
    ids
}
impl State {
    pub(crate) fn unused_audio_summary(&self) -> (usize, u64, u64) {
        let keys = unused(self);
        (
            keys.len(),
            keys.iter()
                .map(|key| self.sources[key].samples.len() as u64 * 4)
                .sum(),
            self.revision,
        )
    }
}
pub(super) fn clear_unused(s: &mut State, request: &Value) -> Result<Value, String> {
    if s.recording.status()["recording"] == true || s.freeze.busy() || s.export_active() {
        return Err("Stop recording, freeze and export before clearing unused media".into());
    }
    if request["reviewed_revision"] != s.revision {
        return Err("Project changed. Review unused media again.".into());
    }
    let ids = unused(s);
    if ids.is_empty() {
        return Err("There are no unused audio sources".into());
    }
    for key in ids {
        s.sources.remove(&key);
    }
    Ok(s.changed())
}

pub(super) fn marker(s: &mut State, v: &Value) -> Result<Value, String> {
    let t = v["seconds"]
        .as_f64()
        .filter(|t| (0.0..=86400.).contains(t))
        .ok_or("Invalid marker time")?;
    if let Some(i) = s.markers.iter().position(|m| (*m - t).abs() < 1e-6) {
        s.markers.remove(i);
    } else {
        if s.markers.len() >= 256 {
            return Err("Marker limit reached".into());
        }
        s.markers.push(t);
        s.markers.sort_by(f64::total_cmp);
    }
    Ok(s.changed())
}

fn slice(s: &State, c: &Clip, a: f64, b: f64) -> Result<Clip, String> {
    let end = c.start + c.duration();
    if a == c.start && b == end {
        return Ok(c.clone());
    }
    if s.warp.entries.contains_key(&c.id) || s.clip_treatments.contains_key(&c.id) {
        return Err("Consolidate treated audio before cutting through it".into());
    }
    slice_unwarped(c, a, b)
}

/// The caller owns the metadata keyed by clip identity. Keep the same offset,
/// loop phase and outer fades for time edits, recording and manual comp slices.
pub(super) fn slice_unwarped(c: &Clip, a: f64, b: f64) -> Result<Clip, String> {
    let mut part = c.clone();
    let end = c.start + c.duration();
    let skip = a - c.start;
    part.start = a;
    part.fade_in = if skip > 0. { 0. } else { c.fade_in.min(b - a) };
    part.fade_out = if b < end { 0. } else { c.fade_out.min(b - a) };
    match &mut part.content {
        Content::Audio {
            offset, duration, ..
        } if c.loop_range.is_none() => {
            *offset += skip;
            *duration = b - a;
            part.window = None;
        }
        Content::Audio { .. } | Content::Midi { .. } => {
            let offset = c.window.as_ref().map_or(0., |w| w.offset) + skip;
            part.window = Some(super::clip_editing::Window {
                offset,
                duration: b - a,
            });
        }
        _ => return Err("Choose a range that does not cut through a meter or control clip".into()),
    }
    Ok(part)
}

pub(super) fn time(s: &mut State, v: &Value) -> Result<Value, String> {
    let [a, b]: [f64; 2] =
        serde_json::from_value(v["range"].clone()).map_err(|_| "Select a time range first")?;
    if !(0. <= a && a < b && b <= 86400.) {
        return Err("Select a positive time range".into());
    }
    if s.audio_playlists.extra_count() > 0
        || s.freeze.any()
        || s.tracks.keys().any(|t| s.recording.busy(t))
    {
        return Err("Time edits require idle, unfrozen lanes without alternate playlists".into());
    }
    let insert = v["action"] == "insert_time";
    let cut = if insert { a } else { b };
    let shift = if insert { b - a } else { a - b };
    let mut result = Vec::new();
    let mut removed = Vec::new();
    let mut serial = 0;
    for id in &s.clip_order {
        let c = &s.clips[id];
        let end = c.start + c.duration();
        if end <= a {
            result.push(c.clone());
            continue;
        }
        if c.start < a {
            result.push(slice(s, c, c.start, a)?);
        }
        if end > cut {
            let mut part = slice(s, c, c.start.max(cut), end)?;
            part.start += shift;
            if part.start + part.duration() > 86400. + 1e-9 {
                return Err("Edit exceeds the timeline".into());
            }
            if c.start < a {
                loop {
                    serial += 1;
                    part.id = format!("time-cut-{serial}");
                    if !s.clips.contains_key(&part.id) {
                        break;
                    }
                }
            }
            result.push(part);
        } else if c.start >= a {
            removed.push(id.clone());
        }
    }
    if result.len() > super::limits::CLIPS
        || result.iter().map(Clip::note_count).sum::<usize>() > super::limits::DOCUMENT_NOTES
        || s.markers.iter().any(|&t| t >= cut && t + shift > 86400.)
    {
        return Err("Time edit exceeds project capacity".into());
    }
    s.markers.retain_mut(|t| {
        if *t >= cut {
            *t += shift;
            true
        } else {
            *t < a
        }
    });
    for id in removed {
        s.drum_rack.unlink(&id);
        s.clip_treatments.remove(&id);
        s.warp.entries.remove(&id);
    }
    s.clip_order = result.iter().map(|c| c.id.clone()).collect();
    s.clips = result.into_iter().map(|c| (c.id.clone(), c)).collect();
    Ok(s.changed())
}

pub(super) fn consolidate(s: &mut State, v: &Value) -> Result<Value, String> {
    let ids: std::collections::BTreeSet<String> =
        serde_json::from_value(v["ids"].clone()).map_err(|_| "Select clips on one lane")?;
    let mut clips: Vec<_> = s
        .clip_order
        .iter()
        .filter(|id| ids.contains(*id))
        .map(|id| &s.clips[id])
        .collect();
    if clips.len() != ids.len() || clips.len() < 2 {
        return Err("Select two or more clips on one lane".into());
    }
    clips.sort_by(|x, y| x.start.total_cmp(&y.start));
    let mut joint = clips[0].clone();
    if s.freeze.frozen(&joint.track)
        || s.recording.busy(&joint.track)
        || clips
            .iter()
            .any(|c| c.track != joint.track || c.output != joint.output || c.lane != joint.lane)
    {
        return Err("Consolidate one idle lane and output at a time".into());
    }
    if clips
        .windows(2)
        .any(|pair| pair[0].start + pair[0].duration() > pair[1].start + 1e-8)
    {
        return Err("Separate overlapping clips before consolidating".into());
    }
    let last = clips.last().unwrap();
    let duration = last.start + last.duration() - joint.start;
    let start = joint.start;
    match &mut joint.content {
        Content::Audio { .. } => {
            if s.sources.len() >= super::limits::SOURCES {
                return Err("Audio source capacity reached".into());
            }
            // A stale preview is safe for playback but never bake it into a new source.
            if clips.iter().any(|c| s.warp.entries.contains_key(&c.id)) {
                super::warp_treatment::ready_for_export(s)?;
            }
            let rate = s.musical_time.map.sample_rate as u32;
            let frame = |sec: f64| (sec * rate as f64).round() as usize;
            let mut regions = Vec::new();
            for c in &clips {
                let Content::Audio { source, offset, .. } = &c.content else {
                    return Err("Select only audio clips".into());
                };
                if c.style.muted {
                    continue;
                }
                let (src, off) = super::warp_treatment::render_source(s, &c.id, source, *offset)?
                    .ok_or("Wait for audio processing to finish")?;
                let loops = c
                    .loop_range
                    .map(|[a, b]| [frame(a), frame(b)])
                    .filter(|[a, b]| b > a);
                regions.push((
                    frame(c.start) - frame(start),
                    frame(c.duration()),
                    src,
                    frame(off),
                    loops,
                    frame(c.window.as_ref().map_or(0., |w| w.offset)),
                    c,
                ));
            }
            let mut pos = 0;
            let n = frame(duration).max(1);
            let samples = super::pcm::Samples::stream((0..n).flat_map(|i| {
                while pos < regions.len() && i >= regions[pos].0 + regions[pos].1 {
                    pos += 1
                }
                let mut sample = [0.; 2];
                if let Some(&(begin, len, src, off, loops, phase, c)) =
                    regions.get(pos).filter(|r| r.0 <= i)
                {
                    let j = i - begin;
                    let index = off + loops.map_or(j, |[a, b]| a + (j + phase) % (b - a));
                    let ratio = src.sample_rate as f64 / rate as f64;
                    if index as f64 * ratio < (src.samples.len() / src.channels) as f64 {
                        sample = if src.sample_rate == rate {
                            src.stereo(index)
                        } else {
                            let range = loops
                                .map(|[a, b]| {
                                    [
                                        ((off + a) as f64 * ratio).round() as usize,
                                        ((off + b) as f64 * ratio).round() as usize,
                                    ]
                                })
                                .filter(|[a, b]| b > a);
                            super::sample_rate::sample(src, index as f64 * ratio, rate, range)
                        };
                        let gain = c.gain as f32
                            * super::clip_fades::envelope(
                                j as u64, len as u64, c.fade_in, c.fade_out, rate, c.style,
                            );
                        sample = sample.map(|x| x * gain);
                    }
                }
                sample.map(Ok)
            }))?;
            let key = (1..)
                .map(|n| format!("consolidated-{n}"))
                .find(|id| !s.sources.contains_key(id))
                .unwrap();
            joint.content = Content::Audio {
                source: key.clone(),
                offset: 0.,
                duration: n as f64 / rate as f64,
            };
            s.sources.insert(
                key,
                super::playback::Source {
                    sample_rate: rate,
                    channels: 2,
                    samples,
                },
            );
        }
        Content::Midi {
            bpm,
            quarters,
            notes,
            edo,
            modulation,
            ..
        } => {
            *quarters = duration * *bpm / 60.;
            notes.clear();
            modulation.clear();
            for c in &clips {
                let Content::Midi {
                    edo: div,
                    bpm: tempo,
                    modulation: cc,
                    ..
                } = &c.content
                else {
                    return Err("Select only MIDI clips".into());
                };
                if div != edo {
                    return Err("Match the tunings before consolidating".into());
                }
                if !cc.is_empty() && (c.loop_range.is_some() || c.window.is_some()) {
                    return Err("Consolidation of windowed modulation is unavailable".into());
                }
                if c.style.muted && !cc.is_empty() {
                    return Err(
                        "Unmute MIDI clips with controller data before consolidating".into(),
                    );
                }
                modulation.extend(
                    cc.iter()
                        .map(|(q, x)| ((c.start - start) * *bpm / 60. + *q * *bpm / tempo, *x)),
                );
                for (a, b, n) in c.midi_contents(c.start, c.start + c.duration(), true)? {
                    if notes.len() >= super::limits::CLIP_NOTES {
                        return Err(
                            "Select fewer clips. A single piano roll holds 2048 notes.".into()
                        );
                    }
                    let mut note = n.clone();
                    note.muted |= c.style.muted;
                    note.id = format!("join-{}", notes.len() + 1);
                    note.quarter = (a - start) * *bpm / 60.;
                    note.length = (b - a) * *bpm / 60.;
                    notes.push(note);
                }
            }
            if modulation.len() > 65536 {
                return Err("Too many modulation points to consolidate".into());
            }
            // Roundoff can put a last CC event a fraction beyond the joined clip.
            for (q, _) in modulation.iter_mut() {
                *q = q.min(*quarters);
            }
            modulation.sort_by(|a, b| a.0.total_cmp(&b.0));
            if *quarters > 65536. {
                return Err("Joined MIDI exceeds the piano roll length limit".into());
            }
            notes.sort_by(|a, b| a.quarter.total_cmp(&b.quarter));
        }
        _ => return Err("Select audio or MIDI clips".into()),
    }
    joint.style.muted = false;
    joint.style.cross_in = None;
    joint.style.cross_out = None;
    joint.fade_in = 0.;
    joint.fade_out = 0.;
    joint.gain = 1.;
    joint.window = None;
    joint.loop_range = None;
    // Loop expansion can multiply the number of stored notes. The
    // per-clip check alone cannot protect the overall project budget.
    if joint.note_count()
        + s.clips
            .values()
            .filter(|c| !ids.contains(&c.id))
            .map(Clip::note_count)
            .sum::<usize>()
        > super::limits::DOCUMENT_NOTES
    {
        return Err("Consolidation exceeds the project note limit".into());
    }
    for id in &ids {
        s.drum_rack.unlink(id);
        s.clips.remove(id);
        s.warp.entries.remove(id);
        s.clip_treatments.remove(id);
    }
    s.clip_order
        .retain(|id| !ids.contains(id) || id == &joint.id);
    let id = joint.id.clone();
    s.clips.insert(id.clone(), joint);
    let mut r = s.changed();
    r["selected_clip"] = json!(id);
    Ok(r)
}

/// Keep both sources editable and leave the two outer edges alone. Reject
/// contained regions because they have two transitions, not one overlap.
pub(super) fn crossfade(s: &mut State, request: &Value) -> Result<Value, String> {
    let ids: [String; 2] =
        serde_json::from_value(request["ids"].clone()).map_err(|_| "Select two audio clips")?;
    let get = |id: &str| s.clips.get(id).ok_or("Missing audio clip");
    let (mut a, mut b) = (get(&ids[0])?, get(&ids[1])?);
    if a.start > b.start {
        std::mem::swap(&mut a, &mut b);
    }
    if a.track != b.track
        || a.output != b.output
        || a.lane != b.lane
        || s.recording.busy(&a.track)
        || s.freeze.frozen(&a.track)
        || ![a, b]
            .iter()
            .all(|c| matches!(c.content, Content::Audio { .. }))
    {
        return Err("Choose two audio clips on the same idle lane and output".into());
    }
    let overlap = a.start + a.duration() - b.start;
    if overlap <= 0. || overlap >= a.duration() || overlap >= b.duration() {
        return Err("Overlap the end of one audio clip with the start of the next".into());
    }
    let (mut left, mut right) = (a.clone(), b.clone());
    let token = s
        .clips
        .values()
        .flat_map(|c| [c.style.cross_in, c.style.cross_out])
        .flatten()
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("Too many crossfades")?;
    left.style.cross_out = Some(token);
    right.style.cross_in = Some(token);
    left.fade_out = overlap;
    left.style.out_curve = Some(4);
    right.fade_in = overlap;
    right.style.out_curve.get_or_insert(right.style.curve);
    right.style.curve = 4;
    s.clips.insert(left.id.clone(), left);
    s.clips.insert(right.id.clone(), right);
    Ok(s.changed())
}

// Resolve the entire marquee before writing anything. In particular, a busy
// lane at the end of the selection must not leave half the other lanes edited.
fn selected<'a>(s: &'a State, v: &Value) -> Result<Vec<&'a Clip>, String> {
    let ids: std::collections::BTreeSet<String> = if v["ids"].is_array() {
        serde_json::from_value(v["ids"].clone()).map_err(|_| "Invalid clip selection")?
    } else {
        [v["id"].as_str().ok_or("Choose a clip")?.to_owned()].into()
    };
    let clips: Vec<_> = s
        .clip_order
        .iter()
        .filter(|id| ids.contains(*id))
        .map(|id| &s.clips[id])
        .collect();
    if clips.is_empty() || clips.len() != ids.len() {
        return Err("Select clips on the main timeline".into());
    }
    if clips
        .iter()
        .any(|c| s.freeze.frozen(&c.track) || s.recording.busy(&c.track))
    {
        return Err("Stop recording and unfreeze the selected lanes first".into());
    }
    Ok(clips)
}
pub(super) fn selection_style(s: &mut State, v: &Value) -> Result<Value, String> {
    let selected = selected(s, v)?;
    let mute = if let Some(value) = v.get("muted") {
        if selected
            .iter()
            .any(|c| !matches!(c.content, Content::Audio { .. } | Content::Midi { .. }))
        {
            return Err("Mute applies to audio and MIDI selections".into());
        }
        Some(value.as_bool().ok_or("Expected mute switch")?)
    } else {
        None
    };
    let color = match v.get("color") {
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(super::track_color::parse(value)?)),
        None => None,
    };
    if mute.is_none() && color.is_none() {
        return Err("Select mute or color".into());
    }
    let ids: Vec<_> = selected.iter().map(|c| c.id.clone()).collect();
    for id in ids {
        let style = &mut s.clips.get_mut(&id).unwrap().style;
        if let Some(x) = mute {
            style.muted = x;
        }
        if let Some(x) = color {
            style.color = x;
        }
    }
    Ok(s.changed())
}
// Session-local snapshots survive cutting and subsequent edits. PCM stays
// owned by the document, as it does for duplicated clips and playlists.
pub(super) struct CopiedClip {
    clip: Clip,
    kind: String,
    treatment: Option<super::clip_treatment::Treatment>,
    warp: Option<super::warp_treatment::Entry>,
    channel: Option<usize>,
    page: Option<usize>,
}
impl State {
    pub(crate) fn copy_timeline(&mut self, request: &Value) -> Result<(),String> {
        let clips = selected(self, request)?;
        self.clip_board = clips.into_iter().map(|c| CopiedClip {
            clip:c.clone(), kind:self.tracks[&c.track].kind.clone(),
            treatment:self.clip_treatments.get(&c.id).cloned(),
            warp:self.warp.entries.get(&c.id).cloned(),
            channel:self.drum_rack.instances.get(&c.id).copied(),
            page:self.drum_rack.instance_pages.get(&c.id).copied(),
        }).collect();
        Ok(())
    }
    pub(crate) fn can_paste_timeline(&self, track: Option<&str>) -> bool {
        let Some(first)=self.clip_board.first() else { return false; };
        let single=self.clip_board.iter().all(|entry|entry.clip.track==first.clip.track);
        self.clip_board.iter().all(|entry| {
            let id=if single {track.unwrap_or(&entry.clip.track)} else {&entry.clip.track};
            self.tracks.get(id).is_some_and(|t|t.kind==entry.kind)
                && !self.freeze.frozen(id) && !self.recording.busy(id)
                && (entry.clip.track==id || (matches!(entry.kind.as_str(),"audio"|"midi") && entry.channel.is_none()))
                && match &entry.clip.content {
                    Content::Audio{source,..}=>self.sources.contains_key(source),
                    _=>true,
                }
        })
    }
}
pub(super) fn duplicate(s: &mut State, v: &Value) -> Result<Value, String> {
    use super::limits::*;
    let paste=v["action"]=="paste";
    let destination=v["track"].as_str();
    let group = if paste {
        if !s.can_paste_timeline(destination) {return Err("Choose a compatible idle lane for the copied clips".into());}
        s.clip_board.iter().map(|entry| &entry.clip).collect()
    } else {selected(s, v)?};
    let single=group.iter().all(|c|c.track==group[0].track);
    if s.clips.len() + s.audio_playlists.extra_count() + group.len() > CLIPS
        || s.clips
            .values()
            .chain(group.iter().copied())
            .map(Clip::note_count)
            .sum::<usize>()
            > DOCUMENT_NOTES
        || s.clips
            .values()
            .chain(group.iter().copied())
            .map(Clip::point_count)
            .sum::<usize>()
            > DOCUMENT_POINTS
    {
        return Err("Duplicate exceeds the project clip, note or automation limit".into());
    }
    let from = group.iter().map(|c| c.start).fold(f64::INFINITY, f64::min);
    let until = group
        .iter()
        .map(|c| c.start + c.duration())
        .fold(0., f64::max);
    let at = if let Some(t) = v.get("start_seconds") {
        t.as_f64().ok_or("Choose a timeline position")?
    } else {
        until
    };
    if !at.is_finite() || at < 0. || at + (until - from) > 86400. {
        return Err("Duplicate outside the timeline".into());
    }
    let mut token = s
        .clips
        .values()
        .flat_map(|c| [c.style.cross_in, c.style.cross_out])
        .flatten()
        .max()
        .unwrap_or(0);
    let mut pairs = std::collections::BTreeMap::new();
    for c in &group {
        if let Some(old) = c.style.cross_out {
            token = token.checked_add(1).ok_or("Too many crossfades")?;
            pairs.insert(old, token);
        }
    }
    let mut n = 0;
    let extra = s.audio_playlists.extra_ids();
    let mut pending = Vec::with_capacity(group.len());
    for c in group {
        let mut copy = c.clone();
        copy.id = loop {
            n += 1;
            let key = format!("clip-copy-{n}");
            if !s.clips.contains_key(&key) && !extra.contains(&key) {
                break key;
            }
        };
        if paste && single {
            if let Some(track)=destination { copy.track=track.to_owned(); }
        }
        copy.start = at + (c.start - from);
        copy.style.cross_in = c.style.cross_in.and_then(|old| pairs.get(&old).copied());
        copy.style.cross_out = c.style.cross_out.and_then(|old| pairs.get(&old).copied());
        pending.push((c.id.clone(), copy));
    }
    let mut added = Vec::with_capacity(pending.len());
    for (index,(old, copy)) in pending.into_iter().enumerate() {
        let saved=paste.then(|| &s.clip_board[index]);
        let key = copy.id.clone();
        if let Some(t) = saved.map_or_else(|| s.clip_treatments.get(&old).cloned(), |entry|entry.treatment.clone()) {
            s.clip_treatments.insert(key.clone(), t);
        }
        if let Some(w) = saved.map_or_else(|| s.warp.entries.get(&old).cloned(), |entry|entry.warp.clone()) {
            s.warp.entries.insert(key.clone(), w);
        }
        if let Some(channel) = saved.map_or_else(|| s.drum_rack.instances.get(&old).copied(), |entry|entry.channel.clone()) {
            s.drum_rack.instances.insert(key.clone(), channel);
            if let Some(page) = saved.map_or_else(|| s.drum_rack.instance_pages.get(&old).copied(), |entry|entry.page.clone()) {
                s.drum_rack.instance_pages.insert(key.clone(), page);
            }
        }
        s.clip_order.push(key.clone());
        s.clips.insert(key.clone(), copy);
        added.push(key);
    }
    let mut r = s.changed();
    if added.len() == 1 {
        r["selected_clip"] = json!(added[0]);
    } else {
        r["selected_clips"] = json!(added);
    }
    Ok(r)
}
