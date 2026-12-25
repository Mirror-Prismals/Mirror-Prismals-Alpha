use super::*;

#[derive(Default)]
pub(super) struct Canvas {
    page: usize,
    tool: usize,
    ink: usize,
    width: usize,
    origin: Option<[f64; 2]>,
    moving: Option<[f64; 2]>,
    drawing: Option<[f64; 2]>,
    resizing: bool,
}

const WIDTHS: [f32; 5] = [3., 6., 12., 20., 32.];
type Rect = [f64; 4];
fn scale(s: &Sticker, r: [f32; 4]) -> f32 {
    if s.resize == 1 {
        (r[2] / s.reference_size[0])
            .min(r[3] / s.reference_size[1])
            .max(0.001)
    } else {
        1.
    }
}
fn center(s: &Sticker, r: [f32; 4]) -> [f32; 2] {
    std::array::from_fn(|i| r[i] + r[i + 2] * s.anchor[i] + s.offset[i] * scale(s, r))
}
fn face(r: Rect, c: [u8; 3], radius: f64) -> Value {
    json!({"rect":r,"color":c,"alpha":1.,"radius":radius})
}
fn outline(f: &mut Vec<Value>, [x, y, w, h]: Rect) {
    if w <= 0. || h <= 0. {
        return;
    }
    for a in [
        [x, y, w, 2.],
        [x, y + h - 2., w, 2.],
        [x, y, 2., h],
        [x + w - 2., y, 2., h],
    ] {
        f.push(face(a, [76, 203, 255], 0.));
    }
}
impl Editor {
    fn box_rect(&self, v: Viewport) -> Rect {
        let w = (v.width - 12.).clamp(1., 576.);
        let h = (v.height - 12.).clamp(
            1.,
            if self.color_channel.is_some() {
                244.
            } else {
                208.
            },
        );
        let [x, y] = self
            .canvas
            .origin
            .unwrap_or([(v.width - w) / 2., (v.height - h) / 2.]);
        [
            x.clamp(0., (v.width - w).max(0.)),
            y.clamp(0., (v.height - h).max(0.)),
            w,
            h,
        ]
    }
    pub(super) fn picker_rect(&self, v: Viewport) -> Rect {
        let [x, y, w, h] = self.box_rect(v);
        [x + 12., y + 42., (w - 24.).max(1.), (h - 84.).max(1.)]
    }
    pub(super) fn buttons(&self, v: Viewport) -> Vec<(Rect, String, usize)> {
        let [x, y, w, h] = self.box_rect(v);
        let mut result = vec![];
        let step = (h - 12.) / 6.;
        let mut row = |n: usize, items: &[(usize, &str)]| {
            let col = (w - 12.) / items.len() as f64;
            for (j, &(id, label)) in items.iter().enumerate() {
                result.push((
                    [
                        x + 7. + j as f64 * col,
                        y + 6. + n as f64 * step,
                        (col - 3.).max(1.),
                        (step - 3.).max(1.),
                    ],
                    label.to_owned(),
                    id,
                ));
            }
        };
        row(
            0,
            &[
                (90, "Drag tools"),
                (2, "Undo"),
                (3, "Redo"),
                (0, "Save copy"),
                (1, "Cancel"),
            ],
        );
        row(
            1,
            &[
                (100, "Paint"),
                (101, "Panel"),
                (102, "Object"),
                (103, "Backdrop"),
                (70, "Lights"),
            ],
        );
        let p = &self.design.panels[self.selected];
        match self.canvas.page {
            0 => {
                row(
                    2,
                    &[
                        (110, "Select"),
                        (111, "Brush"),
                        (112, "Fill"),
                        (113, "Erase"),
                        (114, "Rectangle"),
                        (115, "Diamond"),
                        (116, "Triangle"),
                        (117, "Circle"),
                        (118, "Hexagon"),
                    ],
                );
                row(
                    3,
                    &[
                        (120, "Ink 1"),
                        (121, "Ink 2"),
                        (122, "Ink 3"),
                        (123, "Ink 4"),
                        (124, "Edit ink"),
                        (125, &format!("{} px", WIDTHS[self.canvas.width])),
                    ],
                );
                row(
                    4,
                    &[
                        (4, ["Top", "Bottom", "Left", "Right"][self.selected]),
                        (14, "Duplicate"),
                        (15, "Delete"),
                        (32, "Next object"),
                        (
                            36,
                            if self.design.motion {
                                "Motion on"
                            } else {
                                "Motion off"
                            },
                        ),
                    ],
                );
            }
            1 => {
                row(
                    2,
                    &[
                        (4, ["Top", "Bottom", "Left", "Right"][self.selected]),
                        (
                            60,
                            ["Original", "Classic", "Porcelain"][p.geometry as usize],
                        ),
                        (
                            61,
                            [
                                "Original finish",
                                "Rainbow",
                                "Gem",
                                "Liquid ink",
                                "Aluminum",
                                "Porcelain",
                                "Amethyst",
                                "Plum",
                                "Tinted center",
                                "Reserved",
                                "Black ink",
                                "Painted",
                                "Ruby",
                            ][p.surface as usize],
                        ),
                        (26, "Reset panel"),
                    ],
                );
                row(
                    3,
                    &[
                        (20, &format!("Border {}", p.border)),
                        (21, &format!("Inset {}", p.inset)),
                        (27, &format!("Corner {}", p.corner)),
                        (24, &format!("Stripes {}", p.stripes)),
                        (25, &format!("Fill {:.0}%", p.face * 100.)),
                        (23, &format!("Ink {}", p.channel + 1)),
                    ],
                );
                row(
                    4,
                    &[
                        (71, "Playhead"),
                        (74, "Overview"),
                        (40, "Save panel"),
                        (
                            41,
                            self.presets
                                .get(self.preset_index)
                                .map_or("No presets", |p| p.0.as_str()),
                        ),
                        (42, "Apply preset"),
                    ],
                );
            }
            2 => {
                row(
                    2,
                    &[
                        (32, "Next object"),
                        (5, "Deselect"),
                        (14, "Duplicate"),
                        (15, "Delete"),
                    ],
                );
                if let Some(s) = self.sticker.and_then(|i| self.design.stickers.get(i)) {
                    row(
                        3,
                        &[
                            (9, &format!("{:.0} deg", s.rotation)),
                            (10, &format!("{:.0} x {:.0}", s.size[0], s.size[1])),
                            (11, &format!("{:.0}% opacity", s.opacity * 100.)),
                            (12, &format!("Ink {}", s.channel + 1)),
                            (13, if s.clip { "Clipped" } else { "Unclipped" }),
                            (8, ["Fixed", "Scale", "Tile"][s.resize as usize]),
                        ],
                    );
                    row(
                        4,
                        &[
                            (7, "Anchor"),
                            (16, if s.linked_color { "Linked" } else { "Original" }),
                            (
                                17,
                                ["Static", "Playing", "Recording", "Beat", "Output"]
                                    [s.binding as usize],
                            ),
                            (18, &format!("{:.0}% effect", s.response * 100.)),
                            (19, &format!("Group {}", s.group)),
                        ],
                    );
                }
            }
            _ => {
                let entries = crate::workstation::background::entries();
                row(
                    2,
                    &[
                        (
                            50,
                            entries
                                .get(self.background_choice)
                                .map_or("None", |e| e.name.as_str()),
                        ),
                        (51, "Add layer"),
                        (53, "Remove last"),
                    ],
                );
                row(
                    3,
                    &[
                        (52, "Blend last two"),
                        (55, "Blend amount"),
                        (54, "Save backdrop"),
                    ],
                );
            }
        }
        result
    }
    pub(super) fn canvas_action(&mut self, id: usize, d: f32) {
        match id {
            100..=103 => {
                self.canvas.page = id - 100;
                self.canvas.tool = 0;
            }
            110..=118 => self.canvas.tool = id - 110,
            120..=123 => {
                self.canvas.ink = id - 120;
                if self.canvas.tool == 0 {
                    if let Some(i) = self.sticker {
                        self.checkpoint();
                        let s = &mut self.design.stickers[i];
                        s.channel = id - 120;
                        s.linked_color = true;
                    }
                }
            }
            124 => {
                let i = self.canvas.ink;
                self.color_picker
                    .set(self.design.palette[i].map(|v| (v * 255.).round() as u8));
                self.color_channel = Some(i);
            }
            125 => self.canvas.width = (self.canvas.width + if d < 0. { 4 } else { 1 }) % 5,
            _ => {}
        }
    }
    fn selection_rect(&self, bounds: [[f32; 4]; 4]) -> Option<Rect> {
        let s = self.design.stickers.get(self.sticker?)?;
        let r = bounds[s.panel];
        if r[2] <= 0. || r[3] <= 0. || s.resize == 2 {
            return None;
        }
        let [x, y] = center(s, r);
        let [w, h] = s.size.map(|v| v * scale(s, r));
        Some([x - w / 2., y - h / 2., w, h].map(f64::from))
    }
    pub(super) fn end_canvas_drag(&mut self) {
        self.canvas.moving = None;
        self.canvas.resizing = false;
        self.drag = None;
        if self.canvas.drawing.take().is_none() || self.canvas.tool != 1 {
            return;
        }
        let Some(s) = self.sticker.and_then(|i| self.design.stickers.get_mut(i)) else {
            return;
        };
        // Fit the transform to the entire stroke, retaining its position.
        for j in 0..2 {
            let lo = s
                .vertices
                .iter()
                .map(|p| p[j])
                .fold(f32::INFINITY, f32::min);
            let hi = s
                .vertices
                .iter()
                .map(|p| p[j])
                .fold(f32::NEG_INFINITY, f32::max);
            let mid = (lo + hi) * 0.5;
            s.offset[j] += mid * s.size[j];
            s.size[j] *= hi - lo;
            for p in &mut s.vertices {
                p[j] = (p[j] - mid) / (hi - lo);
            }
        }
        self.publish();
    }
    pub(super) fn canvas_input(
        &mut self,
        p: [f64; 2],
        input: &Input,
        v: Viewport,
        pressed: bool,
    ) -> bool {
        let bounds = shared().lock().unwrap().bounds;
        if let Some([dx, dy]) = self.canvas.moving {
            self.canvas.origin = Some([p[0] - dx, p[1] - dy]);
            return true;
        }
        if let (Some(start), Some(i)) = (self.canvas.drawing, self.sticker) {
            let s = &mut self.design.stickers[i];
            let r = bounds[s.panel];
            let q = [
                p[0].clamp(0., v.width) as f32,
                p[1].clamp(0., v.height) as f32,
            ];
            if self.canvas.tool == 1 {
                let a = start.map(|a| a as f32);
                let len = (q[0] - a[0]).hypot(q[1] - a[1]);
                if len < 1.5 {
                    return true;
                }
                if s.vertices.len() + 4 > 2048 {
                    self.notice = Some("Stroke full. Start another stroke.".into());
                    return true;
                }
                let k = WIDTHS[self.canvas.width] * 0.5 / len;
                let [dx, dy] = [(q[0] - a[0]) * k, (q[1] - a[1]) * k];
                let c = center(s, r);
                let n = s.vertices.len();
                for (pt, t, u) in [(a, -1., -1.), (q, 1., -1.), (q, 1., 1.), (a, -1., 1.)] {
                    s.vertices.push([
                        (pt[0] + t * dx - u * dy - c[0]) / s.size[0],
                        (pt[1] + t * dy + u * dx - c[1]) / s.size[1],
                        0.,
                    ]);
                }
                s.triangles.extend([[n, n + 1, n + 2], [n, n + 2, n + 3]]);
                self.canvas.drawing = Some(p);
            } else {
                for j in 0..2 {
                    s.size[j] = (q[j] - start[j] as f32).abs().clamp(4., 4096.);
                    s.offset[j] = (q[j] + start[j] as f32) * 0.5 - r[j] - r[j + 2] * s.anchor[j];
                }
            }
            self.publish();
            return true;
        }
        if let Some(i) = self.sticker {
            let r = bounds[self.design.stickers[i].panel];
            if self.canvas.resizing {
                let s = &mut self.design.stickers[i];
                let c = center(s, r);
                s.size = std::array::from_fn(|j| {
                    ((p[j] as f32 - c[j]).abs() * 2. / scale(s, r)).clamp(4., 4096.)
                });
                self.publish();
                return true;
            }
            if let Some(old) = self.drag {
                let group = self.design.stickers[i].group;
                for (j, s) in self.design.stickers.iter_mut().enumerate() {
                    if j == i || (group != 0 && s.group == group) {
                        let zoom = scale(s, bounds[s.panel]);
                        for k in 0..2 {
                            s.offset[k] =
                                (s.offset[k] + (p[k] - old[k]) as f32 / zoom).clamp(-9999., 9999.);
                        }
                    }
                }
                self.drag = Some(p);
                self.publish();
                return true;
            }
        }
        let box_r = self.box_rect(v);
        if contains(box_r, p) {
            if pressed
                && input.left
                && self
                    .buttons(v)
                    .iter()
                    .any(|(r, _, id)| *id == 90 && contains(*r, p))
            {
                self.canvas.moving = Some([p[0] - box_r[0], p[1] - box_r[1]]);
                return true;
            }
            return false;
        }
        if !pressed {
            return true;
        }
        self.notice = None;
        if self.canvas.tool == 0
            && input.left
            && self
                .selection_rect(bounds)
                .is_some_and(|[x, y, w, h]| contains([x + w - 9., y + h - 9., 18., 18.], p))
        {
            self.checkpoint();
            self.canvas.resizing = true;
            return true;
        }
        let hit = self
            .design
            .stickers
            .iter()
            .rposition(|s| sticker_hit(s, bounds[s.panel], p));
        let panel = bounds
            .iter()
            .position(|r| r[2] > 0. && r[3] > 0. && contains(r.map(f64::from), p));
        if input.right || self.canvas.tool == 0 {
            self.sticker = hit;
            if let Some(i) = hit {
                self.selected = self.design.stickers[i].panel;
                if input.left {
                    self.checkpoint();
                    self.drag = Some(p);
                }
            } else if let Some(i) = panel {
                self.selected = i;
            }
            return true;
        }
        if self.canvas.tool == 3 {
            if let Some(i) = hit {
                self.checkpoint();
                self.design.stickers.remove(i);
                self.sticker = None;
                self.publish();
            } else if let Some(i) = panel {
                self.checkpoint();
                self.design.panels[i].face = 0.;
                self.publish();
            }
            return true;
        }
        let Some(i) = panel else {
            self.notice = Some("Draw on a visible panel.".into());
            return true;
        };
        self.selected = i;
        if self.canvas.tool == 2 {
            self.checkpoint();
            if let Some(j) = hit {
                self.sticker = Some(j);
                let s = &mut self.design.stickers[j];
                s.channel = self.canvas.ink;
                s.linked_color = true;
            } else {
                self.sticker = None;
                let a = &mut self.design.panels[i];
                a.channel = self.canvas.ink;
                a.face = 1.;
            }
        } else {
            if self.design.stickers.len() >= 64 {
                self.notice = Some("64 objects. Delete one to draw more.".into());
                return true;
            }
            self.checkpoint();
            let r = bounds[i];
            let mut s = primitive(self.canvas.tool.saturating_sub(4));
            s.channel = self.canvas.ink;
            s.panel = i;
            s.clip = true;
            s.reference_size = [r[2], r[3]];
            s.anchor = std::array::from_fn(|j| ((p[j] as f32 - r[j]) / r[j + 2]).clamp(0., 1.));
            if self.canvas.tool == 1 {
                s.name = "Brush".into();
                s.size = [WIDTHS[self.canvas.width]; 2];
            }
            self.sticker = Some(self.design.stickers.len());
            self.design.stickers.push(s);
            self.canvas.drawing = Some(p);
        }
        self.publish();
        true
    }
    pub(super) fn canvas_surface(&self, v: Viewport) -> Value {
        let mut faces = vec![];
        let mut labels = vec![];
        let bounds = shared().lock().unwrap().bounds;
        outline(&mut faces, bounds[self.selected].map(f64::from));
        if self.canvas.tool == 0 {
            if let Some(r @ [x, y, w, h]) = self.selection_rect(bounds) {
                outline(&mut faces, r);
                faces.push(face(
                    [x + w - 6., y + h - 6., 12., 12.],
                    [255, 255, 255],
                    2.,
                ));
            }
        }
        let b @ [x, y, w, h] = self.box_rect(v);
        faces.push(face(b, [24, 30, 40], 10.));
        let mut access = vec![];
        if self.color_channel.is_some() {
            let r = self.picker_rect(v);
            faces.extend(self.color_picker.draw(r));
            access.extend(self.color_picker.accessibility(r));
            labels.push(json!({"rect":[x,y,w,36.],"text":"Pick a color   /   Click outside to finish","size":13.,"center":true,"color":[236,243,250]}));
        } else {
            let rgb = self
                .design
                .palette
                .map(|c| c.map(|n| (255. * n).round() as u8));
            for (r, text, id) in self.buttons(v) {
                access.push(crate::workstation::localization::button(
                    format!("theme-studio-{id}"),
                    &text,
                    r,
                ));
                let active = id == 100 + self.canvas.page
                    || id == 110 + self.canvas.tool
                    || id == 120 + self.canvas.ink;
                let color = if active {
                    [33, 110, 195]
                } else if id == 0 {
                    [28, 126, 105]
                } else {
                    [53, 64, 81]
                };
                faces.push(face(r, color, 4.));
                let [a, t, rw, rh] = r;
                if (120..=123).contains(&id) {
                    faces.push(face(
                        [a + 4., t + 4., (rw - 8.).max(1.), (rh - 8.).max(1.)],
                        rgb[id - 120],
                        2.,
                    ));
                } else if (114..=118).contains(&id) {
                    let shape = primitive(id - 114);
                    let side = (rh - 8.).min(rw - 8.).max(1.);
                    for f in shape.triangles {
                        let pts = f.map(|k| {
                            let p = shape.vertices[k];
                            [
                                a + rw * 0.5 + side * p[0] as f64,
                                t + rh * 0.5 + side * p[1] as f64,
                            ]
                        });
                        let mut icon = face(r, rgb[self.canvas.ink], 0.);
                        icon["polygon"] = json!([pts[0], pts[1], pts[2], pts[2]]);
                        faces.push(icon);
                    }
                } else {
                    let mut label = r;
                    if id == 71 || id == 74 {
                        let i = id - 71;
                        faces.push(face(
                            [a + 4., t + rh / 2. - 5., 10., 10.],
                            self.design.indicators[i].unwrap_or(self.original_indicators[i]),
                            2.,
                        ));
                        label[0] += 12.;
                        label[2] = (rw - 12.).max(1.);
                    }
                    let limit = ((label[2] - 6.) / 6.5).max(1.) as usize;
                    let shown: String = text.chars().take(limit).collect();
                    labels.push(json!({"rect":label,"text":shown,"size":12.,"center":true,"color":[241,246,252]}));
                }
            }
            let hint = match self.canvas.page {
                0 => match self.canvas.tool {
                    0 => "Click a panel or drag an object. Pull its lower corner to resize.",
                    1 => "Drag on a panel to paint. Edit ink changes every linked object.",
                    2 => "Click a panel or object to fill it with the selected ink.",
                    3 => "Click an object to erase it, or a panel to clear its fill.",
                    _ => "Drag on a panel to draw a shape. Choose Select to move it.",
                },
                1 => "Click a panel to target it. Scroll over a value to adjust it.",
                2 => {
                    if self.sticker.is_some() {
                        "Drag to move. Scroll on a value to adjust it."
                    } else {
                        "Select an object on a panel to edit its properties."
                    }
                }
                _ => "Choose a layer, add it, then save the backdrop separately.",
            };
            let info = if self.canvas.page == 3 {
                format!("{} layers   /   {hint}", self.background_blocks.len())
            } else {
                hint.into()
            };
            labels.push(json!({"rect":[x+6.,y+h-36.,w-12.,30.],"text":self.notice.as_deref().unwrap_or(&info),"size":12.,"center":true,"color":[178,215,240]}));
        }
        json!({"studio_revision":self.revision,"clip":[0.,0.,v.width,v.height],"browser_faces":faces,"labels":labels,"accessibility":access})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stroke_transform_keeps_ink_in_place_and_survives_save() {
        let mut e = Editor::default();
        e.canvas.tool = 1;
        e.canvas.drawing = Some([150., 50.]);
        e.checkpoint();
        let mut s = primitive(0);
        s.panel = 0;
        s.vertices[1][0] = 2.;
        s.vertices[2][0] = 2.;
        e.design.stickers.push(s);
        e.sticker = Some(0);
        let bounds = [0., 0., 400., 120.];
        let point = |s: &Sticker| center(s, bounds)[0] + s.vertices[1][0] * s.size[0];
        let x = point(&e.design.stickers[0]);
        e.end_canvas_drag();
        let restored = Design::parse(&e.document()).unwrap();
        assert_eq!(point(&restored.stickers[0]), x);
        assert_eq!(restored.stickers[0].size[0], 160.);
        e.history(true);
        assert!(e.sticker.is_none() && e.design.stickers.is_empty());
        e.history(false);
        assert_eq!(point(&e.design.stickers[0]), x);
        e.close();
    }

    #[test]
    fn all_tool_pages_fit_and_have_clickable_faces() {
        let mut e = Editor::default();
        let view = Viewport {
            width: 640.,
            height: 360.,
            canvas_scale: 0.5,
        };
        e.design.stickers.push(primitive(1));
        e.sticker = Some(0);
        for page in 0..4 {
            e.canvas.page = page;
            let group = e.canvas_surface(view);
            for (r, _, _) in e.buttons(view) {
                assert!(
                    r[0] >= 0.
                        && r[1] >= 0.
                        && r[0] + r[2] <= view.width
                        && r[1] + r[3] <= view.height
                );
                assert!(
                    group["browser_faces"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|f| f["rect"] == json!(r))
                );
            }
            assert!(crate::workstation::plugin_surface::valid(
                &json!({"groups":[group]})
            ));
        }
    }
}
