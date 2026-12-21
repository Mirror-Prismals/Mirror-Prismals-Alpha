//! Cardinal's supported component/plug-in catalog rows and release-to-lane drag.
//! UIOnly labels and hit rectangles share this layout on the authored left gem.
use super::{
    browser,
    panel_layout::{self, Options, Viewport},
    panel_motion::Snapshot,
    piano_roll::Input,
};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Component(&'static str),
    Plugin(Value),
    Audio(Value),
    Midi(Value),
}
#[derive(Clone)]
pub(crate) struct Row {
    pub text: String,
    pub rect: [f64; 4],
    pub item: Option<Item>,
    pub header: bool,
}
pub(crate) struct Layout {
    pub screen: [f64; 4],
    pub clip: [f64; 4],
    pub content: [f64; 4],
    pub categories: [[f64; 4]; 4],
    pub back: [f64;4],
    pub search: [f64;4],
    pub imports: [[f64;4];1],
    pub query: String,
    notice: Option<String>,
    search_focused:bool,
    pub rows: Vec<Row>,
    pub scale: f64,
    pub minimum: f64,
    pub previews: bool,
}
fn inside(r: [f64; 4], p: [f64; 2]) -> bool {
    p.iter().all(|n| n.is_finite())
        && p[0] >= r[0]
        && p[0] < r[0] + r[2]
        && p[1] >= r[1]
        && p[1] < r[1] + r[3]
}
pub(crate) fn layout(
    view: Viewport,
    motion: &Snapshot,
    options: Options,
    catalog: &[Value],
    category: usize,
    scroll: f64,
) -> Result<Layout, String> {
    layout_filtered(view,motion,options,catalog,category,scroll,"")
}
pub(crate) fn layout_filtered(view:Viewport,motion:&Snapshot,options:Options,catalog:&[Value],category:usize,scroll:f64,query:&str)->Result<Layout,String>{
    layout_with_notice(view,motion,options,catalog,category,scroll,query,None)
}
pub(crate) fn layout_with_notice(view:Viewport,motion:&Snapshot,options:Options,catalog:&[Value],category:usize,scroll:f64,query:&str,notice:Option<&str>)->Result<Layout,String>{
    layout_sections(view,motion,options,catalog,category,scroll,query,notice,&Default::default())
}
pub(crate) fn layout_sections(view:Viewport,motion:&Snapshot,options:Options,catalog:&[Value],category:usize,scroll:f64,query:&str,notice:Option<&str>,collapsed:&std::collections::BTreeSet<String>)->Result<Layout,String>{
    let surface = if super::panel_pages::enabled(){super::panel_pages::surface(6,view,motion,options)?}else{panel_layout::resolved_surface(view, motion, options, 2)?};
    let mpp = 1.3 / view.height;
    let c = view.ui_scale();
    let padding = 9.6 * c;
    let clip = [
        view.width * 0.5 + (surface.origin[0] - surface.size[0] * 0.5) / mpp + padding,
        view.height * 0.5 - (surface.origin[1] + surface.size[1] * 0.5) / mpp + padding,
        (surface.size[0] / mpp - 2. * padding).max(0.),
        (surface.size[1] / mpp - 2. * padding).max(0.),
    ];
    // One full-width page: categories at the root, contents after navigation.
    let row_height = 38.4*c;
    let header_height = 30.*c;
    let search=[clip[0],clip[1],clip[2],32.*c];
    let back=[clip[0],clip[1]+36.*c,clip[2],30.*c];
    let imports=std::array::from_fn(|i|[clip[0],clip[1]+clip[3]-(1-i) as f64*38.*c,clip[2],32.*c]);
    let feedback_height=if notice.is_some(){60.*c}else{0.};
    let content=[clip[0],clip[1]+72.*c,clip[2],(clip[3]-114.*c-feedback_height).max(0.)];
    let categories=std::array::from_fn(|i|if (category==4 || (category==1 && i<2)) && query.is_empty() {[content[0],content[1]+i as f64*row_height,content[2],row_height]}else{[0.;4]});
    let mut specs: Vec<(String, Option<Item>, bool)> = Vec::new();
    if category == 0 || category == 5 || category == 6 || ((category==1 || category==4)&&!query.is_empty()) {
        specs.push((match category {5=>"CORE",6=>"OTHER",_=>"DAW COMPONENTS"}.into(), None, true));
        for (name, kind) in [
            ("Audio Lane", "audio"),
            ("MIDI Lane", "midi"),
            ("CC Track", "cc"),
            ("Meter Track", "meter"),
            ("Comp Lane", "comp"),
            ("Matrix Bus", "matrix"),
            ("Mix Bus", "mix"),
        ] {
            let core = matches!(kind, "audio" | "midi" | "cc" | "meter");
            if (category != 5 || core) && (category != 6 || !core) {
                specs.push((name.into(), Some(Item::Component(kind)), false));
            }
        }
    }
    if category == 0 || category == 2 || (category==4&&!query.is_empty()) {
        for (name, formats) in [
            ("STOCK PLUGINS", &["Stock"][..]),
            ("VST3", &["VST3"][..]),
            ("VST2", &["VST2"][..]),
            ("USER_CLAP", &["CLAP"][..]),
            ("USER_AUDIOUNIT", &["Audio Unit"][..]),
        ] {
            let mut entries: Vec<_> = catalog
                .iter()
                .filter(|p| if p["inline"]=="color-distortion" {name=="STOCK PLUGINS"}else{formats.contains(&p["format"].as_str().unwrap_or(""))})
                .collect();
            if (category == 2 && (!crate::platform_profile::CURRENT.touch() || name=="STOCK PLUGINS")) || !entries.is_empty() {
                specs.push((name.into(), None, true));
            }
            entries.sort_by_key(|p|(p["folder"].as_str().unwrap_or(""),p["name"].as_str().unwrap_or("")));
            let mut previous_folder = "";
            for p in entries {
                let folder = p["folder"].as_str().unwrap_or("");
                if !folder.is_empty() && folder != previous_folder {
                    specs.push((super::plugin_surface::label_text(folder,1024), None, true));
                }
                previous_folder = folder;
                specs.push((
                    super::plugin_surface::label_text(p["name"].as_str().unwrap_or(""), 1024),
                    Some(Item::Plugin(p.clone())),
                    false,
                ));
            }
        }
    }
    if category == 0 || category == 3 || (category==4&&!query.is_empty()) {
        specs.push(("USER_SAMPLES".into(), None, true));
        let mut entries: Vec<_> = catalog.iter().filter(|p| p["format"] == "WAV").collect();
        entries.sort_by_key(|p|(p["folder"].as_str().unwrap_or(""),p["name"].as_str().unwrap_or("")));
        let mut previous_folder = "";
        for entry in entries {
            let folder = entry["folder"].as_str().unwrap_or("");
            if !folder.is_empty() && folder != previous_folder {
                specs.push((super::plugin_surface::label_text(folder,1024), None, true));
            }
            previous_folder = folder;
            specs.push((super::plugin_surface::label_text(entry["name"].as_str().unwrap_or(""), 1024), Some(Item::Audio(entry.clone())), false));
        }
    }
    if !query.is_empty() {
        let query=query.to_lowercase();
        specs.retain(|(name,item,_)|item.is_some() && name.to_lowercase().contains(&query));
    }
    if category == 0 || category == 3 || (category == 4 && !query.is_empty()) {
        let clips:Vec<_>=catalog.iter().filter(|p|p["format"]=="MIDI").collect();
        if !clips.is_empty() { specs.push(("MIDI CLIPS".into(),None,true)); }
        for clip in clips { specs.push((super::plugin_surface::label_text(clip["name"].as_str().unwrap_or("MIDI CLIP"),1024),Some(Item::Midi(clip.clone())),false)); }
        if !query.is_empty() { let query=query.to_lowercase();specs.retain(|(name,item,_)|item.is_some()&&name.to_lowercase().contains(&query)); }
    }
    let previews=motion.fullscreen[2]>=0.999;
    let columns=((content[2]/(300.*c)).floor() as usize).clamp(1,4);
    let card_height=210.*c;
    if query.is_empty() {
        let mut hide_section=false;
        specs.retain_mut(|(name,_,header)|{
            if *header && matches!(name.as_str(),"DAW COMPONENTS"|"CORE"|"OTHER"|"STOCK PLUGINS"|"VST3"|"VST2"|"USER_CLAP"|"USER_AUDIOUNIT"|"USER_SAMPLES"|"MIDI CLIPS") {
                hide_section=collapsed.contains(name);
                name.insert_str(0,if hide_section {"> "} else {"v "});
                true
            } else { !hide_section }
        });
    }
    let mut positions=Vec::with_capacity(specs.len());let mut y=0.;let mut column=0;
    for (_,_,header) in &specs {
        if previews {
            if *header {if column>0{y+=card_height;column=0;}positions.push([content[0],y,content[2],header_height]);y+=header_height;}
            else {let w=content[2]/columns as f64;positions.push([content[0]+column as f64*w,y,w,card_height]);column+=1;if column==columns{column=0;y+=card_height;}}
        } else {let h=if *header{header_height}else{row_height};positions.push([content[0],y,content[2],h]);y+=h;}
    }
    if previews&&column>0{y+=card_height;}
    let height: f64 = if previews {y} else {specs
        .iter()
        .map(|(_, _, h)| if *h { header_height } else { row_height })
        .sum()};
    let minimum = (content[3] - height).min(0.);
    let rows = specs
        .into_iter()
        .zip(positions)
        .map(|((text, item, header),mut rect)| {
            rect[1]+=content[1]+scroll.clamp(minimum,0.);
            let row = Row {
                text,
                item,
                header,
                rect,
            };
            row
        })
        .collect();
    Ok(Layout {
        screen: [0., 0., view.width, view.height],
        clip,
        content,
        categories,
        back, search, imports, query:query.into(),notice:notice.map(str::to_owned),search_focused:false,
        rows,
        scale: c,
        minimum,
        previews,
    })
}
impl Layout {
    pub(crate) fn search_focus(mut self,active:bool)->Self{self.search_focused=active;self}
    pub(crate) fn hit(&self, p: [f64; 2]) -> Option<Item> {
        if !inside(self.screen, p) || !inside(self.content, p) {
            return None;
        }
        self.rows
            .iter()
            .find(|r| inside(r.rect, p))
            .and_then(|r| r.item.clone())
    }
    pub(crate) fn presentation(&self, category: usize, selected: Option<&Item>) -> Value {
        self.presentation_with_hover(category, selected, None)
    }
    /// Vst3BrowserPreviewSystem draws row faces below stable MiraText lettering.
    /// Hover follows the current scrolled rectangle, including fractional rows.
    pub(crate) fn presentation_with_hover(
        &self,
        category: usize,
        selected: Option<&Item>,
        pointer: Option<[f64; 2]>,
    ) -> Value {
        let pointer = pointer.filter(|p| inside(self.screen, *p));
        let mut labels = vec![
            json!({"text":if self.query.is_empty()&&!self.search_focused{"Search...".to_owned()}else{format!("Search: {}{}",self.query,if self.search_focused{"|"}else{""})},"rect":self.search,"size":15.6*self.scale,"color":[59,52,46]}),
            json!({"text":if category==4{"BROWSER"}else{"< BACK"},"rect":self.back,"size":14.4*self.scale,"color":[59,52,46]})];
        for (i,name) in ["IMPORT…"].iter().enumerate(){labels.push(json!({"text":name,"rect":self.imports[i],"size":14.4*self.scale,"center":true,"color":[59,52,46]}));}
        if let Some(notice)=&self.notice {
            // Keep feedback in the panel, outside the scrollable library. Window
            // titles truncate long import failures before their useful details.
            let width=(self.clip[2]/(7.8*self.scale)).floor().max(8.) as usize;
            let mut lines=vec![String::new()];
            for word in notice.split_whitespace() {
                let line=lines.last_mut().unwrap();
                if !line.is_empty() && line.chars().count()+1+word.chars().count()>width {
                    if lines.len()==3 {lines.last_mut().unwrap().push_str("...");break;}
                    lines.push(String::new());
                }
                let line=lines.last_mut().unwrap();
                if !line.is_empty(){line.push(' ');}
                line.extend(word.chars().take(width));
            }
            for (i,line) in lines.into_iter().enumerate(){
                labels.push(json!({"text":line,"rect":[self.clip[0],self.imports[0][1]-60.*self.scale+i as f64*18.*self.scale,self.clip[2],18.*self.scale],"size":13.*self.scale,"color":[59,52,46]}));
            }
        }
        labels.retain(|label|label["rect"][2].as_f64().unwrap_or(0.)>0. && label["rect"][3].as_f64().unwrap_or(0.)>0.);
        let mut category_hover = Vec::new();
        let mut category_selected = Vec::new();
        let category_names = if category==1 {["Core", "Other", "", ""]} else {["All", "Components", "Plugins", "Audio"]};
        for (i, name) in category_names.iter().enumerate() {
            let r = self.categories[i];
            if r[1] < self.clip[1] || r[1] + r[3] > self.clip[1] + self.clip[3] {
                continue;
            }
            let face = inset(r, 2. * self.scale, 3. * self.scale);
            if pointer.is_some_and(|p| inside(r, p) && inside(self.clip, p)) {
                category_hover.push(browser_face(face, 6. * self.scale, 0.28));
            }
            if category != 1 && i == category {
                category_selected.push(browser_face(face, 6. * self.scale, 0.76));
            }
            let r = [
                r[0] + 9.6 * self.scale,
                r[1],
                (r[2] - 16.8 * self.scale).max(0.),
                r[3],
            ];
            labels.push(json!({"text":name,"rect":r,"size":16.8*self.scale,"fit":true,"selected":category!=1&&i==category,"color":[59,52,46]}));
        }
        for r in self.imports {
            if r[2]>0. && r[3]>0. {category_hover.push(browser_face(inset(r,2.*self.scale,2.*self.scale),6.*self.scale,if pointer.is_some_and(|p|inside(r,p)){0.76}else{0.28}));}
        }
        if self.search_focused && self.search[2]>0. {category_hover.push(browser_face(self.search,4.*self.scale,0.28));}
        let mut content_labels = Vec::new();
        let mut content_hover = Vec::new();
        let mut content_selected = Vec::new();
        for r in &self.rows {
            if let Some(item) = &r.item {
                let row = intersection(r.rect, self.content);
                if row[2] > 14.4 * self.scale && row[3] > 7.2 * self.scale {
                    let face = inset(row, 7.2 * self.scale, 3.6 * self.scale);
                    if pointer.is_some_and(|p| inside(row, p)) {
                        content_hover.push(browser_face(face, 9.6 * self.scale, 0.28));
                    }
                    if Some(item) == selected {
                        content_selected.push(browser_face(face, 9.6 * self.scale, 0.76));
                    }
                }
            }
            let label_height=if self.previews&&!r.header{30.*self.scale}else{r.rect[3]};
            if r.rect[1] < self.content[1]
                || r.rect[1] + label_height > self.content[1] + self.content[3]
            {
                continue;
            }
            let inset = if r.header||self.previews { 9.6 } else { 40.8 } * self.scale;
            let rect = [
                r.rect[0] + inset,
                r.rect[1],
                (r.rect[2] - inset - 9.6 * self.scale).max(0.),
                label_height,
            ];
            if r.item.is_some() && !self.previews {
                let icon = [
                    r.rect[0] + 7.2 * self.scale,
                    r.rect[1] + (r.rect[3] - 26.4 * self.scale) * 0.5,
                    26.4 * self.scale,
                    26.4 * self.scale,
                ];
                if pointer.is_some_and(|p| inside(icon, p)) {
                    content_hover.push(browser_face(icon, 6. * self.scale, 0.28));
                }
            }
            content_labels.push(json!({"text":r.text,"rect":rect,"icon":if r.header||self.previews{Value::Null}else{json!([r.rect[0]+9.6*self.scale,r.rect[1]+(r.rect[3]-21.6*self.scale)*0.5,21.6*self.scale,21.6*self.scale])},"size":if r.header{14.4*self.scale}else{16.8*self.scale},"fit":true,"color":[59,52,46]}));
        }
        category_hover.extend(category_selected);
        content_hover.extend(content_selected);
        json!([{"clip":self.clip,"labels":labels,"browser_faces":category_hover},
               {"clip":self.content,"labels":content_labels,"browser_faces":content_hover}])
    }
}

fn inset(r: [f64; 4], x: f64, y: f64) -> [f64; 4] {
    [
        r[0] + x,
        r[1] + y,
        (r[2] - 2. * x).max(0.),
        (r[3] - 2. * y).max(0.),
    ]
}
fn intersection(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let x = a[0].max(b[0]);
    let y = a[1].max(b[1]);
    [
        x,
        y,
        (a[0] + a[2]).min(b[0] + b[2]).max(x) - x,
        (a[1] + a[3]).min(b[1] + b[3]).max(y) - y,
    ]
}
fn browser_face(rect: [f64; 4], radius: f64, alpha: f64) -> Value {
    // DawIOSystem's original highlight_text default. Native alpha compositing
    // leaves the approved underlying gem facets intact.
    json!({"rect":rect,"radius":radius,"color":[51.,132.6,209.1],"alpha":alpha})
}
const DROP_SPARKLE_SECONDS: f64 = 0.55;
const DROP_SPARKLE_DIRECTIONS: [[f64; 2]; 8] = [
    [1., 0.],
    [0.71, 0.71],
    [0., 1.],
    [-0.71, 0.71],
    [-1., 0.],
    [-0.71, -0.71],
    [0., -1.],
    [0.71, -0.71],
];

#[derive(Default)]
pub(crate) struct Ui {
    pub previews: super::browser_previews::Cache,
    pub collapsed:std::collections::BTreeSet<String>,
    pub category: usize,
    pub query:String,
    pub search_active:bool,
    pub quick: QuickSearch,
    search_left:bool,
    footer_press:Option<usize>,
    pub scroll: f64,
    selected: Option<Item>,
    drag: Option<(Value, u64, [f64; 4])>,
    drag_wave: Value,
    wave_worker: Option<(std::sync::mpsc::Receiver<Value>,std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    previous_left: bool,
    previous_right: bool,
    trash_menu: Option<(Value, [f64;4])>,
    trash_pressed: Option<usize>,
    trash_hover: Option<usize>,
    pub trash_worker: Option<std::sync::mpsc::Receiver<Result<Vec<String>,String>>>,
    audio_press:Option<[f64;2]>,
    audio_moved:bool,
    captured: bool,
    category_scroll: [f64; 7],
    drop_sparkle: Option<([f64; 2], f64)>,
    pub scanned: bool,
    pub library: super::audio_library::Library,
    pub error: Option<String>,
    pub audio_error:bool,
    error_down:bool,
    error_capture:bool,
    error_click:Option<std::time::Instant>,
}
impl Ui {
    pub(crate) fn onboarding_home(&mut self) {
        self.cancel();
        self.category=0;
        self.query.clear();
        self.search_active=false;
        self.quick=Default::default();
        self.scroll=0.;
        self.category_scroll=[0.;7];
        self.collapsed.clear();
        self.selected=None;
    }
    pub fn audio_error_input(&mut self,input:&Value,layout:&Layout,blocked:bool)->(bool,bool){
        if blocked||!self.audio_error||input["focused"]==false {self.error_capture=false;self.error_down=input["left"]==true;return (false,false);}
        let rect=[layout.clip[0],layout.imports[0][1]-60.*layout.scale,layout.clip[2],60.*layout.scale];
        let mut samples:Vec<_>=input["transport_pointer_events"].as_array().into_iter().flatten().take(16).filter_map(|e|Some((e["left"].as_bool()?,serde_json::from_value::<[f64;2]>(e["pointer"].clone()).ok()?))).collect();
        samples.push((input["left"]==true,serde_json::from_value(input["pointer"].clone()).unwrap_or([f64::NAN;2])));
        let mut owns=self.error_capture;let mut open=false;
        for (down,p) in samples{
            let hit=inside(rect,p);if down&&!self.error_down{self.error_capture=hit;owns|=hit;}
            if !down&&self.error_down&&self.error_capture{owns=true;self.error_capture=false;if hit{let now=std::time::Instant::now();if self.error_click.is_some_and(|t|now.duration_since(t).as_millis()<500){open=true;self.error_click=None;}else{self.error_click=Some(now);}}}
            self.error_down=down;
        }(owns,open)
    }
    pub(crate) fn search_input(&mut self,input:&Value,layout:&Layout,blocked:bool)->bool {
        let left=input["left"]==true;
        let pressed=left&&!self.search_left || input["transport_pointer_events"].as_array().is_some_and(|events|events.iter().any(|e|e["left"]==true));
        self.search_left=left;
        if blocked || input["focused"]==false {self.search_active=false;return false;}
        if pressed {self.search_active=input["pointer"].as_array().and_then(|p|Some([p.first()?.as_f64()?,p.get(1)?.as_f64()?])).is_some_and(|p|inside(layout.search,p)&&inside(layout.screen,p));}
        if !self.search_active{return false;}
        let previous_query=self.query.clone();
        for event in input["browser_keys"].as_array().into_iter().flatten(){
            let key=event[0].as_i64().unwrap_or(0);let mods=event[1].as_i64().unwrap_or(0);
            if key==256 {self.query.clear();}
            else if key==259 {self.query.pop();}
            else if mods&14==0 && self.query.len()<128 {
                let ch=match key {65..=90=>char::from_u32(key as u32+32),51 if mods&1!=0=>Some('#'),48..=57=>char::from_u32(key as u32),32=>Some(' '),45=>Some('-'),61=>Some(if mods&1!=0{'+'}else{'='}),47=>Some('/'),44=>Some(','),46=>Some('.'),_=>None};
                if let Some(ch)=ch{self.query.push(ch);}
            }
        }
        if self.query!=previous_query{self.scroll=0.;}true
    }
    pub(crate) fn dragging_audio(&self) -> bool {
        self.drag.as_ref().is_some_and(|(entry, _, _)| entry["format"] == "WAV")
    }
    pub(crate) fn dragging_stock(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|(entry, _, _)| entry["stock"].is_string())
    }
    pub(crate) fn owns_pointer(&self) -> bool {
        self.captured
    }
    pub(crate) fn deselect(&mut self){self.cancel();self.selected=None;}
    pub(crate) fn selected(&self) -> Option<&Item> {
        self.selected.as_ref()
    }
    pub(crate) fn cancel(&mut self) {
        self.trash_menu=None;self.trash_pressed=None;self.trash_hover=None;
        self.cancel_wave();self.drag_wave=Value::Null;self.drag = None;self.audio_press=None;self.footer_press=None;
        self.captured = false;
        self.drop_sparkle = None;
    }
    /// A command proposal is not success. Call only after the host accepts add.
    pub(crate) fn acknowledge_drop(&mut self, point: Option<[f64; 2]>) {
        self.drop_sparkle = point
            .filter(|p| p.iter().all(|n| n.is_finite()))
            .map(|p| (p, 0.));
    }
    pub(crate) fn advance_feedback(&mut self, dt: f64) {
        if let Some((_, age)) = &mut self.drop_sparkle {
            if dt.is_finite() {
                *age += dt.max(0.);
            }
            if *age >= DROP_SPARKLE_SECONDS {
                self.drop_sparkle = None;
            }
        }
    }
    /// Vst3BrowserSystem: eight alternating * / + glyphs, eased expansion,
    /// shrinking 22-to-10 font size, gone after 0.55s; no invented particles.
    pub(crate) fn drop_feedback(&self, screen: [f64; 4]) -> Value {
        let Some((position, age)) = self.drop_sparkle else {
            return Value::Null;
        };
        let t = (age / DROP_SPARKLE_SECONDS).clamp(0., 1.);
        let radius = 7. + 28. * (1. - (1. - t) * (1. - t));
        let size = 10. + 12. * (1. - t);
        let labels:Vec<_>=DROP_SPARKLE_DIRECTIONS.iter().enumerate().map(|(i,d)|{
            let x=position[0]+d[0]*radius;let y=position[1]+d[1]*radius;
            json!({"text":if i%2==0{"*"}else{"+"},"rect":[x-size,y-size,size*2.,size*2.],"size":size,"center":true,"color":[244,241,232]})
        }).collect();
        json!({"clip":screen,"labels":labels})
    }
    pub(crate) fn component_hit(&self, layout: &Layout, p: [f64; 2]) -> Option<browser::Action> {
        match layout.hit(p) {
            Some(Item::Component(k)) => Some(browser::Action::NewTrack(k)),
            _ => None,
        }
    }
    pub(crate) fn trash_surface(&self)->Value {
        let Some((_,r))=&self.trash_menu else{return Value::Null;};
        let row_height=r[3]/3.;
        let mut faces=vec![json!({"rect":r,"color":[39,34,43],"alpha":1.,"radius":4.})];
        let mut labels=Vec::new();
        for (i,text) in ["Preview sample", "Move sample to Trash", "Cancel"].iter().enumerate() {
            let row=[r[0],r[1]+i as f64*row_height,r[2],row_height];
            if self.trash_hover==Some(i) {faces.push(json!({"rect":row,"color":[99,61,78],"alpha":1.,"radius":3.}));}
            labels.push(json!({"rect":row,"text":text,"size":(row_height*0.42).min(24.),"center":true,"color":[245,235,237]}));
        }
        // Every UIOnly group requires a clip, including floating context menus.
        json!({"clip":r,"browser_faces":faces,"labels":labels})
    }
    fn cancel_wave(&mut self){if let Some((_,cancel))=self.wave_worker.take(){cancel.store(true,std::sync::atomic::Ordering::Relaxed);}}
    pub(crate) fn ghost(&self, p: Option<[f64; 2]>) -> Value {
        let Some((entry, _, _)) = &self.drag else {
            return Value::Null;
        };
        let Some(p) = p else {
            return Value::Null;
        };
        let text = super::plugin_surface::label_text(entry["name"].as_str().unwrap_or(""), 64);
        json!({"text":text,"position":[p[0]+12.,p[1]+8.],
            "preview":if entry["format"]=="WAV"{"tape"}else if entry["stock"]=="LShaping"{"eq"}else{"plugin"},
            "wave":self.drag_wave,
            "eq":if entry["stock"]=="LShaping"{super::stock_eq::presentation(&json!({"state":{"gain_db":0,"edges":[{"frequency_hz":180,"slope_db_oct":12},{"frequency_hz":6000,"slope_db_oct":12}]},"bypassed":false,"response_db":vec![0.;97]}),[0.,36.,230.,132.],1.)}else{Value::Null}})
    }
    /// Replay native button edges before the polled sample. Every release has
    /// its own position and can follow a press in the same rendered frame.
    pub(crate) fn update_events(
        &mut self,
        input: &Input,
        layout: &Layout,
        revision: u64,
        canvas: [f64; 4],
        events: &Value,
        blocked: bool,
        mut drop_target: impl FnMut(&Self, [f64; 2]) -> Option<Value>,
    ) -> (Option<Value>, Option<[f64; 2]>, bool) {
        let mut owned = self.owns_pointer();
        let mut command = None;
        let mut position = None;
        if !blocked && !input.escape {
            for event in events.as_array().into_iter().flatten().take(16) {
                let Some(left) = event["left"].as_bool() else { continue; };
                let point = serde_json::from_value::<[f64; 2]>(event["pointer"].clone())
                    .ok().filter(|p| p.iter().all(|v| v.is_finite()));
                let sample = Input { pointer: point, left, right: self.previous_right, ..Default::default() };
                let target = point.filter(|_| !left && self.previous_left).and_then(|p| drop_target(self, p));
                let action = self.update(&sample, layout, revision, canvas, target.as_ref(), false);
                owned |= self.owns_pointer();
                if command.is_none() && action.is_some() {
                    command = action;
                    position = point;
                }
            }
        }
        let target = input.pointer.filter(|_| !input.left && self.previous_left && !blocked)
            .and_then(|p| drop_target(self, p));
        let action = self.update(input, layout, revision, canvas, target.as_ref(), blocked);
        if command.is_none() && action.is_some() {
            command = action;
            position = input.pointer;
        }
        (command, position, owned || self.owns_pointer())
    }
    /// Drop is an existing document track, never a component insertion boundary.
    pub(crate) fn update(
        &mut self,
        input: &Input,
        layout: &Layout,
        revision: u64,
        canvas: [f64; 4],
        drop: Option<&Value>,
        blocked: bool,
    ) -> Option<Value> {
        if let Some((rx,_))=&self.wave_worker {if let Ok(wave)=rx.try_recv(){self.drag_wave=wave;self.wave_worker=None;}}
        let right_pressed=input.right&&!self.previous_right;
        self.previous_right=input.right;
        let pressed = input.left && !self.previous_left;
        let released = !input.left && self.previous_left;
        self.previous_left = input.left;
        if blocked
            || input.escape
            || input.pointer.is_none()
            || self
                .drag
                .as_ref()
                .is_some_and(|(_, r, c)| *r != revision || *c != canvas)
        {
            self.trash_menu=None;self.trash_pressed=None;self.trash_hover=None;self.cancel_wave();self.drag = None;self.footer_press=None;
            self.captured &= input.left;
            return None;
        }
        let p = input.pointer.unwrap();
        if right_pressed {
            self.cancel();
            if let Some(Item::Audio(entry))=layout.hit(p) {
                let w=(210.*layout.scale).min(layout.screen[2]);let h=(108.*layout.scale).min(layout.screen[3]);
                self.trash_menu=Some((entry, [p[0].min(layout.screen[2]-w).max(0.),p[1].min(layout.screen[3]-h).max(0.),w,h]));
                self.captured=true;
            }
            return None;
        }
        if let Some((entry,rect))=self.trash_menu.clone() {
            let hovered=inside(rect,p).then(||((p[1]-rect[1])/(rect[3]/3.)) as usize);
            self.trash_hover=hovered;
            if pressed {
                self.trash_pressed=hovered;
                if hovered.is_none() {self.cancel();self.captured=true;}
            }
            if released {
                let chosen=self.trash_pressed.filter(|row|Some(*row)==hovered);
                self.cancel();
                return match chosen {
                    Some(0)=>Some(json!({"op":"preview_audio","path":entry["path"]})),
                    Some(1)=>Some(json!({"op":"trash_audio","path":entry["path"]})),
                    _=>None,
                };
            }
            return None;
        }

        if let Some(origin)=self.audio_press{self.audio_moved|=(p[0]-origin[0]).abs()>3.||(p[1]-origin[1]).abs()>3.;}
        // Cardinal consumes category-column wheel separately. These three
        // supported categories fit without moving the contents column.
        if inside(layout.screen, p)
            && inside(layout.content, p)
            && input.wheel.iter().all(|n| n.is_finite())
        {
            self.scroll =
                (self.scroll + input.wheel[1] * 43.2 * layout.scale).clamp(layout.minimum, 0.);
        }
        if pressed {
            if inside(layout.back,p)&&inside(layout.screen,p){self.category=if matches!(self.category,5|6){1}else{4};self.scroll=0.;self.captured=true;return None;}
            if let Some(i)=layout.imports.iter().position(|r|inside(*r,p)&&inside(layout.screen,p)) {
                self.captured=true;self.footer_press=Some(i);return None;
            }
            if inside(layout.search,p){self.captured=true;return None;}
            if inside(layout.screen,p) && inside(layout.content,p) {
                if let Some(name)=layout.rows.iter().find(|row|row.header&&inside(row.rect,p)).and_then(|row|row.text.strip_prefix("> ").or_else(||row.text.strip_prefix("v "))){
                    if !self.collapsed.remove(name){self.collapsed.insert(name.to_owned());}
                    self.captured=true;return None;
                }
            }
            if let Some(i) = layout
                .categories
                .iter()
                .position(|r| inside(*r, p) && inside(layout.clip, p) && inside(layout.screen, p))
            {
                self.category_scroll[self.category] = self.scroll;
                self.category = if self.category==1 {5+i} else {i};
                self.scroll = self.category_scroll[self.category];
                self.captured = true;
            } else if let Some(item) = layout.hit(p) {
                self.selected = Some(item.clone());
                if let Item::Plugin(entry) | Item::Audio(entry) | Item::Midi(entry) = item {
                    self.captured = true;
                    // Decode once on the control side, never while moving or in audio callbacks.
                    self.cancel_wave();self.drag_wave=Value::Null;
                    if entry["format"]=="WAV" {if let Some(path)=entry["path"].as_str(){
                        let path=std::path::PathBuf::from(path);let (tx,rx)=std::sync::mpsc::channel();
                        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));let worker_cancel=cancel.clone();
                        std::thread::spawn(move||{let wave=super::audio_library::drag_wave(&path,&worker_cancel).unwrap_or(Value::Null);let _=tx.send(wave);});
                        self.wave_worker=Some((rx,cancel));
                    }}
                    self.audio_press=(crate::platform_profile::CURRENT.touch()||entry["format"]=="WAV"||entry["format"]=="MIDI"||self.quick.open).then_some(p);self.audio_moved=false;
                    self.drag = Some((entry, revision, canvas));
                }
            }
        }
        if released {
            self.captured = false;
            if let Some(i)=self.footer_press.take(){return inside(layout.imports[i],p).then(||json!({"op":"choose_import"}));}
            self.cancel_wave();let (entry, _, _) = self.drag.take()?;
            let unmoved=self.audio_press.take().is_some()&&!self.audio_moved;
            let clicked=unmoved&&match layout.hit(p){
                Some(Item::Audio(e))=>e["path"]==entry["path"],Some(Item::Midi(e))=>e["id"]==entry["id"],_=>false};
            if clicked{return Some(if entry["format"]=="MIDI"{json!({"op":"open_midi_preview","id":entry["id"]})}else{json!({"op":"preview_audio","path":entry["path"]})});}
            if self.quick.open && unmoved {return None;}
            if entry["format"]=="MIDI" {return None;}
            let mobile_tap=crate::platform_profile::CURRENT.touch() && matches!(layout.hit(p),Some(Item::Plugin(_)));
            if mobile_tap && (!unmoved || !matches!(layout.hit(p),Some(Item::Plugin(ref e)) if e["stock"]==entry["stock"])) {return None;}
            let Some(track)=drop else {
                if mobile_tap {self.error=Some("Select an audio or MIDI lane before adding a plugin.".into());}
                else if layout.hit(p).is_none() && entry["format"]!="WAV" {
                    self.error=Some("Drop the plug-in on an audio or MIDI lane.".into());
                }
                return None;
            };
            if track["kind"] != "audio" && track["kind"] != "midi" && track["kind"] != "mix" && track["kind"] != "channel" {
                return None;
            }
            if entry["instrument"] == true && track["kind"] != "midi" {
                self.error=Some("Select a MIDI lane for this instrument.".into());
                return None;
            }
            if entry["format"] == "WAV" {
                if track["kind"] != "audio" { return None; }
                return Some(json!({"op":"import_audio","track":track["id"],"path":entry["path"]}));
            }
            let mut command = json!({"op":"add","track":track["id"]});
            if entry["stock"].is_string() {
                command["stock"] = entry["stock"].clone();
            } else {
                command["index"] = entry["index"].clone();
            }
            return Some(command);
        }
        None
    }
}

#[cfg(test)]
#[path = "PluginBrowserFeedbackTests.rs"]
mod feedback_tests;

impl Drop for Ui{fn drop(&mut self){self.cancel_wave();}}

#[cfg(test)]mod artwork_drag_tests{
 use super::*;
 #[test]fn artwork_packets_preserve_payload_and_pass_native_validation(){
  for (entry,kind) in [(json!({"stock":"LShaping","name":"U Shaping EQ"}),"eq"),(json!({"format":"WAV","name":"sample.wav"}),"tape"),(json!({"name":"Effect"}),"plugin")]{
   let mut ui=Ui::default();ui.drag=Some((entry,1,[0.,0.,800.,600.]));
   let ghost=ui.ghost(Some([100.,200.]));assert_eq!(ghost["preview"],kind);
   if kind=="eq"{assert!(super::super::plugin_surface::valid(&json!({"groups":[{"clip":[0.,0.,300.,220.],"graphs":[ghost["eq"].clone()],"labels":[]}]})));}
   ui.cancel();assert!(ui.ghost(Some([100.,200.])).is_null());
  }
 }
}

#[path = "QuickSearch.rs"]
mod quick_search;
pub(crate) use quick_search::QuickSearch;


#[cfg(test)] mod meter_track_catalog_tests {
    use super::*;
    #[test] fn meter_track_is_in_the_active_left_browser_and_its_click_route() {
        let view=Viewport{width:1280.,height:900.,canvas_scale:1.};
        let mut motion=super::super::panel_motion::State::default();motion.set_all_open(true);motion.advance(1.);
        let ui=Ui::default();
        // All, Components search, root search, and the actual Core page.
        for category in [0,1,4,5] {
            let layout=layout_filtered(view,&motion.snapshot(),Options::default(),&[],category,0.,"meter").unwrap();
            let row=layout.rows.iter().find(|r|r.item==Some(Item::Component("meter"))).expect("active left panel must list Meter Track");
            assert_eq!(row.text,"Meter Track");
            let point=[row.rect[0]+row.rect[2]*0.5,row.rect[1]+row.rect[3]*0.5];
            assert_eq!(layout.hit(point),Some(Item::Component("meter")));
            assert_eq!(ui.component_hit(&layout,point),Some(browser::Action::NewTrack("meter")));
            let action=super::super::arrangement::create_track(&json!({"revision":0,"tracks":[],"clips":[]}),"meter").unwrap();
            assert!(matches!(action,super::super::arrangement::Action::Document{request,..}if request["kind"]=="meter"));
        }
        let layout=layout(view,&motion.snapshot(),Options::default(),&[],5,0.).unwrap();
        assert!(layout.rows.iter().any(|r|r.item==Some(Item::Component("meter"))),"unfiltered Core page must include it too");
    }
}
