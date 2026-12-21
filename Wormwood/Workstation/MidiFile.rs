//! Standard MIDI files are decoded on the same worker as audio imports.
//! Mirror has a clock per clip. Convert tempo changes through elapsed seconds
//! into the initial local tempo, leaving every pre-existing lane untouched.
use super::document::{self, State};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    io::Read,
    path::Path,
};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_NOTES: usize = super::limits::DOCUMENT_NOTES;

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (head, tail) = self.0.split_at_checked(n).ok_or("Truncated MIDI file")?;
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn data(&mut self) -> Result<u8, String> {
        let b = self.byte()?;
        if b >= 128 {
            return Err("Invalid MIDI data byte".into());
        }
        Ok(b)
    }
    fn word(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn chunk(&mut self, tag: &[u8; 4]) -> Result<Reader<'a>, String> {
        if self.take(4)? != tag {
            return Err("Invalid MIDI file chunk".into());
        }
        let bytes = u32::from_be_bytes(self.take(4)?.try_into().unwrap());
        Ok(Reader(self.take(bytes as usize)?))
    }
    fn var(&mut self) -> Result<u32, String> {
        let mut n = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            n = (n << 7) | u32::from(b & 127);
            if b < 128 {
                return Ok(n);
            }
        }
        Err("Invalid MIDI variable-length number".into())
    }
}

struct Note {
    channel: u8,
    pitch: u8,
    velocity: u8,
    on: u64,
    off: u64,
}
#[derive(Default)]
struct Track {
    name: String,
    end: u64,
    notes: Vec<Note>,
    modulation: Vec<(u64, u8, u8)>,
}
#[derive(Default)]
struct Song {
    tracks: Vec<Track>,
    tempos: BTreeMap<u64, u32>,
    meter: Option<(u8, u8)>,
    count: usize,
}
impl Song {
    fn track(&mut self, mut r: Reader<'_>) -> Result<(), String> {
        let mut result = Track::default();
        let mut running = None;
        let mut down: BTreeMap<(u8, u8), VecDeque<usize>> = BTreeMap::new();
        let mut pedal = [false; 16];
        let mut sustained: [Vec<usize>; 16] = std::array::from_fn(|_| vec![]);
        while !r.0.is_empty() {
            result.end += u64::from(r.var()?);
            let tick = result.end;
            let first = r.byte()?;
            let status = if first < 128 {
                running.ok_or("MIDI event lacks status")?
            } else {
                first
            };
            if status >= 0xf0 {
                running = None;
                match status {
                    0xff => {
                        let kind = r.byte()?;
                        let len = r.var()? as usize;
                        let bytes = r.take(len)?;
                        match (kind, bytes) {
                            (0x2f, []) => break,
                            (0x03, _) => {
                                result.name = String::from_utf8_lossy(&bytes[..bytes.len().min(96)])
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .take(24)
                                    .collect()
                            }
                            (0x51, [a, b, c]) => {
                                let tempo = u32::from_be_bytes([0, *a, *b, *c]);
                                if tempo == 0 || self.tempos.len() >= 65536 {
                                    return Err("Invalid or excessive MIDI tempo changes".into());
                                }
                                self.tempos.insert(tick, tempo);
                            }
                            (0x58, [n, p, ..]) if tick == 0 && (1..=32).contains(n) && *p <= 5 => {
                                self.meter = Some((*n, 1 << *p))
                            }
                            _ => {}
                        }
                    }
                    0xf0 | 0xf7 => {
                        let n = r.var()?;
                        r.take(n as usize)?;
                    }
                    _ => return Err("Unsupported system event in MIDI track".into()),
                }
                continue;
            }
            running = Some(status);
            let channel = status & 15;
            let ch = channel as usize;
            let op = status >> 4;
            let key = if first < 128 { first } else { r.data()? };
            let value = if matches!(op, 12 | 13) { 0 } else { r.data()? };
            match op {
                9 if value > 0 => {
                    self.count += 1;
                    if self.count > MAX_NOTES {
                        return Err("MIDI file exceeds the 65536-note document limit".into());
                    }
                    down.entry((channel, key))
                        .or_default()
                        .push_back(result.notes.len());
                    result.notes.push(Note {
                        channel,
                        pitch: key,
                        velocity: value,
                        on: tick,
                        off: 0,
                    });
                }
                8 | 9 => {
                    if let Some(index) = down.get_mut(&(channel, key)).and_then(VecDeque::pop_front)
                    {
                        if pedal[ch] {
                            sustained[ch].push(index);
                        } else {
                            result.notes[index].off = tick;
                        }
                    }
                }
                11 if key == 1 => {
                    if result.modulation.len() >= 65536 {
                        return Err("MIDI modulation exceeds 65536 events in one track".into());
                    }
                    result.modulation.push((tick, channel, value));
                }
                11 if key == 64 => {
                    pedal[ch] = value >= 64;
                    if !pedal[ch] {
                        for i in sustained[ch].drain(..) {
                            result.notes[i].off = tick;
                        }
                    }
                }
                _ => {}
            }
        }
        for i in down
            .into_values()
            .flatten()
            .chain(sustained.into_iter().flatten())
        {
            result.notes[i].off = result.end;
        }
        if !result.notes.is_empty() {
            self.tracks.push(result);
        }
        Ok(())
    }
    fn lanes(self, ppqn: u16) -> Result<Vec<Value>, String> {
        if self.count == 0 {
            return Err("No notes in MIDI file".into());
        }
        let bpm = (60_000_000. / f64::from(self.tempos[&0])).clamp(1., 1000.);
        let mut segments = Vec::new();
        let (mut last, mut beats, mut slope) = (0u64, 0., 0.);
        for (tick, tempo) in self.tempos {
            beats += (tick - last) as f64 * slope;
            slope = f64::from(tempo) / f64::from(ppqn) * bpm / 60_000_000.;
            segments.push((tick, beats, slope));
            last = tick;
        }
        let quarter = |t: u64| {
            let i = segments.partition_point(|p| p.0 <= t) - 1;
            let (tick, q, step) = segments[i];
            q + (t - tick) as f64 * step
        };
        let (n, d) = self.meter.unwrap_or((4, 4));
        let mut lanes = Vec::new();
        for (i, track) in self.tracks.into_iter().enumerate() {
            let mut channels: BTreeMap<u8, Vec<Value>> = BTreeMap::new();
            let mut duration = quarter(track.end);
            for (j, note) in track.notes.into_iter().enumerate() {
                let start = quarter(note.on);
                let length = (quarter(note.off.max(note.on + 1)) - start).max(1e-6);
                duration = duration.max(start + length);
                channels.entry(note.channel).or_default().push(json!({
                    "id":format!("note-{j}"),"quarter":start,"length_quarters":length,
                    "pitch":note.pitch,"velocity":f64::from(note.velocity)/127.
                }));
            }
            let multi = channels.len() > 1;
            for (channel, notes) in channels {
                let mut name = if track.name.trim().is_empty() {
                    format!("MIDI Lane {}", i + 1)
                } else {
                    track.name.clone()
                };
                if multi {
                    name.push_str(&format!(" Ch {}", channel + 1));
                }
                let modulation = track
                    .modulation
                    .iter()
                    .filter(|p| p.1 == channel)
                    .map(|&(t, _, value)| (quarter(t), value))
                    .collect::<Vec<_>>();
                lanes.push(json!({"name":name,"bpm":bpm,"length_quarters":duration,
                    "meter":{"numerator":n,"denominator":d},"modulation":modulation,"notes":notes}));
            }
        }
        Ok(lanes)
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let mut r = Reader(bytes);
    let mut header = r.chunk(b"MThd")?;
    let format = header.word()?;
    let tracks = header.word()?;
    let division = header.word()?;
    if format > 1 || tracks == 0 || tracks > 1024 || (format == 0 && tracks != 1) {
        return Err("Choose a format 0 or 1 Standard MIDI file".into());
    }
    if division == 0 || division >= 0x8000 {
        return Err("MIDI import needs a musical tick clock (PPQN)".into());
    }
    let mut song = Song::default();
    song.tempos.insert(0, 500000);
    for _ in 0..tracks {
        song.track(r.chunk(b"MTrk")?)?;
    }
    song.lanes(division)
}

pub(crate) fn load(path: &Path) -> Result<Vec<Value>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("MIDI file exceeds 16 MiB".into());
    }
    parse(&bytes)
}

// A MIDI import is one undoable change, even with multiple files/channels.
// Stage normal validated PutTrack/PutClip actions on a private document,
// committing only the four collections they append to.
pub(super) fn insert(state: &mut State, input: &Value) -> Result<Value, String> {
    let lanes = input["lanes"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("No MIDI lanes to import")?;
    if lanes.len() + state.tracks.len() > 64 {
        return Err("MIDI import exceeds the lane limit".into());
    }
    let mut trial = state.freeze_for_export();
    let mut first = None;
    for (i, lane) in lanes.iter().enumerate() {
        let mut ordinal = i;
        let (id, clip) = loop {
            let id = format!("smf-{}-{}", state.revision, ordinal);
            let clip = format!("{id}-clip");
            if !trial.tracks.contains_key(&id)
                && !trial.clips.contains_key(&clip)
                && !state.plugins.has_track(&id, false)
            {
                break (id, clip);
            }
            ordinal += 1;
        };
        let rev = trial.revision;
        document::dispatch_inner(
            &mut trial,
            "PutTrack",
            &json!({"document_revision":rev,
            "id":id,"name":lane["name"],"kind":"midi"}),
        )?;
        let start = input["start_seconds"]
            .as_f64()
            .ok_or("Missing MIDI import position")?;
        let bpm = lane["bpm"]
            .as_f64()
            .filter(|b| (1.0..=1000.).contains(b))
            .ok_or("Invalid MIDI tempo")?;
        let length = lane["length_quarters"]
            .as_f64()
            .ok_or("Missing MIDI duration")?;
        let notes = lane["notes"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= MAX_NOTES)
            .ok_or("Invalid MIDI note count")?;
        let wheel: Vec<(f64, u8)> = if lane["modulation"].is_null() {
            Vec::new()
        } else {
            serde_json::from_value(lane["modulation"].clone()).map_err(|_| "Invalid CC1 data")?
        };
        if wheel.windows(2).any(|p| p[0].0 > p[1].0)
            || wheel.iter().any(|&(q, v)| q < 0. || q > length || v > 127)
        {
            return Err("Invalid CC1 position".into());
        }
        // Split in elapsed time on a single lane. Keep chords together, and
        // let a held note ring across a boundary rather than retriggering it.
        let mut from = 0;
        while from < notes.len() {
            let mut to = (from + super::limits::CLIP_NOTES).min(notes.len());
            if to < notes.len() {
                while to > from && notes[to - 1]["quarter"] == notes[to]["quarter"] {
                    to -= 1;
                }
                if to == from {
                    return Err("Too many simultaneous notes for one piano roll".into());
                }
            }
            let base = if from == 0 {
                0.
            } else {
                notes[from]["quarter"]
                    .as_f64()
                    .ok_or("Missing MIDI start")?
            };
            let next = if to == notes.len() {
                length
            } else {
                notes[to]["quarter"].as_f64().ok_or("Missing MIDI start")?
            };
            let mut end = next;
            let mut part = notes[from..to].to_vec();
            for note in &mut part {
                let q = note["quarter"].as_f64().ok_or("Missing MIDI position")?;
                let stop = q + note["length_quarters"]
                    .as_f64()
                    .ok_or("Missing MIDI length")?;
                if stop > length + 1e-9 {
                    return Err("MIDI note exceeds track duration".into());
                }
                end = end.max(stop);
                note["quarter"] = json!(q - base);
            }
            let left = wheel.partition_point(|p| p.0 < base);
            let mut local = Vec::new();
            if left > 0 && wheel.get(left).is_none_or(|p| p.0 > base) {
                local.push((0., wheel[left - 1].1));
            }
            local.extend(
                wheel[left..]
                    .iter()
                    .take_while(|p| p.0 <= end)
                    .map(|p| (p.0 - base, p.1)),
            );
            let key = if from == 0 {
                clip.clone()
            } else {
                format!("{clip}-{from}")
            };
            if trial.clips.contains_key(&key) || trial.audio_playlists.contains(&key) {
                return Err("MIDI clip ID already in use".into());
            }
            let rev = trial.revision;
            document::dispatch_inner(
                &mut trial,
                "PutClip",
                &json!({
                    "document_revision":rev,"id":key,"track":id,"kind":"midi","start_seconds":start+base*60./bpm,
                    "bpm":bpm,"modulation":local,"notes":part,"length_quarters":end-base,"meter":lane["meter"]
                }),
            )?;
            from = to;
        }
        first.get_or_insert(clip);
    }
    std::mem::swap(&mut state.tracks, &mut trial.tracks);
    std::mem::swap(&mut state.track_order, &mut trial.track_order);
    std::mem::swap(&mut state.clips, &mut trial.clips);
    std::mem::swap(&mut state.clip_order, &mut trial.clip_order);
    let mut result = state.changed();
    result["first_clip"] = json!(first);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(tracks: &[&[u8]]) -> Vec<u8> {
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60".to_vec();
        bytes[9] = if tracks.len() > 1 { 1 } else { 0 };
        bytes[11] = tracks.len() as u8;
        for track in tracks {
            bytes.extend(b"MTrk");
            bytes.extend(&(track.len() as u32).to_be_bytes());
            bytes.extend(*track);
        }
        bytes
    }
    #[test]
    fn import_running_status_sustain_and_velocity_zero_release() {
        let bytes = file(&[&[
            0, 0x90, 60, 100, 0, 64, 127, 0, 0xb0, 64, 127, 0, 1, 79, 48, 0x90, 60, 0, 0, 64, 0,
            48, 0xb0, 64, 0, 0, 0xff, 47, 0,
        ]]);
        let lanes = parse(&bytes).unwrap();
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0]["notes"][1]["velocity"], 1.);
        assert_eq!(lanes[0]["modulation"], json!([[0., 79]]));
        assert_eq!(lanes[0]["notes"][0]["length_quarters"], 1.);
        for n in 0..bytes.len() {
            assert!(parse(&bytes[..n]).is_err());
        }
    }
    #[test]
    fn tempo_map_and_split_channels_are_one_undoable_import() {
        let bytes = file(&[
            &[
                0, 0xff, 0x58, 4, 3, 2, 24, 8, 96, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 0, 0xff, 47, 0,
            ],
            &[
                0, 0x91, 60, 80, 96, 0x90, 62, 70, 96, 0x81, 60, 0, 0, 0x80, 62, 0, 0, 0xff, 47, 0,
            ],
        ]);
        let lanes = parse(&bytes).unwrap();
        assert_eq!(lanes.len(), 2);
        assert_eq!(lanes[0]["meter"]["numerator"], 3);
        assert_eq!(lanes[1]["notes"][0]["length_quarters"], 3.);
        let mut d = State::default();
        let mut input = json!({"document_revision":0,"lanes":lanes,"start_seconds":7.});
        input["lanes"][1]["notes"][0]["pitch"] = json!(200);
        assert!(document::dispatch(&mut d, "ImportMidi", &input).is_err());
        assert!(d.clips.is_empty() && d.tracks.is_empty() && d.revision == 0);
        input["lanes"][1]["notes"][0]["pitch"] = json!(60);
        document::dispatch(&mut d, "ImportMidi", &input).unwrap();
        assert_eq!(d.track_order.len(), 2);
        assert!(d.clips.values().all(|c| c.start == 7.));
        document::dispatch(&mut d, "Undo", &json!({"document_revision":1})).unwrap();
        assert!(d.tracks.is_empty() && d.clips.is_empty());
    }
    #[test]
    fn long_track_preserves_chords_tails_and_controller_at_boundary() {
        let mut s = State::default();
        let mut notes:Vec<_>=(0..2050).map(|i|json!({"id":format!("n{i}"),"quarter":i as f64,"length_quarters":0.5,"pitch":63,"velocity":0.8})).collect();
        notes[2046]["length_quarters"] = json!(1.25);
        notes[2048]["quarter"] = json!(2047.);
        notes[2048]["pitch"] = json!(70);
        let lane = json!({"name":"Long","bpm":120.,"meter":{"numerator":4,"denominator":4},"length_quarters":2050.,"modulation":[[22.,101],[2049.,79]],"notes":notes});
        insert(&mut s, &json!({"lanes":[lane],"start_seconds":3.})).unwrap();
        assert_eq!(s.tracks.len(), 1);
        assert_eq!(s.clips.len(), 2);
        let a = &s.clips[&s.clip_order[0]];
        let b = &s.clips[&s.clip_order[1]];
        assert_eq!(a.note_count(), 2047);
        assert_eq!(a.duration(), 2047.25 * 0.5);
        assert_eq!(b.start, 3. + 2047. * 0.5);
        let document::Content::Midi {
            modulation, notes, ..
        } = &b.content
        else {
            panic!()
        };
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].quarter, notes[1].quarter);
        assert_eq!(modulation, &[(0., 101), (2., 79)]);
    }
    #[test]
    fn reject_invalid_status_unbounded_lengths_and_smpte() {
        for t in [
            &[0u8, 1, 1][..],
            &[0, 0xff, 0, 0xff, 0xff, 0xff, 0xff],
            &[0, 0x90, 255, 100],
        ] {
            assert!(parse(&file(&[t])).is_err());
        }
        let mut bytes = file(&[&[0, 0x90, 60, 80, 96, 0x80, 60, 0]]);
        bytes[12] = 255;
        assert!(parse(&bytes).is_err());
    }
}
