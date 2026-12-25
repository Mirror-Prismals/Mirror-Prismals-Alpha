//! User-owned page placement. Panel geometry stays physical; content is mounted
//! separately. One instance of each editor owns its input and document state.
use super::{panel_layout::{self,Rect,Options,Viewport},panel_motion::Snapshot};
use serde::{Serialize,Deserialize};
use serde_json::{json,Value};
use std::sync::{Mutex,OnceLock};
pub(crate) fn available(page:usize)->bool {
    page < 11 && (page != 4 || super::retrospective_runtime::ENABLED)
}
pub(crate) const NAMES:[&str;11]=["Transport","Mixer","Inserts","Waveform editor","Capture history","Drum rack","Browser","Properties","Routing matrix","Workstation controls","Keyboard"];
pub(crate) const EDGES:[&str;4]=["Top","Bottom","Left","Right"];
#[derive(Clone,Serialize,Deserialize,PartialEq)]
#[serde(default)]
pub(crate) struct Config{pub enabled:bool,pub location:[usize;11],pub active:[usize;4],pub hidden:[bool;4],pub displaced:[Option<usize>;11]}
impl Default for Config{fn default()->Self{Self{enabled:true,location:[0,1,1,1,1,1,2,2,3,3,1],active:[0,1,6,8],hidden:[false;4],displaced:[None;11]}}}
pub(crate) fn toggle_panel(edge:usize)->Result<(),String>{
 if edge>=4{return Err("Invalid panel".into());}
 let mut s=state().lock().unwrap();toggle_config(&mut s.current,edge)
}
fn toggle_config(c:&mut Config,edge:usize)->Result<(),String>{
 let other=edge^1;
 if !c.hidden[edge]&&c.hidden[other]{return Err("Keep at least one horizontal and one vertical panel enabled.".into());}
 c.hidden[edge]=!c.hidden[edge];
 if c.hidden[edge]{
  for page in 0..11{if c.location[page]==edge{c.displaced[page]=Some(edge);c.location[page]=other;}}
  c.active[edge]=11;
 }else{
  // Older two-panel preferences did not record original page locations.
  let legacy=!c.displaced.iter().any(|p|*p==Some(edge));
  for page in 0..11{if c.displaced[page]==Some(edge)||(legacy&&Config::default().location[page]==edge&&c.location[page]==other){c.location[page]=edge;c.displaced[page]=None;}}
  c.active[edge]=(0..11).find(|p|available(*p)&&c.location[*p]==edge).unwrap_or(11);
  if c.active[other]<11&&c.location[c.active[other]]!=other{c.active[other]=(0..11).find(|p|available(*p)&&c.location[*p]==other).unwrap_or(11);}
 }
 Ok(())
}
struct State{saved:Config,current:Config,down:bool,captured:bool,pointer:Option<[f64;2]>}
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path()?.parent().map(|p|p.join("panel-pages.json"))}
fn load_config(bytes:&[u8])->Option<Config>{
 let mut value:Value=serde_json::from_slice(bytes).ok()?;let legacy=value.get("displaced").is_none();
 // Older layouts used 10 as the empty-page sentinel.
 if value["location"].as_array()?.len()==10 {
  value["location"].as_array_mut()?.push(json!(1));
  if let Some(arr)=value["displaced"].as_array_mut(){arr.push(Value::Null);}
  if let Some(arr)=value["active"].as_array_mut(){for v in arr {if *v==10 {*v=json!(11);}}}
 }
 let mut c:Config=serde_json::from_value(value).ok()?;
 // Recover the exact collapsed preset saved by the old disable/re-enable
 // implementation. New intentional page assignments carry the new field.
 if legacy&&c.hidden==[false;4]&&c.location==[1,1,1,1,1,1,2,2,2,2,1]{c.location=Config::default().location;c.active[0]=0;c.active[3]=8;}
 // A saved history tab falls back to another page on its own edge.
 for edge in 0..4 {
  if c.active[edge]==4 && !available(4) {
   c.active[edge]=(0..11).find(|p|available(*p)&&c.location[*p]==edge).unwrap_or(11);
  }
 }
 Some(c)
}
fn state()->&'static Mutex<State>{static S:OnceLock<Mutex<State>>=OnceLock::new();S.get_or_init(||{let mut c=path().and_then(|p|std::fs::read(p).ok()).and_then(|b|load_config(&b)).unwrap_or_default();c.enabled=true;for i in 0..11{if !allowed(i,c.location[i]){c.location[i]=Config::default().location[i];}}for e in 0..4{if c.active[e]>=11||c.location[c.active[e]]!=e{c.active[e]=11;}}Mutex::new(State{saved:c.clone(),current:c,down:false,captured:false,pointer:None})})}
pub(crate) fn config()->Config{
 let mut s=state().lock().unwrap();
 for first in [0,2]{if s.current.hidden[first]&&s.current.hidden[first+1]{s.current.hidden[first]=false;}}
 for page in 0..11{let e=s.current.location[page];if s.current.hidden[e]{s.current.location[page]=e^1;}}
 for e in 0..4{if s.current.hidden[e]||s.current.active[e]>=11||s.current.location[s.current.active[e]]!=e{s.current.active[e]=11;}}
 // Blank active slots are intentional: activating a shared editor clears its
 // previous mounting. Never refill them with another page of that same owner.
 for e in 0..4{let page=s.current.active[e];if page<11{for other in 0..e{let previous=s.current.active[other];if previous<11&&owner(previous)==owner(page){s.current.active[other]=11;}}}}
 s.current.clone()
}
pub(crate) fn enabled()->bool{config().enabled}
pub(crate) fn allowed(page:usize,edge:usize)->bool{edge<4&&(edge<2||!matches!(page,0|3|4|5|10))}
fn owner(page:usize)->usize{match page{2..=5=>2,8|9=>8,_=>page}}
pub(crate) fn visible(page:usize,motion:&Snapshot)->bool{let c=config();(!c.enabled||c.active.contains(&page))&&motion.panel_visible(super::panel_motion::Edge::ALL[c.location[page]])}
pub(crate) fn shown(page:usize)->bool{let c=config();!c.enabled||c.active.contains(&page)}
pub(crate) fn active_bottom()->Option<usize>{config().active.into_iter().find(|p|matches!(p,2..=5))}
pub(crate) fn activate(page:usize){let mut s=state().lock().unwrap();if !available(page){return;}let edge=s.current.location[page];for e in 0..4{if s.current.active[e]<11&&owner(s.current.active[e])==owner(page){s.current.active[e]=11;}}s.current.active[edge]=page;}
// Restore visible pages against the current destinations, keeping accepted
// onboarding layout choices rather than rolling them back with the spotlight.
pub(crate) fn restore_active(pages:[usize;4]){let mut s=state().lock().unwrap();s.current.active=[11;4];for page in pages.into_iter().filter(|p|available(*p)){let edge=s.current.location[page];s.current.active[edge]=page;}}
pub(crate) fn cycle(page:usize){let mut s=state().lock().unwrap();if !available(page){return;}s.current.enabled=true;let old=s.current.location[page];let next=(1..=4).map(|n|(old+n)%4).find(|e|allowed(page,*e)).unwrap_or(old);s.current.location[page]=next;if s.current.active[old]==page{s.current.active[old]=11;}drop(s);activate(page);}
pub(crate) fn preset(index:usize){let mut c=Config::default();if index>0{c.enabled=true;let side=if index==2{3}else{2};c.location[1]=side;c.location[6]=1;c.location[2]=1;c.active=[0,6,if side==2{1}else{7},if side==3{1}else{8}];c.location[7]=2;}state().lock().unwrap().current=c;}
// Settings cancellation restores this session baseline. Leave the stored
// layout untouched until an explicit save.
pub(crate) fn onboarding_defaults() {
 let mut s=state().lock().unwrap();
 s.saved=Config::default();
 s.current=s.saved.clone();
 s.down=false;
 s.captured=false;
 s.pointer=None;
}
pub(crate) fn restore(){let mut s=state().lock().unwrap();s.current=s.saved.clone();s.down=false;s.captured=false;s.pointer=None;}
pub(crate) fn save()->Result<(),String>{let c=config();let p=path().ok_or("Settings location unavailable")?;std::fs::create_dir_all(p.parent().ok_or("Missing settings parent")?).map_err(|e|e.to_string())?;let tmp=p.with_extension("tmp");std::fs::write(&tmp,serde_json::to_vec_pretty(&c).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(tmp,p).map_err(|e|e.to_string())?;state().lock().unwrap().saved=c;Ok(())}
fn rect_for(c:&Config,page:usize,view:Viewport,motion:&Snapshot,options:Options)->Result<Rect,String> {
    let default=Config::default().location[page];
    let edge=if c.enabled{c.location[page]}else{default};
    let mut r=panel_layout::visual_bounds(view,motion,options)?[edge];
    if c.enabled {
        if c.active[edge]!=page||!motion.panel_visible(super::panel_motion::Edge::ALL[edge]){r.x=-16384.;}
        // The vertical mixer already owns Cardinal's 36-pixel top gutter.
        // Its page buttons fit there; adding another tab band shortens LEDs.
        // A rotated side mixer still needs a header above its strip rows.
        if page!=1||edge>=2 {
            let header=30.*view.ui_scale();r.y+=header;r.height=(r.height-header).max(1.);
        }
    }
    Ok(r)
}
pub(crate) fn rect(page:usize,view:Viewport,motion:&Snapshot,options:Options)->Result<Rect,String> {
    rect_for(&config(),page,view,motion,options)
}
pub(crate) fn surface(page:usize,view:Viewport,motion:&Snapshot,options:Options)->Result<super::user_style::Surface,String>{let r=rect(page,view,motion,options)?;let m=1.3/view.height;let center=r.center();Ok(super::user_style::Surface{origin:[(center[0]-view.width*0.5)*m,(view.height*0.5-center[1])*m,0.],size:[(r.width-24.*view.ui_scale()).max(1.)*m,(r.height-20.*view.ui_scale()).max(1.)*m],scale:[1.;3],visual_rect:r})}
fn tabs_for(c:&Config,view:Viewport,motion:&Snapshot,options:Options)->Vec<([f64;4],usize)> {
    if !c.enabled{return vec![];}
    let Ok(rects)=panel_layout::visual_bounds(view,motion,options)else{return vec![];};
    let mut out=vec![];
    for e in 0..4 {
        if !motion.panel_visible(super::panel_motion::Edge::ALL[e]){continue;}
        // Keep the 3 + 24 + 3 tab footprint inside the mixer's reference
        // 36-pixel gutter at large UI scales instead of moving its meters.
        let scale=if e<2&&c.active[e]==1{view.ui_scale().min(36./30.)}else{view.ui_scale()};
        let r=rects[e];
        let pages:Vec<_>=(0..11).filter(|p|available(*p)&&c.location[*p]==e).collect();
        // A lone page has no alternate destination. Avoid drawing a dead
        // selector gem on top of its panel.
        if pages.len()<2{continue;}
        let available=(r.width-12.*scale).max(0.);
        let gap=(8.*scale).min(available/(pages.len() as f64*4.));
        let size=(24.*scale).min((available-gap*(pages.len()-1) as f64)/pages.len() as f64).max(0.);
        for (i,page) in pages.into_iter().enumerate() {
            out.push(([r.x+6.*scale+i as f64*(size+gap),r.y+3.*scale,size,size],page));
        }
    }
    out
}
fn tabs(view:Viewport,motion:&Snapshot,options:Options)->Vec<([f64;4],usize)>{tabs_for(&config(),view,motion,options)}
pub(crate) fn cancel_pointer() {
    let mut state=state().lock().unwrap();
    state.down=false;state.captured=false;state.pointer=None;
}
pub(crate) fn input(raw: &Value, view: Viewport, motion: &Snapshot, options: Options) -> bool {
    if !enabled() { return false; }
    if raw["focused"] == false || raw["transport_pointer_cancelled"] == true {
        cancel_pointer();
        return false;
    }
    state().lock().unwrap().pointer=serde_json::from_value::<[f64;2]>(raw["pointer"].clone()).ok()
        .filter(|p|p.iter().all(|v|v.is_finite()));
    let buttons = tabs(view, motion, options);
    let samples = raw["transport_pointer_events"].as_array().into_iter().flatten()
        .take(16).chain(std::iter::once(raw));
    let mut owns = false;
    for sample in samples {
        let down = sample["left"] == true;
        let hit = serde_json::from_value::<[f64; 2]>(sample["pointer"].clone()).ok()
            .and_then(|p| buttons.iter().find(|(r, _)| p[0] >= r[0] && p[0] < r[0] + r[2]
                && p[1] >= r[1] && p[1] < r[1] + r[3]).map(|(_, page)| *page));
        let page = {
            let mut state = state().lock().unwrap();
            let page = if down && !state.down {
                state.captured = hit.is_some();
                hit
            } else {
                None
            };
            owns |= state.captured;
            if !down { state.captured = false; }
            state.down = down;
            page
        };
        if let Some(page) = page {
            activate(page);
            let _ = save();
        }
    }
    owns
}
fn artwork_for(c:&Config,view:Viewport,motion:&Snapshot,options:Options,pointer:Option<[f64;2]>)->Value {
    let mut shapes=vec![];
    let mut labels=vec![];
    let mut accessibility=vec![];
    let tabs=tabs_for(c,view,motion,options);
    for &(rect,page) in &tabs {
        // The original mini gem and its white active image are baked artwork.
        // Page selection only chooses the image; no lighting is recomputed.
        shapes.push(json!({"rect":rect,"gem":true,"active":c.active.contains(&page)}));
        accessibility.push(super::localization::button(format!("panel-page-{page}"),NAMES[page],rect));
    }
    if let Some((_,page))=pointer.and_then(|p|tabs.iter().find(|(r,_)|
        p[0]>=r[0]&&p[0]<r[0]+r[2]&&p[1]>=r[1]&&p[1]<r[1]+r[3])) {
        if let Ok(panels)=panel_layout::visual_bounds(view,motion,options) {
            let edge=c.location[*page];let panel=panels[edge];let scale=view.ui_scale();
            let end=tabs.iter().filter(|(_,p)|c.location[*p]==edge).map(|(r,_)|r[0]+r[2]).fold(panel.x,f64::max);
            let x=end+8.*scale;let width=(panel.x+panel.width-6.*scale-x).max(0.);
            let r=if width>=48.*scale {[x,panel.y+3.*scale,width,24.*scale]}
                else{[panel.x+6.*scale,panel.y+31.*scale,(panel.width-12.*scale).max(0.),24.*scale]};
            let text=NAMES[*page].to_ascii_uppercase();
            let size=(super::settings::font_size()*scale).min(r[2]/super::engraving::text_width_em(&text));
            if size>0.{labels.push(json!({"rect":r,"text":text,"size":size,"fit":true,"center":true,"color":[255,255,255]}));}
        }
    }
    json!({"panel":[0.,0.,view.width,view.height],"shapes":shapes,
        "labels":labels,"accessibility":accessibility})
}
pub(crate) fn artwork(view:Viewport,motion:&Snapshot,options:Options)->Value {
    let (config,pointer)={let state=state().lock().unwrap();(state.current.clone(),state.pointer)};
    artwork_for(&config,view,motion,options,pointer)
}
pub(crate) fn navigation(view:Viewport,motion:&Snapshot,options:Options,baked:bool)->Value {
    let art=artwork(view,motion,options);
    // The compositor owns the baked gem images and hover lettering, including
    // physical computer screens. Keep native accessibility for every selector.
    let faces:Vec<_>=if baked{vec![]}else{art["shapes"].as_array().unwrap().iter().map(|shape|
        json!({"rect":shape["rect"],"color":[255,255,255],"gem":true,
            "active":shape["active"],"alpha":1.,"radius":0.})
    ).collect()};
    json!({"clip":art["panel"],"browser_faces":faces,
        "labels":if baked{json!([])}else{art["labels"].clone()},"accessibility":art["accessibility"]})
}

pub(crate) fn mixer_labels(packet:&Value,baked:bool)->Value {
    let mut labels=vec![];let mut faces=vec![];
    super::bottom_overlay::mixer_selection(packet, &mut faces);
    for c in packet["controls"].as_array().into_iter().flatten() {
        let id=c["id"].as_str().unwrap_or("");
        if id.starts_with("Fader(")||id.starts_with("SelectBus(")||id.starts_with("SelectTrack("){continue;}
        if id.starts_with("Mute(") {
            // The production mixer uses the same ruby/white rack sprites as
            // the bottom mixer. A native fallback must not paint over them.
            if baked{continue;}
            faces.push(json!({"rect":c["rect"],"color":if c["active"]==true{[182,62,77]}else{[55,43,49]},"alpha":0.95,"radius":5.}));
        }
        labels.push(json!({"rect":c["rect"],"text":c["label"],"size":11.,"fit":true,"center":true,"color":[238,231,218]}));
    }
    for meter in packet["master_meters"].as_array().into_iter().flatten() {
        if meter["label_rect"].is_array(){labels.push(json!({"rect":meter["label_rect"],"text":meter["label"],"size":11.,"fit":true,"center":true,"color":[238,231,218]}));}
    }
    for fader in packet["faders"].as_array().into_iter().flatten() {
        if fader["label_rect"].is_array(){labels.push(json!({"rect":fader["label_rect"],"text":fader["label"],"size":11.,"fit":true,"center":true,"color":[238,231,218]}));}
    }
    if packet["mixer_scrollbar"]["visible"]==true {
        for (key,color)in [("track",[35,38,43]),("thumb",[164,153,141])] {
            faces.push(json!({"rect":packet["mixer_scrollbar"][key],"color":color,"alpha":0.8,"radius":4.}));
        }
    }
    if packet["horizontal"]==true {
        for f in packet["faders"].as_array().into_iter().flatten() {
            if let Ok(h)=serde_json::from_value::<[f64;4]>(f["housing"].clone()) {
                let gain=super::bottom_panel::fader_to_gain(f["normalized"].as_f64().unwrap_or(0.));
                labels.push(json!({"rect":[h[0]+h[2]-62.,h[1]+h[3]+2.,62.,16.],"text":if gain>0.{format!("{:.1} dB",20.*gain.log10())}else{"-inf dB".into()},"size":10.,"fit":true,"color":[235,225,214]}));
            }
        }
    }
    json!({"clip":packet["panel"],"labels":labels,"browser_faces":faces})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_page_preserves_old_layout_and_empty_edges(){
        let old=json!({"location":[0,2,1,1,1,1,1,2,3,3],"active":[10,6,1,8],"displaced":[null,null,null,null,null,null,null,null,null,null]});
        let migrated=load_config(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(migrated.active,[11,6,1,8]);
        assert_eq!(migrated.location[1],2);
        assert_eq!(migrated.location[10],1);
    }
    #[test]fn disabling_and_restoring_panels_preserves_page_destinations(){
        let mut c=Config::default();let original=c.location;
        toggle_config(&mut c,0).unwrap();toggle_config(&mut c,3).unwrap();
        assert_eq!(c.location[0],1);assert_eq!(c.location[5],1);assert_eq!(c.location[8],2);
        assert!(toggle_config(&mut c,1).is_err());assert!(toggle_config(&mut c,2).is_err());
        c.active[1]=5;
        toggle_config(&mut c,0).unwrap();toggle_config(&mut c,3).unwrap();
        assert_eq!(c.location,original);assert_eq!(c.active[0],0);assert_eq!(c.active[1],5);
    }
    #[test]fn restoring_legacy_collapsed_layout_recovers_transport(){
        let mut c=Config::default();c.hidden[0]=true;c.location[0]=1;c.active[0]=11;c.active[1]=5;
        toggle_config(&mut c,0).unwrap();assert_eq!(c.location[0],0);assert_eq!(c.active[0],0);assert_eq!(c.active[1],5);
    }
    #[test]
    fn mixer_uses_physical_cardinal_bounds_without_a_second_header() {
        let motion=Snapshot{extensions:[1.;4],open:[true;4],..Snapshot::default()};
        for height in [720.,1080.,2160.] {
            let view=Viewport{width:height*16./9.,height,canvas_scale:1.};
            let physical=panel_layout::visual_bounds(view,&motion,Options::default()).unwrap();
            for edge in 0..4 {
                let mut c=Config::default();c.location[1]=edge;c.active=[11;4];c.active[edge]=1;
                let r=rect_for(&c,1,view,&motion,Options::default()).unwrap();
                let mut mixer=super::super::bottom_panel::State::default();mixer.external_pages=true;mixer.horizontal=edge>=2;
                let context=super::super::bottom_panel::Context{tracks:vec![super::super::bottom_panel::Track{id:"a".into(),label:"A".into(),gain:1.,muted:false,meter:[0.;2]}],..Default::default()};
                let layout=mixer.layout(super::super::bottom_panel::Rect{x:r.x,y:r.y,w:r.width,h:r.height},&context);
                let meter=layout.faders[0].meters[0];
                if edge<2 {
                    assert_eq!(r,physical[edge]);
                    assert!((meter.y-(physical[edge].y+36.)).abs()<1e-9);
                    assert!((meter.h-(physical[edge].height-60.)).abs()<1e-9);
                    for (tab,page) in tabs_for(&c,view,&motion,Options::default()) {
                        if c.location[page]==edge{assert!(tab[1]+tab[3]<=physical[edge].y+36.);}
                    }
                }else{
                    assert!((r.y-physical[edge].y-30.*view.ui_scale()).abs()<1e-9);
                    assert!((meter.w-(physical[edge].width-60.)).abs()<1e-9);
                }
            }
        }
    }
    #[test]
    fn mixer_selection_matches_in_both_presentations() {
        let mut packet = json!({"page":0,"panel":[0.,0.,900.,300.],"content":[0.,0.,900.,270.],
            "selected_strip":"voice","controls":[{"id":"SelectBus(mx)","rect":[200.,30.,30.,200.]}],
            "faders":[{"track":"voice","housing":[60.,30.,40.,200.],"meters":[[40.,30.,10.,200.]]},
                      {"track":"other","housing":[160.,30.,40.,200.]}]});
        for expected in [[40.,30.,60.,200.], [200.,30.,30.,200.]] {
            let mapped = mixer_labels(&packet,true);
            let bottom = super::super::bottom_overlay::surface(&packet,None);
            assert_eq!(mapped["browser_faces"],bottom["browser_faces"]);
            let faces = mapped["browser_faces"].as_array().unwrap();
            assert_eq!(faces.len(),1);
            assert_eq!(faces[0]["rect"],json!(expected));
            assert_eq!(faces[0]["color"],json!([46,133,242]));
            packet["selected_strip"] = json!("mx");
            packet["controls"][0]["active"] = json!(true);
        }
    }
    #[test]
    fn mapped_mixer_uses_captions_and_does_not_cover_ruby_mutes() {
        let packet=json!({"panel":[0.,0.,900.,300.],"controls":[
            {"id":"SelectTrack(a)","label":"Voice","rect":[60.,10.,84.,20.]},
            {"id":"SelectTrack(a)","label":"Voice","rect":[84.,36.,40.,218.]},
            {"id":"SelectBus(mix)","label":"MX1L","rect":[210.,37.,30.,216.]},
            {"id":"Mute(a)","label":"M","rect":[128.,218.,36.,36.],"active":true}],
            "master_meters":[{"label":"MX1L","rect":[220.,50.,10.,180.],"label_rect":[208.,254.,34.,20.]}],
            "faders":[{"label":"Voice","label_rect":[54.,254.,110.,20.]}]});
        let surface=mixer_labels(&packet,true);
        assert!(surface["browser_faces"].as_array().unwrap().is_empty());
        let labels=surface["labels"].as_array().unwrap();
        assert_eq!(labels.len(),2);
        assert_eq!(labels[1]["text"],"Voice");
        assert_eq!(labels[0]["rect"],packet["master_meters"][0]["label_rect"]);
        assert_eq!(mixer_labels(&packet,false)["browser_faces"].as_array().unwrap().len(),1);
    }
    #[test]
    fn compact_page_gems_share_hit_bounds_and_show_names_only_on_hover() {
        let c=Config::default();
        for (width,height,zoom) in [(1280.,720.,1.),(1920.,1080.,1.),(900.,650.,0.8)] {
            let view=Viewport{width,height,canvas_scale:zoom};
            let mut motion=Snapshot{extensions:[1.;4],open:[true;4],..Snapshot::default()};
            for fullscreen in [false,true] {
                motion.fullscreen=if fullscreen{[0.,1.,0.,0.]}else{[0.;4]};
                let hits=tabs_for(&c,view,&motion,Options::default());
                let art=artwork_for(&c,view,&motion,Options::default(),None);
                let shapes=art["shapes"].as_array().unwrap();
                assert_eq!(shapes.len(),hits.len());
                assert!(art["labels"].as_array().unwrap().is_empty());
                for (shape,(rect,page)) in shapes.iter().zip(&hits) {
                    assert_eq!(shape["rect"],json!(rect));
                    assert_eq!(shape["active"],c.active.contains(page));
                    assert_eq!(shape["gem"],true);
                    assert_eq!(rect[2],rect[3]);
                    assert!(rect[2]<=24.*view.ui_scale());
                }
                let first=hits[0].0;
                let hovered=artwork_for(&c,view,&motion,Options::default(),Some([first[0]+first[2]*0.5,first[1]+first[3]*0.5]));
                assert_eq!(hovered["labels"].as_array().unwrap().len(),1);
                for label in hovered["labels"].as_array().unwrap() {
                    let text=label["text"].as_str().unwrap();
                    assert_eq!(text,text.to_ascii_uppercase());
                    assert_eq!(label["color"],json!([255,255,255]));
                    assert!(super::super::engraving::text_width_em(text)*label["size"].as_f64().unwrap()<=label["rect"][2].as_f64().unwrap());
                }
            }
        }
    }
    #[test]
    fn saved_history_opens_an_available_page_without_renumbering() {
        let mut c=Config::default();
        c.active[1]=4;
        let loaded=load_config(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(loaded.active[1],1);
        assert_eq!(loaded.location,c.location);
        assert!(!available(4) && available(5));
    }
    #[test]
    fn visible_page_rows_stay_compact_when_the_panel_expands() {
        let c=Config::default();let motion=Snapshot{extensions:[1.;4],open:[true;4],..Snapshot::default()};
        for width in [1280.,1920.] {
            let view=Viewport{width,height:720.,canvas_scale:1.};
            let tabs=tabs_for(&c,view,&motion,Options::default());
            assert!(tabs.iter().all(|(_,page)| *page!=4));
            for (edge,count,span) in [(2,2,56.),(1,5,152.)] {
                let row:Vec<_>=tabs.iter().filter(|(_,p)|c.location[*p]==edge).collect();
                assert_eq!(row.len(),count);
                assert_eq!(row.last().unwrap().0[0]+row.last().unwrap().0[2]-row[0].0[0],span);
                assert!(row.windows(2).all(|w|w[0].0[0]+w[0].0[2]<w[1].0[0]));
            }
        }
    }
}
