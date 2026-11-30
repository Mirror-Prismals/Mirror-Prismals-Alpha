//! Native stock-EQ export checks, including the actual WAVs and independent
//! playback histories. These deliberately compare different render partitions.
use super::*;
use crate::workstation::{
    document::{State as Document, dispatch},
    track_io::CcLane,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "wormwood-stock-export-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn output(&self) -> PathBuf {
        self.0.join("render")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn edit(s: &mut Document, hook: &str, mut q: Value) -> Value {
    q["document_revision"] = json!(s.revision);
    dispatch(s, hook, &q).unwrap()
}
fn fixture(automated: bool) -> Document {
    let mut s = Document::default();
    edit(
        &mut s,
        "PutTrack",
        json!({"id":"a","name":"Audio","kind":"audio"}),
    );
    edit(
        &mut s,
        "SetTrackMix",
        json!({"id":"a","output_bus_l":"L","output_bus_r":"FF"}),
    );
    let samples = (0..12000)
        .flat_map(|i| {
            let f = i as f64;
            [
                (0.13 * (f * 0.031).sin() + 0.09 * (f * 2.37).sin()) as f32,
                (0.17 * (f * 0.057).cos()) as f32,
            ]
        })
        .collect::<Vec<_>>();
    edit(
        &mut s,
        "PutSource",
        json!({"id":"src","sample_rate":48000,"channels":2,"samples":samples}),
    );
    edit(
        &mut s,
        "PutClip",
        json!({"id":"audio","track":"a","kind":"audio","source":"src","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.25}),
    );
    let added=s.plugins.command(&json!({"op":"add","stock":"LShaping","track":"a","track_kind":"audio","sample_rate":48000})).unwrap();
    let id = added["inserts"][0]["id"].clone();
    s.plugins
        .command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":8.}))
        .unwrap();
    if automated {
        edit(
            &mut s,
            "PutTrack",
            json!({"id":"cc","name":"Gain","kind":"cc"}),
        );
        let cc = s.tracks.get_mut("cc").unwrap();
        cc.cc_lane = CcLane::Track("a".into());
        cc.cc_device_slot = 1;
        cc.cc_parameter_slot = 0;
        // Deliberately not on the 128/48k control grid.
        edit(
            &mut s,
            "PutClip",
            json!({"id":"automation","track":"cc","kind":"cc","start_seconds":641./48000.,"duration_seconds":0.15,"points":[{"offset_seconds":0.,"value":0.42},{"offset_seconds":0.07,"value":0.72},{"offset_seconds":0.15,"value":0.51}]}),
        );
    }
    s
}
fn render(s: &Document, start: u64, count: u64, block: u64) -> Vec<[f32; 4]> {
    let mut result = Vec::new();
    let mut at = start;
    while at < start + count {
        let n = block.min(start + count - at);
        let v=playback::render(s,&json!({"sample_rate":48000,"start_frame":at,"frames":n,"stem_export":true,"instrument":INSTRUMENT})).unwrap();
        assert_eq!(v["audio_complete"], true);
        result.extend(serde_json::from_value::<Vec<[f32; 4]>>(v["lsffr"].clone()).unwrap());
        at += n;
    }
    result
}
fn begin(s: &mut Document, t: &Temp, start: u64, end: u64) -> Value {
    edit(
        s,
        "ExportBegin",
        json!({"sample_rate":48000,"start_seconds":start as f64/48000.,"end_seconds":end as f64/48000.,"destination":t.output()}),
    )
}
fn finish(s: &mut Document, job: &Value) -> Value {
    for _ in 0..20 {
        let done = dispatch(s, "ExportStep", &json!({"job_id":job["job_id"]})).unwrap();
        if done["phase"] != "rendering" {
            assert_eq!(done["phase"], "completed", "{done}");
            return done;
        }
    }
    panic!("small export did not finish");
}
fn pcm(path: &Value) -> Vec<f32> {
    let bytes = fs::read(path.as_str().unwrap()).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        if &bytes[at..at + 4] == b"data" {
            return bytes[at + 8..at + 8 + n]
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect();
        }
        at += 8 + n + n % 2;
    }
    panic!("WAV contains no data");
}
fn assert_files(done: &Value, expected: &[[f32; 4]]) {
    for ch in 0..4 {
        let actual = pcm(&done["files"][ch]);
        assert_eq!(actual.len(), expected.len());
        let error = actual
            .iter()
            .zip(expected)
            .map(|(a, b)| (*a - b[ch]).abs())
            .fold(0f32, f32::max);
        assert_eq!(error, 0., "stem {ch} max error {error}");
    }
}
#[test]
fn stock_eq_partial_export_matches_fine_partition_playback_and_prerolls_automation() {
    for automated in [false, true] {
        let mut s = fixture(automated);
        let reference = fixture(automated);
        let t = Temp::new();
        let expected = render(&reference, 0, 11000, 73);
        let job = begin(&mut s, &t, 4321, 11000);
        assert_eq!(job["preroll_frames"], 4321);
        let first = dispatch(&mut s, "ExportStep", &json!({"job_id":job["job_id"]})).unwrap();
        assert_eq!(first["frames_written"], 0);
        assert_eq!(first["prepared_frames"], 4096);
        let done = finish(&mut s, &job);
        assert_files(&done, &expected[4321..]);
    }
}
#[test]
fn stock_eq_export_copies_settings_without_advancing_live_histories() {
    let mut s = fixture(true);
    let reference = fixture(true);
    let t = Temp::new();
    assert_eq!(render(&s, 0, 1537, 101), render(&reference, 0, 1537, 101));
    let job = begin(&mut s, &t, 0, 11000);
    let done = finish(&mut s, &job);
    assert_eq!(
        render(&s, 1537, 1731, 97),
        render(&reference, 1537, 1731, 97)
    );
    let pristine = fixture(true);
    assert_files(&done, &render(&pristine, 0, 11000, 97));
}
#[test]
fn stock_eq_export_is_immutable_and_cancellation_removes_preroll_files() {
    let mut s = fixture(false);
    let reference = fixture(false);
    let t = Temp::new();
    let job = begin(&mut s, &t, 0, 11000);
    edit(
        &mut s,
        "PutSource",
        json!({"id":"src","sample_rate":48000,"channels":2,"samples":vec![0.;24000]}),
    );
    let id = s.plugins.status()["inserts"][0]["id"].clone();
    s.plugins
        .command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":-24.}))
        .unwrap();
    let done = finish(&mut s, &job);
    assert_files(&done, &render(&reference, 0, 11000, 97));
    let cancel = Temp::new();
    let job = begin(&mut s, &cancel, 9000, 11000);
    let first = dispatch(&mut s, "ExportStep", &json!({"job_id":job["job_id"]})).unwrap();
    assert_eq!(first["frames_written"], 0);
    let done = dispatch(&mut s, "ExportCancel", &json!({"job_id":job["job_id"]})).unwrap();
    assert_eq!(done["phase"], "cancelled");
    assert!(!cancel.output().exists());
}
#[test]
fn stock_eq_export_rejects_unhandled_native_effect_before_creating_files() {
    let mut s = fixture(false);
    let t = Temp::new();
    // The native rows still describe stock inserts, so use a second unsupported
    // test-only track to exercise the same explicit unsupported-host guard.
    edit(
        &mut s,
        "PutTrack",
        json!({"id":"external","name":"External","kind":"audio"}),
    );
    s.plugins.test_install_tail("external", false);
    let revision = s.revision;
    let result = dispatch(
        &mut s,
        "ExportBegin",
        &json!({"document_revision":revision,"sample_rate":48000,"start_seconds":0.,"end_seconds":0.2,"destination":t.output()}),
    );
    assert!(result.unwrap_err().contains("third-party"));
    assert!(!t.output().exists());
    assert!(!s.export_active());
}

fn channel_fixture() -> Document {
    let mut s = fixture(false);
    edit(
        &mut s,
        "PutBus",
        json!({"id":"eq-channel","name":"EQ channel","kind":"channel","output":"matrix-FF"}),
    );
    edit(
        &mut s,
        "SetTrackMix",
        json!({"id":"a","output":"eq-channel"}),
    );
    let added=s.plugins.command(&json!({"op":"add","stock":"LShaping","track":"eq-channel","track_kind":"audio","sample_rate":48000})).unwrap();
    let id = added["inserts"].as_array().unwrap().last().unwrap()["id"].clone();
    s.plugins
        .command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":-5.}))
        .unwrap();
    // Trackless audio must also pass preflight and feed the same channel EQ.
    edit(
        &mut s,
        "PutClip",
        json!({"id":"free","track":"","output":"eq-channel","kind":"audio","source":"src","start_seconds":0.007,"source_offset_seconds":0.,"duration_seconds":0.2}),
    );
    s
}
#[test]
fn stock_eq_export_includes_channel_inserts_and_trackless_audio() {
    let mut s = channel_fixture();
    let reference = channel_fixture();
    let t = Temp::new();
    let job = begin(&mut s, &t, 997, 11000);
    let done = finish(&mut s, &job);
    assert_files(&done, &render(&reference, 0, 11000, 113)[997..]);
}
#[test]
fn stock_eq_frozen_track_export_does_not_apply_retained_insert_twice() {
    let mut s = fixture(false);
    let reference = fixture(false);
    let t = Temp::new();
    let expected = render(&reference, 0, 11000, 97);
    let job = edit(
        &mut s,
        "TrackFreezeBegin",
        json!({"id":"a","sample_rate":48000}),
    );
    let token = json!({"job_id":job["job_id"]});
    for _ in 0..40 {
        if dispatch(&mut s, "TrackFreezeStep", &token).unwrap()["phase"] == "finished" {
            break;
        }
    }
    assert_eq!(
        dispatch(&mut s, "TrackFreezeStatus", &json!({})).unwrap()["phase"],
        "finished"
    );
    dispatch(&mut s, "TrackFreezeAccept", &token).unwrap();
    assert!(s.plugins.has_track("a", false));
    let job = begin(&mut s, &t, 4321, 11000);
    assert_eq!(job["preroll_frames"], 0);
    let done = finish(&mut s, &job);
    assert_files(&done, &expected[4321..]);
}

#[test]
fn stock_eq_export_aborts_and_removes_files_on_internal_float_overflow() {
    let mut s = fixture(false);
    let t = Temp::new();
    // Fault injection beyond PutSource's public +/-64 input domain: exercise
    // the final safety boundary instead of weakening source validation.
    s.sources.get_mut("src").unwrap().samples = (0..24000)
        .map(|i| f32::MAX * 0.75 * ((i / 2) as f32 * 0.13).sin())
        .collect::<Vec<_>>()
        .into();
    let id = s.plugins.status()["inserts"][0]["id"].clone();
    s.plugins
        .command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":24.}))
        .unwrap();
    let job = begin(&mut s, &t, 0, 4096);
    let done = dispatch(&mut s, "ExportStep", &json!({"job_id":job["job_id"]})).unwrap();
    assert_eq!(done["phase"], "failed", "{done}");
    assert!(
        done["error"]
            .as_str()
            .unwrap()
            .contains("Native plugin processing failed")
    );
    assert!(!s.export_active());
    assert!(!t.output().exists());
}
