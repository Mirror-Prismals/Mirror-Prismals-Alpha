//! Right-page keyboard and timeline options. PanelPages owns page selection.
//! Layout: PanelSystem.cpp:updateTransportOffsets + DawSidePanelLayout::PackOptions.
//! Activation: ButtonSystem.cpp:updateButtonState; state: DawTransportSystem.cpp.
use super::panel_layout::{Rect, Viewport};
use serde_json::{Value, json};

pub(crate) const HEADER: usize = super::track_io_scene::END;
pub(crate) const POSE_BASE: usize = HEADER + 4;
pub(crate) const STRIDE: usize = 5;
pub(crate) const MAX_CONTROLS: usize = 7;
pub(crate) const END: usize = POSE_BASE + MAX_CONTROLS * STRIDE;
const SCALE: f64 = 1.2;
/// Shared page-two grid for both independently handled control groups.
/// Slots read left-to-right, then top-to-bottom, like Cardinal's option rows.
pub(crate) fn option_rect(panel: Rect, slot: usize) -> Rect {
    // Panel width is already in unscaled layout units. The default page is
    // ~200 units wide. Height only controls scrolling, never icon size.
    let (columns, growth, gap) = if panel.width < 160. { (1, 1., 24.) }
        else if panel.width < 340. { (2, 1.18, 8.) }
        else if panel.width < 500. { (3, 1.45, 12.) }
        else {
            // Three-quarter and full extensions share the same row order.
            // Let the artwork grow continuously across the last stretch.
            (5, (panel.width / 510.).clamp(1.5, 2.65), 16.)
        };
    let width = (78. * SCALE * growth).min(((panel.width - 24. - (columns - 1) as f64 * gap) / columns as f64).max(1.));
    let grid_width = columns as f64 * width + (columns - 1) as f64 * gap;
    Rect {
        x: panel.x + (panel.width - grid_width) * 0.5 + (slot % columns) as f64 * (width + gap),
        y: panel.y + 34. + (slot / columns) as f64 * 62. * growth,
        width,
        height: 36. * SCALE * growth,
    }
}
pub(crate) fn visible(panel:Rect, r:Rect)->bool { r.y >= panel.y && r.y+r.height <= panel.y+panel.height }
/// Both input owners must use the same visible sequence. Never reserve
/// space for a missing scene control.
#[derive(Default,Clone,Copy)]
pub(crate) struct OptionsGrid {
    pub theatre:bool,
    pub headset:bool,
}
impl OptionsGrid {
    fn keys(self)->impl Iterator<Item=&'static str> {
        ["follow","learn","loop","drum_rack","audio_rays","keyboard",
         "input_monitoring","meters","faders","arming","theatre","headset_view",
         "settings","load","save","origami","fit_panels","noise_canceling","panel_animations",
         "edge_hover","lane_layout"].into_iter().filter(move |key| match *key {
             "theatre"=>self.theatre,
             "headset_view"=>self.headset,
             _=>true,
         })
    }
    pub(crate) fn cell(self,panel:Rect,key:&str)->Option<Rect>{
        self.keys().position(|k|k==key).map(|slot|option_rect(panel,slot))
    }
}
fn scaled_layout(grid:OptionsGrid,panel: Rect, page: usize, scroll: f64, scale: f64) -> (Vec<(Action,Rect)>,f64) {
    let (targets,limit)=layout(grid,Rect{x:panel.x/scale,y:panel.y/scale,width:panel.width/scale,height:panel.height/scale},page,scroll/scale);
    (targets.into_iter().map(|(a,r)|(a,Rect{x:r.x*scale,y:r.y*scale,width:r.width*scale,height:r.height*scale})).collect(),limit*scale)
}
/// Shared geometry for the controls formerly on right page three.
pub(crate) fn settings_rect(panel: Rect, text: &str) -> Option<Rect> {
    OptionsGrid::default().cell(panel,&text.to_ascii_lowercase())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    // Slots 0 and 1 belonged to the retired footer page selectors.
    // Keep the remaining pressure indices and renderer packet stable.
    FitPanels = 2,
    // Preserve existing pressure indices and renderer packet layout.
    Keyboard = 3,
    Meters,
    Faders,
    Arming,
}
#[derive(Default)]
pub(crate) struct Ui {
    pub grid: OptionsGrid,
    pub chord_mode: bool,
    pub input_allowed: bool,
    pub ui_scale: f64,
    page: usize,
    pub scroll: f64,
    previous_down: bool,
    captured: Option<Action>,
    pending: Option<Action>,
    pub timeline: [bool; 3],
    pub timeline_unfitted: bool,
    pressure: [f32; 7],
    hold: [bool; 7],
    panel: Option<Rect>,
    targets: Vec<(Action, Rect)>,
}
fn contains(rect: Rect, p: [f64; 2]) -> bool {
    p.iter().all(|n| n.is_finite())
        && p[0] >= rect.x
        && p[0] <= rect.x + rect.width
        && p[1] >= rect.y
        && p[1] <= rect.y + rect.height
}
fn layout(grid: OptionsGrid, panel: Rect, page: usize, scroll: f64) -> (Vec<(Action, Rect)>, f64) {
    let mut targets = vec![];
    if page == 1 {
        for (action,key) in [(Action::Keyboard,"keyboard"),(Action::Meters,"meters"),
            (Action::Faders,"faders"),(Action::Arming,"arming"),(Action::FitPanels,"fit_panels")] {
            let Some(mut rect)=grid.cell(panel,key) else {continue};
            rect.y -= scroll;
            if visible(panel, rect) {
                targets.push((action, rect));
            }
        }
    }
    let last = option_rect(panel, grid.keys().count()-1);
    let max_scroll = (last.y + last.height + 12. - panel.y - panel.height).max(0.);
    (targets, max_scroll)
}
impl Ui {
    pub fn owns_pointer(&self) -> bool {
        self.captured.is_some() || self.pending.is_some()
    }
    pub fn cancel(&mut self) {
        self.captured = None;
        self.pending = None;
        self.previous_down = false;
        self.hold = [false; 7];
    }
    fn pointer(&mut self, down: bool, p: Option<[f64; 2]>) {
        let hit = p.and_then(|p| {
            self.targets
                .iter()
                .find(|(_, r)| contains(*r, p))
                .map(|(a, _)| *a)
        });
        if down && !self.previous_down {
            self.captured = hit;
        }
        if !down && self.previous_down {
            if self.captured.is_some() && self.captured == hit {
                self.pending = hit;
                if let Some(action) = hit {
                    self.hold[action as usize] = true;
                }
            }
            self.captured = None;
        }
        self.previous_down = down;
    }
    /// Return a keyboard toggle; the compact PanelPages row selects pages.
    pub fn update(
        &mut self,
        input: &Value,
        panel: Rect,
        page: &mut usize,
        _enabled: bool,
        blocked: bool,
        dt: f64,
    ) -> bool {
        *page = (*page).min(1);
        if self.page != *page {
            self.scroll = 0.;
            self.pending = None;
            self.captured = None;
        }
        self.page = *page;
        self.panel = Some(panel);
        let point = serde_json::from_value::<[f64; 2]>(input["pointer"].clone()).ok();
        let wheel = input["wheel"][1]
            .as_f64()
            .filter(|v| v.is_finite())
            .unwrap_or(0.);
        let (_, max_scroll) = scaled_layout(self.grid,panel, *page, self.scroll, if self.ui_scale>0. {self.ui_scale} else {1.});
        self.scroll=self.scroll.min(max_scroll);
        if *page == 1 && !blocked && point.is_some_and(|p| contains(panel, p)) {
            self.scroll = (self.scroll - wheel * 30. * SCALE).clamp(0., max_scroll);
        }
        self.targets = scaled_layout(self.grid,panel, *page, self.scroll, if self.ui_scale>0. {self.ui_scale} else {1.}).0;
        let activate = self
            .pending
            .take()
            .filter(|action| !blocked && self.targets.iter().any(|(a, _)| a == action));
        let toggle = activate == Some(Action::Keyboard);
        if activate == Some(Action::FitPanels) { self.timeline_unfitted ^= true; }
        if let Some(action @ (Action::Meters | Action::Faders | Action::Arming)) = activate {
            self.timeline[action as usize - 4] ^= true;
        }
        let down = input["left"] == true;
        if blocked {
            self.captured = None;
            self.previous_down = down;
        } else {
            for e in input["transport_pointer_events"]
                .as_array()
                .into_iter()
                .flatten()
                .take(16)
            {
                if let Some(left) = e["left"].as_bool() {
                    self.pointer(left, serde_json::from_value(e["pointer"].clone()).ok());
                }
            }
            self.pointer(down, point);
        }
        let step = (0.5 / 0.15 * dt.clamp(0., 1.)) as f32;
        for i in 0..7 {
            let target = if (i == 2 && !self.timeline_unfitted) || (i == 3 && self.input_allowed) || (i >= 4 && self.timeline[i-4])
                || self.hold[i]
                || (down && self.captured.is_some_and(|a| a as usize == i))
            {
                0.5
            } else {
                0.
            };
            self.pressure[i] = if self.pressure[i] < target {
                (self.pressure[i] + step).min(target)
            } else {
                (self.pressure[i] - step).max(target)
            };
            self.hold[i] = false;
        }
        toggle
    }
    pub fn presentation(&self, enabled: bool) -> Value {
        let Some(panel) = self.panel else {
            return Value::Null;
        };
        json!({"panel":[panel.x,panel.y,panel.width,panel.height],"enabled":enabled,
            "pressure":self.pressure,"page":self.page,
            "controls":self.targets.iter().map(|(action,rect)|json!({"rect":[rect.x,rect.y,rect.width,rect.height],
                "text":match action{Action::FitPanels=>"FIT PANELS",Action::Keyboard=>"KEYBOARD",Action::Meters=>"LANE METERS",Action::Faders=>"LANE FADERS",Action::Arming=>"LANE ARMING"},
                "active":if *action==Action::Keyboard{self.input_allowed}else if *action==Action::FitPanels{!self.timeline_unfitted}else if *action as usize>=4{self.timeline[*action as usize-4]}else{false},
                "pressure":self.pressure[*action as usize]})).collect::<Vec<_>>()})
    }
}
/// Reuse immutable GemButton_Mini geometry and the existing SSLE glyph atlas.
pub(crate) fn append(
    rows: &mut [[f32; 4]],
    view: Viewport,
    value: &Value,
    mini: ([usize; 3], [[f64; 3]; 2]),
) -> Result<(), String> {
    if rows.len() < END {
        return Err("keyboard control requires complete frame storage".into());
    }
    let mut packet = [[0.; 4]; END - HEADER];
    if value.is_null() {
        rows[HEADER..END].copy_from_slice(&packet);
        return Ok(());
    }
    let panel: [f64; 4] =
        serde_json::from_value(value["panel"].clone()).map_err(|e| e.to_string())?;
    if panel.iter().any(|n| !n.is_finite() || n.abs() > 1e6) {
        return Err("invalid keyboard panel".into());
    }
    let controls = value["controls"]
        .as_array()
        .filter(|v| v.len() <= MAX_CONTROLS)
        .ok_or("invalid keyboard controls")?;
    let mpp = 1.3 / view.height;
    let world = |x: f64, y: f64| [(x - view.width * 0.5) * mpp, (view.height * 0.5 - y) * mpp];
    let low = world(panel[0], panel[1] + panel[3]);
    let high = world(panel[0] + panel[2], panel[1]);
    packet[3] = [low[0] as f32, low[1] as f32, high[0] as f32, high[1] as f32];
    let (tree, [min, max]) = mini;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut pressure_key = 0.;
    for (index, control) in controls.iter().enumerate() {
        let rect: [f64; 4] =
            serde_json::from_value(control["rect"].clone()).map_err(|e| e.to_string())?;
        if rect.iter().any(|n| !n.is_finite() || n.abs() > 1e6) || rect[2] <= 0. || rect[3] <= 0. {
            return Err("invalid keyboard control rect".into());
        }
        let press = control["pressure"]
            .as_f64()
            .filter(|p| p.is_finite())
            .unwrap_or(0.)
            .clamp(0., 0.5);
        pressure_key += press * (1 + index * 4) as f64;
        let scale = (rect[2] * mpp / (max[0] - min[0])).min(rect[3] * mpp / (max[1] - min[1]));
        let center = world(
            rect[0] + rect[2] * 0.5 - 10. * press,
            rect[1] + rect[3] * 0.5,
        );
        let label = control["text"].as_str().unwrap_or("");
        let font = 13f64.min((rect[2] - 4.) / (0.55 * label.len().max(1) as f64));
        let at = 4 + index * STRIDE;
        packet[at] = [
            center[0] as f32,
            center[1] as f32,
            (-min[2] * scale + 0.0005) as f32,
            scale as f32,
        ];
        packet[at + 1] = [
            tree[0] as f32,
            tree[1] as f32,
            (font * mpp / scale) as f32,
            if control["active"] == true {12704.} else {tree[2] as f32},
        ];
        for (i, c) in label.bytes().take(12).enumerate() {
            packet[at + 2 + i / 4][i % 4] = c as f32;
        }
        for axis in 0..3 {
            lo[axis] = lo[axis].min(packet[at][axis] as f64 + min[axis] * scale);
            hi[axis] = hi[axis].max(packet[at][axis] as f64 + max[axis] * scale);
        }
    }
    if !controls.is_empty() {
        for axis in 0..3 {
            packet[1][axis] = ((lo[axis] + hi[axis]) * 0.5) as f32;
            packet[2][axis] = ((hi[axis] - lo[axis]) * 0.5 + 1e-6) as f32;
        }
    }
    packet[0] = [
        POSE_BASE as f32,
        controls.len() as f32,
        if value["enabled"] == true { 1. } else { 0. },
        pressure_key as f32,
    ];
    rows[HEADER..END].copy_from_slice(&packet);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_panels_starts_enabled_and_toggles_on_complete_click() {
        let mut ui=Ui::default(); let mut page=1;
        assert!(!ui.timeline_unfitted);
        click(&mut ui,&mut page,Action::FitPanels);
        assert!(ui.timeline_unfitted);
        click(&mut ui,&mut page,Action::FitPanels);
        assert!(!ui.timeline_unfitted);
    }
    #[test]
    fn short_panel_scrolls_to_fit_without_scaling_icons() {
        let full=panel();
        let short=Rect{height:250.,..full};
        let (start,limit)=layout(OptionsGrid::default(),short,1,0.);
        assert!(limit>0.);
        let key=start.iter().find(|(a,_)|*a==Action::Keyboard).unwrap().1;
        assert_eq!(key.height,option_rect(full,5).height);
        let scrolled=OptionsGrid::default().cell(short,"fit_panels").unwrap().y-short.y-16.;
        let (end,_)=layout(OptionsGrid::default(),short,1,scrolled.min(limit));
        assert!(end.iter().any(|(a,r)|*a==Action::FitPanels && visible(short,*r)));
    }
    fn panel() -> Rect {
        Rect {
            x: 1200.,
            y: 18.,
            width: 320.,
            height: 900.,
        }
    }
    fn click(ui: &mut Ui, page: &mut usize, action: Action) -> bool {
        ui.update(&json!({}), panel(), page, false, false, 0.);
        let p = ui
            .targets
            .iter()
            .find(|(a, _)| *a == action)
            .unwrap()
            .1
            .center();
        assert!(!ui.update(
            &json!({"left":true,"pointer":p}),
            panel(),
            page,
            false,
            false,
            0.075
        ));
        assert!(!ui.update(
            &json!({"left":false,"pointer":p}),
            panel(),
            page,
            false,
            false,
            0.075
        ));
        ui.update(
            &json!({"left":false,"pointer":p}),
            panel(),
            page,
            false,
            false,
            0.,
        )
    }
    #[test]
    fn keyboard_keeps_its_option_grid_without_footer_page_selectors() {
        let (cells, _) = layout(OptionsGrid::default(),panel(), 1, 0.);
        let r = cells.iter().find(|(action,_)|*action==Action::Keyboard).unwrap().1;
        assert!(r.width > 78. * SCALE);
        assert_eq!(r, option_rect(panel(), 5));
        assert!(layout(OptionsGrid::default(),panel(), 0, 0.).0.is_empty());
        assert_eq!(cells.len(),5);
        assert!(layout(OptionsGrid::default(),panel(), 2, 0.).0.is_empty());
    }
    #[test]
    fn retired_footer_targets_neither_draw_nor_switch_pages() {
        let mut ui = Ui::default();
        for initial_page in 0..2 {
            let mut page=initial_page;
            for x in [panel().x+12.+21.6,panel().x+60.+21.6] {
                let point=[x,panel().y+panel().height-40.8];
                for down in [true,false,false] {
                    assert!(!ui.update(&json!({"left":down,"pointer":point}),panel(),&mut page,false,false,0.1));
                    assert!(!ui.owns_pointer());
                    assert_eq!(page,initial_page);
                }
            }
            assert!(ui.presentation(false)["controls"].as_array().unwrap().iter().all(|c|!c["text"].as_str().unwrap().is_empty()));
        }
        let mut page=1;
        assert!(click(&mut ui, &mut page, Action::Keyboard));
    }
    #[test]
    fn retired_third_page_redirects_to_second() {
        let mut ui=Ui::default();let mut page=2;
        ui.update(&json!({}),panel(),&mut page,false,false,0.);
        assert_eq!(page,1);
        assert!(ui.presentation(false)["controls"].as_array().unwrap().iter().all(|c|c["text"]!="3"));
    }
    #[test]
    fn width_drives_grid_even_when_the_bottom_editor_is_open() {
        let mut height = 0.;
        for (width, columns) in [(100.,1), (200.,2), (400.,3), (900.,5), (1120.,5)] {
            let panel=Rect{width,height:200.,..panel()};
            let first=option_rect(panel,0);
            assert!(first.height>height);
            height=first.height;
            if columns==1 { assert_eq!(height,36.*SCALE); }
            assert_eq!(first.y,option_rect(panel,columns-1).y);
            assert!(option_rect(panel,columns).y>first.y+height);
            assert_eq!(option_rect(panel,20).height,height);
        }
    }
    #[test]
    fn page_two_settings_buttons_fit_without_overlapping_switches() {
        for (width,height) in [(256.,680.),(320.,900.),(384.,1100.)] {
            let panel=Rect{x:0.,y:0.,width,height};
            let mut rects:Vec<_>=(0..10).map(|i|option_rect(panel,i)).collect();
            for text in ["SETTINGS","LOAD","SAVE","ORIGAMI"] {
                let rect=settings_rect(panel,text).expect("visible settings button");
                for other in &rects {
                    assert!(rect.x+rect.width<=other.x || other.x+other.width<=rect.x || rect.y+rect.height<=other.y || other.y+other.height<=rect.y);
                }
                rects.push(rect);
            }
        }
    }
    #[test]
    fn callback_clicks_preserve_short_press_and_focus_cancels() {
        let mut ui = Ui::default();
        let mut page = 1;
        ui.update(&json!({}), panel(), &mut page, false, false, 0.);
        let p = ui.targets.iter().find(|(action,_)|*action==Action::Keyboard).unwrap().1.center();
        let input = json!({"transport_pointer_events":[{"left":true,"pointer":p},{"left":false,"pointer":p}]});
        assert!(!ui.update(&input, panel(), &mut page, false, false, 0.1));
        assert!(ui.owns_pointer());
        assert!(!ui.update(&json!({}), panel(), &mut page, false, true, 0.1));
        assert!(!ui.update(&json!({}), panel(), &mut page, false, false, 0.1));
    }
    #[test]
    fn enabled_state_is_part_of_retained_packet_identity() {
        let mut ui = Ui::default();
        let mut page = 1;
        ui.update(&json!({}), panel(), &mut page, true, false, 0.15);
        let mut rows = vec![[99.; 4]; END + 1];
        append(
            &mut rows,
            Viewport {
                width: 1600.,
                height: 1000.,
                canvas_scale: 1.,
            },
            &ui.presentation(true),
            ([10, 20, 30], [[-0.02, -0.02, -0.01], [0.02, 0.02, 0.01]]),
        )
        .unwrap();
        assert_eq!(rows[HEADER][1], ui.targets.len() as f32);
        assert_eq!(rows[HEADER][2], 1.);
        assert!(rows[HEADER][3] > 0.);
        assert_eq!(rows[HEADER - 1], [99.; 4]);
        assert_eq!(rows[END], [99.; 4]);
    }
}
