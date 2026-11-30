//! Responsive sampler pads and step sequencer share one drawing/picking layout.
use super::piano_roll::{Input, Rect};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
#[derive(Clone, Copy, PartialEq)]
enum Hit { Body, Title, Mode, Select(i8), Page(usize), Add, Preview, Tempo(i8), Mute, Volume, Sample, Pattern, Color, Pad(usize) }
struct Control { rect:[f64;4], label:String, active:bool, hit:Hit }
pub(crate) struct Ui {
    pub open: bool,
    canvas: Rect,
    panel: Option<Rect>,
    reference_height:f64,
    snapshot: Value,
    previous: Input,
    steps:bool,
    selected:usize,
    stroke:Option<(usize,usize,bool,bool)>,
    drag:Option<usize>,
    volume:bool,
    flash:[Option<Instant>;16],
    adding:bool,
    pub notice:Option<String>,
    serial:u64,
    pending_sample:Option<usize>,
}
impl Default for Ui {
    fn default()->Self {Self {open:false,canvas:Rect{left:0.,top:0.,width:0.,height:0.},panel:None,reference_height:720.,snapshot:Value::Null,previous:Input::default(),steps:false,selected:0,stroke:None,drag:None,volume:false,flash:[None;16],adding:false,notice:None,serial:0,pending_sample:None}}
}
fn contains(r:[f64;4],p:[f64;2])->bool {p[0]>=r[0]&&p[0]<r[0]+r[2]&&p[1]>=r[1]&&p[1]<r[1]+r[3]}
impl Ui {
    pub fn cancel(&mut self,retain:bool) {
        self.stroke=None;self.drag=None;self.volume=false;self.pending_sample=None;self.flash=[None;16];self.adding=false;
        if !retain {self.open=false;}
        #[cfg(target_os="macos")] unsafe {ww_drum_sample_cancel();}
    }
    pub fn sync(&mut self,snapshot:&Value) {
        self.snapshot=snapshot["drum_rack"].clone();self.adding=false;
        self.selected=self.selected.min(self.channels().saturating_sub(1));
    }
    fn channels(&self)->usize {self.snapshot["channels"].as_array().map_or(0,Vec::len).min(16)}
    pub fn timeline_rect(&self,r:Rect)->Rect {r}
    pub fn set_panel_bounds(&mut self,panel:Rect) {
        let coordinates=|r:Rect|[r.left,r.top,r.width,r.height];
        if self.panel.map(coordinates)!=Some(coordinates(panel)) {self.stroke=None;self.volume=false;}
        self.panel=Some(panel);
    }
    pub fn set_reference_height(&mut self,height:f64) {
        let before=self.grid_shape();
        self.reference_height=if height.is_finite()&&height>0. {height}else{720.};
        if before!=self.grid_shape(){self.stroke=None;self.volume=false;}
    }
    pub fn place(&mut self,bounds:Rect) {
        if [self.canvas.left,self.canvas.top,self.canvas.width,self.canvas.height]!=[bounds.left,bounds.top,bounds.width,bounds.height] {self.stroke=None;self.volume=false;}
        self.canvas=bounds;
    }
    fn grid_shape(&self)->(usize,usize) {
        let ratio=self.canvas.height/self.reference_height;
        if ratio<0.14 {(16,1)}else if ratio<0.42 {(8,2)}else{(4,4)}
    }
    fn layout_canvas(&self)->Rect {
        // Compact grids reclaim the redundant content gutters. The resolved
        // panel already excludes page tabs; four-row placement stays exact.
        if self.grid_shape().1==4 {return self.canvas;}
        let Some(panel)=self.panel else{return self.canvas};
        if ![panel.left,panel.top,panel.width,panel.height].iter().all(|v|v.is_finite())
            || panel.height<=16. {return self.canvas;}
        Rect{left:self.canvas.left,top:panel.top+8.,width:self.canvas.width,height:panel.height-16.}
    }
    fn pad_rects(&self)->Vec<[f64;4]> {
        let canvas=self.layout_canvas();
        if !self.open||canvas.width<=1.||canvas.height<22. {return Vec::new();}
        let (cols,rows)=self.grid_shape();
        let header=if rows==1 {22.}else{48.};
        let space=(canvas.height-header-8.).max(0.);
        let mut side=((canvas.width-8.-5.*(cols-1)as f64)/cols as f64).min((space-5.*(rows-1)as f64)/rows as f64).max(0.);
        if rows==1 {side=side.min(50.*self.reference_height/720.);}
        if side<=1. {return Vec::new();}
        let width=cols as f64*side+5.*(cols-1)as f64;
        let height=rows as f64*side+5.*(rows-1)as f64;
        let x=canvas.left+(canvas.width-width)*0.5;
        let y=canvas.top+header+4.+(space-height)*0.5;
        (0..16).map(|i|[x+(i%cols)as f64*(side+5.),y+(i/cols)as f64*(side+5.),side,side]).collect()
    }
    fn controls(&self)->Vec<Control> {
        let canvas=self.layout_canvas();
        if !self.open||canvas.width<=1.||canvas.height<22. {return Vec::new();}
        let c=&self.snapshot["channels"][self.selected];
        let mut rows=vec![vec![
            (Hit::Mode,if self.steps{"STEPS"}else{"PADS"}.into(),54.,self.steps),
            (Hit::Select(-1),"<".into(),22.,false),(Hit::Select(1),">".into(),22.,false),
            (Hit::Title,format!("PAD {:02}",self.selected+1),52.,false),
            (Hit::Page(0),"A".into(),24.,self.snapshot["page"].as_u64().unwrap_or(0)==0),
            (Hit::Page(1),"B".into(),24.,self.snapshot["page"]==1),
            (Hit::Page(2),"C".into(),24.,self.snapshot["page"]==2),
            (Hit::Page(3),"D".into(),24.,self.snapshot["page"]==3),
            (Hit::Add,"+PAD".into(),42.,false),
            (Hit::Preview,if self.snapshot["preview"]==true{"STOP"}else{"PLAY"}.into(),42.,self.snapshot["preview"]==true),
            (Hit::Tempo(-1),"BPM-".into(),42.,false),
            (Hit::Title,format!("{:.0}",self.snapshot["bpm"].as_f64().unwrap_or(120.)),32.,false),
            (Hit::Tempo(1),"BPM+".into(),42.,false)],
            vec![(Hit::Title,c["name"].as_str().unwrap_or("NO SAMPLE").chars().filter(|c|c.is_ascii()).take(12).collect(),92.,false),
            (Hit::Sample,"LOAD".into(),48.,c["source"].is_string()),
            (Hit::Mute,"MUTE".into(),48.,c["mute"]==true),
            (Hit::Volume,format!("VOL {:.0}%",c["volume"].as_f64().unwrap_or(0.62)*100.),70.,self.volume),
            (Hit::Color,format!("COLOR {}",c["color"].as_u64().unwrap_or(0)+1),70.,false),
            (Hit::Pattern,"DRAG".into(),48.,self.drag.is_some())]];
        let compact=self.grid_shape().1==1;
        if compact {let second=rows.pop().unwrap();rows[0].extend(second);}
        let height=if compact {22.}else{24.};
        let mut out=Vec::new();
        for (row,controls) in rows.into_iter().enumerate() {
            let total=controls.iter().map(|c|c.2).sum::<f64>()+3.*(controls.len()-1)as f64;
            let scale=((canvas.width-8.)/total).min(1.).max(0.);
            let mut x=canvas.left+(canvas.width-total*scale)*0.5;
            for (hit,label,width,active) in controls {
                out.push(Control{rect:[x,canvas.top+row as f64*height,width*scale,height-2.],label,active,hit});
                x+=(width+3.)*scale;
            }
        }
        out.extend(self.pad_rects().into_iter().enumerate().map(|(i,rect)|Control{rect,label:String::new(),active:false,hit:Hit::Pad(i)}));
        out.push(Control{rect:[canvas.left,canvas.top,canvas.width,canvas.height],label:String::new(),active:false,hit:Hit::Body});
        out
    }
    pub fn packet(&self)->Value {
        let mut items=self.controls().into_iter().filter(|c|!matches!(c.hit,Hit::Body|Hit::Pad(_))).map(|c|json!({"rect":c.rect,"label":c.label.chars().filter(|c|c.is_ascii()&&!c.is_control()).take(8).collect::<String>(),"active":c.active,"popup":true,"background":false})).collect::<Vec<_>>();
        for (i,rect) in self.pad_rects().into_iter().enumerate() {
            let label=if self.steps {format!("{:02}",i+1)}else if i<self.channels() {self.snapshot["channels"][i]["name"].as_str().unwrap_or("SAMPLE").chars().filter(|c|c.is_ascii()).take(8).collect()}else if i==self.channels(){"+PAD".into()}else{format!("{:02}",i+1)};
            let h=rect[3].min(20.);
            items.push(json!({"rect":[rect[0],rect[1]+(rect[3]-h)*0.5,rect[2],h],"label":label,"active":false,"popup":false,"background":false,"text_only":true}));
        }
        json!(items)
    }
    pub fn pads(&self)->Value {
        let mask=self.snapshot["channels"][self.selected]["steps"].as_u64().unwrap_or(0);
        json!(self.pad_rects().into_iter().enumerate().map(|(i,rect)|{
            let c=&self.snapshot["channels"][if self.steps{self.selected}else{i}];
            let pressed=if self.steps {self.snapshot["preview"]==true&&self.snapshot["preview_step"].as_u64()==Some(i as u64)}else{self.flash[i].is_some()||(self.previous.left&&self.previous.pointer.is_some_and(|p|contains(rect,p)))};
            let enabled=if self.steps {mask&(1<<i)!=0}else{c["source"].is_string()};
            json!({"rect":rect,"color":c["color"].as_u64().unwrap_or(i as u64%8).min(7),"state":if pressed{2}else if enabled{1}else{0},"selected":!self.steps&&self.selected==i})
        }).collect::<Vec<_>>())
    }
    pub fn clip(&self)->Value {let r=self.layout_canvas();json!([r.left,r.top,r.width,r.height])}
    pub fn bubbles(&self,_view:super::panel_layout::Viewport)->Value {Value::Null}
    pub fn timeline(&self)->Value {let r=self.layout_canvas();json!({"canvas":[r.left,r.top,r.width,r.height],"seconds_per_width":4.,"start_seconds":0.,"scroll_tracks":0,"tracks":[],"clips":[],"rack_controls":self.packet(),"rack_pads":self.pads(),"rack_clip":self.clip()})}
    pub fn caption(&self)->Option<String> {self.open.then(||format!("Drum rack | {} | {} BPM | {}{}",if self.steps{"Steps"}else{"Pads"},self.snapshot["bpm"],if self.steps{"left: toggle/paint | right: erase"}else{"click: play sample | LOAD: assign sample"},self.notice.as_ref().map(|s|format!(" | {s}")).unwrap_or_default()))}
    fn add(&mut self,commands:&mut Vec<Value>) {
        if self.channels()>=16||self.adding{return;}
        self.serial+=1;self.selected=self.channels();self.adding=true;
        commands.push(json!({"action":"add","track":format!("drum-{}-{}",crate::platform_runtime::process_id(),self.serial),"name":format!("Pad {:02}",self.selected+1)}));
    }
    pub fn update_events(&mut self,input:&Input,canvas:Rect,blocked:bool,events:&Value)->(bool,Vec<Value>,Option<(usize,[f64;2])>) {
        let mut owned=false;let mut commands=Vec::new();let mut drop=None;
        for event in events.as_array().into_iter().flatten().take(16) {
            let Some(point)=event["pointer"].as_array().and_then(|p|Some([p.first()?.as_f64()?,p.get(1)?.as_f64()?]))else{continue};
            let mut edge=input.clone();edge.pointer=Some(point);edge.left=event["left"]==true;
            if let Some(right)=event["right"].as_bool(){edge.right=right;}
            let (o,c,d)=self.update(&edge,canvas,blocked);owned|=o;commands.extend(c);if d.is_some(){drop=d;}
        }
        let (o,c,d)=self.update(input,canvas,blocked);owned|=o;commands.extend(c);if d.is_some(){drop=d;}
        (owned,commands,drop)
    }
    pub fn update(&mut self,input:&Input,canvas:Rect,blocked:bool)->(bool,Vec<Value>,Option<(usize,[f64;2])>) {
        self.place(canvas);
        let now=Instant::now();let mut expired=false;
        for flash in &mut self.flash {if flash.is_some_and(|until|until<=now){*flash=None;expired=true;}}
        let old=std::mem::replace(&mut self.previous,input.clone());
        if !self.open&&!blocked&&self.drag.is_some()&&!input.left&&old.left {let drop=self.drag.take().zip(input.pointer);return(drop.is_some()||expired,vec![],drop);}
        if !self.open&&self.drag.is_some()&&input.left&&!blocked {return(true,vec![],None);}
        if blocked||!self.open||input.pointer.is_none() {self.stroke=None;self.drag=None;self.volume=false;return(expired,vec![],None);}
        let p=input.pointer.unwrap();let pressed=input.left&&!old.left;let right=input.right&&!old.right;
        let hit=self.controls().into_iter().find(|c|contains(c.rect,p));
        let captured=self.stroke.is_some()||self.drag.is_some()||self.volume;
        let mut commands=Vec::new();let mut drop=None;
        if pressed||right {if let Some(control)=&hit {match control.hit {
            Hit::Body|Hit::Title=>{},
            Hit::Mode=>{self.steps=!self.steps;self.stroke=None;},
            Hit::Select(direction)=>{let count=self.channels();if count>0 {self.selected=(self.selected as isize+direction as isize).rem_euclid(count as isize)as usize;}self.stroke=None;},
            Hit::Page(page)=>{commands.push(json!({"action":"page","page":page}));self.stroke=None;},
            Hit::Add=>self.add(&mut commands),
            Hit::Preview=>commands.push(json!({"action":"preview","enabled":self.snapshot["preview"]!=true})),
            Hit::Tempo(direction)=>commands.push(json!({"action":"tempo","bpm":(self.snapshot["bpm"].as_f64().unwrap_or(120.)+direction as f64).clamp(1.,1000.)})),
            Hit::Mute if self.selected<self.channels()=>commands.push(json!({"action":"mix","channel":self.selected,"mute":self.snapshot["channels"][self.selected]["mute"]!=true})),
            Hit::Volume if self.selected<self.channels()=>self.volume=true,
            Hit::Color if self.selected<self.channels()=>commands.push(json!({"action":"color","channel":self.selected,"color":(self.snapshot["channels"][self.selected]["color"].as_u64().unwrap_or(0)+1)%8})),
            Hit::Pattern if self.selected<self.channels()&&pressed=>self.drag=Some(self.selected),
            Hit::Sample if self.selected<self.channels()=>match chooser_open(){Ok(())=>self.pending_sample=Some(self.selected),Err(e)=>self.notice=Some(e)},
            Hit::Pad(index)=>{
                if self.steps&&self.selected<self.channels() {
                    let enabled=self.snapshot["channels"][self.selected]["steps"].as_u64().unwrap_or(0)&(1<<index)!=0;
                    self.stroke=Some((self.selected,index,!right&&!enabled,right));
                }else if !self.steps&&pressed {
                    if index<self.channels() {self.selected=index;if self.snapshot["channels"][index]["source"].is_string(){commands.push(json!({"action":"trigger","channel":index,"velocity":0.8}));self.flash[index]=Some(now+Duration::from_millis(120));}}
                    else if index==self.channels(){self.add(&mut commands);}
                }
            },
            _=>{},
        }}}
        if let Some((channel,previous,enable,right_button))=self.stroke {
            if let Some(Hit::Pad(index))=hit.as_ref().map(|c|c.hit) {
                let mut mask=self.snapshot["channels"][channel]["steps"].as_u64().unwrap_or(0);
                for step in previous.min(index)..=previous.max(index) {if enable{mask|=1<<step;}else{mask&=!(1<<step);}}
                if mask!=self.snapshot["channels"][channel]["steps"].as_u64().unwrap_or(0) {commands.push(json!({"action":"steps","channel":channel,"steps":mask}));self.snapshot["channels"][channel]["steps"]=json!(mask);}
                self.stroke=Some((channel,index,enable,right_button));
            }
            if (right_button&&!input.right)||(!right_button&&!input.left){self.stroke=None;}
        }
        if self.volume {
            if let Some(c)=self.controls().into_iter().find(|c|c.hit==Hit::Volume){commands.push(json!({"action":"mix","channel":self.selected,"volume":((p[0]-c.rect[0])/c.rect[2]).clamp(0.,1.)}));}
            if !input.left {self.volume=false;}
        }
        if !input.left&&old.left {let bounds=self.layout_canvas();if !contains([bounds.left,bounds.top,bounds.width,bounds.height],p){drop=self.drag.map(|channel|(channel,p));}self.drag=None;}
        if let Some(channel)=self.pending_sample {match chooser_poll(){Ok(Some(path))=>{self.pending_sample=None;self.serial+=1;commands.push(json!({"action":"import","channel":channel,"path":path,"source":format!("drum-sample-{}-{}",crate::platform_runtime::process_id(),self.serial)}));},Err(e)=>{self.pending_sample=None;self.notice=Some(e);},_=>{}}}
        (expired||captured||hit.is_some(),commands,drop)
    }
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn ww_drum_sample_cancel();
    fn ww_drum_sample_open() -> i32;
    fn ww_drum_sample_poll(path: *mut std::ffi::c_char, capacity: usize) -> i32;
}
fn chooser_open() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if unsafe { ww_drum_sample_open() } == 0 {
            return Ok(());
        }
        return Err("sample chooser is already open".into());
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Load a WAV through the DrumRack import command on this platform".into())
    }
}
fn chooser_poll() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let mut b = vec![0u8; 4096];
        match unsafe { ww_drum_sample_poll(b.as_mut_ptr().cast(), b.len()) } {
            1 => {
                let n = b.iter().position(|v| *v == 0).unwrap_or(b.len());
                return String::from_utf8(b[..n].to_vec())
                    .map(Some)
                    .map_err(|e| e.to_string());
            }
            -1 => return Err("Sample selection cancelled".into()),
            _ => return Ok(None),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(None)
    }
}

#[cfg(test)]
mod drum_rack_ui_tests {
    use super::*;
    fn fixture(count:usize)->Ui {
        let mut ui=Ui::default();ui.open=true;
        ui.sync(&json!({"drum_rack":{"bpm":120.,"page":0,"preview":false,"channels":(0..count).map(|i|json!({"name":format!("Pad {}",i+1),"source":format!("sample-{i}"),"steps":0,"color":i%8,"mute":false,"volume":0.62})).collect::<Vec<_>>()}}));
        ui.place(Rect{left:10.,top:20.,width:1200.,height:540.});ui
    }
    fn center(r:[f64;4])->[f64;2] {[r[0]+r[2]*0.5,r[1]+r[3]*0.5]}
    fn click(ui:&mut Ui,hit:Hit)->Vec<Value> {
        let point=center(ui.controls().into_iter().find(|c|c.hit==hit).unwrap().rect);
        let r=ui.canvas;
        let (_,commands,_)=ui.update(&Input{pointer:Some(point),left:true,..Default::default()},r,false);
        ui.update(&Input{pointer:Some(point),..Default::default()},r,false);commands
    }
    #[test]
    fn compact_grids_grow_without_changing_four_row_placement() {
        // Exercise both the legacy panel and the normal page-tab gutter.
        for tab_height in [0.,30.] {
            let mut ui=fixture(16);
            let content=|height:f64|Rect{left:64.,top:tab_height+36.,width:1176.,height:height-tab_height-60.};
            let panel=|height:f64|Rect{left:0.,top:tab_height,width:1280.,height:height-tab_height};
            ui.place(content(216.));
            assert_eq!(ui.grid_shape(),(8,2));
            let old_normal=ui.pad_rects()[0][2];
            ui.set_panel_bounds(panel(216.));
            assert!(ui.pad_rects()[0][2]>old_normal*1.4);

            ui.set_panel_bounds(panel(108.));ui.place(content(108.));
            assert_eq!(ui.grid_shape(),(16,1));
            let slim=ui.pad_rects();
            assert!((slim[0][2]-old_normal).abs()<3.);
            let edge=[slim[15][0]+slim[15][2]*0.5,slim[15][1]+slim[15][3]-1.];
            let (_,commands,_)=ui.update(&Input{pointer:Some(edge),left:true,..Default::default()},content(108.),false);
            assert_eq!(commands[0]["channel"],15);
            let clip=ui.clip();
            assert!(slim.iter().all(|r|r[1]>=clip[1].as_f64().unwrap()
                && r[1]+r[3]<=clip[1].as_f64().unwrap()+clip[3].as_f64().unwrap()));

            ui.panel=None;ui.place(content(540.));
            assert_eq!(ui.grid_shape(),(4,4));
            let original=ui.pad_rects();ui.set_panel_bounds(panel(540.));
            assert_eq!(ui.pad_rects(),original);
        }
    }
    #[test]
    fn all_sixteen_square_targets_fit_three_responsive_layouts() {
        for (height,shape) in [(90.,(16,1)),(225.,(8,2)),(540.,(4,4))] {
            let mut ui=fixture(16);let bounds=Rect{left:10.,top:20.,width:1200.,height};ui.place(bounds);
            assert_eq!(ui.grid_shape(),shape);
            let pads=ui.pad_rects();assert_eq!(pads.len(),16);
            for (index,rect) in pads.iter().enumerate() {
                assert_eq!(rect[2],rect[3]);assert!(rect[2]>0.);
                assert!(rect[0]>=bounds.left&&rect[1]>=bounds.top);
                assert!(rect[0]+rect[2]<=bounds.left+bounds.width+1e-8);
                assert!(rect[1]+rect[3]<=bounds.top+bounds.height+1e-8);
                let commands=click(&mut ui,Hit::Pad(index));
                assert_eq!(commands.len(),1);assert_eq!(commands[0]["action"],"trigger");assert_eq!(commands[0]["channel"],index);
            }
            assert_eq!(ui.pads().as_array().unwrap().len(),16);
            assert_eq!(ui.packet().as_array().unwrap().iter().filter(|v|v["text_only"]==true).count(),16);
            assert_eq!(ui.bubbles(super::super::panel_layout::Viewport{width:1280.,height:720.,canvas_scale:1.}),Value::Null);
        }
    }
    #[test]
    fn sampler_clicks_do_not_edit_steps_and_buffered_presses_flash() {
        let mut ui=fixture(1);let point=center(ui.pad_rects()[0]);let bounds=ui.canvas;
        let events=json!([{"pointer":point,"left":true},{"pointer":point,"left":false}]);
        let (owned,commands,_)=ui.update_events(&Input{pointer:Some(point),..Default::default()},bounds,false,&events);
        assert!(owned);assert_eq!(commands.len(),1);assert_eq!(commands[0]["action"],"trigger");
        assert_eq!(ui.snapshot["channels"][0]["steps"],0);assert_eq!(ui.pads()[0]["state"],2);
        ui.flash[0]=Some(Instant::now()-Duration::from_millis(1));
        let (changed,commands,_)=ui.update(&Input::default(),bounds,false);assert!(changed);assert!(commands.is_empty());assert_eq!(ui.pads()[0]["state"],1);
    }
    #[test]
    fn steps_toggle_paint_erase_and_resize_cancels_strokes() {
        let mut ui=fixture(1);assert!(click(&mut ui,Hit::Mode).is_empty());let bounds=ui.canvas;
        let first=center(ui.pad_rects()[0]);let fourth=center(ui.pad_rects()[3]);
        let (_,commands,_)=ui.update(&Input{pointer:Some(first),left:true,..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],1);
        let (_,commands,_)=ui.update(&Input{pointer:Some(fourth),..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],15);
        let (_,commands,_)=ui.update(&Input{pointer:Some(fourth),left:true,..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],7);
        ui.update(&Input{pointer:Some(fourth),..Default::default()},bounds,false);
        let (_,commands,_)=ui.update(&Input{pointer:Some(first),right:true,..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],6);
        assert!(ui.stroke.is_some());ui.set_reference_height(2000.);assert!(ui.stroke.is_none());
        assert_eq!(ui.grid_shape(),(8,2));
        let held=Input{pointer:Some(center(ui.pad_rects()[10])),right:true,..Default::default()};
        assert!(ui.update(&held,bounds,false).1.is_empty());
        assert!(ui.stroke.is_none());
    }
    #[test]
    fn pages_colors_and_next_empty_slot_use_bounded_commands() {
        let mut ui=fixture(1);
        assert_eq!(click(&mut ui,Hit::Page(3))[0],json!({"action":"page","page":3}));
        assert_eq!(click(&mut ui,Hit::Color)[0],json!({"action":"color","channel":0,"color":1}));
        assert!(click(&mut ui,Hit::Pad(3)).is_empty());
        let added=click(&mut ui,Hit::Pad(1));assert_eq!(added.len(),1);assert_eq!(added[0]["action"],"add");
        assert!(click(&mut ui,Hit::Add).is_empty());
        assert!(ui.packet().as_array().unwrap().iter().filter(|p|p["text_only"]==true).all(|p|p["label"].as_str().unwrap().len()<=8));
    }
    #[test]
    fn pattern_drag_preserves_drop_ownership_and_focus_loss_cancels() {
        let mut ui=fixture(1);let bounds=ui.canvas;let point=center(ui.controls().into_iter().find(|c|c.hit==Hit::Pattern).unwrap().rect);
        ui.update(&Input{pointer:Some(point),left:true,..Default::default()},bounds,false);
        assert_eq!(ui.drag,Some(0));ui.open=false;
        let outside=[1300.,10.];
        assert_eq!(ui.update(&Input{pointer:Some(outside),..Default::default()},bounds,false).2,Some((0,outside)));
        ui.open=true;ui.update(&Input{pointer:Some(point),left:true,..Default::default()},bounds,false);
        ui.update(&Input{pointer:Some(point),left:true,..Default::default()},bounds,true);
        assert!(ui.update(&Input{pointer:Some(outside),..Default::default()},bounds,false).2.is_none());
    }
    #[test]
    fn closed_workspace_emits_no_artwork_and_keeps_timeline_bounds() {
        let mut ui=fixture(1);ui.open=false;
        assert!(ui.pads().as_array().unwrap().is_empty());assert!(ui.packet().as_array().unwrap().is_empty());
        let bounds=ui.canvas;let actual=ui.timeline_rect(bounds);
        assert_eq!([actual.left,actual.top,actual.width,actual.height],[bounds.left,bounds.top,bounds.width,bounds.height]);
    }
    #[test]
    fn empty_and_long_named_racks_keep_every_packet_label_valid() {
        for count in [0,1] {
            let mut ui=fixture(count);
            if count>0 {ui.snapshot["channels"][0]["name"]=json!("Extraordinarily long sample name 🎵");}
            assert!(ui.packet().as_array().unwrap().iter().all(|item|item["label"].as_str().is_some_and(|label|label.len()<=8&&label.is_ascii())));
        }
    }
    #[test]
    fn collapsing_panel_never_emits_zero_size_pad_artwork() {
        let mut ui=fixture(1);
        for height in [2.,20.,29.] {
            ui.place(Rect{left:0.,top:0.,width:900.,height});
            assert!(ui.pads().as_array().unwrap().is_empty());
            assert!(ui.packet().as_array().unwrap().iter().all(|c|c["text_only"]!=true));
            if height<22. {assert!(ui.packet().as_array().unwrap().is_empty());}
        }
    }
}
