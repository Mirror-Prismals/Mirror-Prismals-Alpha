//! Movable performance reference. Piano artwork is baked offline; chord controls
//! use cached, unlit theme paint. Pointer playing shares the keyboard MIDI path.
use super::{
    midi_keyboard::{KEY_MAP, Keys, Sender},
    panel_layout::Viewport,
};
use serde_json::{Value, json};

const ROOTS: [&str; 9] = ["Eb", "Bb", "F", "C", "G", "D", "A", "E", "B"];
const CAPS: [&str; 27] = [
    "Q", "W", "E", "R", "T", "Y", "U", "I", "O / P", "A", "S", "D", "F", "G", "H", "J", "K", "L",
    "Z", "X", "C", "V", "B", "N", "M", ".", "/",
];
const PIANO_CAPS: [&str; 22] = [
    "CAPS", "A", "W", "S", "E", "D", "F", "T", "G", "Y", "H", "U", "J", "K", "O", "L", "P", ";",
    "'", "]", "ENTER", "\\",
];
fn inside(r: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= r[0] && p[1] >= r[1] && p[0] <= r[0] + r[2] && p[1] <= r[1] + r[3]
}
#[derive(Default)]
pub(crate) struct Popout {
    pub open: bool,
    position: Option<[f64; 2]>,
    drag: Option<[f64; 2]>,
    captured: bool,
    wheel_drag: bool,
    down: bool,
    mouse_key: Option<usize>,
    chord: bool,
    full: bool,
    held_full:u64,
    held_piano: [bool; 22],
    held_chord: [bool; 28],
    bounds: [f64; 4],
    scale: f64,
}
impl Popout {
    /// Give the normal controller the next turn immediately on an input edge.
    /// Keeping dispatch in Step preserves the modal, focus and lane checks.
    pub fn needs_input_step(&self, previous: &Value, next: &Value, sender: &Sender) -> bool {
        if !sender.enabled() { return false; }
        let mode = if sender.full_mode {"full"} else if sender.chord_mode {"chords"} else {"keys"};
        let old = &previous["computer_midi"];
        let new = &next["computer_midi"];
        old[mode] != new[mode] || new["cancelled"] == true
            || (mode == "keys" && old["octave"] != new["octave"])
            || ["focused","command","alt"].iter().any(|k|previous[*k] != next[*k])
            || (self.open && (previous["left"] != next["left"]
                || (self.mouse_key.is_some() && previous["pointer"] != next["pointer"])))
    }

    pub fn toggle(&mut self, sender: &mut Sender) {
        self.cancel();
        self.open = !self.open;
        if self.open { sender.set_enabled(true); }
        else {sender.reset_controllers(); if sender.full_mode { sender.set_enabled(false); }}
    }
    fn place(&mut self, view: Viewport, chord: bool) {
        self.chord = chord;
        self.scale = ((view.width - 24.) / 940.)
            .min((view.height - 24.) / if chord { 350. } else { 430. })
            .clamp(0.1, 1.);
        let (w, h) = (
            940. * self.scale,
            if chord { 350. } else { 430. } * self.scale,
        );
        let p = self
            .position
            .unwrap_or([(view.width - w) * 0.5, view.height - h - 18.]);
        let p = [
            p[0].clamp(0., (view.width - w).max(0.)),
            p[1].clamp(0., (view.height - h).max(0.)),
        ];
        self.bounds = [p[0], p[1], w, h];
    }
    fn rect(&self, x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        [
            self.bounds[0] + x * self.scale,
            self.bounds[1] + y * self.scale,
            w * self.scale,
            h * self.scale,
        ]
    }
    fn chord_rect(&self, i: usize) -> [f64; 4] {
        self.rect(
            102. + i as f64 % 9. * 91.,
            112. + (i / 9) as f64 * 65.,
            70.,
            56.,
        )
    }
    fn piano_rect(&self, pitch: u8) -> [f64; 4] {
        let low = super::piano_key_layout::physical(47.5) - 0.5;
        let high = super::piano_key_layout::physical(69.5) + 0.5;
        let step = 892. / (high - low);
        let center = super::piano_key_layout::physical(f64::from(pitch) + 0.5) - low;
        let width = super::piano_key_layout::height(pitch) * step;
        let black = super::piano_tuning::black(pitch);
        self.rect(
            24. + center * step - width * 0.5,
            90.,
            width,
            width * if black { 3.1 / 0.605 } else { 5. / 1.04 },
        )
    }
    fn full_rect(&self,i:usize)->[f64;4]{
        let (row,col,start)=if i<10{(3,i,148.)}else if i<22{(2,i-10,86.)}else if i<36{(1,i-22,24.)}else{(0,i-36,24.)};
        self.rect(start+col as f64*62.,112.+row as f64*64.,58.,56.)
    }
    fn key_at(&self, p: [f64; 2]) -> Option<usize> {
        if self.full { (0..50).find(|&i|inside(self.full_rect(i),p)) } else if self.chord {
            (0..27).find(|&i| inside(self.chord_rect(i), p))
        } else {
            // Raised accidentals take precedence over the ivory underneath.
            [true, false].into_iter().find_map(|black| {
                KEY_MAP
                    .iter()
                    .enumerate()
                    .find(|(_, (_, pitch))| {
                        super::piano_tuning::black(*pitch) == black
                            && inside(self.piano_rect(*pitch), p)
                    })
                    .map(|(i, _)| i)
            })
        }
    }
    pub fn cancel(&mut self) {
        self.drag = None;
        self.wheel_drag = false;
        self.captured = false;
        self.down = false;
        self.mouse_key = None;
        self.held_piano = [false; 22];
        self.held_chord = [false; 28];
        self.held_full=0;
    }
    /// Consume pointer gestures only; typing and transport remain available.
    pub fn update(
        &mut self,
        input: &Value,
        view: Viewport,
        sender: &mut Sender,
        blocked: bool,
    ) -> bool {
        self.full=sender.full_mode;
        self.place(view, sender.chord_mode);
        if blocked || input["focused"] == false || input["transport_pointer_cancelled"] == true {
            self.cancel();
            return false;
        }
        let mut owned = self.captured;
        for e in input["transport_pointer_events"]
            .as_array()
            .into_iter()
            .flatten()
            .take(16)
        {
            if let Some(down) = e["left"].as_bool() {
                owned |= self.pointer(
                    down,
                    serde_json::from_value(e["pointer"].clone()).ok(),
                    sender,
                    view,
                );
            }
        }
        owned |= self.pointer(
            input["left"] == true,
            serde_json::from_value(input["pointer"].clone()).ok(),
            sender,
            view,
        );
        owned
    }
    fn pointer(
        &mut self,
        down: bool,
        p: Option<[f64; 2]>,
        sender: &mut Sender,
        view: Viewport,
    ) -> bool {
        let hover = p.is_some_and(|p| {
            self.open && inside(self.bounds, p)
        });
        let owned = hover || self.captured;
        if down && !self.down {
            if let Some(p) = p {
                if self.open && inside(self.bounds, p) {
                    self.captured = true;
                    if inside(self.rect(892., 10., 36., 30.), p) {
                        self.open = false;
                        sender.reset_controllers();
                        if sender.full_mode {sender.set_enabled(false);}
                    } else if inside(self.rect(146.,12.,82.,30.),p) {
                        sender.set_enabled(true);
                        sender.sustain=!sender.sustain;
                    } else if inside(self.rect(236.,12.,84.,30.),p) {
                        sender.set_enabled(true);
                        self.wheel_drag=true;
                    } else if inside(self.rect(328., 12., 130., 30.), p) {
                        sender.set_enabled(!sender.enabled());
                    } else if inside(self.rect(468.,12.,150.,30.),p){
                        sender.choose_full();
                    } else if sender.full_mode && inside(self.rect(24.,376.,140.,30.),p){sender.shift_full_octave(-1);
                    } else if sender.full_mode && inside(self.rect(176.,376.,140.,30.),p){sender.shift_full_octave(1);
                    } else if inside(self.rect(628., 12., 112., 30.), p) {
                        sender.choose_mode(false);
                    } else if inside(self.rect(750., 12., 124., 30.), p) {
                        sender.choose_mode(true);
                    } else if inside(self.rect(12., 8., 300., 40.), p) {
                        self.drag = Some([p[0] - self.bounds[0], p[1] - self.bounds[1]]);
                    }
                    self.full=sender.full_mode;
                    self.place(view, sender.chord_mode);
                }
            }
        }
        if down && self.captured && self.open {
            if let (Some(offset), Some(p)) = (self.drag, p) {
                self.position = Some([p[0] - offset[0], p[1] - offset[1]]);
                self.full=sender.full_mode;
                self.place(view, sender.chord_mode);
            }
            if self.wheel_drag {
                if let Some(p)=p {
                    let r=self.rect(240.,12.,76.,30.);
                    sender.modulation=(((p[0]-r[0])/r[2]).clamp(0.,1.)*127.).round() as u8;
                }
            }
            self.mouse_key = if self.drag.is_none() && !self.wheel_drag {
                p.and_then(|p| self.key_at(p))
            } else {
                None
            };
        } else {
            self.mouse_key = None;
        }
        if !down {
            self.wheel_drag=false;
            self.captured = false;
            self.drag = None;
        }
        self.down = down;
        owned
    }
    pub fn merge_keys(&mut self, keys: &mut Keys, blocked: bool, sender: &Sender) {
        if !blocked && sender.enabled() {
            if let Some(i) = self.mouse_key {
                if sender.full_mode { keys.full[i]=true; } else if sender.chord_mode {
                    keys.chords[i] = true;
                } else {
                    keys.down[i] = true;
                }
            }
            self.held_full=keys.full.iter().enumerate().fold(0,|bits,(i,down)|bits|if *down{1u64<<i}else{0});
            self.held_piano = keys.down;
            self.held_chord = keys.chords;
        } else {
            self.held_piano = [false; 22];
            self.held_chord = [false; 28];
            self.held_full=0;
        }
    }
    pub fn surface(&self, view: Viewport, sender: &Sender) -> Value {
        if !self.open {
            return Value::Null;
        }
        let mut faces = Vec::new();
        let mut labels = Vec::new();
        let mut images = Vec::new();
        let theme = super::cardinal_theme::selected(&super::cardinal_theme::root())
            .ok()
            .flatten();
        let material = |kind: &str, id: &str| theme.as_ref().map(|t| t.material(kind, id));
        let ruby_panel = theme.as_ref().is_some_and(|t| t.document["gem_name"] == "Ruby" && t.dimension("panel", "panel_bottom") == super::cardinal_theme::Dimension::Three);
        let ruby_button = theme.as_ref().is_some_and(|t| t.document["gem_name"] == "Ruby" && t.dimension("button", "control:__default") == super::cardinal_theme::Dimension::Three);
        let panel = material("panel", "panel_bottom");
        let button = material("button", "control:__default");
        let mut face = |rect: [f64; 4],
                        skin: &Option<super::cardinal_theme::Material>,
                        radius: f64,
                        selected: bool| {
            let color = skin
                .as_ref()
                .map(|m| m.color)
                .unwrap_or([0.5, 0.03, 0.03, 1.]);
            let gradient = skin.as_ref().map(
                |m| json!({"a":m.a[..3],"b":m.b[..3],"params":m.gradient,"selected":selected}),
            );
            faces.push(
                json!({"rect":rect,"color":[color[0]*255.,color[1]*255.,color[2]*255.],
                "radius":radius,"alpha":color[3],"theme_gradient":gradient,
                "baked_panel":ruby_panel && rect == self.bounds, "gem":ruby_button && rect != self.bounds, "active":selected}),
            );
        };
        let mut label = |text: String, rect: [f64; 4], size: f64, color: [f64; 3]| {
            labels.push(
                json!({"text":text,"rect":rect,"size":size.max(1.),"center":true,"color":color}),
            )
        };
        let light = theme
            .as_ref()
            .map(|t| {
                t.material("text", "text").color[..3]
                    .iter()
                    .map(|c| f64::from(*c) * 255.)
                    .collect::<Vec<_>>()
            })
            .map(|v| [v[0], v[1], v[2]])
            .unwrap_or([244., 237., 219.]);
        let pill = theme
            .as_ref()
            .is_some_and(|t| t.shape("button", "control:__default") == "pill");
        let classic_button = theme.as_ref().is_some_and(|t|t.shape("button","control:__default")=="classic");
        let panel_radius = match theme.as_ref().map(|t|t.shape("panel","panel_bottom")) {
            Some("classic") => 0., Some("pill") => 24., _ => 8.,
        };
        let ink = [35., 30., 25.];
        if self.open {
            face(self.bounds, &panel, panel_radius * self.scale, false);
            label(
                if sender.full_mode {"QWERTY — 50 NOTES"} else if sender.chord_mode {
                    "CHORD MACHINE"
                } else {
                    "COMPUTER PIANO"
                }
                .into(),
                self.rect(12., 10., 128., 32.),
                11. * self.scale,
                light,
            );
            let wheel=format!("MOD {}",sender.modulation);
            for (text, x, w, selected) in [
                ("SUSTAIN",146.,82.,sender.sustain),
                (wheel.as_str(),236.,84.,sender.modulation!=0),
                (if sender.enabled() {"INPUT ON"} else {"INPUT OFF"}, 328., 130., sender.enabled()),
                ("QWERTY",468.,150.,sender.full_mode),
                ("PIANO", 628., 112., !sender.chord_mode && !sender.full_mode),
                ("CHORDS", 750., 124., sender.chord_mode),
                ("X", 892., 36., false),
            ] {
                face(
                    self.rect(x, 12., w, 30.),
                    &button,
                    if pill {
                        15. * self.scale
                    } else {
                        5. * self.scale
                    },
                    selected,
                );
                label(
                    text.into(),
                    self.rect(x, 12., w, 30.),
                    13. * self.scale,
                    light,
                );
            }
            face(self.rect(240.+73.*f64::from(sender.modulation)/127.,37.,3.,3.),&button,1.,true);
            if sender.full_mode {
                label("Every key is a different note · rows ascend from bottom to top · Caps Lock excluded".into(),self.rect(24.,64.,892.,24.),12.*self.scale,light);
                for i in 0..50 {
                    let r=self.full_rect(i);face(r,&button,5.*self.scale,self.held_full&(1u64<<i)!=0);
                    let pitch=(36+i as i16+sender.octave() as i16*12) as u8;
                    let mut key_label=r;key_label[3]*=0.55;
                    label(super::midi_keyboard::FULL_LABELS[i].into(),key_label,if i==49{10.}else{13.}*self.scale,light);
                    let mut note_label=r;note_label[1]+=r[3]*0.55;note_label[3]*=0.4;
                    label(format!("{}{}",["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"][(pitch%12)as usize],pitch as i16/12-1),note_label,10.*self.scale,light);
                }
                for (text,x) in [("OCTAVE −",24.),("OCTAVE +",176.)]{
                    let r=self.rect(x,376.,140.,30.);face(r,&button,5.*self.scale,false);label(text.into(),r,12.*self.scale,light);
                }
                label("Mouse: INPUT OFF restores shortcuts · Close also turns QWERTY off".into(),self.rect(330.,376.,586.,30.),11.*self.scale,light);
            } else if sender.chord_mode {
                for (i, root) in ROOTS.iter().enumerate() {
                    label(
                        (*root).into(),
                        self.rect(102. + i as f64 * 91., 72., 70., 26.),
                        20. * self.scale,
                        light,
                    );
                }
                for (i, quality) in ["MAJOR", "MINOR", "7TH"].iter().enumerate() {
                    label(
                        (*quality).into(),
                        self.rect(10., 125. + i as f64 * 65., 84., 24.),
                        13. * self.scale,
                        light,
                    );
                }
                for i in 0..27 {
                    let active = self.held_chord[i] || (i == 8 && self.held_chord[27]);
                    face(
                        self.chord_rect(i),
                        &button,
                        if pill {
                            28. * self.scale
                        } else {
                            7. * self.scale
                        },
                        active,
                    );
                    label(CAPS[i].into(), self.chord_rect(i), 17. * self.scale, light);
                }
                label(
                    "Hold a button or its letter key. Record onto an armed MIDI track.".into(),
                    self.rect(30., 314., 880., 22.),
                    12. * self.scale,
                    light,
                );
            } else {
                for black in [false, true] {
                    for pitch in 47..=69 {
                        if super::piano_tuning::black(pitch) != black {
                            continue;
                        }
                        let key = KEY_MAP.iter().position(|(_, p)| *p == pitch);
                        let active = key.is_some_and(|i| self.held_piano[i]);
                        let r = self.piano_rect(pitch);
                        images.push(
                            // The same four baked images ship in the app. A key
                            // transition must not serialize 23 full PNGs again.
                            json!({"rect":r,"keyboard_key":match (black,active) {
                                (false,false) => "white",
                                (false,true) => "white_down",
                                (true,false) => "black",
                                (true,true) => "black_down",
                            }}),
                        );
                        let color = if black && !active { light } else { ink };
                        if let Some(i) = key {
                            let mut text = r;
                            text[1] += r[3] * 0.60;
                            text[3] = r[3] * 0.25;
                            label(
                                PIANO_CAPS[i].into(),
                                text,
                                if black { 10. } else { 12. } * self.scale,
                                color,
                            );
                        }
                        if !black {
                            let mut text = r;
                            text[1] += r[3] * 0.83;
                            text[3] = r[3] * 0.12;
                            let p =
                                (pitch as i16 + sender.octave() as i16 * 12).clamp(0, 127) as u8;
                            label(
                                format!(
                                    "{}{}",
                                    [
                                        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb",
                                        "B"
                                    ][(p % 12) as usize],
                                    p as i16 / 12 - 1
                                ),
                                text,
                                10. * self.scale,
                                ink,
                            );
                        }
                    }
                }
                label(
                    format!(
                        "Z / X: octave down / up   |   Octave {:+}   |   Hold keys or click to play",
                        sender.octave()
                    ),
                    self.rect(24., 400., 892., 22.),
                    12. * self.scale,
                    light,
                );
            }
        }
        json!({"clip":[0.,0.,view.width,view.height],"labels":labels,"browser_faces":faces,"preview_images":images})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> Viewport { Viewport {width:1200.,height:800.,canvas_scale:1.} }
    #[test]
    fn performance_edges_advance_the_next_step_without_spinning_on_holds() {
        let p = Popout::default();
        let mut sender = Sender::default();
        for mode in ["keys", "full", "chords"] {
            if mode == "full" { sender.choose_full(); } else { sender.choose_mode(mode=="chords"); }
            let up = json!({"computer_midi":{(mode):[false]}});
            let down = json!({"computer_midi":{(mode):[true]}});
            assert!(p.needs_input_step(&up,&down,&sender));
            assert!(p.needs_input_step(&down,&up,&sender));
            assert!(!p.needs_input_step(&down,&down,&sender));
            sender.set_enabled(false);
            assert!(!p.needs_input_step(&up,&down,&sender));
        }
    }

    #[test]
    fn piano_uses_bounded_baked_key_references() {
        let mut p = Popout::default();
        let mut sender = Sender::default();
        sender.choose_mode(false);
        p.toggle(&mut sender);
        p.place(view(), false);
        let mut keys = Keys::default();
        keys.down[1] = true;
        keys.down[2] = true;
        p.merge_keys(&mut keys, false, &sender);
        let mut packet = json!({"groups":[p.surface(view(),&sender)]});
        assert!(super::super::plugin_surface::valid(&packet));
        assert!(packet.to_string().len() < 32768);
        let images = packet["groups"][0]["preview_images"].as_array().unwrap();
        assert_eq!(images.len(),23);
        for key in ["white","white_down","black","black_down"] {
            assert!(images.iter().any(|image|image["keyboard_key"] == key));
        }
        packet["groups"][0]["preview_images"][0]["keyboard_key"] = json!("../unlisted");
        assert!(!super::super::plugin_surface::valid(&packet));
    }
    #[test]
    fn unified_launcher_preserves_mode_and_closing_releases_pointer() {
        let mut p=Popout::default();let mut sender=Sender::default();
        sender.choose_mode(true);p.toggle(&mut sender);p.place(view(),sender.chord_mode);
        assert!(p.open && sender.enabled() && sender.chord_mode);
        let r=p.chord_rect(0);p.pointer(true,Some([r[0]+5.,r[1]+5.]),&mut sender,view());
        assert_eq!(p.mouse_key,Some(0));
        p.toggle(&mut sender);
        assert!(!p.open && sender.enabled() && sender.chord_mode);
        assert_eq!(p.mouse_key,None);
        assert!(p.surface(view(),&sender).is_null());
    }
    #[test]
    fn input_switch_and_mode_tabs_remain_inside_window() {
        let mut p=Popout::default();let mut sender=Sender::default();
        p.toggle(&mut sender);p.place(view(),false);
        let r=p.rect(328.,12.,130.,30.);let at=Some([r[0]+10.,r[1]+10.]);
        p.pointer(true,at,&mut sender,view());p.pointer(false,at,&mut sender,view());
        assert!(p.open && !sender.enabled());
        let r=p.rect(750.,12.,124.,30.);let at=Some([r[0]+10.,r[1]+10.]);
        p.pointer(true,at,&mut sender,view());p.pointer(false,at,&mut sender,view());
        assert!(sender.chord_mode && sender.enabled());
        assert!(p.surface(view(),&sender)["labels"].as_array().unwrap().iter().all(|v|v["text"]!="SHOW KEYS"));
    }
}

#[cfg(test)] mod full_window_tests {
 use super::*;
 #[test] fn full_mode_is_mouse_selected_and_closing_disables_typing(){
  let view=Viewport{width:1200.,height:800.,canvas_scale:1.};
  let mut p=Popout::default();let mut s=Sender::default();p.toggle(&mut s);p.place(view,false);
  let r=p.rect(468.,12.,150.,30.);let at=Some([r[0]+10.,r[1]+10.]);p.pointer(true,at,&mut s,view);p.pointer(false,at,&mut s,view);
  assert!(s.full_mode && s.capture_typing());
  let r=p.full_rect(49);let at=Some([r[0]+10.,r[1]+10.]);p.pointer(true,at,&mut s,view);
  let mut keys=Keys::default();keys.focused=true;p.merge_keys(&mut keys,false,&s);assert!(keys.full[49]);
  p.toggle(&mut s);assert!(!p.open && !s.capture_typing());assert_eq!(p.mouse_key,None);
 }
 #[test] fn full_rows_are_disjoint_and_inside_window(){
  let view=Viewport{width:1200.,height:800.,canvas_scale:1.};let mut p=Popout::default();p.place(view,false);
  for i in 0..50{let a=p.full_rect(i);assert!(inside(p.bounds,[a[0],a[1]])&&inside(p.bounds,[a[0]+a[2],a[1]+a[3]]));
   for j in i+1..50{let b=p.full_rect(j);assert!(a[0]+a[2]<=b[0]||b[0]+b[2]<=a[0]||a[1]+a[3]<=b[1]||b[1]+b[3]<=a[1]);}
  }
 }
}
