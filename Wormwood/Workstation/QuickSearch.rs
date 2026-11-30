//! Floating catalog search. Uses the existing catalog and command routes;
//! presentation is inexpensive unlit UI, never a live artwork bake.
use super::*;

#[derive(Default)]
pub(crate) struct QuickSearch {
    pub open: bool,
    selection: usize,
    first: usize,
    enter: bool,
    pointer_tail: bool,
}
impl Ui {
    pub(crate) fn quick_layout(&self, view: Viewport, catalog: &[Value]) -> Result<Layout, String> {
        let mut l = layout_filtered(
            view,
            &super::super::panel_motion::State::default().snapshot(),
            Options::default(),
            catalog,
            0,
            0.,
            &self.query,
        )?;
        let c = view
            .ui_scale()
            .min((view.width / 360.).min(view.height / 240.))
            .max(0.1);
        let width = (660. * c).min((view.width - 24. * c).max(0.));
        let count = ((view.height / c - 160.) / 36.).floor().clamp(1., 9.) as usize;
        let height = (100. + count as f64 * 36.) * c;
        l.clip = [
            (view.width - width) * 0.5,
            (view.height - height) * 0.5,
            width,
            height,
        ];
        l.search = [
            l.clip[0] + 16. * c,
            l.clip[1] + 16. * c,
            width - 32. * c,
            32. * c,
        ];
        l.content = [
            l.clip[0] + 8. * c,
            l.clip[1] + 64. * c,
            width - 16. * c,
            count as f64 * 36. * c,
        ];
        l.back = [0.; 4];
        l.imports = [[0.; 4]; 1];
        l.categories = [[0.; 4]; 4];
        l.scale = c;
        l.previews = false;
        l.rows.retain(|r| r.item.is_some());
        for (i, row) in l.rows.iter_mut().enumerate() {
            row.rect = [
                l.content[0],
                l.content[1] + (i as f64 - self.quick.first as f64) * 36. * c,
                l.content[2],
                36. * c,
            ];
        }
        l.minimum = 0.;
        Ok(l)
    }
    /// Capture the whole opening/closing sample so shortcuts never leak through.
    pub(crate) fn quick_input(
        &mut self,
        input: &Value,
        view: Viewport,
        catalog: &[Value],
        blocked: bool,
    ) -> Result<bool, String> {
        let events = input["browser_keys"].as_array();
        let shortcut = input["quick_search_pressed"].as_bool().unwrap_or_else(|| events.is_some_and(|es| {
            es.iter()
                .any(|e| e[0] == 32 && e[1].as_i64().unwrap_or(0) & 4 != 0)
        }));
        let was_open = self.quick.open;
        let pointer_tail = self.quick.pointer_tail;
        self.quick.pointer_tail = input["left"] == true && (was_open || pointer_tail);
        self.quick.enter = false;
        if blocked || input["focused"] == false || input["transport_pointer_cancelled"] == true {
            self.quick.open = false;
            if was_open {
                self.search_active = false;
                self.cancel();
            }
            return Ok(was_open || pointer_tail);
        }
        if shortcut {
            self.quick.open = !self.quick.open;
            self.search_active = self.quick.open;
            self.quick.selection = 0;
            self.quick.first = 0;
            self.cancel();
        }
        if !self.quick.open {
            return Ok(was_open || shortcut || pointer_tail);
        }
        let l = self.quick_layout(view, catalog)?;
        let left = input["left"] == true;
        let pressed = left && !self.search_left;
        self.search_left = left;
        let pointer = serde_json::from_value::<[f64; 2]>(input["pointer"].clone()).ok();
        if pressed && pointer.is_some_and(|p| !inside(l.clip, p)) {
            self.quick.open = false;
            self.search_active = false;
            return Ok(true);
        }
        let previous = self.query.clone();
        for e in events.into_iter().flatten() {
            let key = e[0].as_i64().unwrap_or(0);
            let mods = e[1].as_i64().unwrap_or(0);
            if shortcut && crate::workstation::controls::matches("quick_search_pressed",key as i32,mods as i32) {continue;}
            match key {
                256 => {
                    self.quick.open = false;
                    self.search_active = false;
                }
                264 => self.quick.selection = self.quick.selection.saturating_add(1),
                265 => self.quick.selection = self.quick.selection.saturating_sub(1),
                257 | 335 => self.quick.enter = true,
                259 => {
                    self.query.pop();
                }
                _ if mods & 14 == 0 && self.query.len() < 128 => {
                    let ch = match key {
                        65..=90 => char::from_u32(key as u32 + 32),
                        48..=57 => char::from_u32(key as u32),
                        32 => Some(' '),
                        45 => Some('-'),
                        46 => Some('.'),
                        47 => Some('/'),
                        _ => None,
                    };
                    if let Some(ch) = ch {
                        self.query.push(ch);
                    }
                }
                _ => {}
            }
        }
        if self.query != previous {
            self.quick.selection = 0;
            self.quick.first = 0;
        }
        let l = self.quick_layout(view, catalog)?;
        if pointer.is_some_and(|p| inside(l.clip, p)) {
            let wheel = input["wheel"][1].as_f64().unwrap_or(0.);
            if wheel.is_finite() {
                self.quick.selection = (self.quick.selection as f64 + wheel).max(0.) as usize;
            }
            if pressed {
                if let Some(index) = pointer.and_then(|p| {
                    l.rows
                        .iter()
                        .position(|r| inside(r.rect, p) && inside(l.content, p))
                }) {
                    self.quick.selection = index;
                }
            }
        }
        self.quick.selection = self.quick.selection.min(l.rows.len().saturating_sub(1));
        let visible = (l.content[3] / (36. * l.scale)).round() as usize;
        self.quick.first = self.quick.first.min(self.quick.selection);
        if self.quick.selection >= self.quick.first + visible {
            self.quick.first = self.quick.selection + 1 - visible;
        }
        Ok(true)
    }
    pub(crate) fn quick_chosen(&mut self, layout: &Layout) -> Option<Item> {
        if !std::mem::take(&mut self.quick.enter) || !self.quick.open {
            return None;
        }
        layout
            .rows
            .get(self.quick.selection)
            .and_then(|r| r.item.clone())
    }
    pub(crate) fn close_quick(&mut self) {
        self.quick.open = false;
        self.search_active = false;
        self.quick.enter = false;
    }
    pub(crate) fn quick_surface(&self, view: Viewport, catalog: &[Value]) -> Result<Value, String> {
        if !self.quick.open {
            return Ok(Value::Null);
        }
        let l = self.quick_layout(view, catalog)?;
        let mut labels = vec![
            json!({"text":format!("Search: {}|",self.query),"rect":l.search,"size":18.*l.scale,"color":[236,228,246]}),
        ];
        let mut faces =
            vec![json!({"rect":l.clip,"radius":12.*l.scale,"color":[31,27,40],"alpha":1.})];
        for (i, row) in l.rows.iter().enumerate().filter(|(_, r)| {
            r.rect[1] >= l.content[1] && r.rect[1] + r.rect[3] <= l.content[1] + l.content[3] + 0.01
        }) {
            if i == self.quick.selection {
                faces.push(
                    json!({"rect":row.rect,"radius":5.*l.scale,"color":[103,75,137],"alpha":1.}),
                );
            }
            labels.push(json!({"text":super::super::plugin_surface::label_text(&row.text,160),"rect":[row.rect[0]+8.*l.scale,row.rect[1],row.rect[2]-16.*l.scale,row.rect[3]],"size":15.*l.scale,"color":[236,228,246]}));
        }
        labels.push(json!({"text":super::super::plugin_surface::label_text(self.error.as_deref().unwrap_or("Up/Down: select   Return: use   Esc: close"),160),"rect":[l.clip[0]+16.*l.scale,l.content[1]+l.content[3]+4.*l.scale,l.clip[2]-32.*l.scale,24.*l.scale],"size":12.*l.scale,"color":[190,180,200]}));
        if l.rows.is_empty() {
            labels.push(json!({"text":"No results","rect":l.content,"size":15.*l.scale,"color":[190,180,200]}));
        }
        Ok(json!({"clip":l.screen,"labels":labels,"browser_faces":faces}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> Viewport {
        Viewport {
            width: 1280.,
            height: 720.,
            canvas_scale: 1.,
        }
    }
    fn catalog() -> Vec<Value> {
        vec![
            json!({"name":"Unique Effect","format":"VST3","index":2}),
            json!({"name":"Soft Pad","format":"VST3","index":3}),
        ]
    }
    fn input(ui: &mut Ui, keys: Value) -> bool {
        ui.quick_input(
            &json!({"browser_keys":keys,"focused":true}),
            view(),
            &catalog(),
            false,
        )
        .unwrap()
    }
    #[test]
    fn quick_search_shortcut_filter_navigation_and_escape() {
        let mut ui = Ui::default();
        assert!(input(&mut ui, json!([[32, 4]])));
        assert!(ui.quick.open);
        assert!(ui.query.is_empty());
        assert!(input(&mut ui, json!([[85, 0], [78, 0], [73, 0], [81, 0]])));
        let l = ui.quick_layout(view(), &catalog()).unwrap();
        assert_eq!(l.rows.len(), 1);
        assert_eq!(l.rows[0].text, "Unique Effect");
        input(&mut ui, json!([[264, 0], [257, 0]]));
        let l = ui.quick_layout(view(), &catalog()).unwrap();
        assert!(matches!(ui.quick_chosen(&l), Some(Item::Plugin(_))));
        input(&mut ui, json!([[256, 0]]));
        assert!(!ui.quick.open);
        assert!(!ui.search_active);
        assert_eq!(ui.query, "uniq");
        input(&mut ui, json!([[32, 4]]));
        assert!(ui.quick.open);
        input(&mut ui, json!([[32, 4]]));
        assert!(!ui.quick.open);
    }
    #[test]
    fn quick_search_focus_blocking_clickaway_and_payload() {
        let mut ui = Ui::default();
        input(&mut ui, json!([[32, 4]]));
        let surface = ui.quick_surface(view(), &catalog()).unwrap();
        assert!(super::super::super::plugin_surface::valid(
            &json!({"groups":[surface]})
        ));
        assert!(
            ui.quick_input(
                &json!({"left":true,"pointer":[0.,0.]}),
                view(),
                &catalog(),
                false
            )
            .unwrap()
        );
        assert!(!ui.quick.open);
        assert!(
            ui.quick_input(
                &json!({"left":true,"pointer":[0.,0.]}),
                view(),
                &catalog(),
                false
            )
            .unwrap()
        );
        assert!(
            ui.quick_input(
                &json!({"left":false,"pointer":[0.,0.]}),
                view(),
                &catalog(),
                false
            )
            .unwrap()
        );
        assert!(
            !ui.quick_input(&json!({"left":false}), view(), &catalog(), false)
                .unwrap()
        );
        ui.quick_input(&json!({"browser_keys":[[32,4]]}), view(), &catalog(), true)
            .unwrap();
        assert!(!ui.quick.open);
        input(&mut ui, json!([[32, 4]]));
        ui.quick_input(&json!({"focused":false}), view(), &catalog(), false)
            .unwrap();
        assert!(!ui.quick.open);
    }
    #[test]
    fn quick_search_scroll_keeps_selection_visible_and_small_windows_valid() {
        let mut ui = Ui::default();
        input(&mut ui, json!([[32, 4]]));
        for _ in 0..30 {
            input(&mut ui, json!([[264, 0]]));
        }
        let l = ui.quick_layout(view(), &catalog()).unwrap();
        let r = &l.rows[ui.quick.selection];
        assert!(
            r.rect[1] >= l.content[1]
                && r.rect[1] + r.rect[3] <= l.content[1] + l.content[3] + 0.01
        );
        let surface = ui
            .quick_surface(
                Viewport {
                    width: 320.,
                    height: 180.,
                    canvas_scale: 1.,
                },
                &catalog(),
            )
            .unwrap();
        assert!(super::super::super::plugin_surface::valid(
            &json!({"groups":[surface]})
        ));
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;
    #[test]
    fn quick_search_reuses_existing_plugin_drop_route() {
        let view = Viewport {
            width: 1280.,
            height: 720.,
            canvas_scale: 1.,
        };
        let catalog =
            vec![json!({"name":"Unique Effect","format":"VST3","index":7,"instrument":false})];
        let mut ui = Ui::default();
        ui.quick_input(
            &json!({"browser_keys":[[32,4],[85,0]]}),
            view,
            &catalog,
            false,
        )
        .unwrap();
        let layout = ui.quick_layout(view, &catalog).unwrap();
        let row = layout
            .rows
            .iter()
            .find(|r| r.text == "Unique Effect")
            .unwrap()
            .rect;
        let start = [row[0] + 10., row[1] + 10.];
        let canvas = [0., 0., 1280., 720.];
        assert!(
            ui.update(
                &Input {
                    pointer: Some(start),
                    left: true,
                    ..Default::default()
                },
                &layout,
                1,
                canvas,
                None,
                false
            )
            .is_none()
        );
        let track = json!({"id":"audio","kind":"audio"});
        assert!(
            ui.update(
                &Input {
                    pointer: Some(start),
                    left: false,
                    ..Default::default()
                },
                &layout,
                1,
                canvas,
                Some(&track),
                false
            )
            .is_none(),
            "Selecting a row must not drop onto the track hidden behind the popup"
        );
        ui.update(
            &Input {
                pointer: Some(start),
                left: true,
                ..Default::default()
            },
            &layout,
            1,
            canvas,
            None,
            false,
        );

        let command = ui
            .update(
                &Input {
                    pointer: Some([1100., 600.]),
                    left: false,
                    ..Default::default()
                },
                &layout,
                1,
                canvas,
                Some(&track),
                false,
            )
            .unwrap();
        assert_eq!(command, json!({"op":"add","track":"audio","index":7}));
    }
}
