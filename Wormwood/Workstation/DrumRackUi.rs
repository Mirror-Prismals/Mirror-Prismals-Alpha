//! Responsive sampler pads and step sequencer share one drawing/picking layout.
use super::piano_roll::{Input, Rect};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
#[derive(Clone, Copy, PartialEq)]
enum Hit { Body, Title, Mode, Select(i8), Page(usize), Add, Preview, Tempo(i8), Mute, Volume, Sample, Pattern, Color, Pad(usize), Navigate(i8,i8), Function, Confirm, Edit }
struct Control { rect:[f64;4], label:String, active:bool, hit:Hit }
pub(crate) struct Ui {
    pub open: bool,
    canvas: Rect,
    panel: Option<Rect>,
    pad_center: Option<[f64;2]>,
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
    instrument_note:Option<(usize,u8,Instant)>,
    function:bool,
    pitch_step:Option<usize>,
    pitch_choice:u8,
    pitch_base:u8,
}
impl Default for Ui {
    fn default()->Self {Self {open:false,canvas:Rect{left:0.,top:0.,width:0.,height:0.},panel:None,pad_center:None,reference_height:720.,snapshot:Value::Null,previous:Input::default(),steps:false,selected:0,stroke:None,drag:None,volume:false,flash:[None;16],adding:false,notice:None,serial:0,instrument_note:None,function:false,pitch_step:None,pitch_choice:48,pitch_base:48}}
}
fn contains(r:[f64;4],p:[f64;2])->bool {p[0]>=r[0]&&p[0]<r[0]+r[2]&&p[1]>=r[1]&&p[1]<r[1]+r[3]}
impl Ui {
    pub fn cancel(&mut self,retain:bool) {
        self.stroke=None;self.drag=None;self.volume=false;self.flash=[None;16];self.adding=false;
        if !retain {self.open=false;}
    }
    pub fn sync(&mut self,snapshot:&Value) {
        self.snapshot=snapshot["drum_rack"].clone();self.adding=false;
        self.selected=self.selected.min(15);
    }
    pub fn open_pattern(&mut self,index:usize) {
        self.open=true;
        self.selected=index.min(15);
        self.steps=true;
        self.stroke=None;
        self.drag=None;
    }
    pub fn select_pad(&mut self,index:usize){self.selected=index.min(15);}
    pub fn editor_tool(&mut self,tool:u8,index:usize)->Option<Value>{
        self.selected=index.min(15);
        match tool {
            0=>{self.steps=!self.steps;self.stroke=None;None}
            1=>Some(json!({"action":"page","page":(self.snapshot["page"].as_u64().unwrap_or(0)+1)%4})),
            2=>Some(json!({"action":"preview","enabled":self.snapshot["preview"]!=true})),
            3=>Some(json!({"action":"choose_sample","channel":self.selected})),
            4|5=>Some(json!({"action":"channel_tempo","channel":self.selected,"bpm":(self.snapshot["channels"][self.selected]["bpm"].as_f64().unwrap_or(120.)+if tool==4{-1.}else{1.}).clamp(1.,1000.)})),
            6=>{self.steps=true;self.function=true;None}
            7=>self.pitch_step.take().map(|step|json!({"action":"pitch","channel":self.selected,"step":step,"pitch":self.pitch_choice})),
            8|9=>{self.pitch_base=(self.pitch_base as i16+if tool==8{-12}else{12}).clamp(0,112)as u8;None}
            _=>None
        }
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
        // Preserve the established pad sizing area; centering is a translation only.
        if self.grid_shape().1==4 {return self.canvas;}
        let Some(panel)=self.panel else{return self.canvas};
        if ![panel.left,panel.top,panel.width,panel.height].iter().all(|v|v.is_finite())
            || panel.height<=16. {return self.canvas;}
        Rect{left:self.canvas.left,top:panel.top+8.,width:self.canvas.width,height:panel.height-16.}
    }
    pub fn center_pads_on(&mut self,face:Rect) {
        self.pad_center=Some([face.left+face.width*0.5,face.top+face.height*0.5]);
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
        let center=self.pad_center.unwrap_or([canvas.left+canvas.width*0.5,canvas.top+canvas.height*0.5]);
        let x=center[0]-width*0.5;
        let y=center[1]-height*0.5;
        (0..16).map(|i|[x+(i%cols)as f64*(side+5.),y+(i/cols)as f64*(side+5.),side,side]).collect()
    }
    fn controls(&self)->Vec<Control> {
        let canvas=self.layout_canvas();
        if !self.open||canvas.width<=1.||canvas.height<22. {return Vec::new();}
        let pads=self.pad_rects();
        let mut out=Vec::new();
        // Keep sample editing in Waveform. The short strip above the pads
        // switches modes and places an explicit instance of the active bank.
        if let Some(first)=pads.first(){
            let h=(first[1]-canvas.top-3.).min(23.);
            if h>=12. && canvas.width>=90. {
                let page=self.snapshot["page"].as_u64().unwrap_or(0) as usize%4;
                let count=if !self.steps {1}else if canvas.width<190. {2}else{3};
                let width=((canvas.width-6.*count as f64)/count as f64).min(96.);
                let x=canvas.left+(canvas.width-(width+6.)*count as f64)*0.5+3.;
                let rect=|i:f64|[x+i*(width+6.),first[1]-h-3.,width,h];
                out.push(Control{rect:rect(0.),label:if self.steps{"PADS"}else{"STEPS"}.into(),active:false,hit:Hit::Mode});
                if count==3 {
                    out.push(Control{rect:rect(1.),label:format!("BANK {}",page+1),active:false,hit:Hit::Page((page+1)%4)});
                }
                if self.steps {
                    out.push(Control{rect:rect((count-1)as f64),label:format!("DRAG P{}",page+1),active:self.drag.is_some(),hit:Hit::Pattern});
                }
            }
        }
        out.extend(pads.into_iter().enumerate().map(|(i,rect)|Control{rect,label:String::new(),active:false,hit:Hit::Pad(i)}));
        out.push(Control{rect:[canvas.left,canvas.top,canvas.width,canvas.height],label:String::new(),active:false,hit:Hit::Body});
        out
    }
    pub fn sample_pad_at(&self,p:[f64;2])->Option<usize>{
        if !self.open||self.steps{return None;}
        self.pad_rects().iter().position(|r|contains(*r,p))
    }
    pub fn packet(&self)->Value {
        let items=self.controls().into_iter().filter(|c|!matches!(c.hit,Hit::Body|Hit::Pad(_))).map(|c|json!({"rect":c.rect,"label":c.label.chars().filter(|c|c.is_ascii()&&!c.is_control()).take(8).collect::<String>(),"active":c.active,"popup":false,"hologram":true,"background":false})).collect::<Vec<_>>();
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
    pub fn clip(&self)->Value {
        let r=self.layout_canvas();let mut bounds=[r.left,r.top,r.left+r.width,r.top+r.height];
        for p in self.pad_rects(){bounds[0]=bounds[0].min(p[0]);bounds[1]=bounds[1].min(p[1]);bounds[2]=bounds[2].max(p[0]+p[2]);bounds[3]=bounds[3].max(p[1]+p[3]);}
        json!([bounds[0],bounds[1],bounds[2]-bounds[0],bounds[3]-bounds[1]])
    }
    pub fn bubbles(&self,_view:super::panel_layout::Viewport)->Value {Value::Null}
    pub fn timeline(&self)->Value {let r=self.layout_canvas();json!({"canvas":[r.left,r.top,r.width,r.height],"seconds_per_width":4.,"start_seconds":0.,"scroll_tracks":0,"tracks":[],"clips":[],"rack_controls":self.packet(),"rack_pads":self.pads(),"rack_clip":self.clip()})}
    pub fn caption(&self)->Option<String> {self.open.then(||format!("Drum rack | {} | {} BPM | {}{}",if self.steps{"Steps"}else{"Pads"},self.snapshot["bpm"],if self.steps{"left: toggle/paint | right: erase"}else{"left: play / retrigger | right: stop | edit in Waveform"},self.notice.as_ref().map(|s|format!(" | {s}")).unwrap_or_default()))}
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
        let now=Instant::now();let selected_before=self.selected;let mut expired=false;
        let mut releases=Vec::new();if let Some((channel,pitch,until))=self.instrument_note{if now>=until||blocked||!self.open||(input.left&&!self.previous.left){releases.push(json!({"action":"instrument_note","channel":channel,"pitch":pitch,"velocity":0.}));self.instrument_note=None;}}
        for flash in &mut self.flash {if flash.is_some_and(|until|until<=now){*flash=None;expired=true;}}
        let old=std::mem::replace(&mut self.previous,input.clone());
        if !self.open&&!blocked&&self.drag.is_some()&&!input.left&&old.left {let drop=self.drag.take().zip(input.pointer);return(drop.is_some()||expired,vec![],drop);}
        if !self.open&&self.drag.is_some()&&input.left&&!blocked {return(true,vec![],None);}
        if blocked||!self.open||input.pointer.is_none() {self.stroke=None;self.drag=None;self.volume=false;return(expired,releases,None);}
        let p=input.pointer.unwrap();let pressed=input.left&&!old.left;let right=input.right&&!old.right;
        let hit=self.controls().into_iter().find(|c|contains(c.rect,p));
        let captured=self.stroke.is_some()||self.drag.is_some()||self.volume;
        let mut commands=Vec::new();let mut drop=None;

        if !self.steps {if let Some(Hit::Pad(index))=hit.as_ref().map(|c|c.hit){
            if index<self.channels(){
                if right && self.snapshot["channels"][index]["source"].is_string() {commands.push(json!({"action":"stop_sample","channel":index}));}
                if input.wheel[1]!=0. {commands.push(json!({"action":"mix","channel":index,"volume":(self.snapshot["channels"][index]["volume"].as_f64().unwrap_or(0.62)+input.wheel[1]*0.01).clamp(0.,1.)}));}
            }
        }}
        if pressed||right {if let Some(control)=&hit {match control.hit {
            Hit::Body|Hit::Title=>{},
            Hit::Edit=>commands.push(json!({"action":"edit_sample","channel":self.selected})),
            Hit::Function=>{self.function=!self.function;},
            Hit::Confirm=>{if let Some(step)=self.pitch_step.take(){commands.push(json!({"action":"pitch","channel":self.selected,"step":step,"pitch":self.pitch_choice}));}self.function=false;},
            Hit::Navigate(dx,dy) if self.pitch_step.is_some()=>{self.pitch_base=(self.pitch_base as i16-dy as i16*12).clamp(0,112)as u8;self.pitch_choice=self.pitch_base;if dx<0{self.pitch_step=None;}self.function=false;},
            Hit::Navigate(dx,dy)=>{self.function=false;if dx!=0{self.steps=dx>0;}if dy!=0{self.selected=(self.selected as isize+dy as isize).rem_euclid(16)as usize;}self.stroke=None;},
            Hit::Mode=>{self.steps=!self.steps;self.stroke=None;},
            Hit::Select(direction)=>{let count=self.channels();if count>0 {self.selected=(self.selected as isize+direction as isize).rem_euclid(count as isize)as usize;}self.stroke=None;},
            Hit::Page(page)=>{commands.push(json!({"action":"page","page":page}));self.stroke=None;},
            Hit::Add=>self.add(&mut commands),
            Hit::Preview=>commands.push(json!({"action":"preview","enabled":self.snapshot["preview"]!=true})),
            Hit::Tempo(direction)=>commands.push(json!({"action":"channel_tempo","channel":self.selected,"bpm":(self.snapshot["channels"][self.selected]["bpm"].as_f64().unwrap_or(120.)+direction as f64*if right{-1.}else{1.}).clamp(1.,1000.)})),
            Hit::Mute if self.selected<self.channels()=>commands.push(json!({"action":"mix","channel":self.selected,"mute":self.snapshot["channels"][self.selected]["mute"]!=true})),
            Hit::Volume if self.selected<self.channels()=>self.volume=true,
            Hit::Color if self.selected<self.channels()=>commands.push(json!({"action":"color","channel":self.selected,"color":(self.snapshot["channels"][self.selected]["color"].as_u64().unwrap_or(0)+1)%8})),
            Hit::Pattern if self.selected<self.channels()&&pressed=>self.drag=Some(self.selected),
            Hit::Sample=>commands.push(json!({"action":"choose_sample","channel":self.selected})),
            Hit::Pad(index) if self.pitch_step.is_some()=>{self.pitch_choice=(self.pitch_base as usize+index).min(127)as u8;self.function=false;commands.push(json!({"action":"trigger","channel":self.selected,"velocity":1.,"pitch":self.pitch_choice}));},
            Hit::Pad(index) if self.function&&self.steps=>{self.function=false;self.pitch_step=Some(index);self.pitch_choice=self.snapshot["channels"][self.selected]["pitches"][index].as_u64().unwrap_or(48)as u8;self.pitch_base=self.pitch_choice/12*12;},
            Hit::Pad(index)=>{
                if self.steps {
                    // A blank pad can be programmed before a sample or instrument is assigned.
                    if !self.snapshot["channels"].is_array(){self.snapshot["channels"]=json!([]);}
                    let channels=self.snapshot["channels"].as_array_mut().unwrap();
                    while channels.len()<=self.selected{let color=channels.len()%8;channels.push(json!({"steps":0,"color":color}));}
                    let enabled=self.snapshot["channels"][self.selected]["steps"].as_u64().unwrap_or(0)&(1<<index)!=0;
                    self.stroke=Some((self.selected,index,!right&&!enabled,right));
                }else if !self.steps&&pressed {
                    if index<self.channels() {self.selected=index;commands.push(json!({"action":"select_sample","channel":index}));
                    commands.push(json!({"action":"trigger","channel":index,"velocity":1.}));self.flash[index]=Some(now+Duration::from_millis(120));}
                    else {self.selected=index;}
                }
            },
            _=>{},
        }if control.hit!=Hit::Function{self.function=false;}}}
        if self.selected!=selected_before && !commands.iter().any(|c|c["action"]=="select_sample"){commands.push(json!({"action":"select_sample","channel":self.selected}));}
        for command in &mut commands{if command["action"]=="trigger"{let channel=command["channel"].as_u64().unwrap_or(0)as usize;if !self.snapshot["channels"][channel]["source"].is_string(){command["action"]=json!("instrument_note");let pitch=command["pitch"].as_u64().unwrap_or(48)as u8;command["pitch"]=json!(pitch);self.instrument_note=Some((channel,pitch,now+Duration::from_millis(150)));}}}
        if let Some((channel,previous,enable,right_button))=self.stroke {
            let held=if right_button{input.right}else{input.left};
            if held {if let Some(Hit::Pad(index))=hit.as_ref().map(|c|c.hit) {
                let mut mask=self.snapshot["channels"][channel]["steps"].as_u64().unwrap_or(0);
                for step in previous.min(index)..=previous.max(index) {if enable{mask|=1<<step;}else{mask&=!(1<<step);}}
                if mask!=self.snapshot["channels"][channel]["steps"].as_u64().unwrap_or(0) {commands.push(json!({"action":"steps","channel":channel,"steps":mask}));self.snapshot["channels"][channel]["steps"]=json!(mask);}
                self.stroke=Some((channel,index,enable,right_button));
            }
            }
            if !held{self.stroke=None;}
        }
        if self.volume {
            if let Some(c)=self.controls().into_iter().find(|c|c.hit==Hit::Volume){commands.push(json!({"action":"mix","channel":self.selected,"volume":((p[0]-c.rect[0])/c.rect[2]).clamp(0.,1.)}));}
            if !input.left {self.volume=false;}
        }
        if !input.left&&old.left {let bounds=self.layout_canvas();if !contains([bounds.left,bounds.top,bounds.width,bounds.height],p){drop=self.drag.map(|channel|(channel,p));}self.drag=None;}
        (expired||captured||hit.is_some(),commands,drop)
    }
}

#[cfg(test)]
mod drum_rack_ui_tests {
    use super::*;
    #[test]
    fn sample_edit_replaces_range_controls_in_both_modes() {
        let mut ui=fixture(1);
        for _ in 0..2{let commands=click(&mut ui,Hit::Pad(0));assert!(commands.iter().any(|c|c["action"]=="trigger"));assert!(!commands.iter().any(|c|c["action"]=="edit_sample"));}
        let p=center(ui.pad_rects()[0]);let bounds=ui.canvas;
        let (_,commands,_)=ui.update(&Input{pointer:Some(p),right:true,..Default::default()},bounds,false);
        assert_eq!(commands,vec![json!({"action":"stop_sample","channel":0})]);

    }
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
    fn all_grid_shapes_center_on_the_supplied_front_facet() {
        // Exercise both the legacy panel and the normal page-tab gutter.
        for tab_height in [0.,30.] {
            let mut ui=fixture(16);
            let content=|height:f64|Rect{left:64.,top:tab_height+36.,width:1176.,height:height-tab_height-60.};
            let panel=|height:f64|Rect{left:0.,top:tab_height,width:1280.,height:height-tab_height};
            ui.place(content(216.));
            assert_eq!(ui.grid_shape(),(8,2));
            let old_normal=ui.pad_rects()[0][2];
            ui.set_panel_bounds(panel(216.));
            assert!(ui.pad_rects()[0][2]>old_normal);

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
            for height in [108.,216.,540.] {
                let face=panel(height);ui.set_panel_bounds(face);ui.place(content(height));
                let before=ui.pad_rects();ui.center_pads_on(Rect{top:face.top-30.,left:face.left-14.,..face});
                let pads=ui.pad_rects();
                for (old,new) in before.iter().zip(&pads){assert_eq!(old[2..],new[2..]);}
                let first=pads.first().unwrap();let last=pads.last().unwrap();
                assert!(((first[0]+last[0]+last[2])*0.5-(face.left-14.+face.width*0.5)).abs()<1e-8);
                assert!(((first[1]+last[1]+last[3])*0.5-(face.top-30.+face.height*0.5)).abs()<1e-8);
            }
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
                assert_eq!(commands.iter().filter(|c|c["action"]=="trigger"&&c["channel"]==index).count(),1);
            }
            assert_eq!(ui.pads().as_array().unwrap().len(),16);
            assert_eq!(ui.packet().as_array().unwrap().iter().filter(|v|v["text_only"]==true).count(),0);
            assert_eq!(ui.bubbles(super::super::panel_layout::Viewport{width:1280.,height:720.,canvas_scale:1.}),Value::Null);
        }
    }
    #[test]
    fn sampler_clicks_do_not_edit_steps_and_buffered_presses_flash() {
        let mut ui=fixture(1);let point=center(ui.pad_rects()[0]);let bounds=ui.canvas;
        let events=json!([{"pointer":point,"left":true},{"pointer":point,"left":false}]);
        let (owned,commands,_)=ui.update_events(&Input{pointer:Some(point),..Default::default()},bounds,false,&events);
        assert!(owned);assert_eq!(commands.iter().filter(|c|c["action"]=="trigger").count(),1);
        assert_eq!(ui.snapshot["channels"][0]["steps"],0);assert_eq!(ui.pads()[0]["state"],2);
        ui.flash[0]=Some(Instant::now()-Duration::from_millis(1));
        let (changed,commands,_)=ui.update(&Input::default(),bounds,false);assert!(changed);assert!(commands.is_empty());assert_eq!(ui.pads()[0]["state"],1);
    }
    #[test]
    fn steps_toggle_paint_erase_and_resize_cancels_strokes() {
        let mut ui=fixture(1);assert!(ui.editor_tool(0,0).is_none());let bounds=ui.canvas;
        let first=center(ui.pad_rects()[0]);let fourth=center(ui.pad_rects()[3]);
        let (_,commands,_)=ui.update(&Input{pointer:Some(first),left:true,..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],1);
        let (_,commands,_)=ui.update(&Input{pointer:Some(fourth),left:true,..Default::default()},bounds,false);assert_eq!(commands[0]["steps"],15);
        ui.update(&Input{pointer:Some(fourth),..Default::default()},bounds,false);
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
    fn sequence_clicks_on_blank_pads_toggle_lit_steps_without_a_sample() {
        let mut ui=fixture(0);ui.steps=true;ui.selected=12;
        let commands=click(&mut ui,Hit::Pad(5));
        assert_eq!(commands.len(),1);assert_eq!(commands[0]["action"],"steps");assert_eq!(commands[0]["channel"],12);assert_eq!(commands[0]["steps"],32);
        assert_eq!(ui.pads()[5]["state"],1);assert_eq!(ui.pads()[4]["state"],0);
        let commands=click(&mut ui,Hit::Pad(5));assert_eq!(commands[0]["steps"],0);assert_eq!(ui.pads()[5]["state"],0);
    }
    #[test]
    fn releasing_over_a_different_pad_does_not_paint_extra_steps() {
        let mut ui=fixture(1);ui.steps=true;let bounds=ui.canvas;
        let a=center(ui.pad_rects()[0]);let b=center(ui.pad_rects()[7]);
        ui.update(&Input{pointer:Some(a),left:true,..Default::default()},bounds,false);
        let (_,commands,_)=ui.update(&Input{pointer:Some(b),..Default::default()},bounds,false);
        assert!(commands.is_empty());assert_eq!(ui.snapshot["channels"][0]["steps"],1);assert!(ui.stroke.is_none());
    }
    #[test]
    fn buffered_sequence_click_lights_once_and_playback_state_does_not_erase_it() {
        let mut ui=fixture(0);ui.steps=true;let bounds=ui.canvas;let point=center(ui.pad_rects()[9]);
        let events=json!([{"pointer":point,"left":true},{"pointer":point,"left":false}]);
        let (_,commands,_)=ui.update_events(&Input{pointer:Some(point),..Default::default()},bounds,false,&events);
        assert_eq!(commands.len(),1);assert_eq!(commands[0]["steps"],512);assert_eq!(ui.pads()[9]["state"],1);
        let mut snapshot=ui.snapshot.clone();snapshot["preview"]=json!(true);snapshot["preview_step"]=json!(9);ui.sync(&json!({"drum_rack":snapshot}));assert_eq!(ui.pads()[9]["state"],2);
        ui.snapshot["preview_step"]=json!(10);assert_eq!(ui.pads()[9]["state"],1);
    }
    #[test]
    fn groovebox_navigation_selects_pages_and_pads_without_creating_tracks() {
        let mut ui=fixture(1);
        assert!(click(&mut ui,Hit::Pad(12)).iter().all(|c|c["action"]=="select_sample"));assert_eq!(ui.selected,12);
        assert_eq!(ui.sample_pad_at(center(ui.pad_rects()[12])),Some(12));
        assert!(ui.editor_tool(0,12).is_none());assert!(ui.steps);
        assert!(ui.sample_pad_at(center(ui.pad_rects()[0])).is_none());
        ui.select_pad(13);assert_eq!(ui.selected,13);
        ui.editor_tool(0,13);assert!(!ui.steps);
        assert_eq!(ui.editor_tool(1,13).unwrap(),json!({"action":"page","page":1}));
    }
    #[test]
    fn steps_offer_an_explicit_drag_out_to_the_timeline(){
        let mut ui=fixture(1);let bounds=ui.canvas;
        click(&mut ui,Hit::Mode);
        assert!(ui.steps);
        assert_eq!(click(&mut ui,Hit::Page(1))[0]["page"],1);
        let p=center(ui.controls().into_iter().find(|c|matches!(c.hit,Hit::Pattern)).unwrap().rect);
        let down=Input{left:true,pointer:Some(p),..Default::default()};
        assert!(ui.update(&down,bounds,false).0);
        let point=[p[0],bounds.top-20.];
        assert_eq!(ui.update(&Input{pointer:Some(point),..Default::default()},bounds,false).2,Some((0,point)));
    }
    #[test]
    fn launcher_has_no_pattern_handle() {
        let ui=fixture(1);
        assert!(!ui.controls().iter().any(|c|matches!(c.hit,Hit::Pattern|Hit::Add)));
        assert_eq!(ui.controls().iter().filter(|c|matches!(c.hit,Hit::Navigate(..))).count(),0);
        assert_eq!(ui.packet()[0]["label"],"STEPS");
    }
    #[test]
    fn pads_remain_centered_and_screen_only_uses_spare_space() {
        for height in [80.,220.,540.] {
            let mut ui=fixture(1);ui.place(Rect{left:10.,top:20.,width:1200.,height});
            let pads=ui.pad_rects();let first=pads.first().unwrap();let last=pads.last().unwrap();
            assert!(((first[0]+last[0]+last[2])*0.5-610.).abs()<1e-9);
            assert!(!ui.packet().as_array().unwrap().iter().any(|c|c["text_only"]==true));
            let right=pads.iter().map(|p|p[0]+p[2]).fold(0.,f64::max);
            for control in ui.controls().iter().filter(|c|!matches!(c.hit,Hit::Body|Hit::Pad(_))){assert!(control.rect[1]+control.rect[3]<first[1]||control.rect[0]>=right+16.);}
            if height<180.{assert!(!ui.controls().iter().any(|c|matches!(c.hit,Hit::Navigate(..))));}
        }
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
