//! Shared, scrollable choices for routing and arrangement gestures. Menu rows
//! carry stable document IDs so a reorder never silently targets another lane.
use super::piano_roll::Input;
use serde_json::{Value, json};
#[derive(Default)]
pub(crate) struct Menu {
    title: Option<&'static str>,
    rows: Vec<Value>,
    origin: [f64; 2],
    first: usize,
    hover: Option<usize>,
    held: bool,
}

impl Menu {
    pub fn active(&self) -> bool {
        !self.rows.is_empty()
    }
    // A menu closes on mouse-down. Keep the rest of that click out of
    // the timeline and any insert controls under the dismissed menu.
    pub fn captures_input(&self) -> bool {
        self.active() || self.held
    }
    pub fn open(&mut self, rows: Vec<Value>, p: [f64; 2]) {
        *self = Self {
            rows,
            origin: p,
            held: true,
            ..Default::default()
        };
    }
    pub fn context(&mut self, title: &'static str, rows: Vec<Value>, p: [f64; 2]) {
        self.open(rows, p);
        self.title = Some(title);
    }
    fn row_height(&self) -> f64 {
        if self.title.is_some() { 25. } else { 26. }
    }
    fn header(&self) -> f64 {
        if self.title.is_some() { 30. } else { 4. }
    }
    fn bounds(&self, [w, h]: [f64; 2]) -> ([f64; 4], usize) {
        if self.title.is_none() {
            let n = self
                .rows
                .len()
                .min(256)
                .min(((h - 24.) / 26.).max(1.) as usize);
            let width = (w - 12.).clamp(48., 316.);
            let height = n as f64 * 26. + 8.;
            return (
                [
                    self.origin[0].clamp(4., (w - width - 4.).max(4.)),
                    self.origin[1].clamp(4., (h - height - 4.).max(4.)),
                    width,
                    height,
                ],
                n,
            );
        }
        let n = self
            .rows
            .len()
            .min(256)
            .min(((h - 24. - self.header()) / self.row_height()).max(1.) as usize);
        let width = (w - 12.).clamp(48., 252.);
        let height = n as f64 * self.row_height() + self.header() + 5.;
        (
            [
                self.origin[0].clamp(6., (w - width - 4.).max(6.)),
                self.origin[1].clamp(6., (h - height - 4.).max(6.)),
                width,
                height,
            ],
            n,
        )
    }
    pub fn update(&mut self, input: &Input, view: [f64; 2]) -> Option<Value> {
        if !self.active() {
            self.held = input.left;
            return None;
        }
        let ([x, y, w, _], n) = self.bounds(view);
        let pressed = input.left && !self.held;
        self.held = input.left;
        if input.escape {
            self.rows.clear();
            return None;
        }
        self.first = (self.first as f64
            - input.wheel[1].signum() * if input.wheel[1] == 0. { 0. } else { 3. })
        .clamp(0., (self.rows.len() - n) as f64) as usize;
        self.hover = input.pointer.and_then(|[px, py]| {
            let offset = py - y - self.header();
            (px >= x && px < x + w && offset >= 0. && offset < n as f64 * self.row_height())
                .then(|| self.first + (offset / self.row_height()) as usize)
        });
        if self.hover.is_some_and(|i| self.rows[i]["enabled"] == false) {
            self.hover = None;
            return None;
        }
        if pressed {
            let picked = self.hover.and_then(|i| self.rows.get(i).cloned());
            self.rows.clear();
            return picked;
        }
        None
    }
    pub fn surface(&self, view: [f64; 2]) -> Value {
        let (bounds, n) = self.bounds(view);
        let [x, y, w, h] = bounds;
        let mut faces = vec![json!({"rect":bounds,"color":[20,22,29],"alpha":0.99,"radius":5.})];
        let mut labels = Vec::new();
        let mut accessibility = Vec::new();
        let mut text_color = [244, 246, 252];
        let mut disabled = [140, 140, 140];
        let mut hover = [56, 92, 128];
        let mut clip = bounds;
        if let Some(title) = self.title {
            // Cardinal DawContextMenuStyle.h and DawLaneRenderSystem.cpp.
            let theme = super::cardinal_theme::selected(&super::cardinal_theme::root())
                .ok()
                .flatten();
            let color = |key: &str, base: [f32; 4]| {
                let c = theme.as_ref().map_or(base, |t| t.surface(key, base));
                [c[0], c[1], c[2]]
            };
            let rgb = |c: [f32; 3], gain: f32| c.map(|v| (v * 255. * gain).round() as u8);
            let panel = color("context_menu_panel", [0.8, 0.8, 0.8, 1.]);
            let ink = color("context_menu_text", [0., 0., 0., 1.]);
            text_color = rgb(ink, 1.);
            hover = rgb(color("context_menu_hover", [0.85, 0.9, 0.9, 1.]), 1.);
            disabled = rgb(std::array::from_fn(|i| ink[i] * 0.45 + panel[i] * 0.55), 1.);
            clip = [x - 5., y - 5., w + 5., h + 5.];
            let face = |r: [f64; 4], gain: f32| json!({"rect":r,"color":rgb(panel,gain),"alpha":1.,"radius":0.});
            faces = vec![
                face(clip, 1.16),
                face(bounds, 1.),
                face([x, y, 1., h], 0.72),
                face([x + w - 1., y, 1., h], 0.72),
                face([x, y + h - 5., w, 5.], 0.84),
            ];
            labels.push(json!({"text":title,"rect":[x+8.,y,w-16.,30.],"size":13.,"center":false,"color":text_color}));
        }
        for (i, row) in self.rows.iter().skip(self.first).take(n).enumerate() {
            let top = y + self.header() + i as f64 * self.row_height();
            let rect = [
                x + 4.,
                top,
                w - 8.,
                self.row_height() - if self.title.is_some() { 1. } else { 0. },
            ];
            if self.hover == Some(self.first + i) {
                faces.push(json!({"rect":rect,"color":hover,"alpha":1.,"radius":if self.title.is_some(){0.}else{3.}}));
            }
            if let Some(color) = row["color"].as_u64() {
                faces.push(json!({"rect":[x+w-27.,top+6.,14.,14.],"color":[color>>16,(color>>8)&255,color&255],"alpha":1.,"radius":3.}));
            }
            let mut text =
                super::plugin_surface::label_text(row["label"].as_str().unwrap_or(""), 90);
            if self.title.is_some() {
                text.make_ascii_uppercase();
            }
            if row["enabled"] != false {
                accessibility.push(super::localization::button(
                    format!("choice-{i}"),
                    text.clone(),
                    rect,
                ));
            }
            labels.push(json!({"text":text,"rect":[x+12.,top,w-24.,self.row_height()],"size":13.,"center":false,"color":if row["enabled"]==false{disabled}else{text_color}}));
        }
        if self.rows.len() > n {
            let step = (h - self.header() - 5.) / self.rows.len() as f64;
            faces.push(json!({"rect":[x+w-4.,y+self.header()+self.first as f64*step,3.,n as f64*step],"color":[190,204,230],"radius":1.,"alpha":1.}));
        }
        json!({"clip":clip,"labels":labels,"browser_faces":faces,"accessibility":accessibility})
    }
}

pub(crate) fn inputs(id: &str, count: usize, left: Option<usize>) -> Vec<Value> {
    let mut rows = vec![];
    if let Some(l) = left {
        for r in 0..count {
            if l != r {
                rows.push(
                    json!({"label":format!("L  IN{}     R  IN{}",l+1,r+1),"input":id,"pair":[l,r]}),
                );
            }
        }
    } else {
        rows.push(json!({"label":"Desktop Audio","input":id,"desktop":true}));
        rows.push(json!({"label":"VM1","input":id,"virtual":true}));
        for i in 0..count {
            rows.push(json!({"label":format!("Mono   IN{}",i+1),"input":id,"index":i}));
            if count > 1 {
                rows.push(json!({"label":format!("Stereo   L  IN{}    >  choose R",i+1),"input":id,"left":i,"count":count}));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_menu_clamps_and_disabled_rows_never_dispatch() {
        let mut m = Menu::default();
        let view = [640., 480.];
        m.context(
            "CLIP",
            vec![
                json!({"label":"Paste here","enabled":false}),
                json!({"label":"Copy"}),
            ],
            [639., 479.],
        );
        let ([x, y, w, h], _) = m.bounds(view);
        assert_eq!((w, h), (252., 85.));
        assert!(x + w <= 640. && y + h <= 480.);
        let mut input = Input {
            pointer: Some([x + 15., y + 35.]),
            ..Default::default()
        };
        m.update(&input, view);
        input.left = true;
        assert!(m.update(&input, view).is_none() && m.active());
        input.left = false;
        input.pointer = Some([x + 15., y + 60.]);
        m.update(&input, view);
        assert!(super::super::plugin_surface::valid(
            &json!({"groups":[m.surface(view)]})
        ));
        input.left = true;
        assert_eq!(m.update(&input, view).unwrap()["label"], "Copy");
    }
    #[test]
    fn input_menu_fits_viewport_scrolls_and_swallows_the_entire_click() {
        let view = [800., 480.];
        let mut menu = Menu::default();
        menu.open(inputs("lane", 256, None), [795., 475.]);
        let ([x, y, w, h], n) = menu.bounds(view);
        assert!(x + w <= view[0] && y + h <= view[1] && n < menu.rows.len());
        let mut i = Input {
            pointer: Some([x + 15., y + 14.]),
            ..Default::default()
        };
        menu.update(&i, view);
        assert!(super::super::plugin_surface::valid(
            &json!({"groups":[menu.surface(view)]})
        ));
        i.wheel = [0., -1.];
        menu.update(&i, view);
        i.wheel = [0., 0.];
        i.left = true;
        let row = menu.update(&i, view).unwrap();
        assert_eq!(row["left"], 0);
        assert!(menu.captures_input() && !menu.active());
        assert!(menu.update(&i, view).is_none());
        assert!(menu.captures_input());
        i.left = false;
        menu.update(&i, view);
        assert!(!menu.captures_input());
        let other = inputs("lane", 3, Some(2));
        assert_eq!(other.len(), 2);
        assert_eq!(other[0]["pair"], json!([2, 0]));
    }
}
