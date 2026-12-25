//! Shared desktop pause-menu presentation and interaction. Adapters draw Frame
//! and deliver Input; they do not choose pages, labels, hitboxes or navigation.
//! OS preference I/O remains a service, outside this model and audio callbacks.
#[path="GamePreferences.rs"]
pub(crate) mod preferences;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Services {
    pub game_world: bool,
    pub super_key: bool,
    pub graphics: bool,
    pub sound: bool,
    pub hosting: bool,
    pub remote_pairing: bool,
    pub title_return: bool,
    pub display_mode: usize,
    pub cloud_scale: usize,
    #[serde(default)] pub live_resolution:bool,
    pub native_pixels: bool,
    pub active_native_pixels: bool,
    pub sound_levels: [f64; 7],
    pub reflection_wet: bool,
}
impl Default for Services {
    fn default() -> Self { Self { game_world:false,super_key:false,graphics:false,sound:false,
        hosting:false,remote_pairing:false,title_return:false,display_mode:0,cloud_scale:1,
        live_resolution:false,native_pixels:false,active_native_pixels:false,sound_levels:[1.;7],reflection_wet:true } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag="type",rename_all="snake_case")]
pub(crate) enum Input {
    Pointer { x:f64, y:f64 },
    Text { text:String },
    Scroll { delta:f64 },
    Key { key:String, #[serde(default)] modified:bool, #[serde(default)] repeat:bool },
}
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Row {
    pub label:String, pub action:u32, pub rect:[f64;4], pub selected:bool, pub enabled:bool,
    pub control:Option<f64>,
}
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Frame {
    pub heading:String, pub rows:Vec<Row>, pub clip:[f64;4],
    pub logo:[f64;4], pub brand:[f64;4], pub title:[f64;4],
    pub show_prismals:bool, pub animation_seconds:f64,
    pub help:String, pub help_rect:[f64;4], pub footer:[f64;4], pub notice:String,
    pub capturing_control:bool,
    pub title_screen:Option<crate::title_menu::Visual>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ServiceAction { pub id:u32, pub fraction:f64 }
#[derive(Default)]
pub(crate) struct Menu {
    pub visible:bool, flags:u32, flight_step:u8, minutes:i32, page:usize, selected:usize, scroll:f64,
    action:u32, pending:Vec<ServiceAction>, notice:String, binding_capture:Option<usize>,
    title_menu:Option<crate::title_menu::Menu>,
    show_prismals:bool, started:Option<std::time::Instant>,
}
const WORKSTATION:u32=64;
const HOSTING:u32=128;
const EMBEDDED:u32=256;

impl Menu {
    pub(crate) fn show(&mut self, visible:bool, context:&Value) {
        if visible && context["title_menu"].is_object(){
            self.title_menu=crate::title_menu::Menu::from_value(&context["title_menu"]);
            self.visible=self.title_menu.is_some();self.action=0;self.pending.clear();return;
        }
        let was_title=self.title_menu.take().is_some();
        if visible && (!self.visible || was_title) {
            self.page=0;self.selected=0;self.scroll=0.;self.action=0;self.notice.clear();self.pending.clear();self.binding_capture=None;
            self.show_prismals=context["prismals_enabled"]==true;self.started=Some(std::time::Instant::now());
            self.flags=["cheats","flying","noclip","sound_speakers","night_vision","hide_clouds","workstation","hosting","embedded"]
                .iter().enumerate().fold(0,|flags,(i,key)|flags|if context[*key]==true{1<<i}else{0});
            self.flight_step = if self.flags & 1 != 0 {
                context["flight_step"].as_u64().unwrap_or(0).min(6) as u8
            } else { 0 };
            self.minutes=context["time_override_minutes"].as_i64().filter(|m|(-1..1440).contains(m)).unwrap_or(-1) as i32;
        } else if visible {
            self.flags=(self.flags&!HOSTING)|if context["hosting"]==true{HOSTING}else{0};
        }
        self.visible=visible;
    }
    fn items(&self, services:&Services)->Vec<(String,u32,bool)> {
        let mut rows=Vec::new();
        let mut add=|label:&str,id,enabled|rows.push((label.into(),id,enabled));
        match self.page {
            0=>{
                add(if self.flags&WORKSTATION!=0{"BACK TO WORKSTATION"}else{"BACK TO GAME"},1,true);
                if self.flags&WORKSTATION!=0 {
                    add(if self.flags&EMBEDDED!=0{"EXIT COMPUTER"}else{"CLOSE WORKSTATION"},3,true);
                    add(if self.flags&HOSTING!=0{"MANAGE HOSTING"}else{"HOST"},6,services.hosting);
                }
                add("GRAPHICS",10,services.graphics);
                if services.game_world {add("SOUND",11,services.sound);}
                add("CONTROLS",13,true);
                if services.game_world {add("CHEATS",12,true);}
                add("SLEEP (HOST)",5,services.hosting);
                add("PAIR PHONE REMOTE",50,services.remote_pairing);
                if services.title_return {if services.game_world{add("SAVE WORLD",52,true);}add("EXIT TO TITLE",51,true);}
                if services.game_world {add("QUIT GAME",2,true);}
            },
            1=>{
                add(&format!("WINDOW: {}",["WINDOWED","BORDERLESS","FULLSCREEN"][services.display_mode.min(2)]),20,services.graphics);
                if services.game_world {
                    add(&format!("CLOUDS: {}",match services.cloud_scale{2=>"MEDIUM",4=>"LOW",_=>"HIGH"}),21,services.graphics);
                    add(if services.live_resolution {if services.native_pixels {"RESOLUTION: NATIVE"}else{"RESOLUTION: STANDARD"}} else if services.native_pixels{"RESOLUTION: NATIVE (RESTART)"}else{"RESOLUTION: STANDARD (RESTART)"},22,services.graphics);
                    if services.native_pixels!=services.active_native_pixels {add("RESTART GAME",23,services.graphics);}
                }
            },
            2=>{
                for (i,name) in ["AMBIENT","WIND","BIRDS","INSECTS","WATER","OCEAN","UNDERWATER"].iter().enumerate(){
                    add(&format!("{name}: {:.0}%",services.sound_levels[i].clamp(0.,1.)*100.),30+i as u32,services.sound);
                }
                add(if services.reflection_wet{"MATERIAL ECHOES: ON"}else{"MATERIAL ECHOES: OFF"},37,services.sound);
                add("RESET SOUND",38,services.sound);
            },
            3=>{
                for (i,name) in ["CHEATS","FLIGHT","NOCLIP","SOUND SPEAKERS","NIGHT VISION","HIDE CLOUDS"].iter().enumerate(){
                    if i==0||self.flags&1!=0 {add(&format!("{name}: {}",if self.flags&(1<<i)!=0{"ON"}else{"OFF"}),40+i as u32,true);}
                    if i == 1 && self.flags & (1 | WORKSTATION) == 1 {
                        add(&format!("FLIGHT SPEED: {}X", 1u32 << self.flight_step),47,true);
                    }
                }
                if self.flags&1!=0 {
                    add(&if self.minutes<0{"TIME: REAL TIME".into()}else{format!("TIME: {:02}:{:02}",self.minutes/60,self.minutes%60)},46,true);
                    add("DAW ONLY MODE",4,true);
                }
            },
            4=>{
                let start=crate::workstation::controls::GAME_CONTROLS_START;
                for i in 0..7 {
                    let command=&crate::workstation::controls::COMMANDS[start+i];
                    let value=if self.binding_capture==Some(start+i){"PRESS A KEY…".into()}else{crate::workstation::controls::label(crate::workstation::controls::binding(start+i))};
                    add(&format!("{}: {}",command.label,value),60+i as u32,true);
                }
            },
            _=>{},
        }
        if self.page!=0 {add("BACK",9,true);}
        rows
    }
    pub(crate) fn frame(&self, size:[f64;2], services:&Services)->Frame {
        if let Some(title)=&self.title_menu{return title.frame(size);}
        let [w,h]=size.map(|v|if v.is_finite(){v.max(1.)}else{1.});
        let logo_size=(w*0.82).min(140.);
        let top=logo_size+110.;let bottom=(h-54.).max(top);
        let width=460f64.min((w-48.).max(1.));
        let row_height=if self.page==2{58.}else{38.};
        let row_step=if self.page==2{68.}else{51.};
        let rows=self.items(services).into_iter().enumerate().map(|(i,(label,action,enabled))|Row{
            label,action,enabled,selected:i==self.selected,
            rect:[(w-width)/2.,top-self.scroll+i as f64*row_step+if self.page==4{210.}else{0.},width,row_height],
            control:(30..=36).contains(&action).then(||services.sound_levels[(action-30)as usize].clamp(0.,1.)),
        }).collect();
        let key=if services.super_key{"Cmd+Q"}else{"Close window"};
        let help=if self.page!=4 {String::new()}else if self.flags&WORKSTATION!=0 {
            format!("{}\nComma (,) — Pause / Resume\nSpace — Play / Pause     Arrows — Panels\n{key} — Quit\n\nSound rows: click to set level, arrows to adjust.",
                if self.flags&EMBEDDED!=0{"Escape — Exit computer to world"}else{"Escape — Back / Resume"})
        }else{format!("Mouse — Look\nClick a game control below to change its key.\n1–4 — Tools     F — Phone     E — Workstation\nEscape — Pause / Resume     {key} — Quit")};
        Frame { heading:["PAUSED","GRAPHICS","SOUND","CHEATS","CONTROLS"][self.page].into(),rows,
            clip:[0.,logo_size+106.,w,(bottom-logo_size-106.).max(0.)],
            logo:[(w-logo_size)/2.,24.,logo_size,logo_size],brand:[0.,logo_size+25.,w,35.],title:[0.,logo_size+62.,w,35.],
            show_prismals:self.show_prismals,animation_seconds:self.started.map_or(0.,|t|t.elapsed().as_secs_f64()),
            help:if self.page==4{format!("{help}\n\nBackspace clears a key; Escape cancels.")}else{help},
            help_rect:[24.,top-self.scroll,(w-48.).max(1.),200.],footer:[0.,h-42.,w,28.],notice:self.notice.clone(),
            capturing_control:self.binding_capture.is_some(),title_screen:None }
    }
    fn max_scroll(&self,size:[f64;2],services:&Services)->f64 {
        let frame=self.frame(size,services);
        let step=if self.page==2{68.}else{51.};
        (self.items(services).len() as f64*step+if self.page==4{210.}else{0.}-frame.clip[3]+4.).max(0.)
    }
    fn activate(&mut self,id:u32,fraction:f64,services:&Services) {
        if !self.items(services).iter().any(|(_,action,enabled)|*action==id && *enabled){
            self.notice="This platform service is not implemented yet.".into();return;
        }
        self.notice.clear();
        match id {
            1..=6=>self.action=id,
            9=>{self.page=0;self.selected=0;self.scroll=0.;},
            10..=13=>{self.page=(id-9)as usize;self.selected=0;self.scroll=0.;},
            40..=45=>{
                self.flags^=1<<(id-40);
                if self.flags&1==0{self.flags&=WORKSTATION|HOSTING|EMBEDDED;self.minutes=-1;self.flight_step=0;}
                if id==41&&self.flags&2==0{self.flags&=!4;}
                if self.flags&4!=0{self.flags|=2;}
                if self.flags&2==0{self.flags&=!4;}
            },
            52=>self.action=7,
            47=>self.flight_step=(self.flight_step+1)%7,
            46=>self.minutes=if self.minutes<0{0}else if self.minutes>=1380{-1}else{self.minutes+60},
            20..=23|30..=38|50|51=>{
                self.pending.push(ServiceAction{id,fraction:fraction.clamp(0.,1.)});
                if id==23||id==51 {self.action=2;}
            },
            60..=66=>{
                self.binding_capture=Some(crate::workstation::controls::GAME_CONTROLS_START+(id-60)as usize);
                self.notice="Press a key to assign. Backspace clears; Escape cancels.".into();
            },
            _=>{},
        }
    }
    pub(crate) fn input(&mut self,event:Input,size:[f64;2],services:&Services) {
        if !self.visible{return;}
        if let Some(title)=&mut self.title_menu{title.input(event,size);return;}
        if let Some(index)=self.binding_capture {
            match event {
                Input::Text{text}=>{
                    if let Some(ch)=text.chars().find(|ch|ch.is_ascii_graphic()){
                        self.finish_binding(index,Some(crate::workstation::controls::Binding{key:ch.to_ascii_uppercase() as i32,mods:0}));
                    }
                },
                Input::Key{key,repeat,..} if !repeat=>{
                    if key=="escape" {self.binding_capture=None;self.notice="Shortcut change cancelled.".into();return;}
                    if key=="backspace" {self.finish_binding(index,None);return;}
                    if let Some(code)=pause_key_code(&key){self.finish_binding(index,Some(crate::workstation::controls::Binding{key:code,mods:0}));}
                },
                _=>{},
            }
            return;
        }
        match event {
            Input::Pointer{x,y} if x.is_finite()&&y.is_finite()=>{
                let frame=self.frame(size,services);let c=frame.clip;
                if x<c[0]||x>c[0]+c[2]||y<c[1]||y>c[1]+c[3]{return;}
                if let Some(row)=frame.rows.iter().find(|row|{let r=row.rect;x>=r[0]&&x<=r[0]+r[2]&&y>=r[1]&&y<=r[1]+r[3]}){
                    self.activate(row.action,(x-row.rect[0])/row.rect[2],services);
                }
            },
            Input::Scroll{delta} if delta.is_finite()=>self.scroll=(self.scroll+delta).clamp(0.,self.max_scroll(size,services)),
            Input::Key{key,modified,repeat}=>{
                if repeat && matches!(key.as_str(),"escape"|"comma"){return;}
                match key.as_str(){
                    "quit"=>self.action=2,
                    "escape"=>{
                        if self.flags&EMBEDDED!=0{self.action=3;}
                        else if self.page!=0{self.page=0;self.scroll=0.;self.selected=0;}
                        else{self.action=1;}
                    },
                    "comma" if !modified&&self.flags&WORKSTATION!=0=>self.action=1,
                    "up"|"down"=>{
                        let count=self.items(services).len();
                        self.selected=if key=="up"{self.selected.saturating_sub(1)}else{(self.selected+1).min(count.saturating_sub(1))};
                        if let Some(row)=self.frame(size,services).rows.get(self.selected){
                            let clip=self.frame(size,services).clip;
                            if row.rect[1]+row.rect[3]>clip[1]+clip[3]{self.scroll+=row.rect[1]+row.rect[3]-clip[1]-clip[3];}
                            if row.rect[1]<clip[1]{self.scroll=(self.scroll-(clip[1]-row.rect[1])).max(0.);}
                        }
                    },
                    "enter"|"space"|"left"|"right"=>{
                        if let Some((_,id,_))=self.items(services).get(self.selected){
                            let fraction=if (30..37).contains(id){services.sound_levels[(*id-30)as usize]+if key=="left"{-0.1}else{0.1}}else{0.5};
                            self.activate(*id,fraction,services);
                        }
                    },_=>{},
                }
            },_=>{},
        }
    }
    pub(crate) fn take_services(&mut self)->Vec<ServiceAction>{std::mem::take(&mut self.pending)}
    fn finish_binding(&mut self,index:usize,binding:Option<crate::workstation::controls::Binding>){
        self.binding_capture=None;
        self.notice=match crate::workstation::controls::set(index,binding){
            Ok(())=>if binding.is_some(){"Game control saved.".into()}else{"Game control cleared.".into()},
            Err(error)=>error,
        };
    }
    pub(crate) fn service_failed(&mut self){self.notice="The platform could not apply this setting.".into();}
    pub(crate) fn set_notice(&mut self,text:String){self.notice=text;}
    pub(crate) fn packet(&mut self)->Value {
        if !self.visible{return Value::Null;}
        if let Some(title)=&mut self.title_menu{return title.packet();}
        let action=std::mem::take(&mut self.action);
        json!({"active":true,"resume":action==1,"quit":action==2,"exit_workstation":action==3,
            "save_world":action==7,"daw_only":action==4,"sleep_host":action==5,"host_project":action==6,"time_override_minutes":self.minutes,
            "cheats":{"flight_step":self.flight_step,"enabled":self.flags&1!=0,"flight":self.flags&2!=0,"noclip":self.flags&4!=0,
                "sound_speakers":self.flags&8!=0,"night_vision":self.flags&16!=0,"hide_clouds":self.flags&32!=0,"sequence":0}})
    }
}

fn pause_key_code(key:&str)->Option<i32>{Some(match key{
    "space"=>32,"enter"=>257,"backspace"=>259,"up"=>265,"down"=>264,"left"=>263,"right"=>262,
    "left_shift"=>340,"right_shift"=>344,"left_ctrl"=>341,"right_ctrl"=>345,
    "left_alt"=>342,"right_alt"=>346,"left_super"=>343,"right_super"=>347,
    _=>return None,
})}

#[cfg(test)] mod tests {
    use super::*;
    fn services()->Services{Services{game_world:true,graphics:true,sound:true,hosting:true,remote_pairing:true,..Default::default()}}
    #[test] fn save_world_is_separate_from_exit_to_title_and_is_consumed_once(){
        let mut menu=shown();let s=Services{title_return:true,..services()};
        menu.activate(52,0.5,&s);let packet=menu.packet();assert_eq!(packet["save_world"],true);assert_eq!(packet["quit"],false);
        assert_eq!(menu.packet()["save_world"],false);assert!(menu.take_services().is_empty());
        menu.activate(51,0.5,&s);let packet=menu.packet();assert_eq!(packet["quit"],true);assert_eq!(packet["save_world"],false);
    }
    fn shown()->Menu{let mut m=Menu::default();m.show(true,&json!({"workstation":true}));m}
    fn key(m:&mut Menu,name:&str){m.input(Input::Key{key:name.into(),modified:false,repeat:false},[640.,480.],&services());}
    fn click(m:&mut Menu,id:u32){let frame=m.frame([960.,900.],&services());let row=frame.rows.iter().find(|r|r.action==id).unwrap();m.input(Input::Pointer{x:row.rect[0]+row.rect[2]/2.,y:row.rect[1]+10.},[960.,900.],&services());}
    #[test] fn pause_actions_are_consumed_once(){let mut m=shown();key(&mut m,"enter");assert_eq!(m.packet()["resume"],true);assert_eq!(m.packet()["resume"],false);}
    #[test] fn embedded_escape_returns_to_world_but_standalone_backs_out(){let mut m=shown();click(&mut m,13);key(&mut m,"escape");assert_eq!(m.page,0);assert_eq!(m.packet()["resume"],false);key(&mut m,"escape");assert_eq!(m.packet()["resume"],true);m.show(false,&Value::Null);m.show(true,&json!({"embedded":true}));key(&mut m,"escape");assert_eq!(m.packet()["exit_workstation"],true);}
    #[test]
    fn flight_speed_cycles_only_with_game_cheats() {
        let mut m=Menu::default();
        m.show(true,&json!({}));
        click(&mut m,12);
        assert!(!m.items(&services()).iter().any(|row|row.1==47));
        click(&mut m,40);
        for step in [1,2,3,4,5,6,0,1] {
            click(&mut m,47);
            assert_eq!(m.packet()["cheats"]["flight_step"],step);
        }
        click(&mut m,40);
        assert_eq!(m.packet()["cheats"]["flight_step"],0);
    }
    #[test] fn cheats_keep_noclip_and_flight_consistent(){let mut m=shown();click(&mut m,12);click(&mut m,40);click(&mut m,42);assert_eq!(m.packet()["cheats"]["flight"],true);click(&mut m,41);assert_eq!(m.packet()["cheats"]["noclip"],false);click(&mut m,40);assert_eq!(m.packet()["time_override_minutes"],-1);}
    #[test] fn pointer_and_keyboard_share_the_same_rows(){let mut m=shown();click(&mut m,10);assert_eq!(m.page,1);key(&mut m,"enter");assert_eq!(m.take_services(),vec![ServiceAction{id:20,fraction:0.5}]);assert!(m.take_services().is_empty());}
    #[test] fn scroll_is_bounded_and_keyboard_keeps_selected_row_visible(){let mut m=shown();m.input(Input::Scroll{delta:1e9},[640.,480.],&services());assert!(m.scroll<1000.);for _ in 0..20{key(&mut m,"down");}let frame=m.frame([640.,480.],&services());let row=frame.rows.iter().find(|r|r.selected).unwrap();assert!(row.rect[1]+row.rect[3]<=frame.clip[1]+frame.clip[3]+0.01);}
    #[test] fn clipped_rows_cannot_be_clicked(){let mut m=shown();let row=m.frame([640.,480.],&services()).rows.last().unwrap().clone();m.input(Input::Pointer{x:row.rect[0]+10.,y:row.rect[1]+10.},[640.,480.],&services());assert_eq!(m.packet()["quit"],false);}
    #[test] fn unavailable_service_cannot_emit_a_command(){let mut m=shown();m.activate(6,0.5,&Services::default());assert!(m.take_services().is_empty());assert_eq!(m.packet()["host_project"],false);assert!(!m.notice.is_empty());}
    #[test] fn disabled_cheats_cannot_be_invoked_by_hidden_action(){let mut m=shown();m.activate(42,0.5,&services());assert_eq!(m.packet()["cheats"]["noclip"],false);}
    #[test] fn prismals_brand_is_only_shown_for_an_enabled_mod(){
        let mut mirror=Menu::default();mirror.show(true,&Value::Null);assert!(!mirror.frame([960.,720.],&services()).show_prismals);
        let mut prismals=Menu::default();prismals.show(true,&json!({"prismals_enabled":true}));assert!(prismals.frame([960.,720.],&services()).show_prismals);
    }
    #[test] fn pause_sound_rows_are_real_faders_and_pointer_value_is_continuous(){
        let mut m=shown();click(&mut m,11);let mut s=services();s.sound_levels[0]=0.25;
        let frame=m.frame([960.,720.],&s);let row=frame.rows.iter().find(|r|r.action==30).unwrap();
        assert_eq!(row.control,Some(0.25));assert!(row.rect[3]>38.);
        m.input(Input::Pointer{x:row.rect[0]+row.rect[2]*0.75,y:row.rect[1]+8.},[960.,720.],&s);
        let action=m.take_services();assert_eq!(action,vec![ServiceAction{id:30,fraction:0.75}]);
    }
    #[test] fn cloud_cheat_survives_resume_and_clears_when_cheats_are_disabled(){
        let mut m=shown();click(&mut m,12);click(&mut m,40);click(&mut m,45);
        assert_eq!(m.packet()["cheats"]["hide_clouds"],true);
        m.show(false,&Value::Null);m.show(true,&json!({"workstation":true,"cheats":true,"hide_clouds":true}));
        assert_eq!(m.packet()["cheats"]["hide_clouds"],true);
        click(&mut m,12);click(&mut m,40);assert_eq!(m.packet()["cheats"]["hide_clouds"],false);
    }
    #[test] fn missing_service_fields_are_a_protocol_failure(){assert!(serde_json::from_value::<Services>(json!({})).is_err());}
    #[test] fn title_to_game_resets_the_pause_context_and_pending_actions(){
        let mut m=shown();click(&mut m,10);m.action=2;
        m.show(true,&json!({"title_menu":{"heading":"MIRROR","labels":["Play"]}}));
        assert_eq!(m.packet()["title_choice"],Value::Null);
        m.show(true,&json!({"cheats":false,"workstation":false}));
        assert_eq!(m.page,0);assert_eq!(m.packet()["quit"],false);
        assert_eq!(m.frame([960.,600.],&services()).rows[0].label,"BACK TO GAME");
    }
}
