//! Ordinary armed CC tracks record their selected writable insert parameter.
//! Only the UI thread reads plug-in controllers. CaptureInput supplies the
//! timeline frame, and the recorder commits curves with the other takes.
use super::{
    automation::{MAX_POINTS, Point},
    cc_automation::writable_plugin,
    document::{Clip, Content, State as Document, Track},
    limits::{CLIPS, DOCUMENT_POINTS},
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Recorder {
    takes: BTreeMap<String, Take>,
}

#[derive(Clone, Default)]
struct Take {
    insert: u64,
    parameter: u32,
    active: bool,
    at: u64,
    // The recording end is independent of the current cursor. An untouched
    // trip around a loop must not shorten the previous recorded curve.
    end: u64,
    pass_start: Option<u64>,
    wrapped: bool,
    previous: Option<(u64, f64)>,
    // Recording::State is transactionally cloned before every input block.
    // Share unchanged point storage until a controller actually moves.
    points: Arc<Vec<(u64, f64)>>,
}

// Leave room for shared endpoints when a long take is split for the editor.
const TAKE_CAPACITY: usize = DOCUMENT_POINTS - DOCUMENT_POINTS.div_ceil(MAX_POINTS - 1);

impl Take {
    fn advance(&mut self, timeline: u64, frames: u64, range: Option<[u64; 2]>) {
        if frames == 0 {
            if self.pass_start.is_none() {
                self.at = timeline;
            }
            return;
        }
        let cursor = timeline + frames - 1;
        if let Some([a, b]) = range {
            // A wrap can occur within a packet, between packets or even
            // multiple times between controller observations.
            if cursor >= b || (self.pass_start.is_some() && timeline <= self.at) {
                if !self.wrapped && !self.points.is_empty() {
                    self.end = self.end.max(b);
                }
                self.pass_start = Some(a);
                self.wrapped = true;
                if let Some((frame, _)) = &mut self.previous {
                    *frame = a;
                }
            }
            self.at = if cursor >= b {
                a + (cursor - a) % (b - a)
            } else {
                cursor
            };
        } else {
            self.at = cursor;
        }
        self.pass_start.get_or_insert(timeline);
        if !self.wrapped && !self.points.is_empty() {
            self.end = self.at + 1;
        }
    }

    fn observe(&mut self, value: f64) {
        if !value.is_finite() || !self.active {
            return;
        }
        let value = value.clamp(0., 1.);
        let Some((previous, old)) = self.previous.replace((self.at, value)) else {
            return;
        };
        // A zero-frame transport transition can prime a controller but
        // movement during the metronome count-in must not create a clip.
        let Some(start) = self.pass_start else {
            return;
        };
        if (old - value).abs() < 1e-6 {
            return;
        }
        let points = Arc::make_mut(&mut self.points);
        if self.wrapped {
            // Keep the lead-in, replace only the loop on a fresh movement.
            // Until a control moves the previous pass is wholly intact.
            points.truncate(points.partition_point(|p| p.0 < start));
            self.wrapped = false;
        }
        // Retain the last sample of EVERY hold, even if earlier moves have
        // already been captured. Inline controls report before/after with
        // the same timestamp. Anchor the old value one frame earlier there.
        let anchor = previous.min(self.at.saturating_sub(1)).max(start);
        if anchor < self.at && points.last().is_none_or(|p| p.0 < anchor) {
            append(points, (anchor, old));
        }
        append(points, (self.at, value));
        self.end = self.at + 1;
    }
}

fn append(points: &mut Vec<(u64, f64)>, point: (u64, f64)) {
    // Multiple updates at one capture frame collapse to the final value.
    if let Some(last) = points.last_mut().filter(|last| last.0 == point.0) {
        *last = point;
        return;
    }
    if points.len() >= TAKE_CAPACITY {
        // Only at the document ceiling, thin one batch of independent
        // interior points. Rank by interpolation error, never the endpoints.
        // This runs on the UI thread, never the device callback.
        let mut candidates: Vec<_> = (1..points.len() - 1)
            .step_by(2)
            .map(|i| {
                let (l, a) = points[i - 1];
                let (t, b) = points[i];
                let (r, c) = points[i + 1];
                (i, (b - a - (c - a) * (t - l) as f64 / (r - l) as f64).abs())
            })
            .collect();
        let count = candidates.len() / 2;
        candidates.select_nth_unstable_by(count, |a, b| a.1.total_cmp(&b.1));
        let mut discard = vec![false; points.len()];
        for &(i, _) in &candidates[..count] {
            discard[i] = true;
        }
        let mut index = 0;
        points.retain(|_| {
            index += 1;
            !discard[index - 1]
        });
    }
    points.push(point);
}

impl Recorder {
    pub(super) fn start(&mut self, doc: &Document) -> Result<(), String> {
        if !doc
            .tracks
            .values()
            .any(|t| t.kind == "cc" && t.io.records() && t.cc_device_slot > 0)
        {
            return Ok(());
        }
        doc.plugins.with_automation_catalog(|catalog| {
            self.arm(&doc.tracks, catalog);
            Ok(())
        })
    }

    fn arm(&mut self, tracks: &BTreeMap<String, Track>, catalog: &Value) {
        for track in tracks
            .values()
            .filter(|t| t.kind == "cc" && t.io.records() && t.cc_device_slot > 0)
        {
            let Some((insert, parameter)) = writable_plugin(track, catalog) else {
                continue;
            };
            self.takes.insert(
                track.id.clone(),
                Take {
                    insert,
                    parameter,
                    active: true,
                    ..Take::default()
                },
            );
        }
    }

    pub(super) fn advance(
        &mut self,
        tracks: &BTreeMap<String, Track>,
        recording: bool,
        timeline: u64,
        frames: u64,
        range: Option<[u64; 2]>,
    ) {
        for (id, take) in &mut self.takes {
            take.active &= recording && tracks.get(id).is_some_and(|t| t.io.records());
            if take.active {
                take.advance(timeline, frames, range);
            }
        }
    }

    pub(super) fn owns(&self, id: &str) -> bool {
        self.takes.contains_key(id)
    }
    pub(super) fn active(&self, id: &str) -> bool {
        self.takes.get(id).is_some_and(|t| t.active)
    }
    pub(super) fn enabled(&self) -> impl Iterator<Item = String> + '_ {
        self.takes
            .iter()
            .filter(|(_, t)| t.active)
            .map(|(id, _)| id.clone())
    }
    pub(super) fn pending(&self) -> bool {
        !self.takes.is_empty()
    }
    pub(super) fn disarm(&mut self, id: &str) {
        if let Some(t) = self.takes.get_mut(id) {
            t.active = false;
        }
    }
    pub(super) fn commit(
        &mut self,
        clips: &mut BTreeMap<String, Clip>,
        order: &mut Vec<String>,
        rate: u32,
        extra: usize,
    ) -> Result<Vec<String>, String> {
        let mut count = 0;
        let mut point_count = 0;
        for take in self.takes.values().filter(|t| !t.points.is_empty()) {
            let extra_clips = take.points.len().saturating_sub(2) / (MAX_POINTS - 1);
            count += extra_clips + 1;
            point_count += take.points.len() + extra_clips;
        }
        if count != 0
            && (clips.len() + extra + count > CLIPS
                || clips.values().map(Clip::point_count).sum::<usize>() + point_count
                    > DOCUMENT_POINTS)
        {
            return Err("Recording exceeds the project's CC point or clip limit. Free space and stop again.".into());
        }
        let mut created = Vec::with_capacity(count);
        for (lane, take) in std::mem::take(&mut self.takes) {
            // The CC evaluator takes the first active region. Keep new
            // material ahead of older overlaps while retaining the old clips.
            let mut at = order
                .iter()
                .position(|k| clips[k].track == lane)
                .unwrap_or(order.len());
            let mut remaining = take.points.as_slice();
            while !remaining.is_empty() {
                // Adjacent editable clips share one endpoint. A ramp crossing
                // that boundary sounds identical on either side.
                let chunk = &remaining[..remaining.len().min(MAX_POINTS)];
                let first = chunk[0].0;
                let more = remaining.len() > MAX_POINTS;
                let end = if more {
                    chunk.last().unwrap().0
                } else {
                    take.end
                };
                let start = first as f64 / rate as f64;
                let duration = (end - first) as f64 / rate as f64;
                let points = chunk
                    .iter()
                    .map(|&(frame, value)| Point {
                        offset_seconds: (frame - first) as f64 / rate as f64,
                        value,
                    })
                    .collect();
                let id = unique(clips);
                order.insert(at, id.clone());
                clips.insert(
                    id.clone(),
                    Clip {
                        id: id.clone(),
                        track: lane.clone(),
                        start,
                        content: Content::Cc { duration, points },
                        style: Default::default(),
                        mida_source: None,
                        window: None,
                        loop_range: None,
                        output: String::new(),
                        lane: 0.,
                        gain: 1.,
                        fade_in: 0.,
                        fade_out: 0.,
                    },
                );
                created.push(id);
                if !more {
                    break;
                }
                remaining = &remaining[MAX_POINTS - 1..];
                at += 1;
            }
        }
        Ok(created)
    }
}

fn unique(clips: &BTreeMap<String, Clip>) -> String {
    (1..)
        .map(|n| format!("automation-take-{n}"))
        .find(|id| !clips.contains_key(id))
        .unwrap()
}

impl Document {
    pub(crate) fn automation_writing(&self) -> bool {
        self.recording.automation.pending()
    }
    pub(crate) fn sample_automation(&mut self, only_insert: Option<u64>) {
        for take in self
            .recording
            .automation
            .takes
            .values_mut()
            .filter(|t| t.active && only_insert.is_none_or(|id| t.insert == id))
        {
            if let Some(value) = self.plugins.read_automation(take.insert, take.parameter) {
                take.observe(value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::cc_automation::normalized_value;
    use super::*;
    use serde_json::json;

    fn recording() -> Take {
        Take {
            active: true,
            ..Take::default()
        }
    }
    fn finish(take: Take, rate: u32) -> Vec<Clip> {
        let mut recorder = Recorder::default();
        recorder.takes.insert("cc".into(), take);
        let mut clips = BTreeMap::new();
        let mut order = Vec::new();
        let ids = recorder.commit(&mut clips, &mut order, rate, 0).unwrap();
        assert_eq!(order, ids);
        ids.iter().map(|k| clips.remove(k).unwrap()).collect()
    }

    #[test]
    fn long_holds_survive_linear_and_curved_playback_at_native_and_inline_rates() {
        for step in [4800, 800, 480] {
            let mut take = recording();
            for at in (0..=244800).step_by(step) {
                take.advance(at, 1, None);
                take.observe(if (4800..244800).contains(&at) { 1. } else { 0. });
            }
            let clips = finish(take, 48000);
            assert_eq!(clips.len(), 1);
            let clip = &clips[0];
            for curved in [false, true] {
                for time in [0.1, 2.6, 4.9, 5.0] {
                    assert_eq!(
                        normalized_value(&clip.content, time - clip.start, curved),
                        Some(1.)
                    );
                }
                assert!(normalized_value(&clip.content, 5.1 - clip.start, curved).unwrap() < 1e-9);
            }
        }

        // Inline edits can deliver several control changes to one frame.
        let mut take = recording();
        take.advance(24_000, 1, None);
        take.observe(0.);
        take.advance(24_001, 4800, None);
        take.observe(0.);
        take.observe(0.5);
        take.observe(1.);
        take.advance(28_801, 4800, None);
        take.observe(1.);
        take.observe(0.);
        assert_eq!(
            &*take.points,
            &[(28799, 0.), (28800, 1.), (33599, 1.), (33600, 0.)]
        );
    }

    #[test]
    fn count_in_and_unchanged_controllers_do_not_write() {
        let mut take = recording();
        take.advance(10000, 0, None);
        take.observe(0.);
        take.observe(0.5);
        take.advance(10000, 64, None);
        take.observe(0.5);
        assert!(finish(take, 8000).is_empty());
    }

    #[test]
    fn untouched_wrap_preserves_full_pass_and_next_move_starts_a_fresh_loop() {
        let mut take = recording();
        let range = Some([100, 200]);
        take.advance(100, 1, range);
        take.observe(0.);
        take.advance(101, 20, range);
        take.observe(0.6);
        take.advance(121, 79, range);
        take.observe(0.6);
        take.advance(100, 10, range);
        take.observe(0.6);
        let old = finish(take.clone(), 8000);
        assert_eq!(old[0].duration(), 100. / 8000.);
        // More than one lap can fit between UI reads. Even if the cursor
        // has passed the old final point the previous pass must not leak.
        take.advance(110, 260, range);
        take.observe(0.8);
        assert_eq!(&*take.points, &[(100, 0.6), (169, 0.8)]);
        take.advance(170, 30, range);
        take.observe(0.8);
        take.advance(100, 1, range);
        take.observe(0.);
        assert_eq!(&*take.points, &[(100, 0.)]);
    }

    #[test]
    fn long_recording_splits_without_moving_or_dropping_any_points() {
        let mut take = recording();
        let count = 2 * MAX_POINTS + 1;
        for i in 0..count {
            take.advance(i as u64 * 48, 1, None);
            take.observe((i % 2) as f64);
        }
        let clips = finish(take, 48000);
        assert_eq!(clips.len(), 3);
        for pair in clips.windows(2) {
            assert!((pair[0].start + pair[0].duration() - pair[1].start).abs() < 1e-12);
        }
        for c in &clips {
            let Content::Cc { duration, points } = &c.content else {
                panic!()
            };
            assert!(points.len() <= MAX_POINTS);
            assert_eq!(
                *points,
                super::super::automation::parse(&json!(points), *duration).unwrap()
            );
        }
        for i in 0..count {
            let time = i as f64 / 1000.;
            let actual = clips
                .iter()
                .find_map(|c| normalized_value(&c.content, time - c.start, false))
                .unwrap();
            assert!((actual - (i % 2) as f64).abs() < 1e-9);
        }
    }

    #[test]
    fn project_capacity_failure_does_not_discard_the_take() {
        let mut take = recording();
        take.advance(0, 1, None);
        take.observe(0.);
        take.advance(1, 1, None);
        take.observe(1.);
        let mut recorder = Recorder::default();
        recorder.takes.insert("cc".into(), take);
        let mut clips = BTreeMap::new();
        let mut order = Vec::new();
        assert!(
            recorder
                .commit(&mut clips, &mut order, 8000, CLIPS)
                .is_err()
        );
        assert!(recorder.pending() && clips.is_empty() && order.is_empty());
        assert_eq!(
            recorder
                .commit(&mut clips, &mut order, 8000, 0)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn only_moved_parameters_create_points_and_disarm_stops_writing() {
        let mut d = Document::default();
        for (id, kind) in [("a", "audio"), ("c", "cc")] {
            let revision = d.revision;
            super::super::document::dispatch(
                &mut d,
                "PutTrack",
                &json!({"id":id,"kind":kind,"name":id,"document_revision":revision}),
            )
            .unwrap();
        }
        let t = d.tracks.get_mut("c").unwrap();
        t.cc_lane = super::super::track_io::CcLane::Track("a".into());
        t.cc_device_slot = 1;
        t.io.arm_mode = 1;
        let mut r = Recorder::default();
        r.arm(
            &d.tracks,
            &json!({"devices":[{"track":"a","id":5,"parameters":[{"id":37,"writable":true}]}]}),
        );
        assert!(r.active("c"));
        assert_eq!(r.takes["c"].parameter, 37);
        for (when, v) in [(0, 0.2), (20, 0.2), (40, 0.6), (60, 0.8)] {
            r.advance(&d.tracks, true, when, 1, None);
            r.takes.get_mut("c").unwrap().observe(v);
        }
        r.disarm("c");
        r.takes.get_mut("c").unwrap().observe(0.);
        let ids = r.commit(&mut d.clips, &mut d.clip_order, 8000, 0).unwrap();
        let c = &d.clips[&ids[0]];
        assert_eq!(c.start, 20. / 8000.);
        let Content::Cc { points, .. } = &c.content else {
            panic!()
        };
        assert_eq!(points.len(), 3);
        assert_eq!(points[2].value, 0.8);
        assert!((super::super::automation::evaluate(points, 10. / 8000.) - 0.4).abs() < 1e-8);
    }
}
