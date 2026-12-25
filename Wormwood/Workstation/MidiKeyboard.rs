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
/// Full typing surface, ascending left-to-right from the bottom row upward.
/// C2..C#6: 50 distinct semitones. Caps Lock/modifiers/space are not notes.
pub(crate) const FULL_KEYS: [i32;50] = [
 90,88,67,86,66,78,77,44,46,47,
 65,83,68,70,71,72,74,75,76,59,39,257,
 258,81,87,69,82,84,89,85,73,79,80,91,93,92,
 96,49,50,51,52,53,54,55,56,57,48,45,61,259,
];
pub(crate) const FULL_LABELS: [&str;50] = [
 "Z","X","C","V","B","N","M",",",".","/",
 "A","S","D","F","G","H","J","K","L",";","'","ENTER",
 "TAB","Q","W","E","R","T","Y","U","I","O","P","[","]","\\",
 "`","1","2","3","4","5","6","7","8","9","0","-","=","BACK",
];
/// Keep pointing/playing live while mapped typing keys cannot edit the DAW.
pub(crate) fn performance_editor(raw:&Value)->Value{
 let mut editor=raw.clone();
 if let Some(fields)=editor.as_object_mut(){fields.retain(|key,_|matches!(key.as_str(),
  "computer_midi"|"pointer"|"left"|"right"|"wheel"|"focused"|"transport_pointer_events"|"transport_pointer_cancelled"|"escape"|"command"|"alt"|"shift"|"sfx_key_press"));}
 editor
}
/// Columns follow the prototype's circle-of-fifths root order.
/// Top row major, home row minor, bottom row seventh (third + flat seventh).
pub(crate) const CHORD_KEYS: [i32; 28] = [
    81, 87, 69, 82, 84, 89, 85, 73, 79, 65, 83, 68, 70, 71, 72, 74, 75, 76, 90, 88, 67, 86, 66, 78,
    77, 46, 47, 80, // P also plays B major, completing the letter-key surface.
];
const CHORD_ROOTS: [u8; 9] = [63, 58, 65, 60, 55, 62, 57, 64, 59];

/// Fixed performance velocity; computer keys never sample a microphone.
const KEY_VELOCITY: f64 = 0.80;
#[derive(Clone)]
pub(crate) struct Keys {
    pub down: [bool; 22],
    pub full: [bool;50],
    pub chords: [bool; 28],
    release_ms: [Option<f64>; 22],
    pub octave: [bool; 2],
    pub focused: bool,
    pub cancelled: bool,
    pub modifier: bool,
}
impl Default for Keys {
 fn default()->Self{Self{down:[false;22],full:[false;50],chords:[false;28],release_ms:[None;22],octave:[false;2],focused:false,cancelled:false,modifier:false}}
}
impl Keys {
    pub fn parse(editor: &Value) -> Self {
        let v = &editor["computer_midi"];
        Self {
            full: std::array::from_fn(|i| v["full"][i] == true),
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
    pub input_allowed: bool,
    pub chord_mode: bool,
    pub full_mode: bool,
    full_down: [bool;50],
    full_attack: [f64;50],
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
    pub sustain: bool,
    pub modulation: u8,
    controller_target: Option<String>,
    controller_sent: BTreeMap<(String,u8),u8>,
    release_ms: BTreeMap<u8, f64>,
}
impl Default for Sender {
    fn default() -> Self {
        Self {
            enabled: false,
            input_allowed: true,
            chord_mode: false,
            full_mode:false,full_down:[false;50],full_attack:[0.;50],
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
            sustain: false,
            modulation: 0,
            controller_target: None,
            controller_sent: BTreeMap::new(),
            release_ms: BTreeMap::new(),
        }
    }
}
impl Sender {
    pub fn octave(&self) -> i8 {
        self.octave
    }
    pub fn choose_mode(&mut self, chord: bool) {
        if self.chord_mode != chord || self.full_mode {
            self.release_all();
        }
        self.enabled = true;
        self.chord_mode = chord;
        self.full_mode = false;
    }
    pub fn choose_full(&mut self) {
        self.release_all();self.full_mode=true;self.chord_mode=false;
        self.full_down=[false;50];self.octave=self.octave.clamp(-3,3);self.enabled=true;
    }
    pub fn shift_full_octave(&mut self,delta:i8){self.release_all();self.full_down=[false;50];self.octave=(self.octave+delta).clamp(-3,3);}
    pub fn capture_typing(&self)->bool{self.enabled && self.full_mode}
    pub fn cycle_mode(&mut self) {
        self.full_mode=false;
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
    pub fn allow_input(&mut self, allowed: bool) {
        self.input_allowed = allowed;
        self.set_enabled(allowed && self.remembered.is_some());
    }
    pub fn set_enabled(&mut self, v: bool) {
        self.enabled = v;
        if !v {
            self.reset_controllers();
            self.desired.retain(|(_, _, preview), _| *preview);
            self.attack = [0.; 22];
            self.full_attack=[0.;50];
        }
    }
    pub fn reset_controllers(&mut self) {
        self.sustain=false;
        self.modulation=0;
        self.controller_target=None;
    }
    pub fn release_all(&mut self) {
        self.reset_controllers();
        self.release_ms.clear();
        self.desired.clear();
        self.attack = [0.; 22];
        self.chord_attack = [0.; 28];
        self.full_attack=[0.;50];
    }
    pub fn status(&self) -> Value {
        json!({"enabled":self.enabled,"input_allowed":self.input_allowed,"mode":if self.full_mode {"qwerty"} else if self.chord_mode {"chords"} else {"piano"},"octave":self.octave,"selected_midi_track":self.remembered,"sounding_notes":self.delivered.len(),"pending_events":self.events().len(),"preview_enabled":self.preview_enabled})
    }
    pub fn target(
        &mut self,
        snapshot: &Value,
        selected: Option<&str>,
        piano: Option<&str>,
    ) -> Option<String> {
        let tracks = snapshot["tracks"].as_array().map(Vec::as_slice).unwrap_or_default();
        let armed = |t: &&Value| t["kind"] == "midi" && matches!(t["arm_mode"].as_u64(), Some(1 | 2));
        let valid = |id: &&str| tracks.iter().filter(armed).any(|t| t["id"] == *id);
        let target = selected.filter(valid)
            .or_else(|| piano.filter(valid))
            .or_else(|| self.remembered.as_deref().filter(valid))
            .or_else(|| tracks.iter().find(armed)?.get("id")?.as_str())
            .map(str::to_owned);
        self.remembered = target.clone();
        self.set_enabled(self.input_allowed && target.is_some());
        target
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
        if keyboard_blocked { self.reset_controllers(); }
        else { self.controller_target=target.map(str::to_owned); }
        if self.full_mode {
            for i in 0..FULL_KEYS.len(){
                if keyboard_blocked || !keys.full[i]{self.full_attack[i]=0.;}
                else if !self.full_down[i]{self.full_attack[i]=KEY_VELOCITY;}
                if !keyboard_blocked && keys.full[i] {
                    if let Some(target)=target {
                        self.desired.insert((target.into(),(36+i as i16+self.octave as i16*12) as u8,false),self.full_attack[i]);
                    }
                }
            }
            self.full_down=keys.full;
        }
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
        if keyboard_blocked || self.chord_mode || self.full_mode {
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
    /// Release the previous lane's controller state before playing on another.
    /// A failed host dispatch remains pending just like a pending note-off.
    pub fn controller_events(&self) -> Vec<(String,u8,u8)> {
        let mut out=vec![];
        for (track,cc) in self.controller_sent.keys() {
            if self.controller_target.as_ref()!=Some(track) { out.push((track.clone(),*cc,0)); }
        }
        if let Some(track)=&self.controller_target {
            for (cc,v) in [(64,if self.sustain{127}else{0}),(1,self.modulation)] {
                if self.controller_sent.get(&(track.clone(),cc)).copied().unwrap_or(0)!=v {
                    out.push((track.clone(),cc,v));
                }
            }
        }
        out
    }
    pub fn acknowledge_controller(&mut self,track:String,cc:u8,value:u8) {
        if value==0 { self.controller_sent.remove(&(track,cc)); }
        else { self.controller_sent.insert((track,cc),value); }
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
    fn lane_change_and_focus_loss_reset_expression_without_repeating_cc() {
        let mut s=Sender::default();s.set_enabled(true);
        s.sustain=true;s.modulation=87;
        s.update(&keys(1),Some("a"),false,0.,None);
        for (track,cc,value) in s.controller_events() {s.acknowledge_controller(track,cc,value);}
        assert!(s.controller_events().is_empty());
        s.update(&keys(1),Some("b"),false,0.,None);
        assert_eq!(s.controller_events().len(),4);
        for (track,cc,value) in s.controller_events() {s.acknowledge_controller(track,cc,value);}
        s.update(&Keys::default(),Some("b"),false,0.,None);
        assert_eq!(s.controller_events(),vec![("b".into(),1,0),("b".into(),64,0)]);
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
    fn typing_requires_arm_and_respects_disable_across_rearming() {
        let mut s = Sender::default();
        let mut doc = json!({"tracks":[{"id":"a","kind":"audio","arm_mode":1},{"id":"m","kind":"midi","arm_mode":1},{"id":"p","kind":"midi","arm_mode":0}]});
        assert_eq!(s.target(&doc,Some("a"),Some("p")).as_deref(),Some("m"));
        assert!(s.enabled());
        s.update(&keys(1),Some("m"),false,0.,None);
        assert!(send(&mut s)[0].velocity > 0.);
        doc["tracks"][1]["arm_mode"]=json!(0);
        assert!(s.target(&doc,Some("m"),None).is_none());
        assert!(!s.enabled());
        assert_eq!(send(&mut s)[0].velocity,0.);
        s.allow_input(false);
        doc["tracks"][1]["arm_mode"]=json!(2);
        assert!(s.target(&doc,None,None).is_some());
        assert!(!s.enabled());
    }
}

#[cfg(test)] mod full_qwerty_tests {
 use super::*;
 #[test] fn fifty_unique_physical_keys_span_four_octaves_and_one_semitone(){
  let distinct=FULL_KEYS.into_iter().collect::<std::collections::BTreeSet<_>>();
  assert_eq!(distinct.len(),50);assert!(!distinct.contains(&280));
  for code in [258,257,259]{assert!(distinct.contains(&code));}
  let mut s=Sender::default();s.choose_full();
  let keys=Keys{full:[true;50],focused:true,..Default::default()};
  s.update(&keys,Some("track"),false,0.,None);
  let events=s.events();assert_eq!(events.len(),50);
  assert_eq!(events.first().unwrap().pitch,36);assert_eq!(events.last().unwrap().pitch,85);
  assert!(events.iter().all(|e|e.velocity==0.8));
 }
 #[test] fn full_mode_does_not_play_piano_or_use_z_x_as_octave_buttons(){
  let mut s=Sender::default();s.choose_full();
  let mut keys=Keys{focused:true,down:[true;22],octave:[true;2],..Default::default()};keys.full[0]=true;keys.full[1]=true;
  s.update(&keys,Some("track"),false,0.,None);
  assert_eq!(s.octave(),0);assert_eq!(s.events().iter().map(|e|e.pitch).collect::<Vec<_>>(),vec![36,37]);
 }
 #[test] fn full_octave_buttons_remain_unique_at_midi_bounds(){
  for delta in [-127,127]{let mut s=Sender::default();s.choose_full();s.shift_full_octave(delta);
   s.update(&Keys{full:[true;50],focused:true,..Default::default()},Some("track"),false,0.,None);
   assert_eq!(s.events().len(),50);assert!(s.events().iter().all(|e|e.pitch<=127));
  }
 }
 #[test] fn full_snapshot_parser_accepts_all_fifty_keys(){
  let keys=Keys::parse(&json!({"focused":true,"computer_midi":{"full":vec![true;50]}}));assert!(keys.full.iter().all(|v|*v));
 }
}

#[cfg(test)] mod full_input_tests {
 use super::*;
 #[test] fn typing_notes_cannot_delete_switch_editors_record_or_change_camera(){
  let raw=json!({"pointer":[10.,20.],"left":true,"focused":true,"computer_midi":{"full":vec![true;50]},"tab":true,"enter":true,"delete":true,"record":true,"snap_toggle":true,"draw":true,"paint":true,"security_camera":{"cycle":true},"transport_pointer_events":[{"left":true,"pointer":[10.,20.]}],"escape":true});
  let out=performance_editor(&raw);
  for key in ["tab","enter","delete","record","snap_toggle","draw","paint","security_camera"]{assert!(out[key].is_null());}
  assert_eq!(out["pointer"],raw["pointer"]);assert_eq!(out["transport_pointer_events"],raw["transport_pointer_events"]);assert_eq!(out["computer_midi"],raw["computer_midi"]);assert_eq!(out["escape"],true);
 }
 #[test] fn disabling_focus_loss_and_mode_change_release_every_delivered_note(){
  let mut s=Sender::default();s.choose_full();let keys=Keys{full:[true;50],focused:true,..Default::default()};
  s.update(&keys,Some("track"),false,0.,None);for event in s.events(){s.acknowledge(&event);}
  s.set_enabled(false);assert_eq!(s.events().len(),50);assert!(s.events().iter().all(|e|e.velocity==0.));
  for event in s.events(){s.acknowledge(&event);}s.choose_full();s.update(&keys,Some("track"),false,0.,None);for event in s.events(){s.acknowledge(&event);}
  s.update(&Keys{focused:false,..keys.clone()},Some("track"),false,0.,None);assert_eq!(s.events().len(),50);assert!(s.events().iter().all(|e|e.velocity==0.));
  for event in s.events(){s.acknowledge(&event);}s.choose_full();s.update(&keys,Some("track"),false,0.,None);for event in s.events(){s.acknowledge(&event);}
  s.choose_mode(false);assert!(!s.full_mode);assert_eq!(s.events().len(),50);assert!(s.events().iter().all(|e|e.velocity==0.));
 }
}
