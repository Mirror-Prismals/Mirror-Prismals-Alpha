//! The live workstation is the preview. Keep the controls and their hit areas
//! in the same logical coordinates, including on small screens.
use super::{Action, Onboarding, Rect, Settings, inside};
use serde_json::{Value, json};

pub(super) const LAST_STEP: usize = 4;
pub(super) const HEADINGS: [(&str, &str); 5] = [
    (
        "Shape & material",
        "Choose a part, then mix its geometry and finish independently.",
    ),
    (
        "Panel paint",
        "Pick a solid color or blend two. Editing the paint selects the Painted finish.",
    ),
    (
        "Panel lights",
        "Add a light, then drag its position, size and brightness sliders.",
    ),
    (
        "Clips & waveforms",
        "Choose a clip finish and a waveform. The preview updates below.",
    ),
    (
        "Text & indicators",
        "Choose a color target. Save your theme to find it in Settings.",
    ),
];
pub(super) const TARGETS: [(&str, &str); 8] = [
    ("panel:panel_top", "Top"),
    ("panel:panel_bottom", "Bottom"),
    ("panel:panel_left", "Left"),
    ("panel:panel_right", "Right"),
    ("button:*", "Buttons"),
    ("surface:fader_*", "Faders"),
    ("surface:timeline_*", "Zoom / loop"),
    ("surface:track:*", "Track handles"),
];
pub(super) const GEOMETRIES: [(&str, &str); 5] = [
    ("gem", "Gem"),
    ("classic-minimal", "Classic"),
    ("porcelain", "Porcelain"),
    ("modern", "Modern"),
    ("pill", "Pill"),
];
pub(super) const PAINT: usize = 11;
pub(super) const MATERIALS: [(&str, &str); 13] = [
    ("original", "Original"),
    ("gem", "Gem"),
    ("ruby-dye", "Ruby dye"),
    ("rainbow", "Rainbow"),
    ("liquid-ink", "Liquid ink"),
    ("liquid-ink-black", "Black ink"),
    ("brushed-aluminum", "Brushed aluminum"),
    ("black-brushed-aluminum", "Black aluminum"),
    ("porcelain", "Porcelain"),
    ("porcelain-colored", "Tinted porcelain"),
    ("amethyst-dye", "Amethyst"),
    ("classic-painted", "Painted"),
    ("velvet-plum", "Velvet plum"),
];
const ANCHORS: [&str; 5] = [
    "Top left",
    "Top right",
    "Bottom left",
    "Bottom right",
    "Center",
];
const COLORS: [&str; 7] = [
    "Gem tint",
    "Piano backdrop",
    "Lettering",
    "Playhead laser",
    "Routing hologram",
    "Playhead chevron",
    "Clip overview",
];
const INDICATORS: [usize; 4] = [0, 2, 1, 3];

fn grid(
    add: &mut impl FnMut(f64, f64, f64, String, Action),
    y: f64,
    cols: usize,
    items: impl Iterator<Item = (String, Action)>,
) {
    let pitch = 612. / cols as f64;
    for (i, (text, action)) in items.enumerate() {
        add(
            24. + (i % cols) as f64 * pitch,
            y + (i / cols) as f64 * 38.,
            pitch - 10.,
            text,
            action,
        );
    }
}
fn rect(x: f64, y: f64, s: f64, r: Rect) -> Rect {
    [x + r[0] * s, y + r[1] * s, r[2] * s, r[3] * s]
}
impl Onboarding {
    pub(super) fn theme_buttons(&self, add: &mut impl FnMut(f64, f64, f64, String, Action)) {
        let step = self.custom.unwrap_or(0);
        grid(
            add,
            120.,
            5,
            ["Materials", "Paint", "Lights", "Clips", "Colors"]
                .into_iter()
                .enumerate()
                .map(|(i, t)| (t.into(), Action::ThemeStep(i))),
        );
        if step <= 2 {
            let count = if step == 0 { 8 } else { 4 };
            grid(
                add,
                166.,
                4,
                TARGETS
                    .iter()
                    .take(count)
                    .enumerate()
                    .map(|(i, (_, label))| {
                        (
                            label.to_string(),
                            if step == 0 {
                                Action::StyleTarget(i)
                            } else {
                                Action::Panel(i)
                            },
                        )
                    }),
            );
        }
        let panel = &self.panels[self.panel_target];
        match step {
            0 => {
                grid(
                    add,
                    272.,
                    5,
                    GEOMETRIES
                        .iter()
                        .enumerate()
                        .map(|(i, (_, name))| (name.to_string(), Action::Geometry(i))),
                );
                grid(
                    add,
                    338.,
                    3,
                    MATERIALS
                        .iter()
                        .enumerate()
                        .map(|(i, (_, name))| (name.to_string(), Action::Material(i))),
                );
                if self.style_target == 7 {
                    add(24., 530., 294., "Thin handles".into(), Action::ThinHandles(true));
                    add(332., 530., 294., "Fixed square handles".into(), Action::ThinHandles(false));
                    return;
                }
                add(24., 530., 178., "Ruby artwork".into(), Action::Bank(false));
                add(
                    212.,
                    530.,
                    178.,
                    "CandyShell artwork".into(),
                    Action::Bank(true),
                );
                if self.style_target < 4 {
                    add(
                        400.,
                        530.,
                        226.,
                        "Copy to all four panels".into(),
                        Action::CopyPanels,
                    );
                }
            }
            1 => {
                add(
                    24.,
                    208.,
                    180.,
                    if panel.gradient {
                        "Gradient on"
                    } else {
                        "Enable gradient"
                    }
                    .into(),
                    Action::Gradient,
                );
                add(
                    214.,
                    208.,
                    198.,
                    if panel.gradient {
                        "Start color"
                    } else {
                        "Panel color"
                    }
                    .into(),
                    Action::GradientColor(0),
                );
                if panel.gradient {
                    add(
                        422.,
                        208.,
                        204.,
                        "End color".into(),
                        Action::GradientColor(1),
                    );
                    add(
                        24.,
                        248.,
                        296.,
                        format!("Start   {}", ANCHORS[panel.anchors[0]]),
                        Action::AnchorStart,
                    );
                    add(
                        330.,
                        248.,
                        296.,
                        format!("End   {}", ANCHORS[panel.anchors[1]]),
                        Action::Anchor,
                    );
                } else {
                    add(
                        422.,
                        208.,
                        204.,
                        "Use painted finish".into(),
                        Action::Material(PAINT),
                    );
                }
            }
            2 => {
                for i in 0..panel.lights.len() {
                    add(
                        24. + i as f64 * 98.,
                        208.,
                        88.,
                        format!("Light {}", i + 1),
                        Action::Light(i),
                    );
                }
                if panel.lights.len() < 4 {
                    add(422., 208., 204., "Add light".into(), Action::AddLight);
                }
                if let Some(l) = panel.lights.get(self.light_target) {
                    grid(
                        add,
                        246.,
                        4,
                        [
                            (["Ellipse", "Rectangle"][l.shape].into(), Action::LightShape),
                            (
                                ["Open", "Stripes", "Dots", "Window"][l.gobo].into(),
                                Action::LightGobo,
                            ),
                            (format!("Rotate {:.0}°", l.rotation), Action::LightRotate),
                            ("Remove light".into(), Action::RemoveLight),
                            (format!("Azimuth {:.0}°", l.azimuth), Action::LightAzimuth),
                            (
                                format!("Elevation {:.0}°", l.elevation),
                                Action::LightElevation,
                            ),
                            (format!("Scale {:.0}", l.gobo_scale), Action::LightScale),
                        ]
                        .into_iter(),
                    );
                }
            }
            3 => {
                grid(
                    add,
                    192.,
                    3,
                    [
                        "Aluminum",
                        "Black aluminum",
                        "Porcelain",
                        "White porcelain",
                        "Classic tape",
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (t.into(), Action::ClipStyle(i))),
                );
                grid(
                    add,
                    298.,
                    4,
                    ["PCM RGB", "Rainbow FFT", "Cardinal FFT", "Liquid ink"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| (t.into(), Action::Waveform(i))),
                );
            }
            _ => {
                grid(
                    add,
                    166.,
                    4,
                    COLORS
                        .iter()
                        .enumerate()
                        .map(|(i, t)| (t.to_string(), Action::ColorTarget(i))),
                );
                grid(
                    add,
                    250.,
                    3,
                    ["Etched", "Flat color", "Outlined"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| (t.into(), Action::TextStyle(i))),
                );
            }
        }
    }
    pub(super) fn swatch(&self, action: Action) -> Option<[u8; 3]> {
        let panel = &self.panels[self.panel_target];
        match action {
            Action::GradientColor(i) => Some(panel.colors[i]),
            Action::Light(i) => panel.lights.get(i).map(|l| l.color),
            Action::ColorTarget(i @ (0 | 1)) => Some(self.colors[i]),
            Action::ColorTarget(2) => Some(self.colors[3]),
            Action::ColorTarget(i) => Some(self.indicator_colors[INDICATORS[i - 3]]),
            Action::Material(i) if self.custom == Some(0) => match MATERIALS[i].0 {
                "original" | "gem" | "ruby-dye" => Some(self.colors[0]),
                "liquid-ink" => Some([49, 80, 107]),
                "liquid-ink-black" | "black-brushed-aluminum" => Some([25, 26, 30]),
                "brushed-aluminum" => Some([184, 192, 201]),
                "porcelain" => Some([243, 237, 223]),
                "porcelain-colored" | "classic-painted" => Some(panel.colors[0]),
                "amethyst-dye" => Some([131, 83, 172]),
                "velvet-plum" => Some([103, 53, 85]),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn theme_selected(&self, action: Action) -> bool {
        match action {
            Action::ThemeStep(i) => self.custom == Some(i),
            Action::StyleTarget(i) => self.style_target == i,
            Action::Geometry(i) => self.geometry_choice[self.style_target] == i,
            Action::Material(i) => {
                self.material_choice[if self.custom == Some(1) {
                    self.panel_target
                } else {
                    self.style_target
                }] == i
            }
            Action::Bank(candy) => self.candy == candy,
            Action::ThinHandles(thin) => self.thin_handles == thin,
            Action::Panel(i) => self.panel_target == i,
            Action::Gradient => self.panels[self.panel_target].gradient,
            Action::GradientColor(i) => self.gradient_color == i,
            Action::Light(i) => self.light_target == i,
            Action::ClipStyle(i) => self.clip_style == i,
            Action::Waveform(i) => self.waveform == i,
            Action::ColorTarget(i) => self.color_target == i,
            Action::TextStyle(i) => self.text_style == i,
            _ => false,
        }
    }
    pub(super) fn sync_picker(&mut self) {
        self.picker.cancel();
        self.slider = None;
        let panel = &self.panels[self.panel_target];
        let color = match self.custom {
            Some(1) => {
                if !panel.gradient {
                    self.gradient_color = 0;
                }
                panel.colors[self.gradient_color]
            }
            Some(2) => match panel.lights.get(self.light_target) {
                Some(light) => light.color,
                None => return,
            },
            Some(3) => self.clip_color,
            Some(4) => match self.color_target {
                0 | 1 => self.colors[self.color_target],
                2 => self.colors[3],
                i => self.indicator_colors[INDICATORS[i - 3]],
            },
            _ => return,
        };
        self.picker.set(color);
    }
    fn picker_area(&self) -> Option<Rect> {
        let panel = &self.panels[self.panel_target];
        match self.custom {
            Some(1) => Some([24., if panel.gradient { 290. } else { 250. }, 602., 114.]),
            Some(2) if !panel.lights.is_empty() => Some([24., 324., 602., 68.]),
            Some(3) if self.clip_style == 2 => Some([24., 442., 602., 90.]),
            Some(4) if self.color_target != 2 || self.text_style != 0 => {
                Some([24., 320., 602., 174.])
            }
            _ => None,
        }
    }
    fn sliders(&self) -> Vec<(&'static str, f64, Rect)> {
        let panel = &self.panels[self.panel_target];
        let mut rows = Vec::new();
        match self.custom {
            Some(1) => {
                for (i, name) in ["Gradient warp", "Grain", "Specular", "Gloss"]
                    .into_iter()
                    .enumerate()
                {
                    if i == 0 && !panel.gradient {
                        continue;
                    }
                    rows.push((
                        name,
                        panel.effects[i],
                        [180., 442. + i as f64 * 31., 446., 22.],
                    ));
                }
            }
            Some(2) => {
                if let Some(light) = panel.lights.get(self.light_target) {
                    let values = [
                        light.position[0],
                        light.position[1],
                        light.size[0],
                        light.size[1],
                        light.strength,
                    ];
                    for (i, name) in ["Position X", "Position Y", "Width", "Height", "Brightness"]
                        .into_iter()
                        .enumerate()
                    {
                        rows.push((name, values[i], [180., 428. + i as f64 * 28., 446., 21.]));
                    }
                }
            }
            _ => {}
        }
        rows
    }
    pub(super) fn theme_input(&mut self, p: [f64; 2], down: bool, x: f64, y: f64, s: f64) -> bool {
        let pressed = down && !self.down;
        if !down {
            self.slider = None;
        }
        if let Some(area) = self.picker_area() {
            if let Some(color) = self.picker.input(p, down, pressed, rect(x, y, s, area)) {
                let panel = &mut self.panels[self.panel_target];
                match self.custom {
                    Some(1) => {
                        self.material_choice[self.panel_target] = PAINT;
                        panel.colors[self.gradient_color] = color;
                    }
                    Some(2) => panel.lights[self.light_target].color = color,
                    Some(3) => self.clip_color = color,
                    Some(4) => match self.color_target {
                        0 | 1 => self.colors[self.color_target] = color,
                        2 => self.colors[3] = color,
                        i => self.indicator_colors[INDICATORS[i - 3]] = color,
                    },
                    _ => return false,
                }
                return true;
            }
        }
        if !down {
            return false;
        }
        let rows = self.sliders();
        if pressed {
            self.slider = rows
                .iter()
                .position(|(_, _, r)| inside(rect(x, y, s, *r), p));
        }
        let Some(index) = self.slider else {
            return false;
        };
        let Some((_, _, r)) = rows.get(index) else {
            return false;
        };
        let v = ((p[0] - x - s * r[0]) / (s * r[2])).clamp(0., 1.);
        let panel = &mut self.panels[self.panel_target];
        if self.custom == Some(1) {
            panel.effects[index + usize::from(!panel.gradient)] = v;
        } else if let Some(light) = panel.lights.get_mut(self.light_target) {
            match index {
                0 | 1 => light.position[index] = v,
                2 | 3 => light.size[index - 2] = v.max(0.03),
                _ => light.strength = v,
            }
        }
        true
    }
    pub(super) fn theme_accessibility(&self, x: f64, y: f64, s: f64, access: &mut Vec<Value>) {
        if let Some(area) = self.picker_area() {
            access.extend(self.picker.accessibility(rect(x, y, s, area)));
        }
        for (i, (name, value, r)) in self.sliders().into_iter().enumerate() {
            access.push(crate::workstation::localization::slider(
                format!("onboarding-slider-{i}"),
                name,
                rect(x, y, s, r),
                value,
                true,
            ));
        }
    }
    pub(super) fn theme_art(
        &self,
        card: Rect,
        s: f64,
        settings: &Settings,
        faces: &mut Vec<Value>,
        labels: &mut Vec<Value>,
        artwork: &mut Vec<Value>,
    ) {
        let [x, y, _, _] = card;
        if let Some(area) = self.picker_area() {
            faces.extend(self.picker.draw(rect(x, y, s, area)));
        }
        for (name, value, r) in self.sliders() {
            let [left, top, width, h] = rect(x, y, s, r);
            labels.push(json!({"rect":[x+24.*s,top,150.*s,h],"text":format!("{name}  {:.0}%",value*100.),"size":12.*s,"color":[231,240,245]}));
            faces.push(
                json!({"rect":[left,top,width,h],"color":[51,70,83],"alpha":1.,"radius":3.*s}),
            );
            faces.push(json!({"rect":[left,top,width*value,h],"color":[105,177,204],"alpha":1.,"radius":3.*s}));
        }
        let mut caption = |top: f64, text: &str| {
            labels.push(json!({"rect":rect(x,y,s,[24.,top,602.,23.]),"text":text,"size":13.*s,"color":[201,224,233]}));
        };
        match self.custom {
            Some(0) => {
                caption(244., "Geometry");
                caption(310., "Material");
                caption(502., if self.style_target == 7 { "Track handle shape" } else { "Artwork for the whole workspace" });
            }
            Some(1) => {
                let panel = &self.panels[self.panel_target];
                if !panel.gradient {
                    caption(
                        405.,
                        "Turn on the gradient to blend two colors across the panel.",
                    );
                }
            }
            Some(2) if self.panels[self.panel_target].lights.is_empty() => {
                caption(
                    268.,
                    "Add a light to see its color, shape and position on the selected panel.",
                );
                add_light_preview(faces, x, y, s);
            }
            Some(3) => {
                caption(166., "Clip finish");
                caption(272., "Waveform");
                artwork.push(settings.clip_preview(
                    rect(x, y, s, [24., 344., 602., 84.]),
                    self.finish_name(),
                    self.palette_name(),
                ));
                if self.clip_style != 2 {
                    caption(450., "Select Porcelain to tint the clip body.");
                }
            }
            Some(4) => {
                if self.color_target == 2 && self.text_style == 0 {
                    caption(290., "Choose Flat color or Outlined for custom lettering.");
                    return;
                } else {
                    caption(290., COLORS[self.color_target]);
                }
                let color = self.picker.color();
                faces.push(json!({"rect":rect(x,y,s,[24.,528.,42.,30.]),"color":color,"alpha":1.,"radius":3.}));
                labels.push(json!({"rect":rect(x,y,s,[78.,528.,540.,30.]),"text":format!("#{:02X}{:02X}{:02X}",color[0],color[1],color[2]),"size":14.*s,"color":[235,243,247]}));
            }
            _ => {}
        }
    }
}

fn add_light_preview(faces: &mut Vec<Value>, x: f64, y: f64, s: f64) {
    // Illustrate a light before the first fixture is added.
    for i in 0..18 {
        let radius = 110. - i as f64 * 5.;
        faces.push(
            json!({"rect":rect(x,y,s,[325.-radius,420.-radius,radius*2.,radius*2.]),
            "circle":true,"color":[255,210,174],"radius":0.,"alpha":0.045}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workstation::{cardinal_theme::Theme, panel_layout::Viewport};

    #[test]
    fn independent_choices_round_trip_and_do_not_change_other_panels() {
        let mut guide = Onboarding::default();
        guide.base_theme = serde_json::from_str(include_str!(
            "../Art/AudioWorkstation/CardinalThemes/July.json"
        ))
        .unwrap();
        for (geometry, _) in GEOMETRIES.iter().enumerate() {
            for (material, _) in MATERIALS.iter().enumerate() {
                guide.geometry_choice[0] = geometry;
                guide.material_choice[0] = material;
                let parsed = Theme::parse(guide.custom_document()).unwrap();
                let doc = &parsed.document;
                assert_eq!(
                    doc["element_geometry"]["panel:panel_top"],
                    GEOMETRIES[geometry].0
                );
                assert_eq!(
                    doc["element_materials"]["panel:panel_top"],
                    MATERIALS[material].0
                );
                assert_eq!(doc["element_materials"]["panel:panel_bottom"], "original");
                assert!(!parsed.needs_crystal_artwork());
            }
        }
    }

    #[test]
    fn theme_sections_fit_and_keep_actions_separate() {
        let mut guide = Onboarding::default();
        guide.open = true;
        guide.page = 1;
        guide.panels[0].gradient = true;
        guide.panels[0].lights = vec![Default::default(); 4];
        guide.clip_style = 2;
        for (width, height) in [(640., 360.), (1280., 720.), (1509., 966.)] {
            let view = Viewport {
                width,
                height,
                canvas_scale: 1.,
            };
            for step in 0..=LAST_STEP {
                guide.custom = Some(step);
                let (card, s) = guide.geometry(view);
                let mut controls: Vec<Rect> =
                    guide.buttons(view).into_iter().map(|(r, _, _)| r).collect();
                let [x, y, w, h] = card;
                controls.extend(
                    guide
                        .sliders()
                        .into_iter()
                        .map(|(_, _, r)| rect(x, y, s, r)),
                );
                if let Some(mut area) = guide.picker_area() {
                    area[3] += 26.;
                    controls.push(rect(x, y, s, area));
                }
                for (i, &[a, b, c, d]) in controls.iter().enumerate() {
                    assert!(a >= x && b >= y && a + c <= x + w + 0.01 && b + d <= y + h + 0.01);
                    for &[u, v, m, n] in &controls[..i] {
                        assert!(
                            a + c <= u || u + m <= a || b + d <= v || v + n <= b,
                            "theme section {step} has overlapping controls"
                        );
                    }
                }
            }
        }
    }
}
