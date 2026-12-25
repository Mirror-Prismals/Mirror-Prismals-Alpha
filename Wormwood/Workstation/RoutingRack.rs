//! Session-derived crosspoint routing matrix. All edits use the existing
//! revision-checked model; the grid is inexpensive unlit display content.
use super::{piano_roll::Input, track_io::{Control, contains}};
use serde_json::{Value, json};
pub(crate) const BASE: usize = super::timeline_controls::END;
const CAP: usize = 1800;
pub(crate) const END: usize = BASE + 1 + CAP * 5;
const STEMS: [&str; 4] = ["L", "S", "FF", "R"];
pub(crate) fn is_port(key: &str) -> bool { key.starts_with("rack_") }
fn rows(doc: &Value) -> Vec<Value> {
    doc["tracks"].as_array().into_iter().flatten()
        .chain(doc["buses"].as_array().into_iter().flatten()).cloned().collect()
}
#[derive(Clone)]
struct Endpoint { color: u32, id: String, key: &'static str, name: String }
fn endpoint(id: &str, key: &'static str, name: &str) -> Endpoint {
    Endpoint { color:stem_color(id), id:id.into(), key, name:name.into() }
}
fn stem_color(id: &str) -> u32 {
    match id { "L"=>0x487dc4, "S"=>0x3b9b67, "FF"=>0xc6a33d, "R"=>0xb84e76, _=>super::track_color::DEFAULT }
}
fn row_color(t:&Value)->u32 {
    if t["kind"]=="matrix" {stem_color(t["input"].as_str().unwrap_or("L"))}
    else {super::track_color::from_row(t)}
}
fn routing_color(tracks:&[Value], cell:&Control)->[f64;3] {
    let route:Vec<String>=serde_json::from_str(&cell.track).unwrap_or_default();
    let color=route.first().map(|id|tracks.iter().find(|t|t["id"]==*id).map(row_color).unwrap_or_else(||stem_color(id))).unwrap_or(super::track_color::DEFAULT);
    super::track_color::accent(color)
}
struct Section { name: &'static str, sources: Vec<Endpoint>, targets: Vec<Endpoint> }
fn sections(tracks: &[Value]) -> Vec<Section> {
    let audio:Vec<_> = tracks.iter().filter(|t| matches!(t["kind"].as_str(),Some("audio"|"midi"|"channel"))).collect();
    let matrices:Vec<_> = tracks.iter().filter(|t|t["kind"]=="matrix").collect();
    let mixes:Vec<_> = tracks.iter().filter(|t|t["kind"]=="mix").collect();
    let named = |t: &Value, key| {let mut e=endpoint(t["id"].as_str().unwrap_or(""),key,t["name"].as_str().unwrap_or("BUS"));e.color=row_color(t);e};
    let stems = || STEMS.iter().map(|s|endpoint(s,"rack_stem",s)).collect();
    let mut result=vec![];
    let mut add = |name, sources:Vec<Endpoint>, targets:Vec<Endpoint>| {
        if sources.is_empty() || targets.is_empty() {return;}
        // Inputs run across the top, in blocks of at most four. Repeat the
        // destination rows in each block to keep every source accessible.
        for chunk in sources.chunks(4) { result.push(Section{name,sources:chunk.to_vec(),targets:targets.clone()}); }
    };
    add("TRACKS > STEMS",audio.iter().flat_map(|t| {
        let n=t["name"].as_str().unwrap_or("TRACK"); let id=t["id"].as_str().unwrap_or("");
        ["rack_left","rack_right"].map(|key|{let mut e=endpoint(id,key,&format!("{n} {}",if key=="rack_left"{"L"}else{"R"}));e.color=row_color(t);e})
    }).collect(),stems());
    add("STEMS > MATRIX",stems(),matrices.iter().map(|t|named(t,"rack_matrix_in")).collect());
    add("DIRECT TRACK ROUTES",audio.iter().map(|t|named(t,"rack_direct")).collect(),
        audio.iter().map(|t|named(t,"rack_input")).chain(matrices.iter().map(|t|named(t,"rack_matrix_in"))).collect());
    add("TRACKS > PLATE",audio.iter().map(|t|named(t,"rack_direct")).collect(),
        vec![endpoint(super::channels::PLATE_OUTPUT,"rack_plate","PLATE")]);
    // These two tables edit the same output field. Patching a mix
    // replaces the direct route, so both cannot light at once.
    let outputs = || matrices.iter().map(|t| named(t,"rack_matrix_out")).collect();
    add("MATRIX > DIRECT OUT", outputs(), STEMS.iter().map(|s|endpoint(s,"rack_sink",s)).collect());
    add("MATRIX > MIX BUS", outputs(), mixes.iter().map(|t|named(t,"rack_mix_in")).collect());
    add("MIX BUS > MONITOR", mixes.iter().map(|t|named(t,"rack_mix_out")).collect(),
        vec![endpoint("monitor","rack_monitor","MON")]);
    result
}
fn active(tracks:&[Value], s:&Endpoint,t:&Endpoint)->bool {
    let owner = if s.key == "rack_stem" { &t.id } else { &s.id };
    let Some(v)=tracks.iter().find(|v|v["id"]==*owner) else{return false;};
    match (s.key,t.key) {
        ("rack_left"|"rack_right","rack_stem") => v["output"].as_str().unwrap_or("").is_empty() && v[if s.key=="rack_left"{"output_bus_l"}else{"output_bus_r"}].as_str().unwrap_or("OFF")==t.id,
        ("rack_direct",_) => s.id!=t.id && v["output"]==t.id,
        ("rack_stem","rack_matrix_in") => v["input"].as_str().unwrap_or("L")==s.id,
        ("rack_matrix_out","rack_mix_in") => v["output"]==t.id,
        ("rack_matrix_out","rack_sink") => v["output"].as_str().unwrap_or("flown_array")=="flown_array" && v["output_channel"].as_str().unwrap_or("L")==t.id,
        ("rack_mix_out","rack_monitor") => v["output"]!="OFF",
        _=>false,
    }
}
fn cell_patch(doc:&Value,c:&Control)->Result<Option<Value>,String> {
    let (sid,sk,tid,tk):(String,String,String,String)=serde_json::from_str(&c.track).map_err(|_|"Invalid routing cell")?;
    if sk=="rack_stem" && c.active {return Ok(None);}
    let target=if c.active {("OFF".into(),"rack_off".into())}else{(tid,tk)};
    connection(doc,&(sid,sk),&target).map(|mut p|{p["undo_label"]=json!("Edit routing matrix");Some(p)})
}
struct Layout { controls:Vec<Control>, labels:Vec<Value>, height:f64 }
fn layout(tracks:&[Value],r:[f64;4],scroll:f64,inputs:usize)->Layout {
    let mut controls=vec![]; let mut labels=vec![]; let mut y=r[1]+48.+scroll;
    // Keep the whole table on the gem's flat front face, inside its bevel.
    let inset = 0.155 * r[2].min(r[3]) + 8.;
    let face_left = r[0] + inset;
    let face_width = (r[2] - 2. * inset).max(1.);
    let label_w = (face_width * 0.36).clamp(54., 130.).min(face_width * 0.5);
    let font = super::settings::font_size();
    let advance = font * 0.55;
    let visible=|y:f64,h:f64| y>=r[1]+40. && y+h<=r[1]+r[3]-38.;
    let text=|labels:&mut Vec<Value>,x:f64,y:f64,s:&str,n:usize|labels.push(json!({"point":[x,y],"text":s.to_uppercase().chars().take(n).collect::<String>(),"size":font}));
    for section in sections(tracks) {
        // Short input blocks can use the available width for longer names.
        let cell_w = ((face_width - label_w) / section.sources.len() as f64).max(1.);
        let table_width = label_w + cell_w * section.sources.len() as f64;
        let left = face_left + (face_width - table_width) * 0.5;
        if visible(y,14.) {text(&mut labels,face_left,y,section.name,(face_width / advance) as usize);}
        y+=22.;
        // IN is directly above the source columns; OUT heads the destination
        // rows. These refer to signal direction through this crosspoint grid.
        if visible(y,14.) {text(&mut labels,left+label_w,y,"IN",2);}
        y+=22.;
        if visible(y,14.) {text(&mut labels,left,y,"OUT",3);}
        for (i,source) in section.sources.iter().enumerate() {
            if visible(y,14.) {
                let limit=((cell_w-3.)/advance).max(1.) as usize;
                // Preserve the channel suffix on narrow stereo-track columns.
                // Hover still displays the full source and destination names.
                let name=if matches!(source.key,"rack_left"|"rack_right") && source.name.chars().count()>limit {
                    let channel=if source.key=="rack_left"{"L"}else{"R"};
                    let prefix: String=source.name.chars().take(limit.saturating_sub(2)).collect();
                    if limit>2 {format!("{prefix} {channel}")}else if limit==2 {format!("{}{channel}",source.name.chars().next().unwrap_or(' '))}else{channel.into()}
                }else{source.name.clone()};
                text(&mut labels,left+label_w+i as f64*cell_w,y,&name,limit);
                labels.last_mut().unwrap()["color"]=json!(super::track_color::label(source.color));
            }
        }
        y+=22.;
        for target in section.targets {
            if visible(y,26.) {
                let limit=((label_w-6.)/advance) as usize;
                text(&mut labels,left,y+7.,&target.name,limit);
                labels.last_mut().unwrap()["color"]=json!(super::track_color::label(target.color));
                for (i,source) in section.sources.iter().enumerate() {
                    let disabled=source.key=="rack_direct" && source.id==target.id;
                    controls.push(Control{rect:[left+label_w+i as f64*cell_w,y,cell_w-3.,26.],
                        track:json!([source.id,source.key,target.id,target.key]).to_string(),
                        key:if disabled{"rack_fixed"}else{"rack_cell"},text:format!("{} > {}",source.name,target.name),
                        active:active(tracks,source,&target),arm:0,crosswalk:false});
                }
            }
            y+=30.;
        }
        y+=18.;
    }
    let left = face_left;
    if tracks.iter().any(|t|matches!(t["kind"].as_str(),Some("audio"|"midi"|"channel"|"cc"|"cc3d"))) {
        if visible(y,14.) {text(&mut labels,left,y,"INPUT / SOLO / CC",35);} y+=24.;
    }
    for t in tracks {
        let kind=t["kind"].as_str().unwrap_or(""); let id=t["id"].as_str().unwrap_or("");
        if matches!(kind,"cc"|"cc3d") {
            if visible(y,150.) { controls.extend(super::track_io::layout(std::slice::from_ref(t),[r[0],y-38.,r[2],200.],0.,inputs)); }
            y+=160.;
        } else if matches!(kind,"audio"|"midi"|"channel") {
            if visible(y,26.) {
                text(&mut labels,left,y+7.,t["name"].as_str().unwrap_or("TRACK"),((label_w-6.)/advance) as usize);
                labels.last_mut().unwrap()["color"]=json!(super::track_color::label(row_color(t)));
                controls.push(Control{rect:[left+label_w,y,26.,24.],track:id.into(),key:"solo",text:"S".into(),active:t["solo"]==true,arm:0,crosswalk:false});
                if kind=="audio" {controls.push(Control{rect:[left+label_w+34.,y,60.,24.],track:id.into(),key:"input",text:super::track_io::TrackIo::from_patch(t,super::track_io::TrackIo::new("audio"),"audio").unwrap().input_label(inputs),active:false,arm:0,crosswalk:false});}
            }
            y+=34.;
        }
    }
    Layout{controls,labels,height:y-scroll-r[1]+38.}
}
pub(crate) fn content_height(tracks:&[Value],r:[f64;4])->f64 {layout(tracks,r,0.,0).height}
pub(crate) fn controls(tracks:&[Value],r:[f64;4],scroll:f64,inputs:usize)->Vec<Control> {layout(tracks,r,scroll,inputs).controls}
#[derive(Default)]
pub(crate) struct State { previous:bool, pressed:Option<String>, pointer:Option<[f64;2]>, notice:Option<String> }
impl State {
    pub fn error(&mut self,error:Option<String>){self.notice=error;}
    pub fn selected(&self)->bool {self.pressed.is_some()}
    pub fn cancel(&mut self){self.pressed=None;self.previous=false;}
    pub fn update(&mut self,doc:&Value,c:&[Control],input:&Input,blocked:bool,events:&[(bool,[f64;2])])->Option<Value>{
        self.pointer=input.pointer;
        if blocked||input.escape||input.deselect_pressed {self.cancel();self.previous=input.left;return None;}
        let mut patch=None;
        for (left,p) in events.iter().take(16).map(|(l,p)|(*l,Some(*p))).chain(std::iter::once((input.left,input.pointer))) {
            let pressed=left&&!self.previous;let released=!left&&self.previous;self.previous=left;
            let hit=p.and_then(|p|c.iter().find(|c|c.key=="rack_cell"&&contains(c.rect,p)));
            if pressed {self.pressed=hit.map(|c|c.track.clone());}
            if released {
                if let Some(hit)=hit.filter(|c|self.pressed.as_ref()==Some(&c.track)) {
                    match cell_patch(doc,hit) {Ok(p)=>{patch=p;self.notice=None;},Err(e)=>self.notice=Some(e)}
                }
                self.pressed=None;
            }
        }
        patch
    }
    pub fn presentation(&self,doc:&Value,r:[f64;4],scroll:f64,c:&[Control],track_colors:bool)->Value {
        let tracks=rows(doc);
        let mut labels=layout(&tracks,r,scroll,0).labels; let mut shapes=vec![];
        if !track_colors {
            for label in &mut labels {
                if let Some(fields)=label.as_object_mut(){fields.remove("color");}
            }
        }
        let hologram=super::cardinal_theme::indicator_color(2).map(|c|[c[0]as f64,c[1]as f64,c[2]as f64]);
        let hover=self.pointer.and_then(|p|c.iter().find(|c|is_port(c.key)&&contains(c.rect,p)));
        for cell in c.iter().filter(|c|is_port(c.key)) {
            let hovered=hover.is_some_and(|h|h.track==cell.track);
            // State travels separately from color: the baked renderer draws a
            // translucent laser frame and a bright connected crosspoint.
            shapes.push(json!({"rect":cell.rect,"color":hologram.unwrap_or_else(||if track_colors {routing_color(&tracks,cell)}else{[0.9,0.06,0.06]}),
                "hologram":true,"active":cell.active,"hovered":hovered,
                "fixed":cell.key=="rack_fixed"}));
        }
        if let Some(hint)=self.notice.as_deref().or_else(||hover.map(|c|c.text.as_str())) {
            labels.push(json!({"point":[r[0]+12.,r[1]+r[3]-28.],"text":hint.to_uppercase().chars().take(((r[2]-24.)/7.15).max(1.) as usize).collect::<String>(),"size":super::settings::font_size()}));
        }
        json!({"panel":r,"shapes":shapes,"labels":labels})
    }
}
fn connection(
    doc: &Value,
    source: &(String, String),
    target: &(String, String),
) -> Result<Value, String> {
    let all = rows(doc);
    let track = |id: &str| all.iter().find(|t| t["id"] == id);
    let (s, k) = (&source.0, source.1.as_str());
    let (t, j) = (&target.0, target.1.as_str());
    let mut p =
        json!({"document_revision":doc["revision"],"id":s,"undo_label":"Patch routing cable"});
    match (k, j) {
        ("rack_left" | "rack_right", "rack_stem" | "rack_off") => {
            p["output"] = json!("");
            p[if k == "rack_left" {
                "output_bus_l"
            } else {
                "output_bus_r"
            }] = json!(t);
        }
        ("rack_direct", "rack_input" | "rack_matrix_in" | "rack_plate" | "rack_off") => {
            if s == t {
                return Err("A track cannot feed itself".into());
            }
            p["output"] = json!(t);
        }
        ("rack_direct", "rack_stem") => {
            p["output"] = json!("");
            p["output_bus_l"] = json!(t);
            p["output_bus_r"] = json!(t);
        }
        ("rack_stem", "rack_matrix_in") => {
            p["id"] = json!(t);
            p["input"] = json!(s);
            p["bus_edit"] = json!(true);
        }
        ("rack_matrix_out", "rack_mix_in") => {
            p["bus_edit"] = json!(true);
            p["output"] = json!(t);
        }
        ("rack_matrix_out", "rack_sink" | "rack_off") => {
            p["bus_edit"] = json!(true);
            p["output"] = json!(if j == "rack_off" {
                "OFF"
            } else {
                "flown_array"
            });
            if j != "rack_off" {
                p["output_channel"] = json!(t);
            }
        }
        ("rack_mix_out", "rack_monitor" | "rack_off") => {
            p["bus_edit"] = json!(true);
            p["output"] = json!(if j == "rack_off" { "OFF" } else { "monitor" });
        }
        _ => return Err("Choose a compatible input".into()),
    }
    if track(s).is_some_and(|t| t["kind"] == "channel") {
        p["bus_edit"] = json!(true);
    }
    Ok(p)
}
// Fixed-size, bounded display packet. Flat colors/glyphs are unlit content;
// the persistent baked panels and their illumination are never refreshed.
pub(crate) fn append(
    frame: &mut Vec<[f32; 4]>,
    view: super::panel_layout::Viewport,
    io: &Value,
    bottom: &Value,
    pages: &Value,
) {
    frame.resize(END, [0.; 4]);
    frame[BASE..].fill([0.; 4]);
    let mut count = 0usize;
    let m = 1.3 / view.height;
    let mut push = |rect: [f64; 4],
                    color: [f64; 3],
                    clip: [f64; 4],
                    glyph: f32,
                    endpoints: Option<[f64; 4]>,
                    style: [f32; 4]| {
        if count >= CAP {
            return;
        }
        let at = BASE + 1 + count * 5;
        frame[at] = [
            ((rect[0] + rect[2] * 0.5 - view.width * 0.5) * m) as f32,
            ((view.height * 0.5 - rect[1] - rect[3] * 0.5) * m) as f32,
            (rect[2] * m * 0.5) as f32,
            (rect[3] * m * 0.5) as f32,
        ];
        frame[at + 1] = color
            .map(|x| x as f32)
            .into_iter()
            .chain(std::iter::once(glyph))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        frame[at + 2] = [
            ((clip[0] - view.width * 0.5) * m) as f32,
            ((view.height * 0.5 - clip[1] - clip[3]) * m) as f32,
            ((clip[0] + clip[2] - view.width * 0.5) * m) as f32,
            ((view.height * 0.5 - clip[1]) * m) as f32,
        ];
        if let Some(e) = endpoints {
            frame[at + 3] = [
                ((e[0] - view.width * 0.5) * m) as f32,
                ((view.height * 0.5 - e[1]) * m) as f32,
                ((e[2] - view.width * 0.5) * m) as f32,
                ((view.height * 0.5 - e[3]) * m) as f32,
            ];
        }
        frame[at + 4] = style;
        count += 1;
    };
    // Reserve page navigation before a busy routing matrix consumes capacity.
    // Reuse the existing mini-gem command; its page marker keeps the original
    // ruby/white artwork on every theme. Names appear only while hovering.
    if let Ok(clip) = serde_json::from_value::<[f64; 4]>(pages["panel"].clone()) {
        for shape in pages["shapes"].as_array().into_iter().flatten() {
            if shape["gem"]==true {
                if let Ok(rect)=serde_json::from_value(shape["rect"].clone()) {
                    push(rect,[if shape["active"]==true{1.}else{0.},0.,0.],clip,-2.,None,[0.,1.,0.,0.]);
                }
            }
        }
        for label in pages["labels"].as_array().into_iter().flatten() {
            let Ok(rect)=serde_json::from_value::<[f64;4]>(label["rect"].clone()) else {continue;};
            let font=label["size"].as_f64().unwrap_or(11.);
            let text=label["text"].as_str().unwrap_or("");
            let mut left=rect[0]+(rect[2]-super::engraving::text_width_em(text)*font)*0.5;
            let top=rect[1]+rect[3]*0.5-font*0.47;
            for code in text.bytes().filter(|c|c.is_ascii_graphic()||*c==b' ') {
                if code!=b' ' {
                    push([left,top,font,font],[1.;3],clip,
                        code as f32-32.,None,[0.,1.,0.,0.]);
                }
                left+=super::engraving::advance_em(code)*font;
            }
        }
    }
    for rack in std::iter::once(&io["rack"]).chain(io["insert_holograms"].as_array().into_iter().flatten()) {
    if let Ok(clip) = serde_json::from_value::<[f64; 4]>(rack["panel"].clone()) {
        for s in rack["shapes"].as_array().into_iter().flatten() {
            if let (Ok(r), Ok(c)) = (
                serde_json::from_value(s["rect"].clone()),
                serde_json::from_value(s["color"].clone()),
            ) {
                let endpoints = serde_json::from_value::<[f64; 4]>(s["line"].clone()).ok();
                push(
                    r,
                    c,
                    clip,
                    if s["hologram"] == true {
                        -5. - (if s["active"] == true {1.} else {0.})
                            - (if s["hovered"] == true {2.} else {0.})
                    } else if endpoints.is_some() {
                        -4.
                    } else if s["socket"] == true {
                        -3.
                    } else {
                        -1.
                    },
                    endpoints,
                    [0.;4],
                );
            }
        }
        for l in rack["labels"].as_array().into_iter().flatten() {
            let x = l["point"][0].as_f64().unwrap_or(0.);
            let y = l["point"][1].as_f64().unwrap_or(0.);
            let font = l["size"].as_f64().unwrap_or(12.);
            for (i, c) in l["text"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| c.is_ascii())
                .enumerate()
            {
                push(
                    [x + i as f64 * font * 0.55, y, font, font],
                    serde_json::from_value::<[f64;3]>(l["color"].clone()).unwrap_or([0.95,0.94,0.88]),
                    clip,
                    c as u8 as f32 - 32.,
                    None,
                    [0.;4],
                );
            }
        }
    }
    }
    if let Ok(clip) = serde_json::from_value::<[f64; 4]>(bottom["panel"].clone()) {
        for c in bottom["controls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["id"].as_str().is_some_and(|id| id.starts_with("Mute(")))
        {
            if let Ok(rect) = serde_json::from_value::<[f64; 4]>(c["rect"].clone()) {
                push(
                    rect,
                    [if c["active"] == true { 1. } else { 0. }, 0., 0.],
                    clip,
                    -2.,
                    None,
                    [0.;4],
                );
                push(
                    [rect[0] + (rect[2]-16.8)*0.5, rect[1] + (rect[3]-16.8)*0.5, 16.8, 16.8],
                    [1., 0.95, 0.85],
                    clip,
                    b'M' as f32 - 32.,
                    None,
                    [0.;4],
                );
            }
        }
    }
    drop(push);
    frame[BASE][0] = count as f32;
}
/// Native display fallback for non-baked desktop backends. Production WebGPU
/// uses the same packet in its perspective-aware unlit compositor instead.
pub(crate) fn surface(io: &Value, bottom: &Value) -> Value {
    let rack = &io["rack"];
    let mut faces = vec![];
    let mut labels = vec![];
    for f in rack["shapes"].as_array().into_iter().flatten() {
        let color: Vec<f64> = f["color"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap_or(0.) * 255.)
            .collect();
        faces.push(json!({"rect":f["rect"],"color":color,"alpha":1.,"radius":0.}));
    }
    for l in rack["labels"].as_array().into_iter().flatten() {
        labels.push(json!({"rect":[l["point"][0],l["point"][1],240.,l["size"]],"text":l["text"],"size":l["size"],"center":false,"color":serde_json::from_value::<[f64;3]>(l["color"].clone()).unwrap_or([0.95,0.94,0.88]).map(|v|v*255.)}));
    }
    for c in bottom["controls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["id"].as_str().is_some_and(|id| id.starts_with("Mute(")))
    {
        faces.push(json!({"rect":c["rect"],"color":if c["active"]==true{[204,201,186]}else{[140,10,20]},"alpha":1.,"radius":3.}));
        labels.push(
            json!({"rect":c["rect"],"text":"M","size":11.,"center":true,"color":[250,245,235]}),
        );
    }
    json!({"faces":faces,"labels":labels})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_page_gems_and_hover_text_keep_capacity_ahead_of_routing() {
        let view=super::super::panel_layout::Viewport{width:1280.,height:720.,canvas_scale:1.};
        let pages=json!({"panel":[0.,0.,1280.,720.],
            "shapes":[{"rect":[10.,20.,24.,24.],"gem":true,"active":true},
                {"rect":[42.,20.,24.,24.],"gem":true,"active":false}],
            "labels":[{"rect":[10.,20.,120.,24.],"text":"MIXER","size":11.}]});
        let shape=json!({"rect":[300.,100.,20.,20.],"color":[0.9,0.06,0.06],"hologram":true,"active":true});
        let io=json!({"rack":{"panel":[0.,0.,1280.,720.],"shapes":vec![shape;CAP]}});
        let mut frame=vec![];
        append(&mut frame,view,&io,&Value::Null,&pages);
        assert_eq!(frame.len(),END);
        assert_eq!(frame[BASE][0],CAP as f32);
        assert_eq!(frame[BASE+2],[1.,0.,0.,-2.]);
        assert_eq!(frame[BASE+7],[0.,0.,0.,-2.]);
        assert_eq!(frame[BASE+5],[0.,1.,0.,0.]);
        for i in 2..7 {
            assert_eq!(&frame[BASE+2+i*5][..3],&[1.;3]);
            assert_eq!(frame[BASE+5+i*5],[0.,1.,0.,0.]);
        }
        // A routing crosspoint retains its original mode and zero options.
        assert_eq!(frame[BASE+2+7*5][3],-6.);
        assert_eq!(frame[BASE+5+7*5],[0.;4]);
        assert!(frame.iter().flatten().all(|f|f.is_finite()));
    }
    fn doc()->Value {json!({"revision":9,"tracks":[{"id":"a","name":"AUDIO","kind":"audio","output":"","output_bus_l":"FF","output_bus_r":"FF"}],"buses":[{"id":"mat","name":"MATRIX L","kind":"matrix","input":"FF","output":"flown_array","output_channel":"L"},{"id":"mix","name":"MIX BUS 1","kind":"mix","output":"monitor"}]})}
    fn cell<'a>(c:&'a[Control],s:&str,k:&str,t:&str)->&'a Control { c.iter().find(|c| {let v:Value=serde_json::from_str(&c.track).unwrap_or(Value::Null);v[0]==s&&v[1]==k&&v[2]==t}).unwrap() }
    #[test] fn matrix_reflects_routes_without_mutating_document(){
        let d=doc();let before=d.clone();let r=[0.,0.,380.,1800.];let c=controls(&rows(&d),r,0.,2);
        assert!(cell(&c,"a","rack_left","FF").active);assert!(!cell(&c,"a","rack_left","L").active);
        assert!(cell(&c,"mat","rack_matrix_out","L").active);
        assert!(!cell(&c,"mat","rack_matrix_out","mix").active);
        assert!(cell(&c,"mix","rack_mix_out","monitor").active);
        let packet=State::default().presentation(&d,r,0.,&c,false);
        assert!(packet["shapes"].as_array().unwrap().iter().all(|s|s.get("line").is_none()));
        assert_eq!(d,before);
        if let Ok(path)=std::env::var("WORMWOOD_MATRIX_PREVIEW") {std::fs::write(path,serde_json::to_vec_pretty(&packet).unwrap()).unwrap();}
    }
    #[test] fn track_identity_colors_labels_and_crosspoints_without_changing_routes() {
        let mut d=doc();d["tracks"][0]["color"]=json!(0x329b9cu32);
        d["tracks"].as_array_mut().unwrap().push(json!({"id":"b","name":"SECOND","kind":"midi","color":0xb84e76u32}));
        let r=[0.,0.,1000.,2600.];let c=controls(&rows(&d),r,0.,2);
        let p=State::default().presentation(&d,r,0.,&c,true);
        let ruby=State::default().presentation(&d,r,0.,&c,false);
        assert!(ruby["shapes"].as_array().unwrap().iter().all(|s|s["color"]==json!([0.9,0.06,0.06])));
        assert!(ruby["labels"].as_array().unwrap().iter().all(|label|label.get("color").is_none()));
        for (id,color) in [("a",0x329b9c),("b",0xb84e76)] {
            let source=cell(&c,id,"rack_left","L");
            let index=c.iter().filter(|c|is_port(c.key)).position(|c|c.track==source.track).unwrap();
            assert_eq!(p["shapes"][index]["color"],json!(super::super::track_color::accent(color)));
        }
        let labels=p["labels"].as_array().unwrap();
        assert!(labels.iter().any(|l|l["text"]=="AUDIO L"&&l["color"]==json!(super::super::track_color::label(0x329b9c))));
        assert!(labels.iter().any(|l|l["text"]=="SECOND L"&&l["color"]==json!(super::super::track_color::label(0xb84e76))));
        let first=cell(&c,"a","rack_left","FF");assert!(first.active);
        assert_eq!(cell_patch(&d,first).unwrap().unwrap()["output_bus_l"],"OFF");
    }
    #[test] fn tables_fit_the_front_face_and_labels_are_uppercase() {
        let mut d=doc();d["buses"][0]["name"]=json!("Matrix L");
        for width in [300.,380.,580.] {
            let r=[20.,0.,width,2200.];let layout=layout(&rows(&d),r,0.,2);
            let inset=0.155*width+8.;
            for c in layout.controls.iter().filter(|c|is_port(c.key)) {
                assert!(c.rect[0]>=r[0]+inset);
                assert!(c.rect[0]+c.rect[2]<=r[0]+width-inset);
            }
            for label in &layout.labels {
                let text=label["text"].as_str().unwrap();
                assert_eq!(text,text.to_uppercase());assert_eq!(label["size"],super::super::settings::font_size());
            }
            let first=cell(&layout.controls,"a","rack_left","L");
            let last=cell(&layout.controls,"a","rack_right","L");
            let bottom=cell(&layout.controls,"a","rack_left","R");
            assert_eq!(first.rect[1],last.rect[1]);
            assert!(last.rect[0]>first.rect[0]);
            assert_eq!(first.rect[0],bottom.rect[0]);
            assert!(bottom.rect[1]>first.rect[1]);
            let label_width=((width-2.*inset)*0.36).clamp(54.,130.).min((width-2.*inset)*0.5);
            let center=(first.rect[0]-label_width+last.rect[0]+last.rect[2]+3.)*0.5;
            assert!((center-(r[0]+width*0.5)).abs()<1e-9);
        }
    }
    #[test] fn sources_are_columns_and_destinations_are_rows_across_blocks(){
        let mut d=doc();
        for i in 0..5 {d["buses"].as_array_mut().unwrap().push(json!({"id":format!("m{i}"),"name":format!("M{}",i+2),"kind":"matrix","input":"S","output":"flown_array","output_channel":"R"}));}
        let tracks=rows(&d);
        let l=layout(&tracks,[0.,0.,580.,4000.],0.,2);
        let ff=cell(&l.controls,"FF","rack_stem","mat");
        let r=cell(&l.controls,"R","rack_stem","mat");
        let ff_next=cell(&l.controls,"FF","rack_stem","m0");
        assert!(ff.active && !r.active);
        assert_eq!(ff.rect[1],r.rect[1]);
        assert!(r.rect[0]>ff.rect[0]);
        assert_eq!(ff.rect[0],ff_next.rect[0]);
        assert!(ff_next.rect[1]>ff.rect[1]);
        let second_block=cell(&l.controls,"m4","rack_matrix_out","R");
        assert!(second_block.active);
        assert!(!cell(&l.controls,"m4","rack_matrix_out","L").active);
        let patch=cell_patch(&d,cell(&l.controls,"m4","rack_matrix_out","L")).unwrap().unwrap();
        assert_eq!(patch["id"],"m4");
        assert_eq!(patch["output_channel"],"L");
        let groups=sections(&tracks);
        assert!(groups.iter().all(|g|g.sources.len()<=4 && !g.targets.is_empty()));
        assert_eq!(l.labels.iter().filter(|label|label["text"]=="IN").count(),groups.len());
        assert_eq!(l.labels.iter().filter(|label|label["text"]=="OUT").count(),groups.len());
    }
    #[test] fn active_outputs_disconnect_and_input_selection_stays_single_choice(){
        let d=doc();let c=controls(&rows(&d),[0.,0.,380.,1800.],0.,2);
        let p=cell_patch(&d,cell(&c,"a","rack_left","FF")).unwrap().unwrap();assert_eq!(p["output_bus_l"],"OFF");assert_eq!(p["document_revision"],9);
        let p=cell_patch(&d,cell(&c,"mat","rack_matrix_out","L")).unwrap().unwrap();assert_eq!(p["output"],"OFF");assert_eq!(p["bus_edit"],true);
        assert!(cell_patch(&d,cell(&c,"FF","rack_stem","mat")).unwrap().is_none());
        let p=cell_patch(&d,cell(&c,"R","rack_stem","mat")).unwrap().unwrap();assert_eq!(p["input"],"R");assert_eq!(p["id"],"mat");
    }
    #[test] fn one_click_emits_one_revision_checked_patch_and_drag_away_cancels(){
        let d=doc();let c=controls(&rows(&d),[0.,0.,380.,1800.],0.,2);let hit=cell(&c,"a","rack_right","R");let p=[hit.rect[0]+5.,hit.rect[1]+5.];let mut state=State::default();
        let patch=state.update(&d,&c,&Input{pointer:Some(p),..Default::default()},false,&[(true,p),(false,p)]).unwrap();assert_eq!(patch["output_bus_r"],"R");
        assert!(state.update(&d,&c,&Input{pointer:Some(p),..Default::default()},false,&[]).is_none());
        assert!(state.update(&d,&c,&Input{pointer:Some([0.,0.]),..Default::default()},false,&[(true,p),(false,[0.,0.])]).is_none());
        state.update(&d,&c,&Input{pointer:Some(p),left:true,..Default::default()},false,&[]);
        assert!(state.update(&d,&c,&Input{pointer:Some(p),..Default::default()},true,&[]).is_none());assert!(!state.selected());
    }
    #[test] fn scrolling_reaches_all_destinations_and_hitboxes_stay_inside_panel(){
        let mut d=doc();for i in 0..12 {d["buses"].as_array_mut().unwrap().push(json!({"id":format!("m{i}"),"name":format!("MATRIX {i}"),"kind":"matrix"}));}
        let tracks=rows(&d);let r=[0.,0.,300.,500.];let height=content_height(&tracks,r);assert!(height>r[3]);let mut found=false;
        for scroll in (0..height as usize).step_by(30){for c in controls(&tracks,r,-(scroll as f64),2){assert!(c.rect[0]>=r[0]&&c.rect[0]+c.rect[2]<=r[2]);assert!(c.rect[1]>=40.&&c.rect[1]+c.rect[3]<=462.);found|=c.track.contains("m11");}}
        assert!(found);
    }
    #[test] fn plate_cell_connects_and_disconnects_the_physical_exciter(){
        let mut d=doc();let r=[0.,0.,380.,2200.];
        let c=controls(&rows(&d),r,0.,2);let plate=cell(&c,"a","rack_direct","plate");
        assert!(!plate.active);assert!(plate.text.contains("PLATE"));
        let p=cell_patch(&d,plate).unwrap().unwrap();assert_eq!(p["output"],"plate");assert_eq!(p["document_revision"],9);
        d["tracks"][0]["output"]=json!("plate");
        let c=controls(&rows(&d),r,0.,2);let plate=cell(&c,"a","rack_direct","plate");
        assert!(plate.active);assert_eq!(cell_patch(&d,plate).unwrap().unwrap()["output"],"OFF");
    }
}
