//! Incremental, non-real-time mix, matrix and lane export. A frozen document
//! owns each job; neither the monitoring master nor environment audio is read.
use super::{
    document::{Content, State as Document},
    export_wave::Bundle,
    playback,
};
use serde_json::{Value, json};
use std::path::PathBuf;

const BLOCK: u64 = 4096;
// Match the shared native transport's explicit built-in instrument selection.
const INSTRUMENT: &str = "cardinal_sine";
struct Job {
    speed_stream: Option<super::varispeed::Stream>,
    stereo: bool,
    lanes: bool,
    master_gain: f64,
    snapshot: Box<Document>,
    writer: Bundle,
    rate: u32,
    start: u64,
    end: u64,
    cursor: u64,
    render_start: u64,
    write_start: u64,
    render_end: u64,
}
pub(super) struct State {
    job: Option<Job>,
    report: Value,
    next: u64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            job: None,
            report: json!({"phase":"idle","progress":0.}),
            next: 0,
        }
    }
}
fn seconds(input: &Value, key: &str) -> Result<f64, String> {
    input[key]
        .as_f64()
        .filter(|v| v.is_finite() && (0.0..=86400.).contains(v))
        .ok_or_else(|| format!("{key} must be finite elapsed seconds within 0..86400"))
}
fn names(input: &Value) -> Result<[String; 4], String> {
    let defaults = ["master_L", "master_S", "master_F", "master_R"];
    let Some(values) = input.get("stem_names") else {
        return Ok(defaults.map(str::to_owned));
    };
    let values = values
        .as_array()
        .filter(|v| v.len() == 4)
        .ok_or("four stem names are required in L/S/FF/R order")?;
    let mut result = defaults.map(str::to_owned);
    for (i, value) in values.iter().enumerate() {
        let name = value
            .as_str()
            .filter(|s| s.chars().count() <= 48)
            .ok_or("stem names must be text of at most 48 characters")?;
        let clean: String = name
            .trim()
            .chars()
            .map(|c| {
                if c.is_control() || "/\\:*?\"<>|".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let clean = clean.trim_matches(|c| c == ' ' || c == '.');
        result[i] = if clean.is_empty() {
            format!("stem_{}", i + 1)
        } else {
            clean.to_owned()
        };
    }
    Ok(result)
}
// Preserve timeline order even if the map uses lexicographic IDs. A number
// prefix also makes duplicate, blank and Windows-reserved names safe.
fn lane_names(snapshot: &Document) -> Vec<String> {
    snapshot
        .track_order
        .iter()
        .map(|id| &snapshot.tracks[id])
        .filter(|t| matches!(t.kind.as_str(), "audio" | "midi"))
        .enumerate()
        .map(|(i, t)| {
            let label: String = t
                .name
                .chars()
                .take(48)
                .map(|c| {
                    if c.is_control() || "/\\:*?\"<>|".contains(c) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let label = label.trim_matches(|c: char| c.is_whitespace() || c == '.');
            format!(
                "{:02} {}",
                i + 1,
                if label.is_empty() { "Lane" } else { label }
            )
        })
        .collect()
}

fn preflight(snapshot: &Document, rate: u32, start: u64, end: u64) -> Result<(), String> {
    let solo = snapshot
        .tracks
        .values()
        .any(|t| !matches!(t.kind.as_str(), "cc" | "cc3d" | "meter") && t.solo);
    for clip in snapshot.audio_playlists.playback_clips(snapshot) {
        // Trackless clips also feed channel buses and may reach a stock EQ.
        // Their audibility is independent of track mute/solo, as in playback.
        if snapshot
            .tracks
            .get(&clip.track)
            .is_some_and(|track| track.mute || (solo && !track.solo))
        {
            continue;
        }
        let first = (clip.start * rate as f64).round() as u64;
        let last = first + ((clip.duration() * rate as f64).round() as u64).max(1);
        if matches!(clip.content, Content::Audio { .. }) && first < end && last > start {
            // Same production validator as playback, including the full source
            // extent. Validate every contributing region before creating files.
            playback::render(
                snapshot,
                &json!({"sample_rate":rate,
                "start_frame":first.max(start),"frames":1,"instrument":INSTRUMENT}),
            )?;
        }
    }
    Ok(())
}
fn range(input: &Value) -> Result<(u32, u64, u64), String> {
    let rate = input["sample_rate"]
        .as_u64()
        .filter(|r| (8000..=192000).contains(r))
        .ok_or("sample_rate must be an integer within 8000..192000")? as u32;
    let start = (seconds(input, "start_seconds")? * rate as f64).round() as u64;
    let end = (seconds(input, "end_seconds")? * rate as f64).round() as u64;
    if end <= start {
        return Err("Export end must be after start by at least one audio sample".into());
    }
    Ok((rate, start, end))
}

/// Snapshot only the stock playback chains that feed the four stem tap.
/// Native third-party inserts still require their own verified export adapter.
/// Validation runs before attaching DSP: probing clips must never advance the
/// export filters or alter the live playback host's histories.
pub(super) fn prepare_snapshot(source: &Document, input: &Value) -> Result<Box<Document>, String> {
    let (rate, start, end) = range(input)?;
    let stereo = input["mode"] == "stereo";
    let mut tracks = source
        .tracks
        .values()
        .filter(|t| {
            !matches!(t.kind.as_str(), "cc" | "cc3d" | "meter") && !source.freeze.frozen(&t.id)
        })
        .map(|t| (t.id.as_str(), t.kind.as_str()))
        .collect::<Vec<_>>();
    // Mix/master inserts are downstream of this export's existing stem tap.
    tracks.extend(
        source
            .buses
            .rows
            .iter()
            .filter(|b| b.kind == "channel" || (stereo && source.buses.connected_mix(b)))
            .map(|b| (b.id.as_str(), "audio")),
    );
    let status = source.plugins.status();
    let mut stateful = false;
    for (track, _) in &tracks {
        if !source.plugins.has_track(track, false) {
            continue;
        }
        let rows = status["inserts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| {
                p["track"] == *track && p["chain"].as_str().unwrap_or("playback") == "playback"
            })
            .collect::<Vec<_>>();
        if !stereo
            && input["mode"] != "lanes"
            && (rows.is_empty() || rows.iter().any(|p| p["stock"] != true))
        {
            return Err("Export with third-party native plugins requires an isolated render adapter; freeze those tracks before export".into());
        }
        stateful = true;
    }
    let mut snapshot = source.freeze_for_export();
    // The selected delivery rate is an explicit conversion request. Keep
    // real-time source policy unchanged, even if this job is cancelled.
    if input["convert_sources"]==true {snapshot.musical_time.allow_rate_conversion=true;}
    preflight(&snapshot, rate, if stateful { 0 } else { start }, end)?;
    if stateful {
        snapshot.plugins =
            source
                .plugins
                .clone_tracks(&tracks, rate, input["root"].as_str().unwrap_or("."))?;
    }
    Ok(snapshot)
}
impl State {
    pub fn active(&self) -> bool {
        self.job.is_some()
    }
    pub fn status(&self) -> Value {
        self.report.clone()
    }
    fn token(&self, input: &Value) -> Result<(), String> {
        if input["job_id"].as_u64() != self.report["job_id"].as_u64()
            || input["job_id"].as_u64().is_none()
        {
            return Err("stale or missing export job_id".into());
        }
        Ok(())
    }
    pub fn begin(&mut self, snapshot: Box<Document>, input: &Value) -> Result<Value, String> {
        if self.active() {
            return Err("an export is already running".into());
        }
        let (rate, start, end) = range(input)?;
        let destination = PathBuf::from(
            input["destination"]
                .as_str()
                .filter(|p| !p.is_empty())
                .ok_or("export destination required")?,
        );
        if !destination.is_absolute() {
            return Err("export destination must be an absolute path to a new folder".into());
        }
        let stereo = input["mode"] == "stereo";
        let lanes = input["mode"] == "lanes";
        if input.get("mode").is_some() && !stereo && !lanes && input["mode"] != "stems" {
            return Err("Export mode must be stereo, lanes or stems".into());
        }
        let depth = match input.get("bit_depth") {
            None => 32,
            Some(v) => v
                .as_u64()
                .filter(|n| matches!(n, 16 | 24 | 32))
                .ok_or("Invalid WAV depth")? as u16,
        };
        let dither = match input.get("dither") {
            None => false,
            Some(v) => v.as_bool().ok_or("Dither must be a boolean")?,
        };
        let master_gain = input["master_gain"].as_f64().unwrap_or(1.);
        if !master_gain.is_finite() || !(0. ..=16.).contains(&master_gain) {
            return Err("Invalid export master gain".into());
        }
        let names = if lanes {
            let names = lane_names(&snapshot);
            if names.is_empty() {
                return Err("Add an audio or MIDI lane before exporting lane stems".into());
            }
            names
        } else if stereo {
            vec!["mix".into()]
        } else {
            names(input)?.to_vec()
        };
        let mut latency = super::channels::latency_for_state(&snapshot, rate)?;
        if stereo {
            let mix = super::buses::monitor_latencies(&snapshot, rate)?
                .into_values().max().unwrap_or(0);
            latency = latency
                .checked_add(mix)
                .ok_or("Export compensation latency overflow")?;
        }
        let write_start = start
            .checked_add(latency as u64)
            .ok_or("Export compensation start overflow")?;
        let render_end = end
            .checked_add(latency as u64)
            .ok_or("Export compensation end overflow")?;
        let render_start = if snapshot.plugins.any() || latency != 0 {
            0
        } else {
            start
        };
        let next = self
            .next
            .checked_add(1)
            .ok_or("export job counter exhausted")?;
        let mut writer = Bundle::create_mode(
            &destination,
            &names,
            rate,
            end - start,
            stereo || lanes,
            depth,
            dither,
        )?;
        let speed_stream = (super::varispeed::ENABLED
            && !lanes
            && snapshot
                .tracks
                .values()
                .any(|t| t.cc_lane == super::track_io::CcLane::Varispeed))
        .then(super::varispeed::Stream::default);
        if speed_stream.is_some() {
            writer.variable_length();
        }
        self.next = next;
        self.report = json!({"job_id":self.next,"phase":"rendering","progress":0.,
            "document_revision":snapshot.revision,"destination":destination,"stem_names":names,
            "sample_rate":rate,"start_frame":start,"end_frame":end,"frames_written":0,
            "preroll_frames":write_start-render_start,"compensation_frames":latency,"prepared_frames":0,
            "instrument":INSTRUMENT,
            "bus_order":["L","S","FF","R"],"format":"mono_float32_wav","export_tap":"pre_stereo_master",
            "files":[],"error":Value::Null});
        if stereo {
            self.report["format"] = json!("stereo_float32_wav");
            self.report["export_tap"] = json!("post_monitor_mix");
            self.report["master_gain"] = json!(master_gain);
        }
        let encoding = if depth == 32 {
            "float32".to_owned()
        } else {
            format!("pcm{depth}")
        };
        self.report["format"] = json!(format!(
            "{}_{}_wav",
            if stereo || lanes { "stereo" } else { "mono" },
            encoding
        ));
        self.report["bit_depth"] = json!(depth);
        self.report["dither"] = json!(dither);
        if lanes {
            self.report["export_tap"] = json!("lane_post_fader");
            self.report["bus_order"] = Value::Null;
        }
        self.job = Some(Job {
            speed_stream,
            stereo,
            lanes,
            master_gain,
            snapshot,
            writer,
            rate,
            start,
            end,
            cursor: render_start,
            render_start,
            write_start,
            render_end,
        });
        Ok(self.status())
    }
    pub fn step(&mut self, input: &Value) -> Result<Value, String> {
        self.token(input)?;
        let Some(mut job) = self.job.take() else {
            return Ok(self.status());
        };
        let result = (|| -> Result<Option<Vec<PathBuf>>, String> {
            // Each call remains bounded. Partial exports feed the same prior
            // timeline audio/automation into their private filters, discarding
            // only output before the requested start instead of cold-starting.
            // Delay compensation produces output later than its source time.
            // Render the extra tail, then retain exactly the requested source
            // interval so exported files keep their original sample placement.
            let boundary = if job.cursor < job.write_start {
                job.write_start
            } else {
                job.render_end
            };
            let count = BLOCK.min(boundary - job.cursor);
            let mut lane_pcm = Vec::new();
            let block = playback::render_with_lanes(
                &job.snapshot,
                &json!({"sample_rate":job.rate,
                "stem_export":!job.stereo,"master_gain":job.master_gain,"start_frame":job.cursor,"frames":count,"instrument":INSTRUMENT}),
                job.lanes.then_some(&mut lane_pcm),
            )?;
            if block["audio_complete"] != true {
                return Err("MIDI instrument rendering is incomplete".into());
            }
            if job.lanes {
                if job.cursor >= job.write_start {
                    job.writer.write_lanes(&lane_pcm)?;
                }
            } else {
                let frames: Vec<[f32; 4]> = if job.stereo {
                    let stereo: Vec<[f32; 2]> =
                        serde_json::from_value(block["master_stereo"].clone())
                            .map_err(|e| e.to_string())?;
                    stereo.into_iter().map(|f| [f[0], f[1], 0., 0.]).collect()
                } else {
                    serde_json::from_value(block["lsffr"].clone()).map_err(|e| e.to_string())?
                };
                if job.cursor >= job.write_start {
                    if let Some(stream) = job.speed_stream.as_mut() {
                        // Compensated output represents these earlier song frames.
                        let clock = super::render_clock::Clock::parse(
                            &Value::Null,
                            job.cursor - (job.write_start - job.start),
                            frames.len(),
                        )?;
                        let rates = super::varispeed::rates(&job.snapshot, &clock, job.rate);
                        let output = stream.push(&frames, &rates);
                        for chunk in output.chunks(BLOCK as usize) {
                            job.writer.write(chunk)?;
                        }
                    } else {
                        job.writer.write(&frames)?;
                    }
                }
            }
            job.cursor += count;
            self.report["prepared_frames"] = json!(job.cursor - job.render_start);
            self.report["frames_written"] = json!(job.writer.written_frames());
            // Completion includes checked file flush/publication, not only rendering.
            self.report["progress"] = json!(
                ((job.cursor - job.render_start) as f64
                    / (job.render_end - job.render_start) as f64)
                    .min(0.99)
            );
            if job.cursor == job.render_end {
                if let Some(stream) = job.speed_stream.as_mut() {
                    let tail = stream.finish();
                    job.writer.write(&tail)?;
                }
                self.report["frames_written"] = json!(job.writer.written_frames());
                Ok(Some(job.writer.finish()?))
            } else {
                Ok(None)
            }
        })();
        match result {
            Ok(Some(files)) => {
                self.report["phase"] = json!("completed");
                self.report["progress"] = json!(1.);
                self.report["files"] = json!(files);
            }
            Ok(None) => self.job = Some(job),
            Err(error) => {
                let cleanup = job.writer.abort();
                self.report["phase"] = json!("failed");
                self.report["error"] = json!(match cleanup {
                    Ok(()) => error,
                    Err(e) => format!("{error}; cleanup incomplete: {e}"),
                });
            }
        }
        Ok(self.status())
    }
    pub fn cancel(&mut self, input: &Value) -> Result<Value, String> {
        self.token(input)?;
        if let Some(mut job) = self.job.take() {
            match job.writer.abort() {
                Ok(()) => self.report["phase"] = json!("cancelled"),
                Err(error) => {
                    self.report["phase"] = json!("failed");
                    self.report["error"] =
                        json!(format!("Export cancelled; cleanup incomplete: {error}"));
                }
            }
        }
        Ok(self.status())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "ExportStockTests.rs"]
mod stock_tests;
#[cfg(test)]
mod stereo_tests {
    use super::*;
    #[test]
    fn compensated_export_trims_latency_and_keeps_exact_requested_length() {
        for stereo in [false, true] {
            let mut s = Document::default();
            for (h, mut q) in [
                ("PutTrack", json!({"id":"a","name":"a","kind":"audio"})),
                (
                    "SetTrackMix",
                    json!({"id":"a","output_bus_l":"L","output_bus_r":"R"}),
                ),
                (
                    "PutSource",
                    json!({"id":"s","sample_rate":8000,"channels":2,"samples":[0.25,0.5,0.75,1.]}),
                ),
                (
                    "PutClip",
                    json!({"id":"c","track":"a","kind":"audio","source":"s","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.00025}),
                ),
            ] {
                q["document_revision"] = json!(s.revision);
                super::super::document::dispatch(&mut s, h, &q).unwrap();
            }
            s.plugins.test_install_delay("a", 4100);
            if stereo {
                super::super::buses::patch_test_mix(&mut s,"mix-1",&["matrix-L"]);
                s.plugins.test_install_delay("mix-1", 17);
            }
            let path = std::env::temp_dir().join(format!(
                "ww-pdc-export-{}-{stereo}",
                crate::platform_runtime::process_id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            let q = json!({"mode":if stereo{"stereo"}else{"stems"},"sample_rate":8000,"start_seconds":0.,"end_seconds":0.00025,"destination":path});
            let mut export = State::default();
            let started = export.begin(Box::new(s), &q).unwrap();
            assert_eq!(
                started["compensation_frames"],
                if stereo { 4117 } else { 4100 }
            );
            let mut result = started.clone();
            for _ in 0..10 {
                result = export.step(&json!({"job_id":started["job_id"]})).unwrap();
                if result["phase"] != "rendering" {
                    break;
                }
            }
            assert_eq!(result["phase"], "completed");
            assert_eq!(result["frames_written"], 2);
            let filename = if stereo { "mix.wav" } else { "master_L.wav" };
            let bytes = std::fs::read(path.join(filename)).unwrap();
            let expected = if stereo {
                vec![0.25, 0.5, 0.75, 1.]
            } else {
                vec![0.25, 0.75]
            };
            let samples: Vec<_> = bytes[58..]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            assert_eq!(samples, expected, "export {stereo}");
            std::fs::remove_dir_all(path).unwrap();
        }
    }
    #[test]
    fn export_resamples_the_copy_without_changing_live_playback_policy(){
        let mut s=Document::default();
        for (h,mut q) in [
            ("PutTrack",json!({"id":"a","name":"a","kind":"audio"})),
            ("PutSource",json!({"id":"pcm","sample_rate":8000,"channels":2,"samples":([0.25,-0.5].repeat(80))})),
            ("PutClip",json!({"id":"c","track":"a","kind":"audio","source":"pcm","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.01}))
        ] {
            q["document_revision"]=json!(s.revision);
            super::super::document::dispatch(&mut s,h,&q).unwrap();
        }
        let request=json!({"mode":"stereo","sample_rate":48000,"start_seconds":0.,"end_seconds":0.01,"convert_sources":true});
        let copy=prepare_snapshot(&s,&request).unwrap();
        let block=json!({"sample_rate":48000,"start_frame":0,"frames":480});
        let out=playback::render(&copy,&block).unwrap();
        assert_eq!(out["master_stereo"].as_array().unwrap().len(),480);
        assert!(!s.musical_time.allow_rate_conversion);
        assert!(playback::render(&s,&block).is_err());
    }
    #[test]
    fn stereo_export_writes_interleaved_post_mix_audio() {
        let mut s = Document::default();
        for (h, mut q) in [
            ("PutTrack", json!({"id":"a","name":"a","kind":"audio"})),
            (
                "PutSource",
                json!({"id":"s","sample_rate":8000,"channels":2,"samples":[0.25,0.5,0.75,1.]}),
            ),
            (
                "PutClip",
                json!({"id":"c","track":"a","kind":"audio","source":"s","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.00025}),
            ),
        ] {
            q["document_revision"] = json!(s.revision);
            super::super::document::dispatch(&mut s, h, &q).unwrap();
        }
        super::super::buses::patch_test_mix(&mut s,"mix-1",&["matrix-L","matrix-R"]);
        s.buses
            .rows
            .iter_mut()
            .find(|b| b.kind == "mix")
            .unwrap()
            .gain = 0.5;
        let path = std::env::temp_dir().join(format!(
            "ww-stereo-{}",
            crate::platform_runtime::process_id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        let q = json!({"mode":"stereo","sample_rate":8000,"start_seconds":0.,"end_seconds":0.00025,"destination":path,"master_gain":0.25});
        let expected = playback::render(
            &s,
            &json!({"sample_rate":8000,"start_frame":0,"frames":2,"master_gain":0.25}),
        )
        .unwrap();
        let snapshot = prepare_snapshot(&s, &q).unwrap();
        let mut export = State::default();
        let started = export.begin(snapshot, &q).unwrap();
        let done = export.step(&json!({"job_id":started["job_id"]})).unwrap();
        assert_eq!(done["phase"], "completed");
        assert_eq!(done["files"].as_array().unwrap().len(), 1);
        let bytes = std::fs::read(path.join("mix.wav")).unwrap();
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 2);
        assert_eq!(bytes.len(), 58 + 16);
        for (i, v) in expected["master_stereo"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|f| f.as_array().unwrap())
            .enumerate()
        {
            assert_eq!(
                f32::from_le_bytes(bytes[58 + i * 4..62 + i * 4].try_into().unwrap()),
                v.as_f64().unwrap() as f32
            );
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[cfg(test)]
mod lane_tests {
    use super::super::document::dispatch;
    use super::*;
    fn edit(s: &mut Document, hook: &str, mut v: Value) -> Value {
        v["document_revision"] = json!(s.revision);
        dispatch(s, hook, &v).unwrap()
    }
    #[test]
    fn export_lanes_keep_timeline_order_post_gain_and_compensation() {
        let mut s = Document::default();
        edit(
            &mut s,
            "PutSource",
            json!({"id":"source","sample_rate":8000,"channels":2,"samples":[0.25,-0.5,0.125,0.25]}),
        );
        for (id, gain) in [("z", 0.5), ("a", 1.)] {
            edit(
                &mut s,
                "PutTrack",
                json!({"id":id,"name":"Bass/Kit","kind":"audio"}),
            );
            edit(
                &mut s,
                "SetTrackMix",
                json!({"id":id,"gain":gain,"output_bus_l":"L","output_bus_r":"R"}),
            );
            edit(
                &mut s,
                "PutClip",
                json!({"id":format!("clip_{id}"),"track":id,"kind":"audio","source":"source","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.00025}),
            );
        }
        edit(
            &mut s,
            "PutTrack",
            json!({"id":"control","name":"Automation","kind":"cc"}),
        );
        edit(
            &mut s,
            "PutTrack",
            json!({"id":"keys","name":"Keys","kind":"midi"}),
        );
        s.plugins.test_install_delay("a", 4100);
        let path = std::env::temp_dir().join(format!(
            "mirror-lane-export-{}-{}",
            crate::platform_runtime::process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut e = State::default();
        let start=e.begin(Box::new(s),&json!({"mode":"lanes","destination":path,"start_seconds":0.,"end_seconds":0.00025,"sample_rate":8000,"bit_depth":16})).unwrap();
        assert_eq!(start["compensation_frames"], 4100);
        for _ in 0..6 {
            if !e.active() {
                break;
            }
            e.step(&json!({"job_id":start["job_id"]})).unwrap();
        }
        let done = e.status();
        assert_eq!(done["phase"], "completed", "{done}");
        assert_eq!(done["files"].as_array().unwrap().len(), 3);
        for (name, want) in [
            ("01 Bass_Kit", [4096, -8192, 2048, 4096]),
            ("02 Bass_Kit", [8192, -16384, 4096, 8192]),
            ("03 Keys", [0, 0, 0, 0]),
        ] {
            let bytes = std::fs::read(path.join(format!("{name}.wav"))).unwrap();
            let samples = bytes[44..]
                .chunks_exact(2)
                .map(|x| i16::from_le_bytes(x.try_into().unwrap()))
                .collect::<Vec<_>>();
            assert_eq!(samples, want);
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}
