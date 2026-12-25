//! MIDI 1.0 omni input. Track choice belongs to the DAW, independently
//! of whether the computer keyboard is reserved for shortcuts.
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
#[cfg(any(test, target_os = "macos"))]
#[path = "MidiDecode.rs"]
mod decoder;
#[cfg(target_os = "macos")]
use decoder::decode;
#[cfg(target_os = "macos")]
#[path = "../Platform/CoreMidi.rs"]
mod native;

#[cfg(target_os="macos")]
pub(crate) const AVAILABLE:bool=true;
#[cfg(not(target_os="macos"))]
pub(crate) const AVAILABLE:bool=false;

#[derive(Default)]
pub(crate) struct Input {
    pub status: String,
    pub last: String,
    pub error: Option<String>,
    pub learn: Option<usize>,
    pub mapping: [Option<u8>; 3],
    path: Option<PathBuf>,
    target: Option<String>,
    held: BTreeSet<(u8, u8)>,
    pedal: bool,
    wheel: u8,
    open: bool,
    reset: bool,
}
#[derive(Default)]
pub(crate) struct Batch {
    pub notes: Vec<Value>,
    pub mix: Option<Value>,
}
impl Input {
    pub fn load(&mut self, path: Option<&Path>) {
        self.path = path.map(|p| p.with_file_name("midi-controls.json"));
        self.mapping = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or([Some(7), None, None]);
    }
    fn save(&mut self) {
        self.error = (|| -> Result<(), String> {
            let path = self.path.as_ref().ok_or("MIDI preferences unavailable")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let tmp = path.with_extension(format!("{}.tmp", crate::platform_runtime::process_id()));
            std::fs::write(&tmp, serde_json::to_vec(&self.mapping).unwrap())
                .and_then(|_| std::fs::rename(tmp, path))
                .map_err(|e| e.to_string())
        })()
        .err();
    }
    pub fn clear(&mut self, i: usize) {
        self.learn = None;
        self.mapping[i] = None;
        self.save();
    }
    pub fn panic(&mut self) {
        self.reset = true;
        self.learn = None;
    }
    fn release(&mut self, out: &mut Vec<Value>) {
        if let Some(id) = &self.target {
            if self.pedal {
                out.push(json!({"track":id,"controller":64,"value":0}));
            }
            if self.wheel != 0 {
                out.push(json!({"track":id,"controller":1,"value":0}));
            }
            for pitch in self.held.iter().map(|&(_, p)| p).collect::<BTreeSet<_>>() {
                out.push(json!({"track":id,"pitch":pitch,"velocity":0.}));
            }
        }
        self.held.clear();
        self.pedal = false;
        self.wheel = 0;
    }
    pub fn close(&mut self) -> Vec<Value> {
        let mut out = vec![];
        self.release(&mut out);
        self.target = None;
        self.open = false;
        self.learn = None;
        out
    }
    pub fn poll(&mut self, target: Option<&str>) -> Batch {
        #[cfg(target_os = "macos")]
        {
            let mut packets = vec![];
            let lost = native::poll(&mut self.status, &mut packets);
            if lost || !self.open || self.reset {
                packets.clear();
                self.reset = true;
            }
            self.open = true;
            self.process(target, &packets)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = target;
            Batch::default()
        }
    }
    fn process(&mut self, target: Option<&str>, packets: &[[u8; 3]]) -> Batch {
        let mut out = Batch::default();
        if self.target.as_deref() != target || self.reset {
            self.release(&mut out.notes);
            self.target = target.map(str::to_owned);
            self.reset = false;
        }
        for &[s, key, v] in packets {
            let ch = s & 15;
            let kind = s >> 4;
            self.last = format!(
                "Channel {}    {} {}    Value {}",
                ch + 1,
                match kind {
                    8 => "Note off",
                    9 if v == 0 => "Note off",
                    9 => "Note on",
                    11 => "CC",
                    _ => "Bend",
                },
                key,
                v
            );
            if kind == 11 {
                if matches!(key, 120 | 123) {
                    self.release(&mut out.notes);
                    continue;
                }
                if key == 121 {
                    self.release(&mut out.notes);
                    continue;
                }
                if let Some(i) = self.learn.filter(|_| key < 120 && !matches!(key, 1 | 64)) {
                    for m in &mut self.mapping {
                        if *m == Some(key) {
                            *m = None;
                        }
                    }
                    self.mapping[i] = Some(key);
                    self.learn = None;
                    self.save();
                    continue;
                }
            }
            let Some(id) = target else { continue };
            match kind {
                8 | 9 => {
                    let on = kind == 9 && v > 0;
                    if on {
                        self.held.insert((ch, key));
                    } else if !self.held.remove(&(ch, key))
                        || self.held.iter().any(|&(_, p)| p == key)
                    {
                        continue;
                    }
                    out.notes.push(
                        json!({"track":id,"pitch":key,"velocity":if on{v as f64/127.}else{0.}}),
                    );
                }
                11 if matches!(key, 1 | 64) => {
                    if key == 64 {
                        self.pedal = v >= 64;
                    } else {
                        self.wheel = v;
                    }
                    out.notes
                        .push(json!({"track":id,"controller":key,"value":v}));
                }
                11 => {
                    if let Some(i) = self.mapping.iter().position(|m| *m == Some(key)) {
                        let patch = out.mix.get_or_insert_with(|| json!({"id":id}));
                        if i == 0 {
                            patch["gain"] =
                                json!(super::bottom_panel::fader_to_gain(v as f64 / 127.));
                        } else {
                            let (name, other) = if i == 1 {
                                ("mute", "solo")
                            } else {
                                ("solo", "mute")
                            };
                            patch[name] = json!(v >= 64);
                            if v >= 64 {
                                patch[other] = json!(false);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_midi_play_release_and_switch() {
        let mut p = Input::default();
        let mut msgs = vec![];
        decoder::decode(
            &[
                0x92, 60, 0xf8, 100, 61, 90, 60, 0, 0xb2, 64, 127, 1, 50, 0x82, 77,
            ],
            |m| msgs.push(m),
        );
        let a = p.process(Some("a"), &msgs);
        assert_eq!(a.notes.len(), 5);
        assert_eq!(a.notes[0]["velocity"], 100. / 127.);
        assert_eq!(a.notes[2]["velocity"], 0.);
        let b = p.process(Some("b"), &[[0x82, 61, 32]]);
        assert_eq!(b.notes.len(), 3);
        assert_eq!(b.notes[0]["controller"], 64);
        assert_eq!(b.notes[2]["track"], "a");
        assert!(p.process(None, &msgs).notes.is_empty());
    }
    #[test]
    fn external_midi_mapping_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "mirror-midi-{}",
            crate::platform_runtime::process_id()
        ));
        let path = dir.join("settings.json");
        let mut p = Input::default();
        p.load(Some(&path));
        p.learn = Some(2);
        p.process(None, &[[0xbb, 23, 55]]);
        let mut restored = Input::default();
        restored.load(Some(&path));
        assert_eq!(restored.mapping[2], Some(23));
        restored.clear(2);
        p.load(Some(&path));
        assert_eq!(p.mapping[2], None);
        std::fs::remove_file(dir.join("midi-controls.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn external_midi_learn_and_panic() {
        let mut p = Input::default();
        p.load(None);
        p.learn = Some(1);
        let a = p.process(
            Some("x"),
            &[
                [0xb0, 64, 127],
                [0xb0, 22, 0],
                [0xb0, 22, 127],
                [0xb0, 7, 0],
                [0x90, 60, 100],
                [0xb0, 123, 0],
            ],
        );
        let mix = a.mix.unwrap();
        assert_eq!(mix["gain"], 0.);
        assert_eq!(mix["mute"], true);
        assert_eq!(a.notes.last().unwrap()["velocity"], 0.);
        assert!(p.close().is_empty());
    }
}
