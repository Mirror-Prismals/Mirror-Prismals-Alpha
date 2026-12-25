//! Clip windows and explicit edits. Content remains owned by the document;
//! resizing never copies PCM or discards MIDI outside the visible window.
use super::document::{Clip, Content, Note, State};
use serde_json::{Value, json};
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Window {
    pub offset: f64,
    pub duration: f64,
}
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Style {
    pub color: Option<u32>,
    pub muted: bool,
    // 0 linear, 1 gradual attack, 2 fast attack, 3 smoothstep, 4 equal power.
    pub curve: u8,
    // Earlier sessions stored only one curve. A missing release shape keeps
    // their exact joint envelope, including overlapping smoothstep fades.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_curve: Option<u8>,
    // Explicit pairs only. Overlaps in old songs still use last-clip priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_in: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_out: Option<u64>,
}
pub(super) fn shape(g: f32, curve: u8) -> f32 {
    match curve {
        1 => g * g,
        2 => g.sqrt(),
        3 => g * g * (3. - 2. * g),
        4 => (g * std::f32::consts::FRAC_PI_2).sin(),
        _ => g,
    }
}
impl Clip {
    pub(super) fn midi_events(&self, lo: f64, hi: f64) -> Result<Vec<(f64, f64, &Note)>, String> {
        self.midi_contents(lo, hi, false)
    }
    pub(super) fn midi_contents(
        &self,
        lo: f64,
        hi: f64,
        include_muted: bool,
    ) -> Result<Vec<(f64, f64, &Note)>, String> {
        if self.style.muted && !include_muted {
            return Ok(vec![]);
        }
        let Content::Midi { bpm, notes, .. } = &self.content else {
            return Ok(vec![]);
        };
        let phase = self.window.as_ref().map_or(0., |w| w.offset);
        let mut out = Vec::new();
        for note in notes
            .iter()
            .filter(|n| include_muted || (!n.muted && n.velocity > 0.))
        {
            for [on, off] in occurrences(
                note.quarter * 60. / bpm,
                note.length * 60. / bpm,
                self.loop_range,
                phase,
                self.duration(),
                lo - self.start,
                hi - self.start,
            )? {
                if out.len() >= 8192 {
                    return Err("MIDI clip exceeds 8192 events in one render window".into());
                }
                out.push((self.start + on, self.start + off, note));
            }
        }
        Ok(out)
    }
}
pub(super) fn occurrences(
    start: f64,
    length: f64,
    range: Option<[f64; 2]>,
    phase: f64,
    duration: f64,
    lo: f64,
    hi: f64,
) -> Result<Vec<[f64; 2]>, String> {
    let (start, length, period) = if let Some([a, b]) = range {
        let s = start.max(a);
        let e = (start + length).min(b);
        if e <= s {
            return Ok(vec![]);
        }
        (s - a, e - s, Some(b - a))
    } else {
        (start, length, None)
    };
    let first = period.map_or(0., |p| ((lo + phase - start - length) / p).floor().max(0.)) as u64;
    let last = period.map_or(0., |p| {
        ((hi.min(duration) + phase - start) / p).ceil().max(0.)
    }) as u64;
    if last.saturating_sub(first) > 8192 {
        return Err("MIDI loop exceeds render window capacity".into());
    }
    let mut out = Vec::new();
    for cycle in first..=last {
        let on = start + period.unwrap_or(0.) * cycle as f64 - phase;
        let off = (on + length).min(duration);
        let on = on.max(0.);
        if off > on && on < hi && off >= lo {
            out.push([on, off]);
        }
    }
    Ok(out)
}
pub(crate) fn display_notes(c: &mut Value, lo: f64, hi: f64) {
    if c["kind"] != "midi" {
        return;
    }
    let bpm = c["bpm"].as_f64().unwrap_or(120.);
    let start = c["start_seconds"].as_f64().unwrap_or(0.);
    let duration = c["duration_seconds"].as_f64().unwrap_or(0.);
    let phase = c["clip_window"]["offset"].as_f64().unwrap_or(0.);
    let range = c["loop_range"]
        .as_array()
        .and_then(|r| Some([r.first()?.as_f64()?, r.get(1)?.as_f64()?]));
    let mut notes = Vec::new();
    for n in c["notes"].as_array().into_iter().flatten() {
        let q = n["quarter"].as_f64().unwrap_or(0.);
        let len = n["length_quarters"].as_f64().unwrap_or(0.);
        if let Ok(events) = occurrences(
            q * 60. / bpm,
            len * 60. / bpm,
            range,
            phase,
            duration,
            lo - start,
            hi - start,
        ) {
            for [on, off] in events {
                if notes.len() >= 2048 {
                    break;
                }
                let mut n = n.clone();
                n["quarter"] = json!(on * bpm / 60.);
                n["length_quarters"] = json!((off - on) * bpm / 60.);
                n["time_seconds"] = json!(start + on);
                notes.push(n);
            }
        }
    }
    c["notes"] = json!(notes);
}
pub(super) fn resize(s: &mut State, v: &Value) -> Result<Value, String> {
    let id = v["id"].as_str().ok_or("clip id required")?;
    let mut c = s
        .clips
        .get(id)
        .or_else(|| s.audio_playlists.clip(id))
        .ok_or("unknown clip")?
        .clone();
    let a = v["start_fraction"]
        .as_f64()
        .filter(|x| x.is_finite() && *x <= 1.)
        .ok_or("finite start required")?;
    let b = v["end_fraction"]
        .as_f64()
        .filter(|x| x.is_finite())
        .ok_or("finite end required")?;
    let removed = c.duration() * a;
    let length = c.duration() * (b - a);
    if length < 0.000001 || c.start + removed < 0. || c.start + removed + length > 86400. {
        return Err("clip boundary outside timeline".into());
    }
    match &mut c.content {
        Content::Midi { bpm, quarters, .. } => {
            let offset = c.window.as_ref().map_or(0., |w| w.offset) + removed;
            let offset = c
                .loop_range
                .map_or(offset, |r| offset.rem_euclid(r[1] - r[0]));
            if offset < 0. {
                return Err("clip starts before its MIDI content".into());
            }
            if c.loop_range.is_none() {
                *quarters = quarters.max((offset + length) * *bpm / 60.);
                if *quarters > 65536. {
                    return Err("MIDI content length exceeds capacity".into());
                }
            }
            c.window = Some(Window {
                offset,
                duration: length,
            });
        }
        Content::Audio {
            source,
            offset,
            duration,
        } => {
            if c.loop_range.is_some() {
                c.window = Some(Window {
                    offset: (c.window.as_ref().map_or(0., |w| w.offset) + removed)
                        .rem_euclid(c.loop_range.unwrap()[1] - c.loop_range.unwrap()[0]),
                    duration: length,
                });
            } else {
                let mut next = *offset + removed;
                let pcm = s.sources.get(source).ok_or("missing source")?;
                let available =
                    pcm.samples.len() as f64 / pcm.channels as f64 / pcm.sample_rate as f64;
                if next < 0. {
                    return Err("clip starts before its recording".into());
                }
                if s.warp.entries.get(id).is_some_and(|e| e.map.enabled) {
                    next = super::warp_treatment::validate_resize(s, id, removed, length)?;
                } else if next + length > available + 1e-9 {
                    return Err(if super::WARP_EDITOR_ENABLED {
                        "clip edge exceeds recording; enable Loop or use stretch"
                    } else {
                        "clip edge exceeds recording; enable Loop"
                    }.into());
                }
                *offset = next;
                *duration = length;
                c.window = None;
            }
        }
        _ => return Err("window resize requires MIDI or audio".into()),
    }
    c.start += removed;
    c.fade_in = (c.fade_in - removed).max(0.).min(length);
    c.fade_out = c.fade_out.min(length);
    *s.clips
        .get_mut(id)
        .or_else(|| s.audio_playlists.clip_mut(id))
        .unwrap() = c;
    Ok(s.changed())
}
pub(super) fn edit(s: &mut State, v: &Value) -> Result<Value, String> {
    match v["action"].as_str() {
        Some("duplicate" | "paste") => return super::timeline_edits::duplicate(s, v),
        Some("selection_style") => return super::timeline_edits::selection_style(s, v),
        Some("crossfade") => return super::timeline_edits::crossfade(s, v),
        Some("clear_unused") => return super::timeline_edits::clear_unused(s, v),
        Some("consolidate") => return super::timeline_edits::consolidate(s, v),
        Some("marker") => return super::timeline_edits::marker(s, v),
        Some("insert_time" | "delete_time") => return super::timeline_edits::time(s, v),
        _ => {}
    }
    let id = v["id"].as_str().ok_or("clip id required")?;
    let mut c = s
        .clips
        .get(id)
        .ok_or("select a main timeline clip")?
        .clone();
    if s.recording.busy(&c.track) {
        return Err("Stop recording before editing clip content".into());
    }
    match v["action"].as_str() {
        Some("style") => {
            if let Some(value) = v.get("color") {
                c.style.color = if value.is_null() {
                    None
                } else {
                    Some(super::track_color::parse(value)?)
                };
            }
            if let Some(value) = v.get("muted") {
                if !matches!(c.content, Content::Audio { .. } | Content::Midi { .. }) {
                    return Err("Mute requires audio or MIDI".into());
                }
                c.style.muted = value.as_bool().ok_or("Expected mute switch")?;
            }
            if let Some(value) = v.get("curve") {
                if !matches!(c.content, Content::Audio { .. }) {
                    return Err("Fades require audio".into());
                }
                let curve = value
                    .as_u64()
                    .filter(|i| *i <= 4)
                    .ok_or("Unknown fade curve")? as u8;
                match v["edge"].as_str().unwrap_or("both") {
                    "in" => {
                        c.style.out_curve.get_or_insert(c.style.curve);
                        c.style.curve = curve;
                    }
                    "out" => c.style.out_curve = Some(curve),
                    "both" => {
                        c.style.curve = curve;
                        c.style.out_curve = None;
                    }
                    _ => return Err("Choose a fade edge".into()),
                }
            }
            s.clips.insert(id.into(), c);
            Ok(s.changed())
        }
        Some("source_start") => {
            let value = v["seconds"]
                .as_f64()
                .filter(|x| x.is_finite() && (0. ..=86400.).contains(x))
                .ok_or("source start must be nonnegative seconds")?;
            let span = c.duration();
            match &mut c.content {
                Content::Midi { bpm, quarters, .. } => {
                    if value > *quarters * 60. / *bpm + 1e-9 && c.loop_range.is_none() {
                        return Err("source start exceeds MIDI content".into());
                    }
                    c.window = Some(Window {
                        offset: c
                            .loop_range
                            .map_or(value, |r| value.rem_euclid(r[1] - r[0])),
                        duration: span,
                    });
                }
                Content::Audio {
                    source,
                    offset,
                    duration,
                } => {
                    let pcm = s.sources.get(source).ok_or("missing source")?;
                    let limit =
                        pcm.samples.len() as f64 / pcm.channels as f64 / pcm.sample_rate as f64;
                    let end = c.loop_range.map_or(*duration, |r| r[1]);
                    if !s.warp.entries.get(id).is_some_and(|e| e.map.enabled)
                        && value + end > limit + 1e-9
                    {
                        return Err("source start exceeds recording".into());
                    }
                    if s.warp.entries.get(id).is_some_and(|e| e.map.enabled) {
                        super::warp_treatment::shift_source(s, id, value - *offset)?;
                    }
                    *offset = value;
                }
                _ => return Err("source start requires audio or MIDI".into()),
            }
            s.clips.insert(id.into(), c);
            Ok(s.changed())
        }
        Some("stretch") => {
            let original_duration = c.duration();
            let duration = v["duration_seconds"]
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 0.000001 && c.start + *x <= 86400.)
                .ok_or("invalid stretch duration")?;
            match &mut c.content {
                Content::Audio { .. } => {
                    super::warp_treatment::stretch(s, id, duration)?;
                }
                Content::Midi { bpm, .. } => {
                    let factor = duration / original_duration;
                    let next = *bpm / factor;
                    if !(1. ..=1000.).contains(&next) {
                        return Err("MIDI stretch exceeds tempo bounds".into());
                    }
                    if let Some(w) = &mut c.window {
                        w.offset *= factor;
                        w.duration = duration;
                    }
                    if let Some(r) = &mut c.loop_range {
                        r[0] *= factor;
                        r[1] *= factor;
                    }
                    if let Content::Midi { bpm, .. } = &mut c.content {
                        *bpm = next;
                    }
                    s.clips.insert(id.into(), c);
                }
                _ => return Err("stretch requires audio or MIDI".into()),
            }
            Ok(s.changed())
        }
        _ => Err("unknown clip edit".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::document::dispatch;
    use super::*;
    fn call(s: &mut State, h: &str, mut v: Value) -> Result<Value, String> {
        v["document_revision"] = json!(s.revision);
        dispatch(s, h, &v)
    }
    fn midi() -> State {
        let mut s = State::default();
        call(
            &mut s,
            "PutTrack",
            json!({"id":"m","name":"M","kind":"midi"}),
        )
        .unwrap();
        call(&mut s,"PutClip",json!({"id":"c","track":"m","kind":"midi","start_seconds":2.,"bpm":120.,"length_quarters":4.,"notes":[{"id":"n","quarter":1.,"length_quarters":0.5,"pitch":60,"velocity":1.},{"id":"later","quarter":3.,"length_quarters":0.5,"pitch":64,"velocity":1.}]})).unwrap();
        s
    }
    fn audio() -> State {
        let mut s = State::default();
        call(
            &mut s,
            "PutTrack",
            json!({"id":"a","name":"A","kind":"audio"}),
        )
        .unwrap();
        call(&mut s,"PutSource",json!({"id":"s","sample_rate":8000,"channels":1,"samples":(0..16000).map(|i|(i%64)as f32/64.).collect::<Vec<_>>()})).unwrap();
        call(&mut s,"PutClip",json!({"id":"c","track":"a","kind":"audio","source":"s","start_seconds":2.,"source_offset_seconds":0.,"duration_seconds":1.})).unwrap();
        s
    }
    #[test]
    fn clipboard_survives_cut_and_preserves_spacing_and_original_notes() {
        let mut s=midi();
        call(&mut s,"EditClip",json!({"action":"duplicate","id":"c","start_seconds":5.})).unwrap();
        let ids=s.clip_order.clone();
        s.copy_timeline(&json!({"ids":ids})).unwrap();
        call(&mut s,"RemoveClip",json!({"ids":ids})).unwrap();
        call(&mut s,"PutTrack",json!({"id":"other","name":"Other","kind":"midi"})).unwrap();
        let result=call(&mut s,"EditClip",json!({"action":"paste","track":"other","start_seconds":9.})).unwrap();
        assert_eq!(result["selected_clips"].as_array().unwrap().len(),2);
        let clips:Vec<_>=s.clip_order.iter().map(|id|&s.clips[id]).collect();
        assert_eq!((clips[0].start,clips[1].start),(9.,12.));
        assert!(clips.iter().all(|c|c.track=="other" && c.note_count()==2));
        call(&mut s,"Undo",json!({})).unwrap();
        assert!(s.clips.is_empty());
    }
    #[test]
    fn clipboard_rejects_wrong_lane_and_preserves_audio_after_cut() {
        let mut s=audio();
        s.copy_timeline(&json!({"id":"c"})).unwrap();
        call(&mut s,"RemoveClip",json!({"ids":["c"]})).unwrap();
        assert_eq!(s.unused_audio_summary().0,0);
        call(&mut s,"PutTrack",json!({"id":"m","name":"M","kind":"midi"})).unwrap();
        assert!(call(&mut s,"EditClip",json!({"action":"paste","track":"m","start_seconds":1.})).is_err());
        assert!(s.clips.is_empty());
        call(&mut s,"EditClip",json!({"action":"paste","track":"a","start_seconds":1.})).unwrap();
        assert_eq!(s.clips.len(),1);
    }
    #[test]
    fn marquee_operations_preserve_spacing_mute_and_reject_partial_edits() {
        let mut s = midi();
        call(
            &mut s,
            "EditClip",
            json!({"action":"duplicate","id":"c","start_seconds":5.}),
        )
        .unwrap();
        let ids = s.clip_order.clone();
        let before = s.revision;
        assert!(
            call(
                &mut s,
                "EditClip",
                json!({"action":"selection_style","ids":["c","missing"],"muted":true})
            )
            .is_err()
        );
        assert!(
            call(
                &mut s,
                "EditClip",
                json!({"action":"duplicate","ids":ids,"start_seconds":86397.})
            )
            .is_err()
        );
        assert_eq!(s.revision, before);
        call(
            &mut s,
            "EditClip",
            json!({"action":"selection_style","ids":ids,"muted":true,"color":0x2266ff}),
        )
        .unwrap();
        let copies = call(&mut s, "EditClip", json!({"action":"duplicate","ids":ids})).unwrap();
        assert_eq!(copies["selected_clips"].as_array().unwrap().len(), 2);
        assert_eq!(
            (
                s.clips[&s.clip_order[2]].start,
                s.clips[&s.clip_order[3]].start
            ),
            (7., 10.)
        );
        assert!(
            s.clips
                .values()
                .all(|c| c.style.muted && c.style.color == Some(0x2266ff))
        );
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.clip_order, ids);
        call(
            &mut s,
            "EditClip",
            json!({"action":"consolidate","ids":ids}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].note_count(), 4);
        assert!(s.clips["c"].midi_events(0., 9.).unwrap().is_empty());
    }
    #[test]
    fn unused_audio_cleanup_is_undoable_and_never_discards_live_sources() {
        let mut s = audio();
        let src = s.sources["s"].clone();
        s.sources.insert("unused".into(), src);
        assert_eq!(s.unused_audio_summary().0, 1);
        let rev = s.revision;
        assert!(
            call(
                &mut s,
                "EditClip",
                json!({"action":"clear_unused","reviewed_revision":rev+1})
            )
            .is_err()
        );
        call(
            &mut s,
            "EditClip",
            json!({"action":"clear_unused","reviewed_revision":rev}),
        )
        .unwrap();
        assert!(s.sources.contains_key("s") && !s.sources.contains_key("unused"));
        call(&mut s, "Undo", json!({})).unwrap();
        assert!(s.sources.contains_key("unused"));
    }
    #[test]
    fn consolidate_preserves_silence_style_and_undo() {
        let mut s = audio();
        call(
            &mut s,
            "EditClip",
            json!({"action":"style","id":"c","color":0x336699,"curve":2}),
        )
        .unwrap();
        call(&mut s,"PutClip",json!({"id":"e","track":"a","kind":"audio","source":"s","start_seconds":4.,"source_offset_seconds":0.,"duration_seconds":1.})).unwrap();
        call(
            &mut s,
            "EditClip",
            json!({"action":"consolidate","ids":["e","c"]}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].style.color, Some(0x336699));
        let Content::Audio { source, .. } = &s.clips["c"].content else {
            panic!()
        };
        let pcm = &s.sources[source];
        let rate = pcm.sample_rate as usize;
        assert_eq!(pcm.stereo(rate + rate / 2), [0.; 2]);
        assert!(
            pcm.stereo(2 * rate + rate / 250)
                .iter()
                .all(|v| (0.45..0.55).contains(v))
        );
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.clips.len(), 2);
    }
    #[test]
    fn clip_color_mute_markers_and_stereo_pair_survive_project_reopen() {
        let mut s = audio();
        call(
            &mut s,
            "EditClip",
            json!({"action":"marker","seconds":1.25}),
        )
        .unwrap();
        call(
            &mut s,
            "EditClip",
            json!({"action":"style","id":"c","color":0x765432,"muted":true,"curve":3}),
        )
        .unwrap();
        call(&mut s, "SetTrackMix", json!({"id":"a","stereo_pair":[4,0]})).unwrap();
        let path = std::env::temp_dir().join(format!(
            "mirror-style-roundtrip-{}.wormwood",
            std::process::id()
        ));
        let rev = s.revision;
        super::super::project::dispatch(
            &mut s,
            "ProjectSave",
            &json!({"path":path,"document_revision":rev}),
        )
        .unwrap();
        let mut fresh = State::default();
        let rev = fresh.revision;
        let result = super::super::project::dispatch(
            &mut fresh,
            "ProjectOpen",
            &json!({"path":path,"document_revision":rev}),
        );
        let _ = std::fs::remove_file(path);
        result.unwrap();
        assert_eq!(fresh.markers, vec![1.25]);
        let style = fresh.clips["c"].style;
        assert_eq!(
            (style.muted, style.color, style.curve),
            (true, Some(0x765432), 3)
        );
        assert_eq!(fresh.tracks["a"].io.stereo_pair, Some([4, 0]));
    }
    #[test]
    fn markers_follow_time_edits_and_undo() {
        let mut s = midi();
        call(&mut s, "EditClip", json!({"action":"marker","seconds":4.})).unwrap();
        call(
            &mut s,
            "EditClip",
            json!({"action":"insert_time","range":[3.,5.]}),
        )
        .unwrap();
        assert_eq!(s.markers, vec![6.]);
        assert_eq!(s.clips.len(), 2);
        call(
            &mut s,
            "EditClip",
            json!({"action":"delete_time","range":[3.,5.]}),
        )
        .unwrap();
        assert_eq!(s.markers, vec![4.]);
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.markers, vec![6.]);
    }
    #[test]
    fn midi_resize_preserves_hidden_notes_and_can_extend_empty_content() {
        let mut s = midi();
        let notes = match &s.clips["c"].content {
            Content::Midi { notes, .. } => serde_json::to_value(notes).unwrap(),
            _ => unreachable!(),
        };
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":0.5}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].duration(), 1.);
        assert_eq!(s.clips["c"].midi_events(0., 10.).unwrap().len(), 1);
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":2.}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].midi_events(0., 10.).unwrap().len(), 2);
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":2.}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].duration(), 4.);
        let Content::Midi { notes: after, .. } = &s.clips["c"].content else {
            panic!()
        };
        assert_eq!(serde_json::to_value(after).unwrap(), notes);
    }
    #[test]
    fn exact_boundary_note_off_is_retained_in_render_window() {
        let mut s = midi();
        call(
            &mut s,
            "SetClipLoop",
            json!({"id":"c","enabled":true,"start_seconds":0.,"end_seconds":1.}),
        )
        .unwrap();
        let events = s.clips["c"].midi_events(2.75, 3.).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1, 2.75);
    }
    #[test]
    fn midi_left_edge_and_source_start_are_nondestructive() {
        let mut s = midi();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.25,"end_fraction":1.}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].start, 2.5);
        assert_eq!(s.clips["c"].window.as_ref().unwrap().offset, 0.5);
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":-1./3.,"end_fraction":1.}),
        )
        .unwrap();
        assert!((s.clips["c"].start - 2.).abs() < 1e-9);
        assert_eq!(s.clips["c"].midi_events(0., 10.).unwrap().len(), 2);
    }
    #[test]
    fn midi_loop_repeats_at_partial_edges_and_snapshot_restores_window() {
        let mut s = midi();
        call(
            &mut s,
            "SetClipLoop",
            json!({"id":"c","enabled":true,"start_seconds":0.,"end_seconds":1.}),
        )
        .unwrap();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":1.75}),
        )
        .unwrap();
        let events = s.clips["c"].midi_events(0., 10.).unwrap();
        assert_eq!(
            events.iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![2.5, 3.5, 4.5]
        );
        let saved = s.clips["c"].snapshot();
        call(&mut s, "PutClip", saved).unwrap();
        assert_eq!(s.clips["c"].duration(), 3.5);
        assert_eq!(s.clips["c"].midi_events(0., 10.).unwrap().len(), 3);
        call(&mut s, "Undo", json!({})).unwrap();
    }
    #[test]
    fn audio_reveal_slip_and_duplicate_share_pcm_and_undo() {
        let mut s = audio();
        let original = s.sources["s"].samples.clone();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":1.5}),
        )
        .unwrap();
        call(
            &mut s,
            "EditClip",
            json!({"id":"c","action":"source_start","seconds":0.25}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].start, 2.);
        assert_eq!(s.clips["c"].duration(), 1.5);
        let result = call(&mut s, "EditClip", json!({"id":"c","action":"duplicate"})).unwrap();
        let copy = result["selected_clip"].as_str().unwrap();
        assert_eq!(s.clips[copy].start, 3.5);
        assert_eq!(s.clips[copy].snapshot()["source_offset_seconds"], 0.25);
        assert!(std::sync::Arc::ptr_eq(&original, &s.sources["s"].samples));
        call(&mut s, "Undo", json!({})).unwrap();
        assert_eq!(s.clips.len(), 1);
        let before = dispatch(&mut s, "Snapshot", &Value::Null).unwrap();
        assert!(
            call(
                &mut s,
                "EditClip",
                json!({"id":"c","action":"source_start","seconds":1.})
            )
            .is_err()
        );
        assert_eq!(dispatch(&mut s, "Snapshot", &Value::Null).unwrap(), before);
    }
    #[test]
    fn audio_stretch_preserves_source_and_can_loop_its_warped_output() {
        let mut s = audio();
        let source = s.sources["s"].samples.clone();
        call(
            &mut s,
            "EditClip",
            json!({"id":"c","action":"stretch","duration_seconds":2.}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].duration(), 2.);
        assert!(s.warp.entries["c"].map.enabled);
        assert!(std::sync::Arc::ptr_eq(&source, &s.sources["s"].samples));
        call(&mut s, "SetClipLoop", json!({"id":"c","enabled":true})).unwrap();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":2.}),
        )
        .unwrap();
        assert_eq!(s.clips["c"].duration(), 4.);
        assert_eq!(s.clips["c"].loop_range, Some([0., 2.]));
        let Content::Audio { duration, .. } = &s.clips["c"].content else {
            panic!()
        };
        assert_eq!(*duration, 2.);
        let before = s.clips["c"].snapshot();
        assert!(
            call(
                &mut s,
                "EditClip",
                json!({"id":"c","action":"stretch","duration_seconds":50.})
            )
            .is_err()
        );
        assert_eq!(s.clips["c"].snapshot(), before);
    }
    #[test]
    fn warped_loop_renders_repeated_pcm_after_its_original_end() {
        let mut s = audio();
        call(
            &mut s,
            "EditClip",
            json!({"id":"c","action":"stretch","duration_seconds":1.5}),
        )
        .unwrap();
        call(
            &mut s,
            "SetClipLoop",
            json!({"id":"c","enabled":true,"start_seconds":0.,"end_seconds":0.1}),
        )
        .unwrap();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":3.}),
        )
        .unwrap();
        let started = std::time::Instant::now();
        loop {
            dispatch(&mut s, "PumpWarp", &Value::Null).unwrap();
            let snap = dispatch(&mut s, "Snapshot", &Value::Null).unwrap();
            if snap["warp"][0]["status"] == "ready" {
                break;
            }
            assert!(started.elapsed().as_secs() < 10, "{snap}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let a = call(
            &mut s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":32000,"frames":64}),
        )
        .unwrap();
        let b = call(
            &mut s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":32800,"frames":64}),
        )
        .unwrap();
        assert_eq!(a["lsffr"], b["lsffr"]);
        assert!(a["lsffr"].as_array().unwrap().iter().any(|row| {
            row.as_array()
                .into_iter()
                .flatten()
                .any(|v| v.as_f64().unwrap_or(0.).abs() > 0.001)
        }));
    }
    #[test]
    fn content_window_and_loop_survive_project_save_open() {
        let mut s = midi();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.25,"end_fraction":1.}),
        )
        .unwrap();
        call(&mut s, "SetClipLoop", json!({"id":"c","enabled":true})).unwrap();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":3.}),
        )
        .unwrap();
        let before = s.clips["c"].snapshot();
        let path = std::env::temp_dir().join(format!(
            "mirror-clip-windows-{}.wormwood",
            crate::platform_runtime::process_id()
        ));
        call(&mut s, "ProjectSave", json!({"path":path})).unwrap();
        call(&mut s, "RemoveClip", json!({"id":"c"})).unwrap();
        let result = call(&mut s, "ProjectOpen", json!({"path":path}));
        let _ = std::fs::remove_file(path);
        result.unwrap();
        assert_eq!(s.clips["c"].snapshot(), before);
    }
    #[test]
    fn midi_loop_renders_the_same_events_to_builtin_and_hosted_instruments() {
        let mut s = midi();
        call(
            &mut s,
            "SetClipLoop",
            json!({"id":"c","enabled":true,"start_seconds":0.,"end_seconds":1.}),
        )
        .unwrap();
        call(
            &mut s,
            "TrimClip",
            json!({"id":"c","start_fraction":0.,"end_fraction":2.}),
        )
        .unwrap();
        let rendered = call(
            &mut s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":24000,"frames":4096}),
        )
        .unwrap();
        assert!(rendered.to_string().contains("note_on"));
        let clock = super::super::render_clock::Clock::parse(&json!({}), 24000, 4096).unwrap();
        let mut pcm = vec![[0.; 2]; 4096];
        let mut held = false;
        super::super::plugin_render::process_clocked_with(
            &s,
            "m",
            &mut pcm,
            8000,
            &clock,
            false,
            None,
            true,
            |_, _, _, _, notes, _, _, _| {
                held |= notes[60] > 0.;
                Ok(())
            },
        )
        .unwrap();
        assert!(held);
    }
}
