//! Cardinal's selected-track Edison chain, adapted to real Blender models.
//! Instrument first, effects in order. One layout drives drawing and picking.
fn native_insert_controls() -> bool {
    crate::platform_profile::CURRENT.insert_controls()
}

use super::{
    panel_layout::{self, Options, Viewport},
    panel_motion::Snapshot,
};
use crate::host::Host;
use serde_json::{Value, json};
use std::sync::OnceLock;
#[path="StockPanel.rs"]
pub(crate) mod rack;
fn rack_width(insert:&Value)->Option<f64>{
    if rack::available(insert){return Some(match insert["plugin_id"].as_str(){Some("hyacinth")=>618.,Some("starried")=>600.,Some("color-distortion"|"color-distortion-midi")=>696.,_=>660.});}
    None
}

/// Screen-space extent of the connected assembly, measured relative to the
/// socket face. The cable is real geometry now, not Cardinal's painted offset.
pub(crate) struct Hardware {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub footprint: [f64; 4],
}
pub(crate) fn hardware() -> Result<&'static Hardware, String> {
    static HARDWARE: OnceLock<Result<Hardware, String>> = OnceLock::new();
    HARDWARE
        .get_or_init(|| {
            let socket: Value = serde_json::from_str(include_str!(
                "../Art/AudioWorkstation/EdisonHardware/runtime.json"
            ))
            .map_err(|e| e.to_string())?;
            let plug: Value = serde_json::from_str(include_str!(
                "../Art/AudioWorkstation/EdisonHardware/connected.json"
            ))
            .map_err(|e| e.to_string())?;
            let bounds = |data: &Value| -> Result<([f64; 3], [f64; 3]), String> {
                let min: [f64; 3] =
                    serde_json::from_value(data["min"].clone()).map_err(|e| e.to_string())?;
                let max: [f64; 3] =
                    serde_json::from_value(data["max"].clone()).map_err(|e| e.to_string())?;
                if data["rotation_degrees_xyz"] != json!([0, 0, 0])
                    || min.iter().chain(&max).any(|n| !n.is_finite())
                    || (0..3).any(|i| min[i] >= max[i])
                {
                    return Err("Edison requires upright authored hardware bounds".into());
                }
                Ok((min, max))
            };
            let (min, max) = bounds(&socket)?;
            let (plug_min, plug_max) = bounds(&plug)?;
            let width = max[0] - min[0];
            Ok(Hardware {
                min,
                max,
                footprint: [
                    (plug_min[0].min(min[0]) - min[0]) / width,
                    (max[1] - plug_max[1].max(max[1])) / width,
                    (plug_max[0].max(max[0]) - min[0]) / width,
                    (max[1] - plug_min[1].min(min[1])) / width,
                ],
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}
/// Both drag previews show a square around the socket and the cord boot.
/// The 3D bake stores the entire tall cable assembly in a square texture.
/// Crop in the model's physical coordinates so all hosts restore its aspect.
pub(crate) fn style_drag(ghost: &mut Value, style: &str) {
    if ghost["preview"] != "plugin" { return; }
    ghost["edison_style"] = json!(style);
    if style == "3d" && let Ok(model) = hardware() {
        let [left,top,right,bottom] = model.footprint;
        let side = (160.0_f64 / 112.).min(right-left).min(bottom-top);
        ghost["edison_crop"] = json!([side/(right-left),side/(bottom-top)]);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Slot {
    pub rect: [f64; 4],
    pub index: usize,
}
pub(crate) fn contains(r: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}
pub(crate) struct Layout {
    pub vertical:bool,
    pub panel: [f64; 4],
    pub viewport: [f64; 4],
    pub navigation: [[f64; 4]; 4],
    pub size: f64,
    pub stride: f64,
    pub top: f64,
    pub scale: f64,
    pub depth: f64,
    pub footprint: [f64; 4],
}
impl Layout {
    pub(crate) fn navigation_visible(&self, r: [f64; 4]) -> bool {
        r[2] > 0.
            && r[3] > 0.
            && r[0] >= self.panel[0]
            && r[1] >= self.panel[1]
            && r[0] + r[2] <= self.panel[0] + self.panel[2]
            && r[1] + r[3] <= self.panel[1] + self.panel[3]
    }
    pub(crate) fn minimum_scroll(&self, count: usize) -> f64 {
        if count == 0 || self.size <= 0. {
            return 0.;
        }
        if self.vertical{return (self.viewport[3]-((count-1)as f64*(self.size+24.)+self.size+24.)).min(0.);}
        (self.viewport[2]
            - ((count - 1) as f64 * self.stride
                + self.size * (self.footprint[2] - self.footprint[0])))
            .min(0.)
    }
    pub(crate) fn slot(&self, index: usize, scroll: f64) -> Slot {
        if self.vertical{return Slot{rect:[self.viewport[0],self.top+index as f64*(self.size+24.)+scroll,self.size,self.size],index};}
        Slot {
            rect: [
                self.viewport[0] - self.footprint[0] * self.size
                    + index as f64 * self.stride
                    + scroll,
                self.top,
                self.size,
                self.size,
            ],
            index,
        }
    }
    pub(crate) fn slots(&self, count: usize, scroll: f64) -> Vec<Slot> {
        if self.size <= 0. {
            return Vec::new();
        }
        let scroll = scroll.clamp(self.minimum_scroll(count), 0.);
        (0..count)
            .map(|i| self.slot(i, scroll))
            .filter(|s| {
                // Reserve the connected silhouette even with its editor shut,
                // so opening a plug never moves the chain or its scroll limit.
                s.rect[0] + self.size * self.footprint[2] > self.viewport[0]
                    && s.rect[0] + self.size * self.footprint[0]
                        < self.viewport[0] + self.viewport[2]
            })
            .take(16)
            .collect()
    }
    pub(crate) fn chain_slot(&self, inserts: &[Value], index: usize, scroll: f64) -> Slot {
        if self.vertical{
            let mut y=self.top+scroll;
            for p in inserts.iter().take(index){y+=if inline_stock(p)||super::color_distortion::is_inline(p){132.*self.scale+20.}else{self.size+24.};}
            let wide=inserts.get(index).is_some_and(|p|rack::available(p)||inline_stock(p)||super::color_distortion::is_inline(p));
            return Slot{rect:[self.viewport[0],y,if wide{self.viewport[2]}else{self.size},if wide{132.*self.scale}else{self.size}],index};
        }
        let mut x = self.viewport[0] - self.footprint[0] * self.size + scroll;
        for p in inserts.iter().take(index) {
            x += if let Some(width)=rack_width(p){(width+20.)*self.scale} else if inline_stock(p) {
                230. * self.scale + 20. * self.scale
            } else if super::color_distortion::is_inline(p) {
                360. * self.scale + 20. * self.scale
            } else {
                self.stride
            };
        }
        let stock = inserts.get(index).is_some_and(|p| inline_stock(p));
        let inline=inserts.get(index).is_some_and(super::color_distortion::is_inline);
        let width = if let Some(w)=inserts.get(index).and_then(rack_width){w*self.scale} else if stock { 230. * self.scale } else if inline {360.*self.scale} else { self.size };
        let height = if stock { 132. * self.scale } else if inline {132.*self.scale} else { self.size };
        Slot {
            rect: [x, self.top + self.size * 0.5 - height * 0.5, width, height],
            index,
        }
    }
    pub(crate) fn chain_minimum_scroll(&self, inserts: &[Value]) -> f64 {
        let Some(last) = inserts.len().checked_sub(1) else {
            return 0.;
        };
        let r = self.chain_slot(inserts, last, 0.).rect;
        if self.vertical{return (self.viewport[1]+self.viewport[3]-r[1]-r[3]-12.).min(0.);}
        let overhang = if inline_stock(&inserts[last]) || super::color_distortion::is_inline(&inserts[last]) {
            0.
        } else {
            self.size * (self.footprint[2] - 1.)
        };
        (self.viewport[0] + self.viewport[2] - r[0] - r[2] - overhang).min(0.)
    }
    pub(crate) fn chain_slots(&self, inserts: &[Value], scroll: f64) -> Vec<Slot> {
        if self.size <= 0. {
            return Vec::new();
        }
        let scroll = scroll.clamp(self.chain_minimum_scroll(inserts), 0.);
        (0..inserts.len())
            .map(|i| self.chain_slot(inserts, i, scroll))
            .filter(|s| {
                let stock = inline_stock(&inserts[s.index]) || super::color_distortion::is_inline(&inserts[s.index]);
                if self.vertical{return s.rect[1]+s.rect[3]>self.viewport[1]&&s.rect[1]<self.viewport[1]+self.viewport[3];}
                s.rect[0]
                    + if stock {
                        s.rect[2]
                    } else {
                        self.size * self.footprint[2]
                    }
                    > self.viewport[0]
                    && s.rect[0]
                        + if stock {
                            0.
                        } else {
                            self.size * self.footprint[0]
                        }
                        < self.viewport[0] + self.viewport[2]
            })
            .take(16)
            .collect()
    }
}
fn custom_content_rect(
    view: Viewport,
    motion: &Snapshot,
    options: Options,
) -> Result<Option<panel_layout::Rect>, String> {
    let Some(style) = super::user_style::selected()? else {
        return Ok(None);
    };
    let Some(surface) = style.surface(1, view, motion, options)? else {
        return Ok(None);
    };
    let mpp = 1.3 / view.height;
    Ok(Some(panel_layout::Rect {
        x: view.width * 0.5 + (surface.origin[0] - surface.size[0] * 0.5) / mpp,
        y: view.height * 0.5 - (surface.origin[1] + surface.size[1] * 0.5) / mpp,
        width: surface.size[0] / mpp,
        height: surface.size[1] / mpp,
    }))
}
pub(crate) fn layout(
    view: Viewport,
    motion: &Snapshot,
    options: Options,
) -> Result<Layout, String> {
    let hardware = hardware()?;
    let custom = custom_content_rect(view, motion, options)?;
    let mapped=super::panel_pages::enabled();
    let mut panel = if mapped{super::panel_pages::rect(2,view,motion,options)?}else{custom.unwrap_or(panel_layout::layout(view, motion, options)?[1])};
    let vertical=mapped&&super::panel_pages::config().location[2]>=2;
    // Reserve the input chain inside the same bottom-panel housing.
    let pre = panel_layout::preamp_rect(view, motion, options)?;
    let reserved = if mapped{0.}else{(pre.x + pre.width - panel.x).clamp(0., panel.width)};
    panel.x += reserved;
    panel.width -= reserved;
    let mut c = view.ui_scale();
    if custom.is_some() {
        c = c.min(panel.width / 400.).min(panel.height / 160.);
    }
    let height = panel.height - 60. * c;
    let socket_scale = ((view.width / view.height) * (720. / 1200.)).min(720. / 780.) * c;
    let size = if vertical{(panel.width-30.).max(1.).min(124.7*socket_scale)}else if height > 76. * c {
        (124.7 * socket_scale).min(height)
    } else {
        0.
    };
    // Cardinal's navigation is beside the chain. The extra left/depth skew
    // belonged to its 2D painter; an upright 3D housing has no such overhang.
    let left = panel.x + if mapped{12.}else{(40. + 66. + 20.) * c};
    let right = panel.x + panel.width - if mapped{12.}else{40. * c};
    let top = if vertical{panel.y+24.}else{panel.y + 36. * c + height * 0.5 - size * 0.5};
    let navigation = std::array::from_fn(|i| {
        [
            panel.x + (40. + (i % 2) as f64 * 38.) * c,
            panel.y + (36. + (i / 2) as f64 * 36.) * c,
            28. * c,
            28. * c,
        ]
    });
    let surface = panel_layout::resolved_surface(view, motion, options, 1)?;
    Ok(Layout {
        vertical,
        panel: [panel.x, panel.y, panel.width, panel.height],
        viewport: [left, panel.y, (right - left).max(0.), panel.height],
        navigation,
        size,
        stride: size * (hardware.footprint[2] - hardware.footprint[0]) + 20. * c,
        top,
        scale: c,
        depth: if custom.is_some() {
            surface.origin[2]
        } else {
            // Mount hardware on the gem's actual top face, rather than hiding
            // the small navigation buttons inside its transparent volume.
            0.30 * panel_layout::panel_shape(view, motion, options, 1)?.local_unit_m
        },
        footprint: hardware.footprint,
    })
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Insert(u64),
    Presentation(u64),
    Navigation(usize),
    StockBypass(u64),
    StockRemove(u64),
}
fn presentation_button(slot: &Value, scale: f64) -> Option<[f64; 4]> {
    let [x, y, w, _] = serde_json::from_value::<[f64; 4]>(slot["rect"].clone()).ok()?;
    let [_, top, _, _] = serde_json::from_value::<[f64; 4]>(slot["clip"].clone()).ok()?;
    let width = w.min(124. * scale);
    (width > 0.).then_some([x + (w - width) * 0.5, (y - 24. * scale).max(top), width, 20. * scale])
}
struct Press {
    target: Target,
    start: [f64; 2],
    dragging: bool,
    was_selected: bool,
}
#[derive(Default)]
pub(crate) struct Ui {
    pub(crate) parameter_choices: Option<Vec<Value>>,
    pub selected: Option<String>,
    pub scroll: f64,
    status: Value,
    previous_left: bool,
    gesture: u64,
    previous_right: bool,
    tick: f64,
    error: Option<String>,
    preferred: Option<String>,
    caption: String,
    mixer: bool,
    shared_navigation: bool,
    selected_insert: Option<u64>,
    generic_controls: std::collections::BTreeSet<u64>,
    hover: Option<u64>,
    press: Option<Press>,
    previous_delete: bool,
    // Cardinal DawFaderSystem::PluginOwnsDelete retains ownership until key-up.
    delete_consumed: bool,
    consumes_input: bool,
    drop_index: Option<usize>,
    drop_x: Option<f64>,
    stock_drag: Option<(u64, usize)>,
    value_drag: Option<super::stock_sidechain::ValueDrag>,
    balance_pan_drag: Option<u64>,
    sidechain_names: std::collections::BTreeMap<String,String>,
    racks:std::collections::BTreeMap<u64,rack::Panel>,
    rack_drag:Option<u64>,
    color_drag: Option<(u64,u32)>,
    color_editors: std::collections::BTreeMap<u64, super::color_distortion::Editor>,
    pub deck_picker: super::file_picker::Picker,
    deck_target: Option<(u64,usize)>,
    last_stock_command: Option<Value>,
    preamp_scroll: f64,
    previous_z: bool,
    poses: std::collections::BTreeMap<u64, ([f64; 4], f64)>,
    rendered: Vec<Value>,
    drag_position: Option<[f64; 2]>,
    drag_origin: Option<[f64; 4]>,
    destination: Option<(&'static str, usize)>,
}
impl Ui {
    pub(crate) fn deck_input(&mut self, host: &mut Host, input: &Value, view: Viewport) -> bool {
        let owned=self.deck_picker.input(input,view);
        if let Some((paths,_))=self.deck_picker.take_selection()
            && let (Some((id,deck)),Some(path))=(self.deck_target.take(),paths.first()) {
            let editor=self.color_editors.entry(id).or_default();
            match host.invoke("PluginConnectionSystem.Command",json!({"op":"load_deck","id":id,"deck":deck,"path":path})) {
                Ok(status)=>{self.status=status;editor.notice=format!("Loaded {}",path.file_name().unwrap_or_default().to_string_lossy());}
                Err(e)=>editor.notice=e,
            }
        }
        if !self.deck_picker.open { self.deck_target=None; }
        owned
    }

    pub(crate) fn set_bottom_page(&mut self, page: usize) {
        self.shared_navigation = true;
        self.set_mixer(page != 1);
    }

    pub(crate) fn set_mixer(&mut self, mixer: bool) -> bool {
        if self.mixer != mixer {
            self.clear_selection();
        }
        std::mem::replace(&mut self.mixer, mixer)
    }
    pub(crate) fn caption(&self) -> &str {
        &self.caption
    }
    pub(crate) fn owns_pointer(&self) -> bool {
        self.press.is_some() || self.stock_drag.is_some() || self.value_drag.is_some() || self.balance_pan_drag.is_some() || self.rack_drag.is_some() || self.color_drag.is_some() || self.delete_consumed
    }
    pub(crate) fn consumes_input(&self) -> bool {
        self.consumes_input
    }
    pub(crate) fn presentation(&self) -> Value {
        let inserts = self.status["inserts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|p| p["track"].as_str() == self.selected.as_deref())
                    .cloned()
                    .map(|mut p| {
                        if p["inline"] == "external" {
                            p["presentation_switch"] = json!(true);
                            if !p["id"].as_u64().is_some_and(|id| self.generic_controls.contains(&id)) {
                                p.as_object_mut().unwrap().remove("inline");
                            }
                        }
                        p
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let pressed = self
            .press
            .as_ref()
            .filter(|p| !p.dragging)
            .and_then(|p| match p.target {
                Target::Insert(id) => Some(id),
                _ => None,
            });
        let nav_pressed = self.press.as_ref().and_then(|p| match p.target {
            Target::Navigation(i) => Some(i),
            _ => None,
        });
        json!({"enabled":native_insert_controls()&&!self.mixer,"navigation":native_insert_controls()&&!self.shared_navigation,
            "track":self.selected,"inserts":inserts,"scroll":self.scroll,"slots":self.rendered,
            "selected":self.selected_insert,"hover":self.hover,"pressed":pressed,
            "nav_pressed":nav_pressed,"drop_x":self.drop_x,
            "stock_bypass_pressed":self.press.as_ref().and_then(|p|if let Target::StockBypass(id)=p.target{Some(id)}else{None}),
            "stock_remove_pressed":self.press.as_ref().and_then(|p|if let Target::StockRemove(id)=p.target{Some(id)}else{None})})
    }
    pub(crate) fn update(
        &mut self,
        host: &mut Host,
        document_snapshot: Option<&Value>,
        input: &Value,
        dt: f64,
        view: Viewport,
        motion: &Snapshot,
        options: Options,
        preferred: Option<String>,
        blocked: bool,
    ) -> Result<bool, String> {
        if !native_insert_controls() {
            return Ok(false);
        }
        let before = self.presentation();
        let mut color_changed = false;
        let owned;
        let snapshot = if let Some(v) = document_snapshot {
            v
        } else {
            owned = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
            &owned
        };
        let rows:Vec<&Value>=snapshot["tracks"].as_array().ok_or("missing workstation tracks")?.iter().chain(snapshot["buses"].as_array().into_iter().flatten().filter(|b|(b["kind"]=="mix"||b["kind"]=="channel"))).collect();
        let tracks=&rows;
        self.sidechain_names=tracks.iter().filter_map(|row|Some((row["id"].as_str()?.to_owned(),row["name"].as_str().or(row["id"].as_str())?.to_owned()))).collect();
        let preferred =
            preferred.filter(|id| tracks.iter().any(|t| t["id"] == *id && t["kind"] != "cc" && t["kind"] != "cc3d"));
        let previous = self.selected.clone();
        if preferred != self.preferred {
            self.preferred = preferred.clone();
            if preferred.is_some() {
                self.selected = preferred;
            }
        }
        if !tracks
            .iter()
            .any(|t| t["id"].as_str() == self.selected.as_deref())
        {
            self.selected = tracks
                .iter()
                .find(|t| t["kind"] != "cc" && t["kind"] != "cc3d")
                .and_then(|t| t["id"].as_str())
                .map(str::to_owned);
        }
        if previous != self.selected {
            self.clear_selection();
            self.scroll = 0.;
            self.preamp_scroll = 0.;
            self.poses.clear();
        }
        let audio = tracks
            .iter()
            .any(|t| t["id"].as_str() == self.selected.as_deref() && t["kind"] == "audio");
        self.tick += dt;
        if self.tick >= 0.1 || self.status.is_null() {
            self.tick = 0.;
            match host.invoke("PluginConnectionSystem.Command", json!({"op":"tick"})) {
                Ok(s) => self.status = s,
                Err(e) => self.error = Some(e),
            }
        } else if tracks.iter().any(|t| t["kind"] == "cc" && matches!(t["arm_mode"].as_u64(), Some(1 | 2))) {
            // The regular editor service tick already samples the controllers.
            // On intervening UI frames read just the armed controls, never the
            // whole plug-in catalog or a controller on the audio worker.
            host.workstation.with(|d| {
                if d.automation_writing() {
                    d.sample_automation(None);
                }
                Ok(())
            })?;
        }
        self.generic_controls.retain(|id| self.status["inserts"].as_array().into_iter().flatten()
            .any(|insert| insert["id"] == *id && insert["inline"] == "external"));
        let p = self.presentation();
        let inserts = p["inserts"].as_array().unwrap();
        if self
            .selected_insert
            .is_some_and(|id| !inserts.iter().any(|p| p["id"] == id))
        {
            self.clear_selection();
        }
        let main = layout(view, motion, options)?;
        let pre = preamp_layout(view, motion, options)?;
        let pointer = serde_json::from_value::<[f64; 2]>(input["pointer"].clone())
            .ok()
            .filter(|p| p.iter().all(|v| v.is_finite()));
        let left = input["left"] == true;
        let right = input["right"] == true;
        let delete = input["delete"] == true;
        let z = input["preamp_switch"] == true
            && input["command"] != true
            && input["alt"] != true
            && input["shift"] != true;
        let cancelled = blocked
            || input["escape"] == true
            || input["focused"] == false
            || input["pointer_cancelled"] == true
            || input["transport_pointer_cancelled"] == true
            || pointer.is_none()
            || self.mixer;
        if cancelled {
            self.drag_origin = None;
            self.press = None;
            self.stock_drag = None;
            self.value_drag = None;
            self.balance_pan_drag = None;
            self.color_drag = None;
            self.destination = None;
            self.drag_position = None;
        }
        let chain_at = pointer.and_then(|point| {
            if contains(pre.viewport, point) && pre.panel[2] > 1. && audio {
                Some("preamp")
            } else if contains(main.viewport, point) {
                Some("playback")
            } else {
                None
            }
        });
        let enabled = !cancelled && !self.mixer;
        let mut action = None;
        if enabled && let Some(chain) = chain_at {
            let wheel =
                serde_json::from_value::<[f64; 2]>(input["wheel"].clone()).unwrap_or([0.; 2]);
            if wheel.iter().all(|v| v.is_finite()) {
                let scroll = if chain == "preamp" {
                    &mut self.preamp_scroll
                } else {
                    &mut self.scroll
                };
                *scroll += (wheel[0] + wheel[1]) * 40. * view.ui_scale();
            }
        }
        // A drag begins only from the selected Edison. Keep its grab offset,
        // and preserve stable instance IDs while every neighbor moves around it.
        if left && let Some(press) = &mut self.press {
            if press.was_selected
                && matches!(press.target, Target::Insert(_))
                && pointer.is_some_and(|p| {
                    (p[0] - press.start[0]).hypot(p[1] - press.start[1]) > 6. * view.ui_scale()
                })
            {
                press.dragging = true;
            }
        }
        let moving = self.press.as_ref().filter(|p| p.dragging).and_then(|p| {
            if let Target::Insert(id) = p.target {
                inserts
                    .iter()
                    .find(|p| p["id"] == id && p["instrument"] != true && p["plugin_id"]!="Metronome" && p["available"]!=false)
                    .and_then(|p| p["id"].as_u64())
            } else {
                None
            }
        });
        self.destination = None;
        if enabled
            && moving.is_some()
            && let (Some(chain), Some(point)) = (chain_at, pointer)
        {
            let l = if chain == "preamp" { &pre } else { &main };
            let scroll = if chain == "preamp" {
                &mut self.preamp_scroll
            } else {
                &mut self.scroll
            };
            if left {
                let edge = 24. * view.ui_scale();
                let axis=if l.vertical{1}else{0};
                if point[axis] < l.viewport[axis] + edge {
                    *scroll += 260. * dt;
                } else if point[axis] > l.viewport[axis] + l.viewport[axis+2] - edge {
                    *scroll -= 260. * dt;
                }
            }
            let others: Vec<_> = inserts
                .iter()
                .filter(|p| chain_name(p) == chain && p["id"].as_u64() != moving)
                .cloned()
                .collect();
            let index = others
                .iter()
                .enumerate()
                .filter(|(_, p)| p["instrument"] != true && p["plugin_id"]!="Metronome")
                .take_while(|(i, _)| {
                    let r = l.chain_slot(&others, *i, *scroll).rect;
                    let axis=if l.vertical{1}else{0};point[axis] >= r[axis] + r[axis+2] * 0.5
                })
                .count();
            self.destination = Some((chain, index));
        }
        let blend = 1. - (-dt.clamp(0., 0.05) * 22.).exp();
        let mut rendered = Vec::new();
        for (chain, l, scroll) in [
            ("playback", &main, &mut self.scroll),
            ("preamp", &pre, &mut self.preamp_scroll),
        ] {
            if chain == "preamp" && (!audio || l.panel[2] < 1.) {
                continue;
            }
            let mut order: Vec<_> = inserts
                .iter()
                .filter(|p| chain_name(p) == chain && p["id"].as_u64() != moving)
                .cloned()
                .collect();
            if let (Some(id), Some((destination, index))) = (moving, self.destination) {
                if destination == chain {
                    let offset = order.iter().take_while(|p|p["instrument"]==true || p["plugin_id"]=="Metronome").count();
                    let at = (index + offset).min(order.len());
                    order.insert(at, inserts.iter().find(|p| p["id"] == id).unwrap().clone());
                }
            }
            *scroll = scroll.clamp(l.chain_minimum_scroll(&order), 0.);
            for (i, insert) in order.iter().enumerate() {
                let id = insert["id"].as_u64().unwrap_or(0);
                if Some(id) == moving {
                    continue;
                }
                let target = l.chain_slot(&order, i, *scroll).rect;
                let pose = self.poses.entry(id).or_insert((target, 0.));
                for j in 0..4 {
                    pose.0[j] += (target[j] - pose.0[j]) * blend;
                }
                pose.1 += (0. - pose.1) * blend;
                if pose.0[0] + pose.0[2] > l.viewport[0]
                    && pose.0[0] < l.viewport[0] + l.viewport[2]
                {
                    rendered.push(json!({"id":id,"rect":pose.0,"lift":pose.1,"clip":if pose.0.iter().zip(target).any(|(a,b)|(a-b).abs()>1.){[0.,0.,view.width,view.height]}else{l.viewport}}));
                }
            }
        }
        if moving.is_some() {
            rendered.truncate(15);
        }
        if let Some(id) = moving {
            let pose = self
                .poses
                .entry(id)
                .or_insert(([0., 0., main.size, main.size], 0.));
            let origin = *self.drag_origin.get_or_insert(pose.0);
            if let (Some(point), Some(press)) = (pointer, self.press.as_ref()) {
                let follow = self.drag_position.get_or_insert(press.start);
                for j in 0..2 {
                    follow[j] += (point[j] - follow[j]) * blend;
                    pose.0[j] = origin[j] + follow[j] - press.start[j];
                } // corrected below: anchored grab
            }
            pose.1 += (18. * view.ui_scale() - pose.1) * blend;
            rendered.push(
                json!({"id":id,"rect":pose.0,"lift":pose.1,"clip":[0.,0.,view.width,view.height]}),
            );
        } else {
            self.drag_position = None;
            self.drag_origin = None;
        }
        if motion.fullscreen[1] >= 0.5 && moving.is_none() {
            let selected = self.selected_insert.and_then(|id|inserts.iter().find(|p|p["id"].as_u64()==Some(id)));
            let chosen=selected
                .filter(|p|rack::available(p)||inline_stock(p)||super::color_distortion::is_inline(p))
                .or_else(|| {
                    if selected.is_some_and(|p| p["presentation_switch"] == true) { return None; }
                    inserts.iter().find(|p|rack::available(p)||inline_stock(p)||super::color_distortion::is_inline(p))
                });
            if let Some(insert)=chosen {
                let pad=12.*view.ui_scale();
                let mut r=[main.viewport[0]+pad,main.panel[1]+48.*view.ui_scale(),
                    (main.viewport[2]-2.*pad).max(1.),(main.panel[3]-76.*view.ui_scale()).max(1.)];
                if !rack::available(insert) && inline_stock(insert) && !super::color_distortion::is_inline(insert) {
                    // Reserve the authored EQ buttons above and hint below.
                    let scale=(r[2]/230.).min(r[3]/192.);let width=230.*scale;let height=132.*scale;
                    r=[r[0]+(r[2]-width)*0.5,r[1]+(r[3]-192.*scale)*0.5+36.*scale,width,height];
                }
                rendered=vec![json!({"id":insert["id"],"rect":r,"lift":0.,"clip":main.panel,"full":true})];
            }
        }
        rendered.truncate(16);
        self.rendered = rendered;
        let hit = if enabled {
            pointer.and_then(|point| {
                self.rendered
                    .iter()
                    .rev()
                    .find(|s| {
                        serde_json::from_value::<[f64; 4]>(s["rect"].clone())
                            .is_ok_and(|r| contains(r, point))
                            && serde_json::from_value::<[f64; 4]>(s["clip"].clone())
                                .is_ok_and(|r| contains(r, point))
                    })
                    .and_then(|s| s["id"].as_u64())
            })
        } else {
            None
        };
        self.hover = hit;
        let mut target = hit.map(Target::Insert);
        let mut rack_hit=false;
        {
            if cancelled { self.rack_drag=None; }
            self.racks.retain(|id,_|self.rendered.iter().any(|slot|slot["id"]==*id));
            if self.rack_drag.is_some_and(|id|!self.racks.contains_key(&id)){self.rack_drag=None;}
            for slot in &self.rendered {
                let Some(id)=slot["id"].as_u64() else{continue};
                let Some(insert)=inserts.iter().find(|p|p["id"]==id && rack::available(p)) else{continue};
                if let std::collections::btree_map::Entry::Vacant(e)=self.racks.entry(id){
                    let Some(panel)=rack::Panel::new(insert["plugin_id"].as_str().unwrap_or_default()) else{continue};
                    e.insert(panel);
                }
                let mut r:[f64;4]=serde_json::from_value(slot["rect"].clone()).unwrap();
                r[1]-=slot["lift"].as_f64().unwrap_or(0.);
                let plugin=insert["plugin_id"].as_str().unwrap_or_default();
                let full=rack::expanded(slot,plugin);
                let [width,height]=rack::dimensions(full,plugin);
                let face=rack::rect(r,full,plugin);
                let over=hit==Some(id)&&pointer.is_some_and(|pt|contains(face,pt));
                if over && left && !self.previous_left {self.rack_drag=Some(id);}
                let event=if self.rack_drag==Some(id)&&enabled{
                    pointer.map(|pt|([((pt[0]-face[0])*width/face[2]) as f32,((pt[1]-face[1])*height/face[3]) as f32],left,input["shift"]==true))
                }else{None};
                let Some((dirty,edits))=self.racks.get_mut(&id).unwrap().update(insert,full,event) else{
                    self.racks.remove(&id);
                    if self.rack_drag==Some(id){self.rack_drag=None;}
                    continue;
                };
                color_changed|=dirty;
                if hit==Some(id){
                    rack_hit=true;
                    let rail=(r[0]+r[2]-face[0]-face[2]).min(24.);
                    if !over && pointer.is_some_and(|pt|rail>=8. && pt[0]>=face[0]+face[2] && pt[0]<face[0]+face[2]+rail && pt[1]>=face[1] && pt[1]<face[1]+rail*2.){
                        target=Some(if pointer.unwrap()[1]<face[1]+rail{Target::StockRemove(id)}else{Target::StockBypass(id)});
                    }else if over{target=None;}
                }
                for mut edit in edits{
                    edit["gesture"]=json!(self.gesture);
                    match host.invoke("PluginConnectionSystem.Command",edit){
                        Ok(status)=>{self.status=status;self.error=None;}
                        Err(error)=>self.error=Some(error),
                    }
                }
            }
            if !left { self.rack_drag=None; }
        }
        if enabled && let (Some(id), Some(point)) = (hit, pointer) {
            if !rack_hit && let Some(insert)=inserts.iter().find(|p|p["id"]==id&&p["available"]!=false&&super::color_distortion::is_inline(p)) {
                let slot=self.rendered.iter().find(|slot|slot["id"]==id).unwrap();
                let r: [f64; 4]=serde_json::from_value(slot["rect"].clone()).unwrap();
                let default_editor=super::color_distortion::Editor::default();
                let controls=super::color_distortion::current_layout(insert,r,slot["full"]==true,view.ui_scale(),self.color_editors.get(&id).unwrap_or(&default_editor));
                if contains(controls.bypass,point){target=Some(Target::StockBypass(id));}
                else if contains(controls.remove,point){target=Some(Target::StockRemove(id));}
                else if right && !self.previous_right && let Some(control)=controls.controls.iter().find(|c|contains(c.rect,point)) {
                    let mut items=Vec::new();
                    if chain_name(insert)=="playback" {
                        items.push(json!({"label":"Create automation clip","automation":{"insert":id,"parameter":control.id,"track":insert["track"],"name":control.name,"value":control.value}}));
                    }
                    if insert["custom_controls"]==true {
                        items.push(json!({"label":"Remove from panel","stock_change":{"op":"editor","id":id,"remove_control":control.id}}));
                    }
                    self.parameter_choices=Some(items);
                    target=None;
                }
                else if left&&!self.previous_left {
                    if let Some(button)=super::color_distortion::button(&controls,point) {
                        color_changed = true;
                        use super::color_distortion::{self,Button};
                        let editor=self.color_editors.entry(id).or_default();
                        let root=super::audio_library::user_root(host.root());
                        let result=(||->Result<(),String>{
                            match button {
                                Button::NativeEditor => action=Some(json!({"op":"toggle_editor","id":id})),
                                Button::Configure => {
                                    editor.page=0;
                                    action=Some(json!({"op":"editor","id":id,"configure":insert["configuring"]!=true}));
                                },
                                Button::PageBack => {editor.page=editor.page.saturating_sub(1);editor.notice.clear();},
                                Button::PageNext => {editor.page=(editor.page+1).min(color_distortion::page_count(insert)-1);editor.notice.clear();},
                                Button::Deck(deck) => {self.deck_target=Some((id,deck));self.deck_picker.open_vinyl();},
                                Button::Faceplate=>{editor.open=!editor.open;editor.notice=if editor.open && slot["full"]!=true{"Expand panel to rewire inputs".into()}else{String::new()};},
                                Button::Previous|Button::Next=>{
                                    color_distortion::refresh_presets(&root,insert,editor)?;
                                    if !editor.names.is_empty(){editor.preset=if matches!(button,Button::Next){(editor.preset+1)%editor.names.len()}else{(editor.preset+editor.names.len()-1)%editor.names.len()};}
                                    editor.notice.clear();
                                },
                                Button::Save=>{
                                    let saved=host.invoke("PluginConnectionSystem.Command",json!({"op":"save_preset","id":id}))?;
                                    color_distortion::save_preset(&root,insert,saved["state"].clone(),editor)?;
                                },
                                Button::Load=>{
                                    color_distortion::refresh_presets(&root,insert,editor)?;
                                    action=Some(color_distortion::load_preset(&root,insert,editor,id)?);
                                },
                                Button::Reset=>{
                                    for command in color_distortion::reset_commands(insert,id){self.status=host.invoke("PluginConnectionSystem.Command",command)?;}
                                    editor.notice="Stock wiring restored".into();
                                },
                            }
                            Ok(())
                        })();
                        if let Err(error)=result{editor.notice=error;}
                        target=None;
                    } else if let Some((drag,command))=super::color_distortion::press(&controls,point,id) {
                        self.color_drag=drag.map(|parameter|(id,parameter));action=Some(command);target=None;
                    }
                }
            }
            if let Some(insert) = inserts.iter().find(|p| p["id"] == id && inline_stock(p) && !super::color_distortion::is_inline(p) && p["available"]!=false) {
                let r: [f64; 4] = serde_json::from_value(
                    self.rendered.iter().find(|s| s["id"] == id).unwrap()["rect"].clone(),
                )
                .unwrap();
                let scale=if self.rendered.iter().any(|slot|slot["id"]==id&&slot["full"]==true){r[2]/230.}else{view.ui_scale()};
                let controls = super::stock_eq::Controls::new(r, scale);
                if right && !self.previous_right && insert["plugin_id"]=="LShaping" && chain_name(insert)=="playback" {
                    use super::stock_eq::Press;
                    let param=if contains(controls.bypass,point){Some(5)}else{controls.press(point,&insert["state"]).map(|(control,_)|match control {
                        Press::Slope(edge)=>3+edge, Press::Drag(2)=>0, Press::Drag(edge)=>edge+1,
                    })};
                    if let Some(parameter)=param {
                        let name=["Gain","Low frequency","High frequency","Low slope","High slope","Bypass"][parameter];
                        self.parameter_choices=Some(vec![json!({"label":"Create automation clip","automation":{"insert":id,"track":insert["track"],"parameter":parameter,"name":name}})]);
                    }
                    target=None;
                } else if contains(controls.bypass, point) {
                    target = Some(Target::StockBypass(id));
                } else if contains(controls.remove, point) {
                    target = Some(Target::StockRemove(id));
                } else if insert["plugin_id"]=="Sidechain" {
                    if left&&!self.previous_left {
                        if let Some((key,_))=super::stock_sidechain::controls(r,scale).into_iter().find(|(_,rect)|contains(*rect,point)){
                            self.value_drag=super::stock_sidechain::drag(key,insert,tracks,point,scale);
                            target=None;
                        }
                    }
                } else if insert["plugin_id"]=="Metronome" {
                    if (left&&!self.previous_left)||(right&&!self.previous_right) {
                        if contains(controls.slopes[0],point) {
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"tap"}));target=None;
                        } else if contains(controls.slopes[1],point) {
                            let count=super::metronome::next_count(insert["state"]["count"].as_u64().unwrap_or(0),right);
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"count","value":count}));target=None;
                        } else if let Some((_,_,step))=super::metronome::nudges(controls.plot,scale).into_iter().find(|(_,r,_)|contains(*r,point)) {
                            let bpm=insert["state"]["bpm"].as_f64().unwrap_or(120.);
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"bpm","value":(bpm.round()+step).clamp(30.,300.)}));target=None;
                        } else if left && contains(controls.plot,point) {
                            self.balance_pan_drag=Some(id);target=None;
                        }
                    }
                } else if insert["plugin_id"]=="BalancePan" {
                    if left&&!self.previous_left {
                        if let Some((key,_))=super::stock_balance_pan::switches(r,scale).into_iter().find(|(_,rect)|contains(*rect,point)){
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":key,"value":insert["state"][key]!=true}));target=None;
                        }else if contains(controls.slopes[0],point){
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"mode","value":if insert["state"]["mode"]=="pan"{"balance"}else{"pan"}}));target=None;
                        }else if contains(controls.slopes[1],point){
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"position","value":0.}));target=None;
                        }else if contains(controls.plot,point){
                            self.balance_pan_drag=Some(id);target=None;
                        }
                    }
                } else if insert["plugin_id"]=="VuMeter" {
                    if left && !self.previous_left && contains(controls.rect,point) {
                        action=Some(json!({"op":"stock_parameter","id":id,"parameter":"reset_meter","value":1.}));
                    }
                    target=None;
                } else if insert["plugin_id"]=="Tuner" {
                    if (left&&!self.previous_left)||(right&&!self.previous_right) {
                        let backwards=right;
                        if contains(controls.slopes[0],point) {
                            let choices=[12,19,24,31,53];let current=insert["state"]["divisions"].as_i64().unwrap_or(12);
                            let at=choices.iter().position(|v|*v==current).unwrap_or(0);
                            let next=choices[(at+if backwards{choices.len()-1}else{1})%choices.len()];
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"divisions","value":next}));target=None;
                        } else if contains(controls.slopes[1],point) {
                            let value=insert["state"]["reference_hz"].as_f64().unwrap_or(440.)+if backwards{-1.}else{1.};
                            action=Some(json!({"op":"stock_parameter","id":id,"parameter":"reference_hz","value":value}));target=None;
                        }
                    }
                } else if insert["plugin_id"]=="LShaping" && contains(controls.phase,point) {
                    if left && !self.previous_left {
                        action=Some(json!({"op":"stock_parameter","id":id,"parameter":"linear_phase","value":if insert["state"]["linear_phase"]==true{0}else{1}}));
                    }
                    target=None;
                } else if left && !self.previous_left && point[1] > r[1] + 26. * view.ui_scale() {
                    if let Some((parameter, value)) = controls.press(point, &insert["state"]) {
                        match parameter {
                            super::stock_eq::Press::Slope(edge) => {
                                self.value_drag = super::stock_eq::slope_drag(id, edge, value, point, scale)
                            }
                            super::stock_eq::Press::Drag(pole) => {
                                self.stock_drag = Some((id, pole))
                            }
                        }
                    }
                    target = None;
                }
            }
        }
        let presentation_hit = if enabled {
            pointer.and_then(|point| self.rendered.iter().rev().find_map(|slot| {
                let id = slot["id"].as_u64()?;
                let clip = serde_json::from_value::<[f64; 4]>(slot["clip"].clone()).ok()?;
                (contains(clip, point) && contains(presentation_button(slot, view.ui_scale())?, point)
                    && inserts.iter().any(|p| p["id"] == id && p["presentation_switch"] == true && p["available"] != false))
                    .then_some(id)
            }))
        } else { None };
        if let Some(id) = presentation_hit { target = Some(Target::Presentation(id)); }
        if enabled && (chain_at.is_some() || presentation_hit.is_some()) && left && !self.previous_left {
            let was_selected = hit.is_some() && hit == self.selected_insert;
            self.selected_insert = presentation_hit.or(hit);
            self.press = target.map(|target| Press {
                target,
                start: pointer.unwrap(),
                dragging: false,
                was_selected,
            });
        }
        if enabled
            && left
            && let (Some((id, pole)), Some(point)) = (self.stock_drag, pointer)
        {
            if let Some(slot) = self.rendered.iter().find(|s| s["id"] == id) {
                let r: [f64; 4] = serde_json::from_value(slot["rect"].clone()).unwrap();
                let insert = inserts.iter().find(|p| p["id"] == id).unwrap();
                action = Some(
                    super::stock_eq::Controls::new(r, if slot["full"]==true{r[2]/230.}else{view.ui_scale()}).drag_command(
                        id,
                        pole,
                        point,
                        &insert["state"],
                        self.status["sample_rate"].as_f64().unwrap_or(48000.),
                    ),
                );
            }
        }
        if enabled && left && let (Some(drag),Some(point))=(&mut self.value_drag,pointer) {
            if let Some(insert)=inserts.iter().find(|p|p["id"]==drag.id) {
                if let Some(value)=drag.value(point) {
                    let current=match drag.key {
                        "low_slope"=>&insert["state"]["edges"][0]["slope_db_oct"],
                        "high_slope"=>&insert["state"]["edges"][1]["slope_db_oct"],
                        key=>&insert["state"][key],
                    };
                    if current!=&value && !current.as_f64().zip(value.as_f64()).is_some_and(|(a,b)|a==b) {
                        action=Some(json!({"op":"stock_parameter","id":drag.id,"parameter":drag.key,"value":value}));
                    }
                }
            }
        }
        if !left {
            self.stock_drag = None;
            self.value_drag = None;
            self.balance_pan_drag = None;
            self.color_drag = None;
        }
        if enabled && left && let (Some((id,parameter)),Some(point))=(self.color_drag,pointer) {
            if let (Some(slot),Some(insert))=(self.rendered.iter().find(|s|s["id"]==id),inserts.iter().find(|p|p["id"]==id)){
                let r: [f64; 4]=serde_json::from_value(slot["rect"].clone()).unwrap();
                let default_editor=super::color_distortion::Editor::default();
                let controls=super::color_distortion::current_layout(insert,r,slot["full"]==true,view.ui_scale(),self.color_editors.get(&id).unwrap_or(&default_editor));
                action=super::color_distortion::drag(&controls,point,id,parameter);
            }
        }
        if enabled && left && let (Some(id),Some(point))=(self.balance_pan_drag,pointer) {
            if let Some(slot)=self.rendered.iter().find(|s|s["id"]==id){
                let rect:[f64;4]=serde_json::from_value(slot["rect"].clone()).unwrap();
                let scale=if slot["full"]==true{rect[2]/230.}else{view.ui_scale()};
                action=Some(if inserts.iter().any(|p|p["id"]==id && p["plugin_id"]=="Metronome"){
                    super::metronome::tempo_request(id,rect,scale,point)
                }else{super::stock_balance_pan::command(id,rect,scale,point)});
            }
        }
        if !left {self.color_drag=None;self.balance_pan_drag=None;}
        let captured = self.press.is_some() || self.stock_drag.is_some() || self.value_drag.is_some() || self.balance_pan_drag.is_some() || self.rack_drag.is_some() || self.color_drag.is_some();
        if !left
            && self.previous_left
            && let Some(press) = self.press.take()
        {
            if enabled {
                if press.dragging {
                    if let (Target::Insert(id), Some((chain, index))) =
                        (press.target, self.destination)
                    {
                        action = Some(json!({"op":"transfer","id":id,"chain":chain,"index":index}));
                    }
                } else if Some(press.target) == target {
                    match press.target {
                        Target::Presentation(id) => {
                            if !self.generic_controls.remove(&id) {
                                self.generic_controls.insert(id);
                            }
                            self.poses.remove(&id);
                        }
                        Target::Insert(id) => {
                            if press.was_selected
                                && inserts.iter().any(|p| p["id"] == id && !inline_stock(p) && !super::color_distortion::is_inline(p))
                            {
                                action = Some(json!({"op":"toggle_editor","id":id}));
                            }
                        }
                        Target::StockBypass(id) => {
                            if let Some(p) = inserts.iter().find(|p| p["id"] == id) {
                                action = Some(
                                    json!({"op":"bypass","id":id,"value":p["bypassed"]!=true}),
                                );
                            }
                        }
                        Target::StockRemove(id) => action = Some(json!({"op":"remove","id":id})),
                        _ => {}
                    }
                }
            }
            self.destination = None;
        }
        if enabled
            && !left
            && right
            && !self.previous_right
            && action.is_none()
            && self.parameter_choices.is_none()
            && hit == self.selected_insert
            && let Some(p) = inserts.iter().find(|p| p["id"].as_u64() == hit)
        {
            action = Some(json!({"op":"bypass","id":p["id"],"value":p["bypassed"]!=true}));
        }
        let mut shortcut = false;
        if enabled
            && !left
            && (input["preamp_switch_pressed"] == true || (z && !self.previous_z))
            && audio
            && let Some(p) = inserts
                .iter()
                .find(|p| p["id"].as_u64() == self.selected_insert && p["instrument"] != true)
        {
            let chain = if chain_name(p) == "preamp" {
                "playback"
            } else {
                "preamp"
            };
            action = Some(json!({"op":"transfer","id":p["id"],"chain":chain,"index":128}));
            shortcut = true;
        }
        if enabled
            && delete
            && !self.previous_delete
            && let Some(id) = self.selected_insert
        {
            action = Some(json!({"op":"remove","id":id}));
            self.delete_consumed = true;
            self.clear_selection();
        }
        if !delete {
            self.delete_consumed = false;
        }
        if left && !self.previous_left {self.gesture=self.gesture.wrapping_add(1);}
        if let Some(mut command) = action {
            if left && (self.stock_drag.is_some() || self.value_drag.is_some()||self.color_drag.is_some()||self.balance_pan_drag.is_some()){
                command["gesture"]=json!(self.gesture);
            }
            if self.last_stock_command.as_ref() != Some(&command) {
                match host.invoke("PluginConnectionSystem.Command", command.clone()) {
                    Ok(status) => {
                        self.status = status;
                        self.error = None;
                    }
                    Err(e) => {
                        if let Some(editor)=command["id"].as_u64().and_then(|id|self.color_editors.get_mut(&id)){editor.notice=e.clone();}
                        self.error = Some(e);
                    },
                }
            }
            self.last_stock_command = Some(command);
        } else {
            self.last_stock_command = None;
        }
        self.consumes_input = enabled
            && (captured
                || chain_at.is_some()
                || shortcut
                || (delete && (self.selected_insert.is_some() || self.delete_consumed)));
        self.previous_left = left;
        self.previous_right = right;
        self.previous_delete = delete;
        self.previous_z = z;
        self.caption=self.error.clone().unwrap_or_else(||{
            if let Some(p)=inserts.iter().find(|p|p["offline_placeholder"]==true &&
                (p["instrument"]==true || p["bypassed"]!=true)) {
                let effect=if p["chain"]=="preamp" {"Recording blocked"} else {"Lane muted"};
                return format!("{effect}. {} is offline. Install it and reopen the session, or remove this insert.",
                    p["name"].as_str().unwrap_or("Plug-in"));
            }
            "Edison: click to select; click selected to open; Z switches preamp; drag selected to reorder or move between chains".into()
        });
        Ok(before != self.presentation() || color_changed)
    }
    fn clear_selection(&mut self) {
        self.rack_drag = None;
        self.selected_insert = None;
        self.press = None;
        self.hover = None;
        self.drop_index = None;
        self.drop_x = None;
        self.stock_drag = None;
        self.value_drag = None;
        self.balance_pan_drag = None;
        self.color_drag = None;
        self.last_stock_command = None;
    }
    pub(crate) fn catalog(&self) -> Vec<Value> {
        self.status["catalog"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    pub(crate) fn refresh(&mut self, status: Value) {
        self.status = status;
        self.tick = 0.;
    }
    pub(crate) fn surface(
        &self,
        view: Viewport,
        motion: &Snapshot,
        options: Options,
    ) -> Result<Value, String> {
        self.panel_surface(view,motion,options,None)
    }
    pub(crate) fn panel_surface(&self,view:Viewport,motion:&Snapshot,options:Options,
        mut baked:Option<(&mut Vec<Value>,Option<[f64;2]>)>)->Result<Value,String>{
        if self.mixer || !native_insert_controls() {
            return Ok(Value::Null);
        }
        let p = self.presentation();
        let inserts = p["inserts"].as_array().unwrap();
        let mut groups: Vec<Value> = Vec::new();
        for slot in &self.rendered {
            let Some(insert) = inserts.iter().find(|p| p["id"] == slot["id"]) else {
                continue;
            };
            let mut r: [f64; 4] = serde_json::from_value(slot["rect"].clone()).unwrap();
            r[1] -= slot["lift"].as_f64().unwrap_or(0.);
            let clip = slot["clip"].clone();
            let index = groups
                .iter()
                .position(|g| g["clip"] == clip)
                .unwrap_or_else(|| {
                    groups.push(json!({"clip":clip,"labels":[],"graphs":[]}));
                    groups.len() - 1
                });
            if insert["presentation_switch"] == true && insert["available"] != false
                && let Some(button @ [x, y, w, h]) = presentation_button(slot, view.ui_scale())
            {
                let group = &mut groups[index];
                let text = if insert["inline"] == "external" { "EDISON" } else { "STOCK CONTROLS" };
                group["labels"].as_array_mut().unwrap().push(json!({
                    "text":text,"rect":button,"size":(10.*view.ui_scale()).min(w/9.),
                    "center":true,"color":[244,237,219]
                }));
                if group["browser_faces"].is_null() { group["browser_faces"] = json!([]); }
                let color = super::cardinal_theme::indicator_color(2).unwrap_or([0.9,0.06,0.06,1.]);
                let [red, green, blue, _] = color.map(|c| f64::from(c) * 255.);
                for edge in [[x,y,w,1.],[x,y+h-1.,w,1.],[x,y+1.,1.,h-2.],[x+w-1.,y+1.,1.,h-2.]] {
                    group["browser_faces"].as_array_mut().unwrap().push(json!({
                        "rect":edge,"color":[red,green,blue],"alpha":0.68,"radius":0.
                    }));
                }
            }
            if let Some(image)=self.racks.get(&insert["id"].as_u64().unwrap_or(0)).and_then(|panel|panel.image(r)){
                let face=rack::rect(r,image["rack_full"]==true,image["rack_plugin"].as_str().unwrap_or_default());
                let rail=(r[0]+r[2]-face[0]-face[2]).min(24.);
                if groups[index]["preview_images"].is_null(){groups[index]["preview_images"]=json!([]);}
                groups[index]["preview_images"].as_array_mut().unwrap().push(image);
                if rail>=8. {
                    for (row,text) in ["×",if insert["bypassed"]==true{"○"}else{"●"}].iter().enumerate(){
                        groups[index]["labels"].as_array_mut().unwrap().push(json!({"text":text,"rect":[face[0]+face[2],face[1]+row as f64*rail,rail,rail],"size":(rail*0.8).min(16.),"center":true,"color":[241,219,194]}));
                    }
                }
                continue;
            }
            if insert["available"] == false {
                groups[index]["labels"].as_array_mut().unwrap().push(json!({"text":super::plugin_surface::label_text(&format!("{} · Unavailable",insert["name"].as_str().unwrap_or("Plugin")),256),"rect":r,"size":12.*view.ui_scale(),"center":true,"color":[238,226,208]}));
            } else if super::color_distortion::is_inline(insert) {
                let default_editor=super::color_distortion::Editor::default();
                let editor=self.color_editors.get(&insert["id"].as_u64().unwrap_or(0)).unwrap_or(&default_editor);
                if let Some((packets,pointer))=baked.as_mut() {
                    if matches!(insert["inline"].as_str(),Some("external"|"mirror-stock")) {
                        packets.push(super::color_distortion::hologram(insert,r,slot["full"]==true,view.ui_scale(),editor,&clip,*pointer));
                        continue;
                    }
                }
                let surface=super::color_distortion::presentation_editor(insert,r,slot["full"]==true,view.ui_scale(),editor);
                for key in ["labels","browser_faces"] {
                    if groups[index][key].is_null(){groups[index][key]=json!([]);}
                    groups[index][key].as_array_mut().unwrap().extend(surface[key].as_array().unwrap().iter().cloned());
                }
            } else if inline_stock(insert) {
                let scale=if slot["full"]==true{r[2]/230.}else{view.ui_scale()};
                let mut graph = if insert["plugin_id"]=="Metronome"{super::metronome::presentation(insert,r,scale)}else if insert["plugin_id"]=="VuMeter"{super::stock_vu_meter::presentation(insert,r,scale)}else if insert["plugin_id"]=="Sidechain"{super::stock_sidechain::presentation(insert,r,scale,&self.sidechain_names)}else if insert["plugin_id"]=="BalancePan"{super::stock_balance_pan::presentation(insert,r,scale)}else if insert["plugin_id"]=="Tuner"{super::stock_tuner::presentation(insert,r,scale)}else{super::stock_eq::presentation(insert,r,scale)};
                if insert["plugin_id"]=="BalancePan" {
                    for ((key,rect),label) in super::stock_balance_pan::switches(r,scale).into_iter().zip(["MONO","INV L","INV R"]){
                        let active=insert["state"][key]==true;
                        groups[index]["labels"].as_array_mut().unwrap().push(json!({"text":if active{format!("[{label}]")}else{label.to_string()},"rect":rect,"size":10.*scale,"center":true,"color":if active{[255,198,65]}else{[238,239,240]}}));
                    }
                }
                if insert["plugin_id"]=="Metronome" {
                    let controls=super::stock_eq::Controls::new(r,scale);
                    for (text,rect,_) in super::metronome::nudges(controls.plot,scale){
                        groups[index]["labels"].as_array_mut().unwrap().push(json!({"text":text,"rect":rect,"size":17.*scale,"center":true,"color":[238,239,240]}));
                    }
                }
                if graph["vu_meter"]==true {
                    groups[index]["labels"].as_array_mut().unwrap().extend(
                        super::stock_vu_meter::readouts(insert,&graph,r,scale));
                }
                graph["selected"] = json!(insert["id"].as_u64() == self.selected_insert);
                groups[index]["graphs"].as_array_mut().unwrap().push(graph);
            } else {
                let label_y = if insert["presentation_switch"] == true { r[1]+r[3] } else { r[1]-30.*view.ui_scale() };
                groups[index]["labels"].as_array_mut().unwrap().push(json!({"text":super::plugin_surface::label_text(insert["name"].as_str().unwrap_or(""),1024),"rect":[r[0],label_y,r[2],24.*view.ui_scale()],"size":10.*view.ui_scale(),"center":true,"color":[38.25,38.25,38.25]}));
            }
        }
        let pre = preamp_layout(view, motion, options)?;
        if pre.panel[2] > 40. {
            groups.push(json!({"clip":pre.panel,"labels":[{"text":"PREAMP / RECORD FX","rect":[pre.panel[0]+12.,pre.panel[1]+6.,pre.panel[2]-24.,22.],"size":10.*view.ui_scale(),"center":true,"color":[38.25,38.25,38.25]}]}));
        }
        Ok(json!(groups))
    }
}

#[cfg(test)]
mod tests {
    use super::Ui;

    #[cfg(target_os = "macos")]
    #[test]
    fn edison_first_click_selects_and_second_click_requests_editor() {
        use super::*;
        let mut host = Host::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut ui = Ui::default();
        // An absent native instance makes an editor request fail explicitly;
        // the first selection must never issue that request.
        ui.refresh(json!({"inserts":[{"id":987654,"track":"a","name":"Fixture","inline":"external"}]}));
        let document = json!({"tracks":[{"id":"a","kind":"audio"}]});
        let view = Viewport {
            width: 1280.,
            height: 720.,
            canvas_scale: 1.,
        };
        let mut motion = super::super::panel_motion::State::default();
        motion.set_all_open(true);
        motion.advance(1.);
        let motion = motion.snapshot();
        let options = Options::default();
        let r = layout(view, &motion, options).unwrap().slot(0, 0.).rect;
        let point = [r[0] + r[2] * 0.5, r[1] + r[3] * 0.5];
        for left in [true, false] {
            ui.update(
                &mut host,
                Some(&document),
                &json!({"pointer":point,"left":left}),
                0.,
                view,
                &motion,
                options,
                Some("a".into()),
                false,
            )
            .unwrap();
        }
        assert_eq!(ui.selected_insert, Some(987654));
        assert!(ui.presentation()["inserts"][0]["inline"].is_null());
        assert!(ui.error.is_none(), "first click must only select");
        for left in [true, false] {
            ui.update(
                &mut host,
                Some(&document),
                &json!({"pointer":point,"left":left}),
                0.,
                view,
                &motion,
                options,
                Some("a".into()),
                false,
            )
            .unwrap();
        }
        assert!(
            ui.error.is_some(),
            "second click requests the absent editor"
        );
        for show_controls in [true, false] {
            ui.update(&mut host, Some(&document), &json!({"pointer":point,"left":false}),
                0., view, &motion, options, Some("a".into()), false).unwrap();
            let [x, y, w, h] = presentation_button(&ui.rendered[0], view.ui_scale()).unwrap();
            let point = [x + w * 0.5, y + h * 0.5];
            for left in [true, false] {
                ui.update(&mut host, Some(&document), &json!({"pointer":point,"left":left}),
                    0., view, &motion, options, Some("a".into()), false).unwrap();
            }
            assert_eq!(ui.presentation()["inserts"][0]["inline"] == "external", show_controls);
        }
    }

    #[test]
    fn workstation_control_diagnostic_selects_existing_mixer_page() {
        let mut ui = Ui::default();
        let before = ui.presentation();
        let previous = ui.set_mixer(true);
        assert!(!previous);
        assert_eq!(ui.presentation()["enabled"], false);
        assert!(ui.set_mixer(previous));
        assert_eq!(ui.presentation(), before);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn preamp_transfer_preserves_instance_order_and_prints_only_capture() {
    use super::*;
    let mut h = Host::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    h.invoke(
        "WorkstationDataSystem.PutTrack",
        json!({"document_revision":0,"id":"a","name":"Audio","kind":"audio"}),
    )
    .unwrap();
    let command = |h: &mut Host, q: Value| {
        crate::base_system::layer_one::plugin_connection_system::dispatch(h, "Command", &q).unwrap()
    };
    let mut ids = Vec::new();
    for _ in 0..3 {
        let s = command(
            &mut h,
            json!({"op":"add","track":"a","stock":"LShaping","sample_rate":8000}),
        );
        ids.push(
            s["inserts"].as_array().unwrap().last().unwrap()["id"]
                .as_u64()
                .unwrap(),
        );
    }
    command(
        &mut h,
        json!({"op":"stock_parameter","id":ids[1],"parameter":"gain_db","value":6.}),
    );
    let transferred = command(
        &mut h,
        json!({"op":"transfer","id":ids[1],"chain":"preamp","index":0}),
    );
    let row = transferred["inserts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == ids[1])
        .unwrap();
    assert_eq!(row["state"]["gain_db"], 6.);
    assert_eq!(row["chain"], "preamp");
    command(
        &mut h,
        json!({"op":"transfer","id":ids[2],"chain":"preamp","index":0}),
    );
    let s = command(&mut h, json!({"op":"status"}));
    assert_eq!(
        s["inserts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["chain"] == "preamp")
            .map(|p| p["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![ids[2], ids[1]]
    );
    command(
        &mut h,
        json!({"op":"transfer","id":ids[2],"chain":"playback","index":0}),
    );
    h.workstation.with(|d|{
        d.tracks.get_mut("a").unwrap().io.arm_mode=1;
        let samples:Vec<f32>=(0..512).map(|n|((n as f32)*0.21).sin()*0.1).collect();
        let q=json!({"sample_rate":8000,"capture_start_frame":0,"timeline_start_frame":0,"frames":512,"playing":true,"recording":true,"live_inputs":{"physical":[samples]}});
        crate::workstation::recording::capture(d,&q)?;
        crate::workstation::recording::capture(d,&json!({"sample_rate":8000,"capture_start_frame":512,"timeline_start_frame":512,"frames":0,"playing":false,"recording":false}))?;
        let recorded=d.sources.values().next().unwrap().samples.to_vec();
        assert!(recorded.iter().zip(&samples).any(|(a,b)|(a-b).abs()>0.01),"capture must print the EQ");
        // Source creation is the same path used by imported clips. Its PCM is
        // stored verbatim and must never pass through the capture chain.
        let rev=d.revision;
        crate::workstation::document::dispatch(d,"PutSource",&json!({"document_revision":rev,"id":"imported","sample_rate":8000,"channels":1,"samples":samples}))?;
        assert_eq!(&d.sources["imported"].samples[..],samples.as_slice());
        Ok(())
    }).unwrap();
    let rev = h.workstation.with(|d| Ok(d.revision)).unwrap();
    h.invoke(
        "WorkstationDataSystem.PutTrack",
        json!({"document_revision":rev,"id":"m","name":"MIDI","kind":"midi"}),
    )
    .unwrap();
    let s = command(&mut h, json!({"op":"add","track":"m","stock":"LShaping"}));
    let id = s["inserts"].as_array().unwrap().last().unwrap()["id"].clone();
    assert!(
        crate::base_system::layer_one::plugin_connection_system::dispatch(
            &mut h,
            "Command",
            &json!({"op":"transfer","id":id,"chain":"preamp","index":0})
        )
        .is_err()
    );
}

fn chain_name(p: &Value) -> &str {
    p["chain"].as_str().unwrap_or("playback")
}
pub(crate) fn preamp_layout(
    view: Viewport,
    motion: &Snapshot,
    options: Options,
) -> Result<Layout, String> {
    let mut l = layout(view, motion, options)?;
    let p = panel_layout::preamp_rect(view, motion, options)?;
    l.panel = [p.x, p.y, p.width, p.height];
    l.viewport = [
        p.x + 18. * view.ui_scale(),
        p.y + 30. * view.ui_scale(),
        (p.width - 36. * view.ui_scale()).max(0.),
        (p.height - 42. * view.ui_scale()).max(0.),
    ];
    l.navigation = [[0.; 4]; 4];
    l.top = p.y + p.height * 0.5 - l.size * 0.5 + 6. * view.ui_scale();
    Ok(l)
}

#[cfg(test)]
mod preamp_motion_tests {
    use super::*;
    #[test]
    fn preamp_region_stays_inside_bottom_panel_and_reverses_continuously() {
        let view = Viewport {
            width: 1280.,
            height: 720.,
            canvas_scale: 1.,
        };
        let mut motion = super::super::panel_motion::State::default();
        motion.set_all_open(true);
        motion.advance(1.);
        motion.set_preamp(true);
        motion.advance(0.016);
        let first = motion.snapshot();
        assert!(first.preamp_split > 0. && first.preamp_split < 1.);
        motion.set_preamp(false);
        motion.advance(0.016);
        assert!(motion.snapshot().preamp_split < first.preamp_split);
        motion.set_preamp(true);
        for _ in 0..90 {
            motion.advance(0.016);
        }
        let snapshot = motion.snapshot();
        let rects = panel_layout::layout(view, &snapshot, Options::default()).unwrap();
        let pre = panel_layout::preamp_rect(view, &snapshot, Options::default()).unwrap();
        assert!((pre.x - rects[1].x).abs() < 0.01);
        assert!((pre.y - rects[1].y).abs() < 0.01);
        assert!((pre.height - rects[1].height).abs() < 0.01);
        let playback = layout(view, &snapshot, Options::default()).unwrap();
        if super::super::panel_pages::enabled() {
            // The current page system gives the insert page its own full
            // content area. A legacy preamp split must not shift its sockets.
            let mapped = super::super::panel_pages::rect(2, view, &snapshot, Options::default()).unwrap();
            assert_eq!(playback.panel, [mapped.x, mapped.y, mapped.width, mapped.height]);
            motion.set_preamp(false);
            for _ in 0..90 { motion.advance(0.016); }
            let closed = layout(view, &motion.snapshot(), Options::default()).unwrap();
            assert_eq!(playback.panel, closed.panel);
        } else {
            assert!((playback.panel[0] - pre.x - pre.width).abs() < 0.01);
        }
        assert!(playback.panel[2] >= 160.);
    }
    #[test]
    fn preamp_selected_drag_lifts_follows_and_opens_a_neighbor_gap_then_cancels() {
        let mut host = Host::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view = Viewport {
            width: 1600.,
            height: 900.,
            canvas_scale: 1.,
        };
        let mut motion = super::super::panel_motion::State::default();
        motion.set_all_open(true);
        motion.advance(1.);
        let motion = motion.snapshot();
        let options = Options::default();
        let document = json!({"tracks":[{"id":"a","kind":"audio"}]});
        let status =
            json!({"inserts":[{"id":1,"track":"a"},{"id":2,"track":"a"},{"id":3,"track":"a"}]});
        let mut ui = Ui::default();
        ui.refresh(status.clone());
        let l = layout(view, &motion, options).unwrap();
        let r = l
            .chain_slot(status["inserts"].as_array().unwrap(), 0, 0.)
            .rect;
        let point = [r[0] + r[2] * 0.5, r[1] + r[3] * 0.5];
        for left in [true, false, true] {
            ui.update(
                &mut host,
                Some(&document),
                &json!({"pointer":point,"left":left}),
                0.,
                view,
                &motion,
                options,
                Some("a".into()),
                false,
            )
            .unwrap();
        }
        let neighbor = ui.poses[&2].0;
        let destination = [point[0] + l.stride * 1.8, point[1] - 5.];
        for _ in 0..6 {
            ui.refresh(status.clone());
            ui.update(
                &mut host,
                Some(&document),
                &json!({"pointer":destination,"left":true}),
                0.016,
                view,
                &motion,
                options,
                Some("a".into()),
                false,
            )
            .unwrap();
        }
        assert!(ui.poses[&1].1 > 0.);
        assert!(ui.poses[&1].0[0] > r[0]);
        assert!(ui.poses[&1].0[0] < r[0] + l.stride * 1.8);
        assert!(
            ui.poses[&2].0[0] < neighbor[0],
            "neighbor must slide into the vacated slot"
        );
        assert!(ui.consumes_input());
        assert!(ui.destination.is_some());
        ui.update(
            &mut host,
            Some(&document),
            &json!({"pointer":destination,"left":true,"escape":true}),
            0.,
            view,
            &motion,
            options,
            Some("a".into()),
            false,
        )
        .unwrap();
        assert!(ui.press.is_none());
        assert!(ui.destination.is_none());
        assert!(ui.error.is_none());
        assert_eq!(ui.status, status);
    }
}

#[cfg(all(test,target_os="macos"))]
mod inline_full_view_tests {
 use super::*;
 #[test] fn full_bottom_shows_selected_color_or_eq_and_restores_compact_geometry(){
  let mut host=Host::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let view=Viewport{width:1280.,height:720.,canvas_scale:1.};
  let options=Options::default();let document=json!({"tracks":[{"id":"a","kind":"audio"}]});
  for stock in [false,true] {
   let mut ui=Ui::default();ui.set_bottom_page(1);ui.selected=Some("a".into());ui.preferred=Some("a".into());ui.selected_insert=Some(9);
   let insert=if stock{json!({"id":9,"track":"a","name":"U Shaping EQ","stock":true,"state":{"gain_db":0.,"edges":[{"frequency_hz":180.,"slope_db_oct":12},{"frequency_hz":6000.,"slope_db_oct":12}]},"bypassed":false})}else{json!({"id":9,"track":"a","name":"Color Distortion","inline":"color-distortion","bypassed":false,"inline_parameters":[{"id":1,"name":"Circuit rate","value":0.25,"text":"220 Hz","steps":0}]})};
   ui.refresh(json!({"inserts":[insert],"sample_rate":48000}));
   let mut motion=super::super::panel_motion::State::default();motion.set_all_open(true);motion.advance(1.);
   ui.update(&mut host,Some(&document),&json!({"pointer":[0.,0.],"focused":true}),0.,view,&motion.snapshot(),options,Some("a".into()),false).unwrap();
   let compact=ui.rendered[0]["rect"][2].as_f64().unwrap();
   motion.set_fullscreen(super::super::panel_motion::Edge::Bottom,true);motion.advance(1.);
   ui.update(&mut host,Some(&document),&json!({"pointer":[0.,0.],"focused":true}),0.,view,&motion.snapshot(),options,Some("a".into()),false).unwrap();
   assert_eq!(ui.rendered.len(),1);assert_eq!(ui.rendered[0]["full"],true);assert_eq!(ui.rendered[0]["id"],9);
   assert!(ui.rendered[0]["rect"][2].as_f64().unwrap()>compact*2.);
   let groups=ui.surface(view,&motion.snapshot(),options).unwrap();assert!(super::super::plugin_surface::valid(&json!({"groups":groups})));
   motion.set_fullscreen(super::super::panel_motion::Edge::Bottom,false);motion.advance(1.);
   ui.update(&mut host,Some(&document),&json!({"pointer":[0.,0.],"focused":true}),0.,view,&motion.snapshot(),options,Some("a".into()),false).unwrap();
   assert_ne!(ui.rendered[0]["full"],true);assert!((ui.rendered[0]["rect"][2].as_f64().unwrap()-compact).abs()<0.1);
  }
 }
}

pub(super) fn inline_stock(insert: &serde_json::Value) -> bool {
    insert["stock"] == true && insert["native_editor"] != true
}
