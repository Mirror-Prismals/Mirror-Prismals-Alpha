//! A stock click generator. Tempo belongs to this insert, never to the
//! arrangement. Its sound joins the owning lane before playback effects.
//! A count-in is a one-shot request handed to the native transport when the
//! user starts recording. Only the countdown is outside normal lane routing.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

const ID_BASE: u64 = 4_000_000_000;
const MIN: f64 = 30.;
const MAX: f64 = 300.;
const COUNTS: [u8; 7] = [0, 1, 2, 3, 4, 6, 8];

#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
struct Settings {
    bpm: f64,
    count: u8,
    bypassed: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            bpm: 120.,
            count: 0,
            bypassed: false,
        }
    }
}

#[derive(Default)]
struct Device {
    track: String,
    settings: Settings,
    taps: std::collections::VecDeque<Instant>,
}
impl Device {
    fn tap(&mut self, now: Instant) {
        if let Some(&last) = self.taps.back() {
            let seconds = now.saturating_duration_since(last).as_secs_f64();
            if seconds < 0.15 {
                return;
            }
            if seconds > 2.1 {
                self.taps.clear();
            }
        }
        if self.taps.len() >= 5 {
            self.taps.pop_front();
        }
        self.taps.push_back(now);
        if self.taps.len() > 1 {
            let duration = now.duration_since(self.taps[0]).as_secs_f64();
            let tempo = 60. * (self.taps.len() - 1) as f64 / duration;
            self.settings.bpm = (tempo.clamp(MIN, MAX) * 10.).round() / 10.;
        }
    }
}

/// No heap references reach the device callback. Use fractional beat
/// lengths so e.g. 137 BPM never accumulates a frame of drift per beat.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct CountIn {
    pub(crate) frames: u64,
    period: f64,
    rate: u32,
    level: f32,
}
impl CountIn {
    pub(crate) fn new(bpm: f64, beats: u8, rate: u32, level: f32) -> Self {
        let period = 60. * rate as f64 / bpm;
        Self {
            frames: (beats as f64 * period).round() as u64,
            period,
            rate,
            level,
        }
    }
    pub(crate) fn sample(self, frame: i64) -> f32 {
        let beat = ((frame as f64 + 0.5) / self.period).floor();
        let dt = frame - (beat * self.period).round() as i64;
        if dt < 0 || dt >= self.rate as i64 / 40 {
            return 0.;
        }
        let t = dt as f32 / self.rate as f32;
        let envelope = (1. - 40. * t).max(0.).powi(4) * (t * 2000.).min(1.);
        let tone = if (beat as i64).rem_euclid(4) == 0 {
            1600.
        } else {
            1100.
        };
        0.22 * self.level * envelope * (std::f32::consts::TAU * tone * t).sin()
    }
}

#[derive(Default)]
pub(crate) struct Bank {
    devices: BTreeMap<u64, Device>,
    origin: u64,
}
impl Bank {
    pub(crate) fn owns(&self, q: &Value) -> bool {
        q["op"] == "add" && q["stock"] == "Metronome"
            || q["id"]
                .as_u64()
                .is_some_and(|id| self.devices.contains_key(&id))
    }
    pub(crate) fn status(&self, mut status: Value) -> Value {
        if status["remote"] == true {
            return status;
        }
        if let Some(catalog) = status["catalog"].as_array_mut() {
            if !catalog.iter().any(|p| p["stock"] == "Metronome") {
                catalog.push(json!({"stock":"Metronome","name":"Metronome","format":"Stock","instrument":false}));
            }
        }
        // Our generators are first in the signal path. Keep native effects
        // at the end so adding a native effect still returns its own row last.
        if let Some(rows) = status["inserts"].as_array_mut() {
            for (&id, d) in self.devices.iter().rev() {
                if rows.iter().any(|p| p["id"] == id) {
                    continue;
                }
                rows.insert(0,json!({"id":id,"track":d.track,"name":"Metronome","plugin_id":"Metronome",
                    "chain":"playback","state":d.settings,"bypassed":d.settings.bypassed,"stock":true,"instrument":false,
                    "available":true,"format":"Stock","native_editor":false,"latency_frames":0}));
            }
        }
        status
    }
    pub(crate) fn command(&mut self, q: &Value, mut backend: Value) -> Result<Value, String> {
        if q["op"] == "add" {
            if !matches!(q["track_kind"].as_str(), Some("audio" | "midi"))
                || !matches!(q["chain"].as_str(), None | Some("playback"))
            {
                return Err("Add the metronome to an audio or MIDI lane's playback chain".into());
            }
            let track = q["track"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Choose a metronome lane")?;
            if self.devices.values().any(|d| d.track == track) {
                return Err("This lane already has a metronome".into());
            }
            let rows = backend["inserts"]
                .as_array()
                .ok_or("Metronome unavailable")?;
            if backend["remote"] == true || rows.len() + self.devices.len() >= 256 {
                return Err("Cannot add a local insert here".into());
            }
            let free =
                |id: &u64| !self.devices.contains_key(id) && !rows.iter().any(|p| p["id"] == *id);
            let id = q["restore_id"]
                .as_u64()
                .or_else(|| (ID_BASE..=ID_BASE + 256).find(free))
                .filter(|id| *id >= ID_BASE && *id <= ID_BASE + 256 && free(id))
                .ok_or("Invalid metronome identity")?;
            backend["insert"] = json!(id);
            self.devices.insert(
                id,
                Device {
                    track: track.to_owned(),
                    ..Device::default()
                },
            );
        } else {
            let id = q["id"].as_u64().ok_or("Missing metronome identity")?;
            let d = self.devices.get_mut(&id).ok_or("Missing metronome")?;
            match q["op"].as_str() {
                Some("remove") => {
                    self.devices.remove(&id);
                }
                Some("bypass") => {
                    d.settings.bypassed = q["value"].as_bool().ok_or("Expected bypass state")?
                }
                Some("save") => {
                    return Ok(
                        json!({"state":serde_json::to_vec(&d.settings).map_err(|e|e.to_string())?}),
                    );
                }
                Some("restore") => {
                    let bytes: Vec<u8> =
                        serde_json::from_value(q["state"].clone()).map_err(|e| e.to_string())?;
                    let s: Settings = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    if !(MIN..=MAX).contains(&s.bpm) || !COUNTS.contains(&s.count) {
                        return Err("Invalid metronome settings".into());
                    }
                    d.settings = s;
                    d.taps.clear();
                }
                Some("stock_parameter") => match q["parameter"].as_str() {
                    Some("tap") => d.tap(Instant::now()),
                    Some("bpm") => {
                        d.settings.bpm = q["value"]
                            .as_f64()
                            .filter(|b| (MIN..=MAX).contains(b))
                            .ok_or("Tempo must be between 30 and 300 BPM")?;
                        d.taps.clear();
                    }
                    Some("count") => {
                        d.settings.count = q["value"]
                            .as_u64()
                            .and_then(|n| u8::try_from(n).ok())
                            .filter(|n| COUNTS.contains(n))
                            .ok_or("Invalid count-in length")?
                    }
                    _ => return Err("Unknown metronome parameter".into()),
                },
                _ => {
                    return Err(
                        "The metronome is a playback source and stays first in the lane".into(),
                    );
                }
            }
        }
        Ok(self.status(backend))
    }
    pub(crate) fn mix(
        &self,
        track: &str,
        pcm: &mut [[f32; 2]],
        rate: u32,
        at: impl Fn(usize) -> u64,
    ) {
        if let Some(d) = self
            .devices
            .values()
            .find(|d| d.track == track && !d.settings.bypassed)
        {
            let click = CountIn::new(d.settings.bpm, 0, rate, 1.);
            for (i, s) in pcm.iter_mut().enumerate() {
                let sound = click.sample(at(i) as i64 - self.origin as i64);
                s[0] += sound;
                s[1] += sound;
            }
        }
    }
}
impl super::document::State {
    pub(crate) fn start_clicks(
        &self,
        position: u64,
        rate: u32,
        recording: bool,
    ) -> Option<CountIn> {
        let mut bank = self.plugins.clicks.borrow_mut();
        bank.origin = position;
        if !recording || bank.devices.is_empty() {
            return None;
        }
        let solo = self
            .tracks
            .values()
            .any(|t| !matches!(t.kind.as_str(), "cc" | "cc3d" | "meter") && t.solo);
        // Multiple clicks may coexist. Only one can own a particular
        // count-in, chosen by the order of audible lanes.
        self.track_order.iter().find_map(|id| {
            let lane = &self.tracks[id];
            if lane.mute || (solo && !lane.solo) || lane.gain <= 0. {
                return None;
            }
            let s = bank.devices.values().find(|d| &d.track == id)?.settings;
            (!s.bypassed && s.count > 0)
                .then(|| CountIn::new(s.bpm, s.count, rate, lane.gain.min(2.)))
        })
    }
}

pub(crate) fn next_count(current: u64, reverse: bool) -> u8 {
    let i = COUNTS
        .iter()
        .position(|&n| n as u64 == current)
        .unwrap_or(0);
    COUNTS[(i + if reverse { COUNTS.len() - 1 } else { 1 }) % COUNTS.len()]
}
// Small insert views can have fewer horizontal pixels than BPM values.
// Keep one-BPM nudges independent from the absolute scrub position.
pub(crate) fn nudges(plot: [f64; 4], scale: f64) -> [(&'static str, [f64; 4], f64); 2] {
    let [x, y, w, _] = plot;
    let width = 26. * scale;
    [
        ("-", [x, y, width, width], -1.),
        ("+", [x + w - width, y, width, width], 1.),
    ]
}
pub(crate) fn tempo_request(id: u64, r: [f64; 4], scale: f64, p: [f64; 2]) -> Value {
    let plot = super::stock_eq::Controls::new(r, scale).plot;
    let bpm = (MIN + (MAX - MIN) * ((p[0] - plot[0]) / plot[2]).clamp(0., 1.)).round();
    json!({"op":"stock_parameter","id":id,"parameter":"bpm","value":bpm})
}
/// Reuse the stock readout, tick strip and two-button surface.
pub(crate) fn presentation(insert: &Value, r: [f64; 4], scale: f64) -> Value {
    let c = super::stock_eq::Controls::new(r, scale);
    let bpm = insert["state"]["bpm"].as_f64().unwrap_or(120.);
    let count = insert["state"]["count"].as_u64().unwrap_or(0);
    let count_label = if count == 0 {
        "COUNT OFF".into()
    } else {
        format!("COUNT {count}")
    };
    json!({"tuner":true,"gem_surface":true,"rect":r,"plot":c.plot,"slopes":c.slopes,"bypass":c.bypass,
       "remove":c.remove,"scale":scale,"bypassed":insert["bypassed"],"note":format!("{bpm:.1} BPM"),
       "note_size":20.,"valid":true,"reading":if count==0{"No count-in".into()}else{format!("{count} beats before record")},
       "position":(bpm-MIN)/(MAX-MIN)-0.5,"slope_labels":["TAP TEMPO",count_label],
       "title":"METRONOME","hint":"Drag BPM or tap. Click count to cycle"})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workstation::{document, playback};

    #[test]
    fn manual_taps_average_recent_intervals_and_reset_after_a_pause() {
        let mut d = Device::default();
        let start = Instant::now();
        for ms in [0, 610, 1200, 1800] {
            d.tap(start + std::time::Duration::from_millis(ms));
        }
        assert_eq!(d.settings.bpm, 100.);
        d.tap(start + std::time::Duration::from_millis(5000));
        d.tap(start + std::time::Duration::from_millis(5500));
        assert_eq!(d.settings.bpm, 120.);
    }

    #[test]
    fn click_is_local_to_audible_lane_offline_render_stays_clean() {
        let mut s = document::State::default();
        document::dispatch(
            &mut s,
            "PutTrack",
            &json!({"document_revision":0,"id":"a","name":"A","kind":"audio"}),
        )
        .unwrap();
        let status = s
            .plugins
            .command(&json!({"op":"add","stock":"Metronome","track":"a","track_kind":"audio"}))
            .unwrap();
        let id = status["inserts"][0]["id"].as_u64().unwrap();
        s.plugins
            .command(&json!({"op":"stock_parameter","id":id,"parameter":"bpm","value":137.}))
            .unwrap();
        s.plugins
            .command(&json!({"op":"stock_parameter","id":id,"parameter":"count","value":4}))
            .unwrap();
        assert!(s.start_clicks(10_000, 8000, false).is_none());
        let request =
            json!({"start_frame":10_000,"sample_rate":8000,"frames":128,"metronome_live":true});
        let heard = |s: &document::State, q: &Value| {
            playback::render(s, q).unwrap()["lsffr"]
                .as_array()
                .unwrap()
                .iter()
                .any(|frame| {
                    frame
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v.as_f64().unwrap().abs() > 0.001)
                })
        };
        assert!(heard(&s, &request));
        let mut bounce = request.clone();
        bounce["metronome_live"] = json!(false);
        assert!(!heard(&s, &bounce));
        assert_eq!(s.start_clicks(10_000, 8000, true).unwrap().frames, 14_015);
        s.tracks.get_mut("a").unwrap().mute = true;
        assert!(s.start_clicks(10_000, 8000, true).is_none());
        assert!(!heard(&s, &request));
        s.tracks.get_mut("a").unwrap().mute = false;
        s.plugins
            .command(&json!({"op":"bypass","id":id,"value":true}))
            .unwrap();
        assert!(s.start_clicks(10_000, 8000, true).is_none());
        assert!(!heard(&s, &request));
    }

    #[test]
    fn count_cancels_on_stop_and_does_not_resume_from_an_old_generation() {
        let (mut producer, mut device) = crate::audio::transport::prepare(8000).unwrap();
        producer.set_playing(true);
        producer.set_recording(true);
        producer
            .seek_with_count_in(4000, CountIn::new(110., 4, 8000, 1.))
            .unwrap();
        device.begin_block();
        assert!(device.counting_in());
        device.frame();
        device.end_block(1);
        producer.set_playing(false);
        producer.set_recording(false);
        producer.seek(4000).unwrap();
        device.begin_block();
        assert!(!device.counting_in());
        device.end_block(0);
        producer.set_playing(true);
        producer.seek(9000).unwrap();
        device.begin_block();
        assert!(!device.counting_in());
        assert_eq!(device.capture_position(), (9000, true));
    }
}
