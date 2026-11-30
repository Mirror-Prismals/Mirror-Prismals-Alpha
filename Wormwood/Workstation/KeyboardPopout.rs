//! Movable performance reference. Piano artwork is baked offline; chord controls
//! use cached, unlit theme paint. Pointer playing shares the keyboard MIDI path.
use super::{
    midi_keyboard::{KEY_MAP, Keys, Sender},
    panel_layout::{Rect, Viewport},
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
const ART: [&str; 6] = [
    include_str!("../Art/AudioWorkstation/KeyboardPopout/chord.b64"),
    include_str!("../Art/AudioWorkstation/KeyboardPopout/chord_down.b64"),
    include_str!("../Art/AudioWorkstation/KeyboardPopout/white.b64"),
    include_str!("../Art/AudioWorkstation/KeyboardPopout/white_down.b64"),
    include_str!("../Art/AudioWorkstation/KeyboardPopout/black.b64"),
    include_str!("../Art/AudioWorkstation/KeyboardPopout/black_down.b64"),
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
    down: bool,
    mouse_key: Option<usize>,
    chord: bool,
    held_piano: [bool; 22],
    held_chord: [bool; 28],
    launcher: Option<[f64; 4]>,
    bounds: [f64; 4],
    scale: f64,
}
impl Popout {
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
    fn key_at(&self, p: [f64; 2]) -> Option<usize> {
        if self.chord {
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
        self.captured = false;
        self.down = false;
        self.mouse_key = None;
        self.held_piano = [false; 22];
        self.held_chord = [false; 28];
    }
    /// Consume pointer gestures only; typing and transport remain available.
    pub fn update(
        &mut self,
        input: &Value,
        view: Viewport,
        launcher: Option<Rect>,
        sender: &mut Sender,
        blocked: bool,
    ) -> bool {
        self.launcher = launcher.map(|r| [r.x, r.y, r.width, r.height]);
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
            self.launcher.is_some_and(|r| inside(r, p)) || (self.open && inside(self.bounds, p))
        });
        let owned = hover || self.captured;
        if down && !self.down {
            if let Some(p) = p {
                if self.launcher.is_some_and(|r| inside(r, p))
                    && !(self.open && inside(self.bounds, p))
                {
                    self.open = !self.open;
                    self.captured = true;
                    if self.open {
                        sender.set_enabled(true);
                    }
                } else if self.open && inside(self.bounds, p) {
                    self.captured = true;
                    if inside(self.rect(892., 10., 36., 30.), p) {
                        self.open = false;
                    } else if inside(self.rect(628., 12., 112., 30.), p) {
                        sender.choose_mode(false);
                    } else if inside(self.rect(750., 12., 124., 30.), p) {
                        sender.choose_mode(true);
                    } else if inside(self.rect(12., 8., 592., 40.), p) {
                        self.drag = Some([p[0] - self.bounds[0], p[1] - self.bounds[1]]);
                    }
                    self.place(view, sender.chord_mode);
                }
            }
        }
        if down && self.captured && self.open {
            if let (Some(offset), Some(p)) = (self.drag, p) {
                self.position = Some([p[0] - offset[0], p[1] - offset[1]]);
                self.place(view, sender.chord_mode);
            }
            self.mouse_key = if self.drag.is_none() {
                p.and_then(|p| self.key_at(p))
            } else {
                None
            };
        } else {
            self.mouse_key = None;
        }
        if !down {
            self.captured = false;
            self.drag = None;
        }
        self.down = down;
        owned
    }
    pub fn merge_keys(&mut self, keys: &mut Keys, blocked: bool, sender: &Sender) {
        if !blocked && sender.enabled() {
            if let Some(i) = self.mouse_key {
                if sender.chord_mode {
                    keys.chords[i] = true;
                } else {
                    keys.down[i] = true;
                }
            }
            self.held_piano = keys.down;
            self.held_chord = keys.chords;
        } else {
            self.held_piano = [false; 22];
            self.held_chord = [false; 28];
        }
    }
    pub fn surface(&self, view: Viewport, sender: &Sender) -> Value {
        if !self.open && self.launcher.is_none() {
            return Value::Null;
        }
        let mut faces = Vec::new();
        let mut labels = Vec::new();
        let mut images = Vec::new();
        let theme = super::cardinal_theme::selected(&super::cardinal_theme::root())
            .ok()
            .flatten();
        let material = |kind: &str, id: &str| theme.as_ref().map(|t| t.material(kind, id));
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
                "radius":radius,"alpha":color[3],"theme_gradient":gradient}),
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
        if let Some(r) = self.launcher {
            face(r, &button, if pill { r[3] * 0.5 } else if classic_button {0.} else {7.}, self.open);
            label(
                if self.open { "HIDE KEYS" } else { "SHOW KEYS" }.into(),
                r,
                12.,
                light,
            );
        }
        if self.open {
            face(self.bounds, &panel, panel_radius * self.scale, false);
            label(
                if sender.chord_mode {
                    "CHORD MACHINE"
                } else {
                    "COMPUTER PIANO"
                }
                .into(),
                self.rect(18., 10., 300., 32.),
                19. * self.scale,
                light,
            );
            for (text, x, w, selected) in [
                ("PIANO", 628., 112., !sender.chord_mode),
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
            if sender.chord_mode {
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
                            json!({"rect":r,"png":ART[if black {4}else{2}+usize::from(active)]}),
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
