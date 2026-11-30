//! Cardinal's actual computer-keyboard/preview sender. Only the application
//! thread calls this; the existing EnvironmentAudioSystem timestamps events.
use serde_json::{Value, json};
use std::collections::BTreeMap;
/// GLFW key codes paired with Cardinal's exact base pitches (A=C3).
pub(crate) const KEY_MAP: [(i32, u8); 22] = [
    (280, 47),
    (65, 48),
    (87, 49),
    (83, 50),
    (69, 51),
    (68, 52),
    (70, 53),
    (84, 54),
    (71, 55),
    (89, 56),
    (72, 57),
    (85, 58),
    (74, 59),
    (75, 60),
    (79, 61),
    (76, 62),
    (80, 63),
    (59, 64),
    (39, 65),
    (93, 66),
    (257, 67),
    (92, 68),
];
/// Columns follow the prototype's circle-of-fifths root order.
/// Top row major, home row minor, bottom row seventh (third + flat seventh).
pub(crate) const CHORD_KEYS: [i32; 28] = [
    81, 87, 69, 82, 84, 89, 85, 73, 79, 65, 83, 68, 70, 71, 72, 74, 75, 76, 90, 88, 67, 86, 66, 78,
    77, 46, 47, 80, // P also plays B major, completing the letter-key surface.
];
const CHORD_ROOTS: [u8; 9] = [63, 58, 65, 60, 55, 62, 57, 64, 59];

/// Fixed performance velocity; computer keys never sample a microphone.
const KEY_VELOCITY: f64 = 0.80;
#[derive(Clone, Default)]
pub(crate) struct Keys {
    pub down: [bool; 22],
    pub chords: [bool; 28],
    release_ms: [Option<f64>; 22],
    pub octave: [bool; 2],
    pub focused: bool,
    pub cancelled: bool,
    pub modifier: bool,
}
impl Keys {
    pub fn parse(editor: &Value) -> Self {
        let v = &editor["computer_midi"];
        Self {
            down: std::array::from_fn(|i| v["keys"][i] == true),
            chords: std::array::from_fn(|i| v["chords"][i] == true),
            release_ms: std::array::from_fn(|i| {
                v["release_ms"][i]
                    .as_f64()
                    .filter(|ms| (0.0..=250.0).contains(ms))
            }),
            octave: std::array::from_fn(|i| v["octave"][i] == true),
            focused: editor["focused"] != false,
            cancelled: v["cancelled"] == true,
            modifier: editor["command"] == true || editor["alt"] == true,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Event {
    pub track: String,
    pub pitch: u8,
    pub velocity: f64,
    pub preview: bool,
}
impl Event {
    pub fn request(&self) -> Value {
        json!({"track":self.track,"pitch":self.pitch,"velocity":self.velocity,"source":if self.preview{"preview"}else{"keyboard"}})
    }
}
type Key = (String, u8, bool);
pub(crate) struct Sender {
    enabled: bool,
    pub chord_mode: bool,
    chord_down: [bool; 28],
    chord_attack: [f64; 28],
    octave: i8,
    was_down: [bool; 22],
    was_octave: [bool; 2],
    attack: [f64; 22],
    remembered: Option<String>,
    desired: BTreeMap<Key, f64>,
    delivered: BTreeMap<Key, f64>,
    pub preview_enabled: bool,
    release_ms: BTreeMap<u8, f64>,
}
impl Default for Sender {
    fn default() -> Self {
        Self {
            enabled: false,
            chord_mode: false,
            chord_down: [false; 28],
            chord_attack: [0.; 28],
            octave: 0,
            was_down: [false; 22],
            was_octave: [false; 2],
            attack: [0.; 22],
            remembered: None,
            desired: BTreeMap::new(),
            delivered: BTreeMap::new(),
            preview_enabled: true,
            release_ms: BTreeMap::new(),
        }
    }
}
impl Sender {
    pub fn octave(&self) -> i8 {
        self.octave
    }
    pub fn choose_mode(&mut self, chord: bool) {
        if self.chord_mode != chord {
            self.release_all();
        }
        self.enabled = true;
        self.chord_mode = chord;
    }
    pub fn cycle_mode(&mut self) {
        self.release_all();
        if !self.enabled {
            self.enabled = true;
            self.chord_mode = false;
        } else if !self.chord_mode {
            self.chord_mode = true;
        } else {
            self.enabled = false;
            self.chord_mode = false;
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, v: bool) {
        self.enabled = v;
        if !v {
            self.desired.retain(|(_, _, preview), _| *preview);
            self.attack = [0.; 22];
        }
    }
    pub fn release_all(&mut self) {
        self.release_ms.clear();
        self.desired.clear();
        self.attack = [0.; 22];
        self.chord_attack = [0.; 28];
    }
    pub fn status(&self) -> Value {
        json!({"enabled":self.enabled,"mode":if self.chord_mode {"chords"} else {"piano"},"octave":self.octave,"selected_midi_track":self.remembered,"sounding_notes":self.delivered.len(),"pending_events":self.events().len(),"preview_enabled":self.preview_enabled})
    }
    pub fn target(
        &mut self,
        snapshot: &Value,
        selected: Option<&str>,
        piano: Option<&str>,
    ) -> Option<String> {
        let valid = |id: &str| {
            snapshot["tracks"]
                .as_array()
                .is_some_and(|t| t.iter().any(|t| t["id"] == id && t["kind"] == "midi"))
        };
        if let Some(id) = selected.filter(|id| valid(id)) {
            self.remembered = Some(id.into());
        }
        if self.remembered.as_deref().is_some_and(|id| !valid(id)) {
            self.remembered = None;
        }
        piano
            .filter(|id| valid(id))
            .map(str::to_owned)
            .or_else(|| self.remembered.clone())
    }
    pub fn update(
        &mut self,
        keys: &Keys,
        target: Option<&str>,
        blocked: bool,
        _dt: f64,
        preview: Option<(&str, u8, f64)>,
    ) {
        self.desired.clear();
        self.release_ms.clear();
        let unavailable = blocked || !keys.focused || keys.cancelled;
        let keyboard_blocked = unavailable || !self.enabled || keys.modifier;
        if self.chord_mode {
            if !keyboard_blocked {
                if let Some(target) = target {
                    for i in 0..CHORD_KEYS.len() {
                        if keys.chords[i] {
                            if !self.chord_down[i] {
                                self.chord_attack[i] = KEY_VELOCITY;
                            }
                            let chord = if i == 27 { 8 } else { i };
                            let root = CHORD_ROOTS[chord % 9];
                            let third = if chord / 9 == 1 { 3 } else { 4 };
                            let last = if chord / 9 == 2 { 10 } else { 7 };
                            for pitch in [root, root + third, root + last] {
                                let value = self
                                    .desired
                                    .entry((target.into(), pitch, false))
                                    .or_insert(0f64);
                                *value = value.max(self.chord_attack[i]);
                            }
                        } else {
                            self.chord_attack[i] = 0.;
                        }
                    }
                }
            } else {
                self.chord_attack = [0.; 28];
            }
            self.chord_down = keys.chords;
        }
        if keyboard_blocked || self.chord_mode {
            self.was_down = keys.down;
            self.was_octave = keys.octave;
            self.attack = [0.; 22];
        } else {
            for (index, (_, base)) in KEY_MAP.iter().enumerate() {
                if self.was_down[index] && !keys.down[index] {
                    if let Some(ms) = keys.release_ms[index] {
                        let pitch = (*base as i16 + self.octave as i16 * 12).clamp(0, 127) as u8;
                        self.release_ms.insert(pitch, ms);
                    }
                }
            }
            if keys.octave[0] && !self.was_octave[0] {
                self.octave = (self.octave - 1).max(-3);
            }
            if keys.octave[1] && !self.was_octave[1] {
                self.octave = (self.octave + 1).min(4);
            }
            self.was_octave = keys.octave;
            if let Some(target) = target {
                for (i, (_, base)) in KEY_MAP.iter().enumerate() {
                    if keys.down[i] {
                        if !self.was_down[i] {
                            self.attack[i] = KEY_VELOCITY;
                        }
                        let pitch = (*base as i16 + self.octave as i16 * 12).clamp(0, 127) as u8;
                        let v = self
                            .desired
                            .entry((target.into(), pitch, false))
                            .or_insert(0f64);
                        *v = v.max(self.attack[i]);
                    } else {
                        self.attack[i] = 0.;
                    }
                    self.was_down[i] = keys.down[i];
                }
            }
        }
        if !unavailable && self.preview_enabled {
            if let Some((target, pitch, v)) = preview {
                if v.is_finite() && v > 0. {
                    self.desired
                        .insert((target.into(), pitch, true), v.clamp(1. / 127., 1.));
                }
            }
        }
        self.desired.retain(|_, v| *v > 0.);
        // A shared chord tone stays held until its final key is released.
        // Different attack velocities must not retrigger that sustained note.
        if self.chord_mode {
            for (key, value) in &mut self.desired {
                if !key.2 {
                    if let Some(delivered) = self.delivered.get(key) {
                        *value = *delivered;
                    }
                }
            }
        }
    }
    /// Offs precede ons. Only acknowledge a successfully queued native event;
    /// failure leaves it pending so a release cannot be silently forgotten.
    pub fn events(&self) -> Vec<Event> {
        let mut events = Vec::new();
        for (key, value) in &self.delivered {
            if self.desired.get(key) != Some(value) {
                events.push(Event {
                    track: key.0.clone(),
                    pitch: key.1,
                    preview: key.2,
                    velocity: 0.,
                });
            }
        }
        for (key, value) in &self.desired {
            if self.delivered.get(key) != Some(value) {
                events.push(Event {
                    track: key.0.clone(),
                    pitch: key.1,
                    preview: key.2,
                    velocity: *value,
                });
            }
        }
        events
    }
    pub fn browser_release_ms(&self, event: &Event) -> Option<f64> {
        if event.preview || event.velocity != 0. {
            return None;
        }
        self.release_ms.get(&event.pitch).copied()
    }
    pub fn acknowledge(&mut self, e: &Event) {
        let key = (e.track.clone(), e.pitch, e.preview);
        if e.velocity > 0. {
            self.delivered.insert(key, e.velocity);
        } else {
            self.delivered.remove(&key);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn keys(index: usize) -> Keys {
        let mut k = Keys {
            focused: true,
            ..Default::default()
        };
        k.down[index] = true;
        k
    }
    fn send(s: &mut Sender) -> Vec<Event> {
        let e = s.events();
        for v in &e {
            s.acknowledge(v);
        }
        e
    }
    #[test]
    fn original_22_key_mapping_and_fallback_velocity() {
        assert_eq!(
            KEY_MAP.map(|v| v.1),
            [
                47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67,
                68
            ]
        );
        let mut s = Sender::default();
        s.set_enabled(true);
        s.update(&keys(1), Some("m"), false, 0.016, None);
        let e = send(&mut s);
        assert_eq!((e[0].pitch, e[0].velocity), (48, 0.8));
        s.update(&keys(1), Some("m"), false, 0.016, None);
        assert!(s.events().is_empty());
    }
    #[test]
    fn octave_switch_releases_then_retargets_held_note_and_is_clamped() {
        let mut s = Sender::default();
        s.set_enabled(true);
        let mut k = keys(1);
        s.update(&k, Some("a"), false, 0., None);
        send(&mut s);
        k.octave[1] = true;
        s.update(&k, Some("a"), false, 0., None);
        let e = send(&mut s);
        assert_eq!(
            e.iter().map(|e| (e.pitch, e.velocity)).collect::<Vec<_>>(),
            [(48, 0.), (60, 0.8)]
        );
        for _ in 0..10 {
            k.octave[1] = false;
            s.update(&k, Some("a"), false, 0., None);
            k.octave[1] = true;
            s.update(&k, Some("a"), false, 0., None);
        }
        assert_eq!(s.octave, 4);
    }
    #[test]
    fn focus_modifier_disable_and_target_changes_release_without_retrigger() {
        let mut s = Sender::default();
        s.set_enabled(true);
        let mut k = keys(1);
        s.update(&k, Some("a"), false, 0., None);
        send(&mut s);
        s.update(&k, Some("b"), false, 0., None);
        let e = send(&mut s);
        assert_eq!(
            (e[0].track.as_str(), e[0].velocity, e[1].track.as_str()),
            ("a", 0., "b")
        );
        k.modifier = true;
        s.update(&k, Some("b"), false, 0., None);
        assert_eq!(send(&mut s)[0].velocity, 0.);
        k.modifier = false;
        s.update(&k, Some("b"), false, 0., None);
        assert!(s.events().is_empty());
        k.down[1] = false;
        s.update(&k, Some("b"), false, 0., None);
        k.down[1] = true;
        s.update(&k, Some("b"), false, 0., None);
        send(&mut s);
        s.set_enabled(false);
        assert_eq!(send(&mut s)[0].velocity, 0.);
    }
    #[test]
    fn release_retry_and_preview_are_independent_of_keyboard_enable() {
        let mut s = Sender::default();
        s.update(
            &Keys {
                focused: true,
                ..Default::default()
            },
            None,
            false,
            0.,
            Some(("m", 60, 0.4)),
        );
        let on = send(&mut s);
        assert!(on[0].preview);
        s.release_all();
        let off = s.events();
        assert_eq!(s.events(), off);
        s.acknowledge(&off[0]);
        assert!(s.events().is_empty());
    }
    #[test]
    fn target_priority_uses_open_roll_then_selected_then_remembered() {
        let mut s = Sender::default();
        let doc = json!({"tracks":[{"id":"a","kind":"audio"},{"id":"m","kind":"midi"},{"id":"p","kind":"midi"}]});
        assert_eq!(s.target(&doc, Some("m"), Some("p")), Some("p".into()));
        assert_eq!(s.target(&doc, Some("a"), None), Some("m".into()));
    }
}
