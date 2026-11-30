//! Inline Color Distortion controls. Native VST3 parameter mailboxes own the DSP.
//! The surface uses only existing unlit rectangles and labels; no optical baking.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Editor {
    pub open: bool,
    pub preset: usize,
    pub page: usize,
    pub names: Vec<String>,
    pub notice: String,
}
#[derive(Clone, Copy)]
pub(crate) enum Button { Faceplate, Previous, Next, Save, Load, Reset, PageBack, PageNext, Deck(usize) }
#[derive(Clone)]
pub(crate) struct Control {
    pub id: u32,
    pub rect: [f64; 4],
    pub value: f64,
    pub steps: u32,
    pub name: String,
    pub text: String,
}
pub(crate) struct Layout {
    pub controls: Vec<Control>,
    pub bypass: [f64; 4],
    pub remove: [f64; 4],
    pub rect: [f64; 4],
    pub buttons: Vec<(Button, [f64;4], &'static str)>,
}
pub(crate) fn is_inline(insert: &Value) -> bool {
    insert["inline"] == "color-distortion" || insert["inline"] == "mirror-stock"
}
fn inside(r: [f64; 4], p: [f64; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}
fn short(name: &str) -> &str {
    match name {
        "MIDI triggered circuit" => "FREE / MIDI",
        "Synthesis engine" => "ENGINE",
        "Icosik color encoding" => "ICOSIK",
        "Circuit rate" | "SU(3) Circuit rate" => "CIRCUIT RATE",
        "B feedback" | "SU(3) State feedback" => "FEEDBACK",
        "Dry / wet" | "SU(3) Dry / wet" => "DRY / WET",
        "Output level" | "SU(3) Output level" => "OUTPUT",
        "SU(3) Mixing" => "MIXING",
        "SU(3) Phase twist" => "PHASE TWIST",
        "SU(3) Input influence" => "INPUT DRIVE",
        _ => name,
    }
}
struct Board { cards:[[f64;4];4], dock:[[f64;4];6], routing:[[f64;4];3], knobs:[[f64;4];7] }
fn board(rect:[f64;4],s:f64)->Board {
    let x=rect[0]+28.*s;let width=(rect[2]-56.*s).max(1.);
    let card_width=(width-52.*s)*0.5;
    let card_height=((rect[3]-324.*s)*0.5).max(68.*s);
    let cards=std::array::from_fn(|i|[x+(i%2)as f64*(card_width+52.*s),rect[1]+88.*s+(i/2)as f64*(card_height+36.*s),card_width,card_height]);
    let dock=std::array::from_fn(|i|[rect[0]+16.*s+i as f64*(rect[2]-32.*s)/6.,rect[1]+34.*s,(rect[2]-32.*s)/6.-8.*s,26.*s]);
    let routing=std::array::from_fn(|i|[x+i as f64*(width+12.*s)/3.,rect[1]+rect[3]-172.*s,(width-24.*s)/3.,44.*s]);
    let knobs=std::array::from_fn(|i|[x+(i%4)as f64*(width+10.*s)/4.,rect[1]+rect[3]-110.*s+(i/4)as f64*46.*s,(width-30.*s)/4.,38.*s]);
    Board{cards,dock,routing,knobs}
}
fn board_control(name:&str,rect:[f64;4],s:f64)->Option<[f64;4]> {
    let b=board(rect,s);
    for n in 0..4 {for key in ["Operation","A","B"] {
        if name==format!("FW Node {} {key}",n+1) {
            let r=b.cards[n];let h=((r[3]-50.*s)*0.5).max(20.*s);
            return Some(match key {
                "Operation"=>[r[0]+14.*s,r[1]+28.*s,r[2]-28.*s,h],
                _=>[r[0]+14.*s+if key=="B"{(r[2]-14.*s)*0.5}else{0.},r[1]+36.*s+h,(r[2]-42.*s)*0.5,h],
            });
        }
    }}
    if let Some(n)=["FW Output L","FW Output R","FW Feedback"].iter().position(|v|*v==name){return Some(b.routing[n]);}
    ["FW Knob Rate","FW Knob Feedback","FW Knob Color","FW Knob Twist","FW Knob Drive","FW Knob Wet","FW Knob Output"]
        .iter().position(|v|*v==name).map(|n|b.knobs[n])
}
// Keep paging identical in both layouts so opening the full panel keeps the
// user's place. Each parameter ID comes from the processor, including instruments.
const STOCK_PAGE: usize = 6;
pub(crate) fn page_count(insert: &Value) -> usize {
    insert["inline_parameters"].as_array().map_or(1, |p| p.len().div_ceil(STOCK_PAGE).max(1))
}
pub(crate) fn current_layout(insert: &Value, rect: [f64;4], full: bool, scale: f64, editor: &Editor) -> Layout {
    if insert["inline"] != "mirror-stock" { return layout_editor(insert,rect,full,scale,editor.open); }
    let [x,y,w,h] = rect;
    let scale = scale.min(w/210.).min(h/104.).max(0.001);
    let pad = 6.*scale;
    let header = 25.*scale;
    let footer = 26.*scale;
    let page = editor.page.min(page_count(insert)-1);
    let cell_w = (w-4.*pad)/3.;
    let cell_h = (h-header-footer-pad)/2.;
    let controls = insert["inline_parameters"].as_array().into_iter().flatten()
        .skip(page*STOCK_PAGE).take(STOCK_PAGE).enumerate().filter_map(|(i,p)|{
            let value=p["value"].as_f64()?.clamp(0.,1.);
            Some(Control{id:u32::try_from(p["id"].as_u64()?).ok()?,value,steps:p["steps"].as_u64().unwrap_or(0) as u32,
                name:p["name"].as_str()?.to_owned(),
                text:p["text"].as_str().filter(|s|!s.is_empty()).map(str::to_owned).unwrap_or_else(||format!("{:.0}%",value*100.)),
                rect:[x+pad+(i%3) as f64*(cell_w+pad),y+header+(i/3) as f64*(cell_h+pad),cell_w,cell_h]})
        }).collect();
    let bw=24.*scale;
    let footer_y=y+h-footer+2.*scale;
    let vinyl=insert["plugin_id"]=="vinyl-sim";
    let mut buttons=Vec::new();
    if page_count(insert)>1 {
        buttons.push((Button::PageBack,[x+pad,footer_y,bw,footer-4.*scale],"<"));
        buttons.push((Button::PageNext,[x+pad+bw+pad,footer_y,bw,footer-4.*scale],">"));
    }
    if vinyl {
        for (i,title) in ["LOAD A","LOAD B"].into_iter().enumerate() {
            buttons.push((Button::Deck(i),[x+w-(2-i) as f64*(47.*scale+pad),footer_y,47.*scale,footer-4.*scale],title));
        }
    }
    Layout{controls,buttons,rect,bypass:[x+w-2.*(bw+pad),y+2.*scale,bw,header-4.*scale],
        remove:[x+w-bw-pad,y+2.*scale,bw,header-4.*scale]}
}
fn stock_surface(insert: &Value, rect:[f64;4], full:bool, scale:f64, editor:&Editor) -> Value {
    let l=current_layout(insert,rect,full,scale,editor);
    let scale = scale.min(rect[2]/210.).min(rect[3]/104.).max(0.001);
    let mut faces=vec![json!({"rect":rect,"radius":6.*scale,"color":[34,40,44],"alpha":0.98})];
    let mut labels=vec![];
    let label=|text:&str,r:[f64;4]|json!({"text":super::plugin_surface::label_text(text,256),"rect":r,"size":12.*scale,"fit":true,"center":true,"color":[234,237,231]});
    let heading=format!("{}  {}/{}",insert["name"].as_str().unwrap_or("Stock"),editor.page.min(page_count(insert)-1)+1,page_count(insert));
    labels.push(label(&heading,[rect[0]+3.*scale,rect[1],(l.bypass[0]-rect[0]-6.*scale).max(0.),25.*scale]));
    for (r,text) in l.buttons.iter().map(|(_,r,t)|(*r,*t)).chain([(l.bypass,if insert["bypassed"]==true{"OFF"}else{"ON"}),(l.remove,"×")]) {
        faces.push(json!({"rect":r,"radius":3.*scale,"color":[63,76,74],"alpha":1.}));
        labels.push(label(text,r));
    }
    for c in &l.controls {
        let [x,y,w,h]=c.rect;
        faces.push(json!({"rect":c.rect,"radius":3.*scale,"color":[51,65,69],"alpha":1.}));
        faces.push(json!({"rect":[x,y+h-3.*scale,w*c.value,3.*scale],"radius":0.,"color":[132,209,183],"alpha":1.}));
        labels.push(label(&c.name,[x,y,w,h*0.5]));
        labels.push(label(&c.text,[x,y+h*0.5,w,h*0.5-3.*scale]));
    }
    if !editor.notice.is_empty() {
        let start=l.buttons.iter().filter(|(b,_,_)|matches!(b,Button::PageNext)).map(|(_,r,_)|r[0]+r[2]).next().unwrap_or(rect[0]);
        let end=l.buttons.iter().filter(|(b,_,_)|matches!(b,Button::Deck(0))).map(|(_,r,_)|r[0]).next().unwrap_or(rect[0]+rect[2]);
        labels.push(label(&editor.notice,[start,rect[1]+rect[3]-24.*scale,(end-start).max(0.),22.*scale]));
    }
    json!({"labels":labels,"browser_faces":faces})
}
pub(crate) fn layout(insert: &Value, rect: [f64; 4], full: bool, scale: f64) -> Layout {
    layout_editor(insert, rect, full, scale, false)
}
pub(crate) fn layout_editor(insert: &Value, rect: [f64; 4], full: bool, scale: f64, open: bool) -> Layout {
    let params = insert["inline_parameters"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let su3 = params
        .iter()
        .any(|p| p["name"] == "Synthesis engine" && p["value"].as_f64().unwrap_or(0.) >= 0.5);
    let selected: Vec<_> = params
        .iter()
        .filter(|p| {
            let name = p["name"].as_str().unwrap_or("");
            if name.starts_with("FW ") { return open && (full || name.ends_with(" Operation") || name.starts_with("FW Output ")); }
            if open { return false; }
            if name == "Bypass" || name == "CNOT toggle control" {
                return false;
            }
            if full {
                return if su3 {
                    !matches!(name,"Circuit rate"|"B feedback"|"Dry / wet"|"Output level"|"CNOT")
                } else { !name.starts_with("SU(3)") };
            }
            matches!(
                name,
                "MIDI triggered circuit"
                    | "MPE"
                    | "Synthesis engine"
                    | "Icosik color encoding"
                    | "Subhex"
                    | "DYN"
                    | "LAB"
            ) || if su3 {
                matches!(
                    name,
                    "SU(3) Circuit rate"
                        | "SU(3) State feedback"
                        | "SU(3) Dry / wet"
                        | "SU(3) Output level"
                )
            } else {
                matches!(
                    name,
                    "Circuit rate" | "B feedback" | "Dry / wet" | "Output level"
                )
            }
        })
        .take(40)
        .collect();
    let pad = 8. * scale;
    let header = 30. * scale;
    let cols = if !full || rect[2] > 640. * scale {
        4
    } else {
        3
    };
    let rows = selected.len().div_ceil(cols).max(1);
    let gap = 5. * scale;
    let width = ((rect[2] - 2. * pad - gap * (cols - 1) as f64) / cols as f64).max(1.);
    let height = ((rect[3] - header - 22. * scale - gap * (rows - 1) as f64) / rows as f64).max(1.);
    let controls = selected
        .iter()
        .enumerate()
        .map(|(i, p)| Control {
            id: p["id"].as_u64().unwrap_or(0) as u32,
            rect: if full&&open {board_control(p["name"].as_str().unwrap_or(""),rect,scale).unwrap_or([0.;4])} else {[
                rect[0] + pad + (i % cols) as f64 * (width + gap),
                rect[1] + header + (i / cols) as f64 * (height + gap),
                width,
                height,
            ]},
            value: p["value"].as_f64().unwrap_or(0.).clamp(0., 1.),
            steps: p["steps"].as_u64().unwrap_or(0).min(10000) as u32,
            name: short(p["name"].as_str().unwrap_or("")).trim_start_matches("FW ").into(),
            text: if p["name"] == "MIDI triggered circuit" {
                if p["value"].as_f64().unwrap_or(0.) >= 0.5 {
                    "MIDI".into()
                } else {
                    "FREE".into()
                }
            } else {
                p["text"].as_str().unwrap_or("").into()
            },
        })
        .collect();
    Layout {
        controls,
        bypass: [
            rect[0] + rect[2] - 60. * scale,
            rect[1] + 3. * scale,
            25. * scale,
            22. * scale,
        ],
        remove: [
            rect[0] + rect[2] - 30. * scale,
            rect[1] + 3. * scale,
            25. * scale,
            22. * scale,
        ],
        rect,
        buttons: vec![
            (Button::Faceplate,[rect[0]+rect[2]-142.*scale,rect[1]+3.*scale,76.*scale,22.*scale],if open {"FACEPLATE"} else {"OPEN CASE"}),
            (Button::Previous,[rect[0]+8.*scale,rect[1]+rect[3]-20.*scale,18.*scale,17.*scale],"<"),
            (Button::Next,[rect[0]+29.*scale,rect[1]+rect[3]-20.*scale,18.*scale,17.*scale],">"),
            (Button::Load,[rect[0]+50.*scale,rect[1]+rect[3]-20.*scale,34.*scale,17.*scale],"LOAD"),
            (Button::Save,[rect[0]+87.*scale,rect[1]+rect[3]-20.*scale,34.*scale,17.*scale],"SAVE"),
            (Button::Reset,[rect[0]+rect[2]-64.*scale,rect[1]+rect[3]-20.*scale,56.*scale,17.*scale],"STOCK"),
        ],
    }
}
pub(crate) fn button(layout:&Layout, point:[f64;2])->Option<Button> {
    layout.buttons.iter().find(|(_,r,_)|inside(*r,point)).map(|(button,_,_)|*button)
}
pub(crate) fn press(layout: &Layout, point: [f64; 2], id: u64) -> Option<(Option<u32>, Value)> {
    layout
        .controls
        .iter()
        .find(|c| inside(c.rect, point))
        .map(|c| {
            let value = if c.steps > 0 {
                ((c.value * c.steps as f64).round() + 1.) % (c.steps as f64 + 1.) / c.steps as f64
            } else {
                ((point[0] - c.rect[0]) / c.rect[2]).clamp(0., 1.)
            };
            (
                if c.steps == 0 { Some(c.id) } else { None },
                json!({"op":"parameter","id":id,"parameter":c.id,"value":value}),
            )
        })
}
pub(crate) fn drag(layout: &Layout, point: [f64; 2], id: u64, parameter: u32) -> Option<Value> {
    layout.controls.iter().find(|c|c.id==parameter).map(|c|json!({"op":"parameter","id":id,"parameter":parameter,"value":((point[0]-c.rect[0])/c.rect[2]).clamp(0.,1.)}))
}
pub(crate) fn presentation(insert: &Value, rect: [f64; 4], full: bool, scale: f64) -> Value {
    presentation_editor(insert,rect,full,scale,&Editor::default())
}
pub(crate) fn presentation_editor(insert:&Value,rect:[f64;4],full:bool,scale:f64,editor:&Editor)->Value {
    if insert["inline"] == "mirror-stock" { return stock_surface(insert,rect,full,scale,editor); }
    let l = layout_editor(insert, rect, full, scale,editor.open);
    let mut faces = vec![json!({"rect":l.rect,"radius":7.*scale,"color":if editor.open{[18,40,32]}else{[28,35,39]},"alpha":0.97})];
    let mut labels = Vec::new();
    let label = |text: Value, rect: [f64; 4], size: f64, color: [f64; 3]| json!({"text":text,"rect":rect,"size":size,"center":true,"color":color});
    labels.push(label(
        json!(format!("{}{}",insert["name"].as_str().unwrap_or("Color Distortion"),if bent(insert){"  ● BENT"}else{"  ○ BENT"})),
        [
            rect[0] + 8. * scale,
            rect[1] + 3. * scale,
            (rect[2] - 154. * scale).max(1.),
            22. * scale,
        ],
        12. * scale,
        if bent(insert){[255.,187.,79.]}else{[234.,238.,240.]},
    ));
    if editor.open && full {
        let b=board(rect,scale);
        let colors=[[228,171,80],[87,197,194],[129,206,124],[176,146,220],[132,165,216],[215,153,185],
            [228,171,80],[87,197,194],[129,206,124],[176,146,220]];
        for (i,r) in b.cards.iter().enumerate() {
            faces.push(json!({"rect":r,"radius":7.*scale,"color":[30,57,49],"alpha":1.}));
            labels.push(label(json!(format!("MODULE {}",i+1)),[r[0]+14.*scale,r[1]+3.*scale,r[2]-28.*scale,20.*scale],10.*scale,[195.,206.,185.]));
        }
        for (i,r) in b.dock.iter().enumerate() {
            faces.push(json!({"rect":r,"radius":4.*scale,"color":[37,59,56],"alpha":1.}));
            labels.push(label(json!(["CIRCUIT A","CIRCUIT B","INPUT L","INPUT R","PREVIOUS L","PREVIOUS R"][i]),*r,10.*scale,colors[i].map(f64::from)));
        }
        // Cables run only along the source dock, module gaps and outer lanes.
        // Actual selector indices choose each cable; no cable crosses a label.
        for c in l.controls.iter().filter(|c|c.name.ends_with(" A")||c.name.ends_with(" B")||c.name.starts_with("Output")||c.name=="Feedback") {
            let selected=(c.value*c.steps as f64).round() as usize;
            let source=if c.name=="Feedback" {match selected {0=>continue,1=>2,2=>3,3=>4,4=>5,n=>n+1}}else{selected}.min(9);
            let node=c.name.strip_prefix("Node ").and_then(|v|v.chars().next()?.to_digit(10)).map(|n|n as usize-1);
            let (end,lane,bus_y)=if let Some(n)=node {
                let card=b.cards[n];let right=c.name.ends_with(" B");
                let edge=card[0]+if right{card[2]}else{0.};
                ([edge,c.rect[1]+c.rect[3]*0.5],edge+if right{10.*scale}else{-10.*scale},card[1]-(16.-(source%4)as f64*3.)*scale)
            }else {
                let point=[c.rect[0]+c.rect[2]*0.5,c.rect[1]];
                (point,point[0],b.cards[2][1]+b.cards[2][3]+(10.+(source%4)as f64*3.)*scale)
            };
            let (start,source_lane,escape_y)=if source<6 {
                let port=b.dock[source];
                ([port[0]+port[2]*0.5,port[1]+port[3]],rect[0]+(7.+source as f64*2.)*scale,rect[1]+(65.+source as f64*2.)*scale)
            }else {
                let card=b.cards[source-6];
                ([card[0]+card[2],card[1]+14.*scale],card[0]+card[2]+(7.+(source%3)as f64*3.)*scale,card[1]+14.*scale)
            };
            let points=if source<6 {vec![start,[start[0],escape_y],[source_lane,escape_y],[source_lane,bus_y],[lane,bus_y],[lane,end[1]],end]}
                else{vec![start,[source_lane,start[1]],[source_lane,bus_y],[lane,bus_y],[lane,end[1]],end]};
            for pair in points.windows(2) {
                faces.push(json!({"rect":[pair[0][0].min(pair[1][0]),pair[0][1].min(pair[1][1]),(pair[0][0]-pair[1][0]).abs().max(1.4*scale),(pair[0][1]-pair[1][1]).abs().max(1.4*scale)],"radius":0.,"color":colors[source],"alpha":0.9}));
            }
            for point in [start,end] {faces.push(json!({"rect":[point[0]-3.*scale,point[1]-3.*scale,6.*scale,6.*scale],"radius":3.*scale,"color":colors[source],"alpha":1.}));}
        }
    } else if editor.open {
        // Cheap unlit copper paths. Parameter cells are the cable destinations;
        // their source selectors change actual firmware, never just the picture.
        for c in l.controls.iter().filter(|c|c.name.ends_with(" A")||c.name.ends_with(" B")||c.name.starts_with("Output")) {
            let source=(c.value*c.steps as f64).round() as usize;
            let node=source.checked_sub(6).and_then(|n|l.controls.iter().find(|p|p.name==format!("Node {} Operation",n+1)));
            let start=node.map(|p|[p.rect[0]+p.rect[2]*0.5,p.rect[1]+p.rect[3]])
                .unwrap_or([rect[0]+(10.+source.min(5) as f64*8.)*scale,rect[1]+28.*scale]);
            let end=[c.rect[0],c.rect[1]+c.rect[3]*0.5];
            faces.push(json!({"rect":[start[0],start[1].min(end[1]),scale,(end[1]-start[1]).abs()],"radius":0.,"color":[124,104,47],"alpha":0.7}));
            faces.push(json!({"rect":[start[0].min(end[0]),end[1],(end[0]-start[0]).abs(),scale],"radius":0.,"color":[124,104,47],"alpha":0.7}));
        }
    }
    for (_,r,title) in &l.buttons {
        faces.push(json!({"rect":r,"radius":3.*scale,"color":[59,71,67],"alpha":1.}));
        labels.push(label(json!(title),*r,8.*scale,[226.,223.,199.]));
    }
    let preset=if !editor.notice.is_empty(){editor.notice.as_str()}else{editor.names.get(editor.preset).map(String::as_str).unwrap_or("User presets")};
    labels.push(label(json!(preset),[rect[0]+126.*scale,rect[1]+rect[3]-20.*scale,(rect[2]-196.*scale).max(1.),17.*scale],8.*scale,[205.,220.,207.]));
    for c in &l.controls {
        faces.push(json!({"rect":c.rect,"radius":4.*scale,"color":if c.steps>0&&c.value>0.{[46,92,88]}else{[49,60,65]},"alpha":1.}));
        if c.steps == 0 {
            faces.push(json!({"rect":[c.rect[0],c.rect[1]+c.rect[3]-3.*scale,c.rect[2]*c.value,3.*scale],"radius":0.,"color":[113,219,194],"alpha":1.}));
        }
        labels.push(label(
            json!(if editor.open&&full {
                if c.name.ends_with(" Operation"){"OPERATION"}else if c.name.ends_with(" A"){"INPUT A"}else if c.name.ends_with(" B"){"INPUT B"}else{c.name.as_str()}
            }else{c.name.as_str()}),
            [
                c.rect[0] + 2.,
                c.rect[1] + 1.,
                (c.rect[2] - 4.).max(1.),
                c.rect[3] * 0.48,
            ],
            if full { if editor.open{10.5*scale}else{12.*scale} } else { 9. * scale },
            [199., 215., 213.],
        ));
        labels.push(label(
            json!(c.text),
            [
                c.rect[0] + 2.,
                c.rect[1] + c.rect[3] * 0.46,
                (c.rect[2] - 4.).max(1.),
                c.rect[3] * 0.5,
            ],
            if full { if editor.open{12.*scale}else{13.*scale} } else { 10. * scale },
            [244., 246., 247.],
        ));
    }
    for (r, text) in [
        (
            l.bypass,
            if insert["bypassed"] == true {
                "ON"
            } else {
                "B"
            },
        ),
        (l.remove, "X"),
    ] {
        faces.push(json!({"rect":r,"radius":3.*scale,"color":[70,76,80],"alpha":1.}));
        labels.push(label(json!(text), r, 11. * scale, [238., 241., 243.]));
    }
    json!({"labels":labels,"browser_faces":faces})
}

pub(crate) fn bent(insert:&Value)->bool {
    insert["inline_parameters"].as_array().into_iter().flatten().any(|p|{
        p["name"].as_str().is_some_and(|n|n.starts_with("FW "))
        && (p["value"].as_f64().unwrap_or(0.)-p["default"].as_f64().unwrap_or(0.)).abs()>1e-6
    })
}
pub(crate) fn reset_commands(insert:&Value,id:u64)->Vec<Value> {
    insert["inline_parameters"].as_array().into_iter().flatten()
        .filter(|p|p["name"].as_str().is_some_and(|n|n.starts_with("FW ")))
        .map(|p|json!({"op":"parameter","id":id,"parameter":p["id"],"value":p["default"].as_f64().unwrap_or(0.)})).collect()
}
fn preset_directory(root:&Path,insert:&Value)->Result<PathBuf,String> {
    let class=insert["plugin_id"].as_str().ok_or("Missing plugin identity")?;
    if class.len()!=32||!class.bytes().all(|c|c.is_ascii_hexdigit()){return Err("Invalid plugin identity".into());}
    Ok(root.join("ColorDistortionPresets").join(class))
}
pub(crate) fn refresh_presets(root:&Path,insert:&Value,editor:&mut Editor)->Result<(),String> {
    let dir=preset_directory(root,insert)?;
    editor.names=if dir.is_dir(){std::fs::read_dir(dir).map_err(|e|e.to_string())?.filter_map(Result::ok)
        .filter_map(|e|e.path().file_name()?.to_str().filter(|s|s.starts_with("Patch ")&&s.ends_with(".json")).map(|s|s.trim_end_matches(".json").to_owned())).collect()}else{Vec::new()};
    editor.names.sort();editor.preset=editor.preset.min(editor.names.len().saturating_sub(1));Ok(())
}
pub(crate) fn save_preset(root:&Path,insert:&Value,state:Value,editor:&mut Editor)->Result<(),String> {
    use std::io::Write;
    let dir=preset_directory(root,insert)?;std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    for number in 1..=9999 {
        let name=format!("Patch {number:04}");let path=dir.join(format!("{name}.json"));
        let mut file=match std::fs::OpenOptions::new().write(true).create_new(true).open(&path){Ok(f)=>f,Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e.to_string())};
        let preset=json!({"format":"mirror-color-distortion-preset","version":1,"name":name,"plugin_id":insert["plugin_id"],"state":state});
        let bytes=serde_json::to_vec(&preset).map_err(|e|e.to_string())?;
        if let Err(e)=file.write_all(&bytes).and_then(|_|file.sync_all()){let _=std::fs::remove_file(path);return Err(e.to_string());}
        refresh_presets(root,insert,editor)?;editor.preset=editor.names.iter().position(|n|*n==name).unwrap_or(0);editor.notice=format!("Saved {name}");return Ok(());
    }
    Err("Preset library is full".into())
}
pub(crate) fn load_preset(root:&Path,insert:&Value,editor:&mut Editor,id:u64)->Result<Value,String> {
    let name=editor.names.get(editor.preset).ok_or("Save a preset first")?;
    let path=preset_directory(root,insert)?.join(format!("{name}.json"));
    if std::fs::metadata(&path).map_err(|e|e.to_string())?.len()>64*1024*1024{return Err("Preset is too large".into());}
    let p:Value=serde_json::from_slice(&std::fs::read(path).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    if p["format"]!="mirror-color-distortion-preset"||p["version"]!=1||p["plugin_id"]!=insert["plugin_id"]||!p["state"].is_array(){return Err("Invalid Color Distortion preset".into());}
    editor.notice=format!("Preset: {name}");Ok(json!({"op":"restore","id":id,"state":p["state"]}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_and_full_use_same_parameter_ids_and_normalized_commands() {
        let i = json!({"inline":"color-distortion","name":"Color Distortion","inline_parameters":[{"id":1,"name":"Circuit rate","value":0.25,"steps":0,"text":"220 Hz"},{"id":2,"name":"Synthesis engine","value":0.,"steps":1,"text":"Original"},{"id":3,"name":"Pitch bend range","value":0.1,"steps":0,"text":"2 st"}]});
        let compact = layout(&i, [0., 0., 360., 210.], false, 1.);
        let full = layout(&i, [0., 0., 900., 650.], true, 1.);
        assert_eq!(compact.controls.len(), 2);
        assert_eq!(full.controls.len(), 3);
        let rate = &compact.controls[0];
        let command = drag(
            &compact,
            [rate.rect[0] + rate.rect[2] * 0.75, rate.rect[1]],
            8,
            1,
        )
        .unwrap();
        assert_eq!(command["parameter"], 1);
        assert_eq!(command["value"], 0.75);
        let mut out = presentation(&i, [0., 0., 360., 210.], false, 1.);
        out["clip"] = json!([0., 0., 360., 210.]);
        assert!(super::super::plugin_surface::valid(
            &json!({"groups":[out]})
        ));
    }
    #[test]
    fn bent_ignores_ordinary_parameters_and_stock_routes_turn_it_off() {
        let mut i=json!({"inline_parameters":[{"id":1,"name":"Circuit rate","value":0.9,"default":0.1},
            {"id":2,"name":"FW Output R","value":0.111111111,"default":0.111111111}]});
        assert!(!bent(&i));
        i["inline_parameters"][1]["value"]=json!(0.7);assert!(bent(&i));
        assert_eq!(reset_commands(&i,4),vec![json!({"op":"parameter","id":4,"parameter":2,"value":0.111111111})]);
    }
    #[test]
    fn real_compact_slot_keeps_rows_readable_and_full_exposes_all_wiring() {
        let names=["Circuit rate","B feedback","Dry / wet","Output level","MIDI triggered circuit","MPE","Synthesis engine","Icosik color encoding","Subhex","DYN","LAB"];
        let mut params:Vec<Value>=names.iter().enumerate().map(|(i,n)|json!({"id":i,"name":n,"value":0.,"steps":1})).collect();
        for n in 1..=4 {for key in ["Operation","A","B"] {params.push(json!({"id":params.len(),"name":format!("FW Node {n} {key}"),"value":0.,"steps":9}));}}
        for n in ["Output L","Output R","Feedback","Knob Rate","Knob Feedback","Knob Color","Knob Twist","Knob Drive","Knob Wet","Knob Output"] {params.push(json!({"id":params.len(),"name":format!("FW {n}"),"value":0.,"steps":9}));}
        let i=json!({"inline_parameters":params});
        let closed=layout_editor(&i,[0.,0.,360.,132.],false,1.,false);
        assert_eq!(closed.controls.len(),11);assert!(closed.controls.iter().all(|c|c.rect[3]>=20.));
        assert_eq!(layout_editor(&i,[0.,0.,360.,132.],false,1.,true).controls.len(),6);
        let editor=Editor{open:true,..Default::default()};
        let surface=presentation_editor(&i,[0.,0.,900.,650.],true,1.,&editor);
        assert_eq!(layout_editor(&i,[0.,0.,900.,650.],true,1.,true).controls.len(),22);
        assert!(super::super::plugin_surface::valid(&json!({"groups":[{"clip":[0.,0.,900.,650.],"labels":surface["labels"],"browser_faces":surface["browser_faces"]}]})));
    }
    #[test]
    fn preset_roundtrip_keeps_full_plugin_state_and_rejects_other_identity() {
        let root=std::env::temp_dir().join(format!("color-preset-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let insert=json!({"plugin_id":"4D697261436F6C6F7244697374303031"});let mut e=Editor::default();
        save_preset(&root,&insert,json!([0,1,2,255]),&mut e).unwrap();
        assert_eq!(load_preset(&root,&insert,&mut e,5).unwrap(),json!({"op":"restore","id":5,"state":[0,1,2,255]}));
        let other=json!({"plugin_id":"4D697261436F6C6F724D696469303031"});
        assert!(load_preset(&root,&other,&mut e,5).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
