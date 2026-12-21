//! First-run setup. Persistent preferences and theme files are written on the
//! control thread; the card uses the existing inexpensive UIOnly surface.
use super::{panel_layout::Viewport, settings::{self,Settings}};
use serde_json::{json,Value};
type Rect=[f64;4];
#[derive(Clone,Copy,PartialEq)]
enum Action { SystemVst, Language(usize),LanguagePage(bool),Reader,Speech,Keyboard,FeedbackSound(usize), BackgroundModern, BackgroundPinwheel, PianoStyle(usize),Camera(bool),PianoBackground(usize),PianoPage(usize), Sound(usize), Background(usize),BackgroundPage(usize),EditBackground,ReloadBackground,Video,AudioInput,OutputInput, Next, Skip, SkipAll, KeepSkip, Music, NoFuture, Back, Preset(usize), PresetPage, PresetPrevious, Custom, ClipStyle(usize), Waveform(usize), ColorTarget(usize), IndicatorTarget(usize), StyleTarget(usize), Style(usize), TextStyle(usize), Gradient, Anchor, AnchorStart, Panel(usize), GradientColor(usize), AddLight, RemoveLight, Light(usize), LightShape, LightGobo, LightRotate, LightAzimuth, LightElevation, LightScale, WorkspaceChoice(bool), Audio, Midi }

#[derive(Clone)]
struct PaintLight { color:[u8;3],position:[f64;2],size:[f64;2],strength:f64,shape:usize,gobo:usize,rotation:f64,azimuth:f64,elevation:f64,gobo_scale:f64 }
impl Default for PaintLight{fn default()->Self{Self{color:[255,210,174],position:[0.5,0.3],size:[0.55,0.55],strength:0.6,shape:0,gobo:0,rotation:0.,azimuth:315.,elevation:45.,gobo_scale:8.}}}
#[derive(Clone)]
struct PanelLook{gradient:bool,anchors:[usize;2],colors:[[u8;3];2],effects:[f64;4],lights:Vec<PaintLight>}
impl Default for PanelLook{fn default()->Self{Self{gradient:false,anchors:[0,3],colors:[[185,35,61],[239,236,222]],effects:[0.35,0.,0.,0.],lights:Vec::new()}}}

#[derive(Default)]
pub(crate) struct Onboarding {
    plugins_page:bool,intro:bool,language_page:usize,
    dont_show_again:bool,
    stage_age:f64,last_hint:Option<super::onboarding_stage::Hint>,
    sounds:super::sound_setup::Setup, piano_page:usize,
    background:String, background_page:usize,background_slider:Option<usize>,
    loaded:bool, pub open:bool, page:usize, custom:Option<usize>, preset_page:usize,
    presets:Vec<String>,
    base_theme:Value,
    clip_style:usize,
    waveform:usize,
    theme_labels:Vec<String>,
    theme_thumbnails:std::collections::BTreeMap<String,String>,
    indicator_colors:[[u8;3];4], indicator_target:usize,
    selection:Option<String>, colors:[[u8;3];4], clip_color:[u8;3], color_target:usize, styles:[usize;8], style_target:usize, panels:[PanelLook;4],panel_target:usize,gradient_color:usize,light_target:usize,
    picker:super::theme_picker::Picker, effects:[f64;4], gradient:bool, anchor:usize, text_style:usize, slider:Option<usize>,
    pub reset_workspace:bool, pub fit:bool, pub follow:bool, pub inputs:bool, pub restore_preferences:bool,
    saved_preferences:[bool;3],
    origami:usize,saved_origami:usize,pub origami_request:Option<usize>,
    workspace_step:usize,
    workspace_time:f64,
    down:bool, captured:Option<Action>, pub lesson:Option<bool>,
    pub music_request:Option<bool>, music:bool, notice:Option<String>,
}
fn inside(r:Rect,p:[f64;2])->bool {p.iter().all(|v|v.is_finite())&&p[0]>=r[0]&&p[1]>=r[1]&&p[0]<r[0]+r[2]&&p[1]<r[1]+r[3]}
impl Onboarding {
    pub(crate) fn sounds_cancel_for_world(&mut self,settings:&mut Settings){
        if self.loaded {self.sounds.cancel(settings);if let Err(e)=settings.restore_preview(){settings.notice=Some(e);}}
    }
    /// Called each frame. Only a new world that actually opens the guide
    /// changes theme. Returning to the DAW keeps any choice made in setup.
    pub fn start_if_needed(&mut self, settings: &mut Settings) -> bool {
        if self.loaded { return false; }
        self.load();
        if !self.open { return false; }
        self.start_defaults(settings);
        true
    }
    fn start_defaults(&mut self, settings: &mut Settings) {
        // Start once per guide, before the first spotlight saves panel state.
        // Skip should return to these defaults or a choice accepted this run.
        self.fit = true;
        self.follow = false;
        self.inputs = false;
        self.saved_preferences = [self.fit, self.follow, self.inputs];
        self.origami = super::origami_control::Mode::default() as usize;
        self.saved_origami = self.origami;
        self.origami_request = Some(self.origami);
        self.restore_preferences = true;
        self.reset_workspace = true;
        self.preset_page = 0;
        self.selection = None;
        if let Err(error) = settings.start_onboarding_theme() {
            self.preview_error(error);
        }
    }
    pub fn load(&mut self) {
        if self.loaded{return;} self.loaded=true;
        // Desktop onboarding uses the same theme, skip flag and settings on every native host.
        if !crate::platform_profile::CURRENT.native_desktop(){return;}
        let root=super::cardinal_theme::root();
        self.base_theme=std::fs::read(root.join("Art/AudioWorkstation/CardinalThemes/July.json")).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        self.indicator_colors=super::cardinal_theme::INDICATOR_DEFAULTS;
        self.clip_style=2;self.waveform=3;self.clip_color=[55,29,46];
        self.presets=super::cardinal_theme::presets(&root);
        self.theme_labels=self.presets.iter().map(|name|super::cardinal_theme::display_label(&root,name)).collect();
        // Reuse Settings' baked preview catalog, loaded once outside drawing.
        self.theme_thumbnails=std::fs::read(root.join("Art/AudioWorkstation/CardinalThemes/thumbnails.catalog"))
            .ok().and_then(|bytes|serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        self.colors=[[185,35,61],[12,29,34],[239,236,222],[239,236,222]];self.picker.set(self.colors[0]);self.effects=[0.35,0.,0.,0.];self.anchor=3;self.text_style=1;self.fit=true;
        let value=settings::preferences_path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        self.dont_show_again=value["onboarding_skip_new_worlds"]==true;
        self.open=show_for_world(&value);self.intro=self.open;
        self.background=value["background"].as_str().unwrap_or("plain").into();
        if self.open{self.music=true;self.music_request=Some(true);}
        if let Some(p)=value["onboarding_preferences"].as_object(){
            self.fit=p.get("fit_timeline").and_then(Value::as_bool).unwrap_or(true);
            self.follow=p.get("follow_playhead").and_then(Value::as_bool).unwrap_or(false);
            self.inputs=p.get("input_monitoring").and_then(Value::as_bool).unwrap_or(false);
            self.restore_preferences=true;
        }
        self.origami=value["onboarding_preferences"]["origami_mode"].as_u64().filter(|v|*v<=2).unwrap_or(2)as usize;
        self.saved_origami=self.origami;
        if value["onboarding_preferences"]["origami_mode"].is_u64(){self.origami_request=Some(self.origami);}
        self.saved_preferences=[self.fit,self.follow,self.inputs];
    }
    pub fn reopen(&mut self,settings:&mut Settings){self.plugins_page=false;self.intro=true;self.language_page=0;self.open=true;self.music=true;self.music_request=Some(true);self.page=0;self.background=super::background::selected();self.background_page=0;self.workspace_step=0;self.workspace_time=0.;self.custom=None;self.selection=None;self.notice=None;self.captured=None;self.sounds=Default::default();self.start_defaults(settings);}
    pub fn view_hint(&self)->Option<super::onboarding_stage::Hint>{
        use super::{onboarding_stage::Hint,panel_motion::Edge};
        if !self.open{return None;}
        let mut hint=Hint{key:[self.page,self.custom.unwrap_or(99),self.style_target,self.panel_target],panels:[true;4],panel:None,page:None,piano:self.page==3,dim:false};
        if self.custom==Some(1){hint.key[2]=self.color_target;hint.piano=self.color_target==1;}
        if self.page==0||hint.piano{hint.panels=[false;4];}
        if self.intro||self.plugins_page{hint.panels=[false;4];return Some(hint);}
        if self.guiding(){hint.dim=true;hint.panel=self.guide_panel();
            match self.custom{Some(0) if self.style_target==4=>hint.page=Some(0),Some(0) if self.style_target==5=>hint.page=Some(1),Some(6)=>hint.page=Some(0),Some(7)=>{hint.key[2]=self.indicator_target;if self.indicator_target==2{hint.page=Some(8);}},_=>{}}
        }
        if self.page==2{hint.key[1]=self.workspace_step;}
        if let Some(page)=hint.page{hint.panel=Some(Edge::ALL[super::panel_pages::config().location[page]]);}
        Some(hint)
    }
    pub fn animate_workspace(&mut self,dt:f64)->bool{
        let hint=self.view_hint();let changed=hint!=self.last_hint;if changed{self.last_hint=hint;self.stage_age=0.;}
        if self.open{self.stage_age+=if dt.is_finite(){dt.clamp(0.,0.1)}else{0.};}
        let transition=changed||(self.open&&self.stage_age<0.65);
        if self.open&&self.page==4{return self.sounds.tick(dt)||transition;}
        if !self.open||self.page!=2{return transition;}
        let before=(self.workspace_time*30.).floor();
        self.workspace_time+=if dt.is_finite(){dt.clamp(0.,0.1)}else{0.};
        (self.workspace_time*30.).floor()!=before||transition
    }
    fn workspace_choice(&self)->bool{if self.workspace_step==0{self.fit}else if self.workspace_step==1{self.origami!=0}else{super::track_handles::square()}}
    fn advance_workspace(&mut self,skip:bool)->Result<(),String>{
        if skip{if self.workspace_step==0{self.fit=self.saved_preferences[0];}else if self.workspace_step==1{self.origami=self.saved_origami;self.origami_request=Some(self.origami);}else{super::track_handles::restore();}}
        if self.workspace_step==2{super::track_handles::save()?;}
        self.persist(false)?;
        self.saved_origami=self.origami;
        self.saved_preferences=[self.fit,self.follow,self.inputs];self.restore_preferences=true;
        if self.workspace_step<2{self.workspace_step+=1;}else{self.page=3;}
        self.workspace_time=0.;Ok(())
    }
    fn persist(&self,complete:bool)->Result<(),String>{
        let path=settings::preferences_path().ok_or("Settings location is unavailable")?;
        let mut value=match std::fs::read(&path) {
            Ok(bytes)=>serde_json::from_slice::<Value>(&bytes).map_err(|e|e.to_string())?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>json!({"version":2}),
            Err(e)=>return Err(e.to_string()),
        };
        if !value.is_object(){return Err("Settings must contain an object".into());}
        if complete {value["onboarding_version"]=json!(1);}
        value["onboarding_skip_new_worlds"]=json!(self.dont_show_again);
        value["onboarding_preferences"]=json!({"fit_timeline":self.fit,"follow_playhead":self.follow,"input_monitoring":self.inputs,"origami_mode":self.origami});
        std::fs::create_dir_all(path.parent().ok_or("Missing settings directory")?).map_err(|e|e.to_string())?;
        let temp=path.with_extension(format!("onboarding.{}.tmp",crate::platform_runtime::process_id()));
        std::fs::write(&temp,serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        std::fs::rename(temp,path).map_err(|e|e.to_string())
    }
    fn custom_document(&self)->Value{
        let mut value=self.base_theme.clone();
            value["name"]=json!("My Wormwood Theme");value["builtin"]=json!(false);
            value["description"]=json!("Created with Wormwood onboarding");
            let hex=|c:[u8;3]|format!("{:02X}{:02X}{:02X}FF",c[0],c[1],c[2]);
            value["gem_color"]=json!(hex(self.colors[0]));value["background"]=json!(hex(self.colors[1]));
            value["piano_roll"]=json!(hex(self.colors[1]));value["text_colors"]["text"]=json!(hex(self.colors[2]));
        let keys=["panel:panel_top","panel:panel_bottom","panel:panel_left","panel:panel_right","button:*","surface:fader_*","surface:timeline_*","surface:track:*"];
        for (i,key) in keys.iter().enumerate(){
            value["element_dimensions"][*key]=json!(if self.styles[i]>=2{"2d"}else{"3d"});
            value["element_shapes"][*key]=json!(match self.styles[i]{2=>"classic",4 if i<5||i==7=>"pill",_=>"modern"});
            value["element_materials"][*key]=json!(match self.styles[i]{5 if i<5||i==7=>"brushed-aluminum",6 if i<5||i==7=>"black-brushed-aluminum",_=>"default"});
            if i<4{
                let panel=&self.panels[i];let name=["panel_top","panel_bottom","panel_left","panel_right"][i];
                value[name]=json!(hex(panel.colors[0]));
                value["gradients"][*key]=json!({"enabled":panel.gradient,"color_a":hex(panel.colors[0]),"color_b":hex(panel.colors[1]),"anchor_a":panel.anchors[0],"anchor_b":panel.anchors[1],"warp":panel.effects[0]});
                for(field,v)in [("element_grain",panel.effects[1]),("element_specular",panel.effects[2]),("element_gloss",panel.effects[3])]{value[field][*key]=json!(v);}
                value["panel_paint_lights"][name]=json!(panel.lights.iter().map(|l|json!({"color":hex(l.color),"position":l.position,"size":l.size,"strength":l.strength,"shape":if l.shape==0{"ellipse"}else{"rectangle"},"gobo":(["open","stripes","dots","window"][l.gobo]),"gobo_scale":l.gobo_scale,"rotation":l.rotation,"azimuth":l.azimuth,"elevation":l.elevation})).collect::<Vec<_>>());
            }
        }
        for name in ["transport_play","transport_stop","transport_record","transport_rewind"]{value["button_colors"][name]=json!(hex(self.colors[0]));}
        if self.styles.contains(&1){value["artwork_bank"]=json!("CandyShell");}
        value["text_style"]=json!(["etched","flat","outline"][self.text_style]);
        value["text_colors"]["text"]=json!(hex(self.colors[3]));
        for(i,key)in super::cardinal_theme::INDICATOR_KEYS.iter().enumerate(){value[*key]=json!(hex(self.indicator_colors[i]));}
        value["clip_color"]=json!(hex(self.clip_color));
        value["workspace_background"]=json!(super::background::selected());
        value["background_parameters"]=json!(super::background::parameters());
        value["clip_finish"]=json!(self.finish_name());
        value["waveform_palette"]=json!(self.palette_name());value
    }
    fn finish_name(&self)->&'static str{["aluminum","black-aluminum","porcelain","porcelain-bare","classic-tape"][self.clip_style]}
    fn palette_name(&self)->&'static str{["pcm24-rgb","rainbow","cardinal","liquid-ink"][self.waveform]}
    pub fn guiding(&self)->bool{self.open&&!self.intro&&self.page==1&&self.custom.is_some()}
    pub fn guide_panel(&self)->Option<super::panel_motion::Edge>{
        use super::panel_motion::Edge;
        if !self.guiding(){return None;}
        match self.custom{
            Some(0)=>match self.style_target{0..=3=>Edge::ALL.get(self.style_target).copied(),4=>Some(Edge::Top),5=>Some(Edge::Bottom),_=>None},
            Some(2|3)=>Edge::ALL.get(self.panel_target).copied(),
            // Palette, waveform and handle steps highlight the central workspace.
            _=>None,
        }
    }
    fn save_theme(&mut self,settings:&mut Settings)->Result<(),String>{
        if self.custom.is_some(){
            let mut document=self.custom_document();
            let count=super::cardinal_theme::presets(&super::cardinal_theme::root()).iter().filter(|name|std::path::Path::new(name).is_absolute()).count()+1;
            document["name"]=json!(format!("My Wormwood Theme {count}"));
            let theme=super::cardinal_theme::Theme::parse(document)?;
            let parent=settings::preferences_path().and_then(|p|p.parent().map(std::path::Path::to_path_buf)).ok_or("Settings location is unavailable")?.join("Themes");
            std::fs::create_dir_all(&parent).map_err(|e|e.to_string())?;
            // Each completed creation gets a new file, preserving earlier custom themes.
            let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
            let path=parent.join(format!("My-Wormwood-Theme-{stamp}.json"));theme.save_copy(&path)?;
            settings.onboarding_theme(path.to_str().ok_or("Theme path is not UTF-8")?)?;
            self.selection=Some(path.to_string_lossy().into_owned());
            self.presets=super::cardinal_theme::presets(&super::cardinal_theme::root());
            self.theme_labels=self.presets.iter().map(|name|super::cardinal_theme::display_label(&super::cardinal_theme::root(),name)).collect();
            self.notice=Some(format!("Saved {} — available in Settings > Themes",theme.name));
            Ok(())
        }else{settings.onboarding_theme(self.selection.as_deref().unwrap_or(super::cardinal_theme::DEFAULT_THEME))}
    }
    fn choosing_theme(&self)->bool{self.page==1&&self.custom.is_none()}
    fn geometry(&self,view:Viewport)->(Rect,f64){
        let height=(if self.guiding()||self.page==0||self.page==3||self.page==4{658.}else if self.choosing_theme(){618.}else{478.})+88.;
        let docked=self.guiding()||matches!(self.page,0|2|3);
        let s=if docked{((view.width*0.46)/650.).min((view.height-32.)/height).clamp(0.001,1.)}else{((view.width-24.)/650.).min((view.height-24.)/height).clamp(0.001,1.)};
        let right=self.view_hint().is_some_and(|h|h.piano)||self.guide_panel()==Some(super::panel_motion::Edge::Left);
        let top=self.guide_panel()==Some(super::panel_motion::Edge::Bottom);
        ([if docked{if right{view.width-650.*s-16.}else{16.}}else{(view.width-650.*s)/2.},if docked{if top{16.}else{view.height-height*s-16.}}else{(view.height-height*s)/2.},650.*s,height*s],s)
    }
    fn buttons(&self,view:Viewport)->Vec<(Rect,String,Action)>{
        let ([x,y,_,_],s)=self.geometry(view);let mut out=Vec::new();
        let mut add=|a:f64,b:f64,w:f64,text:String,action|out.push(([x+a*s,y+b*s,w*s,32.*s],text,action));
        let footer=if self.guiding()||self.page==0||self.page==3||self.page==4{606.}else if self.choosing_theme(){566.}else{426.};
        add(24.,footer,170.,"Skip this step".into(),Action::Skip);
        add(454.,footer,172.,if self.page==5{"Start audio lesson"}else if self.page==1&&self.custom==Some(8){"Save theme & continue"}else{"Continue"}.into(),if self.page==5{Action::Audio}else{Action::Next});
        if self.page>0||self.custom.is_some(){add(214.,footer,110.,"Back".into(),Action::Back);}
        add(24.,footer+44.,414.,format!("[{}] Don't show onboarding for future new worlds",if self.dont_show_again{"x"}else{" "}),Action::NoFuture);
        add(454.,footer+44.,172.,"Skip all onboarding".into(),Action::SkipAll);
        add(24.,footer+88.,602.,"Keep changes & skip the rest".into(),Action::KeepSkip);
        add(454.,18.,172.,if self.music{"Mute song"}else{"Unmute song"}.into(),Action::Music);
        if self.plugins_page {
            add(214.,footer,110.,"Back".into(),Action::Back);
            add(24.,174.,602.,format!("[{}] Scan system VST folders",if super::plugin_discovery::enabled(){"x"}else{" "}),Action::SystemVst);
            return out;
        }
        if self.intro {
            let langs=super::localization::languages();let config=super::localization::config();
            for(i,language)in langs.iter().enumerate().skip(self.language_page*15).take(15){let slot=i%15;add(24.+(slot%3)as f64*204.,126.+(slot/3)as f64*40.,194.,format!("{}{}",if language["id"]==config.language{"[x] "}else{""},language["name"].as_str().unwrap_or("")),Action::Language(i));}
            add(24.,338.,144.,"Previous".into(),Action::LanguagePage(false));add(482.,338.,144.,"Next".into(),Action::LanguagePage(true));
            add(24.,382.,602.,format!("Screen reader support: {}",if config.screen_reader{"On"}else{"Off"}),Action::Reader);
            add(24.,462.,602.,format!("Keyboard navigation: {}",if config.keyboard_navigation{"On"}else{"Off"}),Action::Keyboard);
            add(24.,422.,602.,format!("Spoken guidance: {}",if config.spoken_guidance{"On"}else{"Off"}),Action::Speech);
            for (y,i,label) in [(502.,8,"Button hover SFX"),(542.,3,"Button press SFX")]{add(24.,y,602.,format!("{label}: {}",if super::settings::onboarding_sound_on(i){"On"}else{"Off"}),Action::FeedbackSound(i));}
            add(24.,606.,170.,"Skip this step".into(),Action::Skip);add(454.,606.,172.,"Continue".into(),Action::Next);
            out.drain(..2);return out;
        }
        if self.page==1 {
            if self.custom.is_none(){
                let names=&self.presets;
                // Card hit boxes include their image and name, just like Settings.
                for (i,_) in names.iter().enumerate().skip(self.preset_page*6).take(6){let n=i%6;
                    add(24.+(n%3)as f64*204.,126.+(n/3)as f64*164.,194.,self.theme_labels.get(i).cloned().unwrap_or_else(||names[i].clone()),Action::Preset(i));}
                add(24.,458.,294.,"Create your own theme".into(),Action::Custom);
                if self.preset_page>0{add(332.,458.,140.,"Previous".into(),Action::PresetPrevious);}
                if (self.preset_page+1)*6<names.len(){add(486.,458.,140.,"Next".into(),Action::PresetPage);}
            }else if self.custom==Some(1){
                for (i,name) in ["Gem / base","Piano backdrop"].iter().enumerate(){add(24.+i as f64*204.,126.,194.,format!("{}{}",if self.color_target==i{"[x] "}else{""},name),Action::ColorTarget(i));}
            }else if self.custom==Some(0){
                for (i,name) in ["Top panel","Bottom panel","Left panel","Right panel","Buttons","Faders","Zoom / loop","Track handles"].iter().enumerate(){add(24.+(i%4)as f64*154.,126.+(i/4)as f64*42.,144.,format!("{}{}",if self.style_target==i{"[x] "}else{""},name),Action::StyleTarget(i));}
                for (i,name) in ["Ruby gem","CandyShell gem","Classic minimal","Modern minimal","Pill","Brushed aluminum","Black brushed aluminum"].iter().enumerate().filter(|(i,_)|*i<4||self.style_target<5||self.style_target==7){add(24.+(i%2)as f64*308.,232.+(i/2)as f64*48.,294.,format!("{}{}",if self.styles[self.style_target]==i{"[x] "}else{""},name),Action::Style(i));}
            }else if self.custom==Some(2)||self.custom==Some(3){
                for(i,name)in ["Top","Bottom","Left","Right"].iter().enumerate(){add(24.+i as f64*154.,126.,144.,format!("{}{}",if self.panel_target==i{"[x] "}else{""},name),Action::Panel(i));}
                let panel=&self.panels[self.panel_target];
                if (2..5).contains(&self.styles[self.panel_target]){
                    if self.custom==Some(2){
                        add(24.,170.,190.,format!("Gradient: {}",if panel.gradient{"On"}else{"Off"}),Action::Gradient);
                        if panel.gradient{
                            add(228.,170.,190.,format!("Start anchor: {}",panel.anchors[0]+1),Action::AnchorStart);add(432.,170.,194.,format!("End anchor: {}",panel.anchors[1]+1),Action::Anchor);
                            add(24.,218.,294.,"Start color".into(),Action::GradientColor(0));add(332.,218.,294.,"End color".into(),Action::GradientColor(1));
                        }
                    }else{
                        for(i,_)in panel.lights.iter().enumerate(){add(24.+i as f64*108.,170.,98.,format!("Light {}",i+1),Action::Light(i));}
                        if panel.lights.len()<4{add(456.,170.,170.,"Add light".into(),Action::AddLight);}
                        if let Some(light)=panel.lights.get(self.light_target){add(24.,218.,294.,format!("Shape: {}",if light.shape==0{"Ellipse"}else{"Rectangle"}),Action::LightShape);add(332.,218.,294.,"Remove light".into(),Action::RemoveLight);add(24.,262.,294.,format!("Gobo: {}",["Open","Stripes","Dots","Window"][light.gobo]),Action::LightGobo);add(332.,262.,294.,format!("Rotation: {:.0}°",light.rotation),Action::LightRotate);add(24.,306.,194.,format!("Azimuth: {:.0}°",light.azimuth),Action::LightAzimuth);add(228.,306.,194.,format!("Elevation: {:.0}°",light.elevation),Action::LightElevation);add(432.,306.,194.,format!("Gobo scale: {:.0}",light.gobo_scale),Action::LightScale);}
                    }
                }
            }else if self.custom==Some(4){
                for (i,name) in ["Aluminum","Black aluminum","Porcelain metal","White porcelain","Classic tape"].iter().enumerate(){add(24.+(i%3)as f64*204.,126.+(i/3)as f64*44.,194.,format!("{}{}",if self.clip_style==i{"[x] "}else{""},name),Action::ClipStyle(i));}
            }else if self.custom==Some(5){
                for (i,name) in ["PCM RGB","Rainbow FFT","Cardinal FFT","Liquid Ink"].iter().enumerate(){add(24.+(i%2)as f64*308.,126.+(i/2)as f64*44.,294.,format!("{}{}",if self.waveform==i{"[x] "}else{""},name),Action::Waveform(i));}
            }else if self.custom==Some(7){
                for(i,name)in ["Playhead laser","Playhead chevron","Routing hologram","Clip overview hologram"].iter().enumerate(){add(24.+(i%2)as f64*308.,126.+(i/2)as f64*44.,294.,format!("{}{}",if self.indicator_target==i{"[x] "}else{""},name),Action::IndicatorTarget(i));}
            }else if self.custom==Some(6){
                for (i,name) in ["Etched","Flat color","Outlined"].iter().enumerate(){add(24.+i as f64*204.,126.,194.,format!("{}{}",if self.text_style==i{"[x] "}else{""},name),Action::TextStyle(i));}
            }
        }else if self.page==0 {
            let entries=super::background::entries();for (i,e)in entries.iter().enumerate().skip(self.background_page*18).take(18){let n=i%18;add(24.+(n%3)as f64*204.,126.+(n/3)as f64*44.,194.,format!("{}{}",if super::background::same_choice(&e.id,&self.background){"[x] "}else{""},e.name),Action::Background(i));}
            if self.background_page>0{add(24.,404.,144.,"Previous".into(),Action::BackgroundPage(self.background_page-1));}if (self.background_page+1)*18<entries.len(){add(482.,404.,144.,"Next".into(),Action::BackgroundPage(self.background_page+1));}
            let edit_y=if super::background::parameter_sliders(&self.background).is_empty(){456.}else{558.};
            if super::background::is_pinwheel(&self.background){add(24.,438.,294.,format!("[{}] Modern style",if self.background=="pinwheel"{"x"}else{" "}),Action::BackgroundModern);add(332.,438.,294.,format!("[{}] Show pinwheel",if super::background::parameters()[0]>0.5{"x"}else{" "}),Action::BackgroundPinwheel);}
            if self.background=="passthrough"{add(24.,edit_y,500.,super::piano_appearance::camera_label(false),Action::Camera(false));}
            if self.background!="plain"&&self.background!="passthrough"{add(24.,edit_y,190.,"Edit shader".into(),Action::EditBackground);add(234.,edit_y,190.,"Reload shader".into(),Action::ReloadBackground);if super::background::source().is_some_and(|s|s.contains("video_at(")){add(444.,456.,182.,"Choose video".into(),Action::Video);}}
        if super::background::source().is_some_and(|code|code.contains("audio_at(")||code.contains("simulation:")){add(24.,506.,294.,"Choose audio file".into(),Action::AudioInput);add(332.,506.,294.,"Use DAW output".into(),Action::OutputInput);}
        }else if self.page==2 {
            add(24.,340.,294.,if self.workspace_step==2{"Thin"}else{"Off"}.into(),Action::WorkspaceChoice(false));
            add(332.,340.,294.,if self.workspace_step==2{"Fixed square"}else{"On"}.into(),Action::WorkspaceChoice(true));
        }else if self.page==3{
            for(i,(_,name))in super::piano_appearance::STYLES.iter().enumerate(){add(24.+(i%3)as f64*204.,132.+(i/3)as f64*44.,194.,format!("{}{}",if super::piano_appearance::style_code()==i{"[x] "}else{""},name),Action::PianoStyle(i));}
            let config=super::piano_appearance::config();let entries=super::piano_appearance::backgrounds();
            for(i,e)in entries.iter().enumerate().skip(self.piano_page*18).take(18){let n=i%18;add(24.+(n%3)as f64*204.,276.+(n/3)as f64*40.,194.,format!("{}{}",if config.background==e.id{"[x] "}else{""},e.name),Action::PianoBackground(i));}
            if super::piano_appearance::passthrough(){add(176.,528.,298.,super::piano_appearance::camera_label(true),Action::Camera(true));}
            if self.piano_page>0{add(24.,528.,144.,"Previous".into(),Action::PianoPage(self.piano_page-1));}if(self.piano_page+1)*18<entries.len(){add(482.,528.,144.,"Next".into(),Action::PianoPage(self.piano_page+1));}
        }else if self.page==4{for(r,label,id)in self.sounds.buttons(){add(r[0],r[1],r[2],label,Action::Sound(id));}}else {add(24.,162.,294.,"Audio basics".into(),Action::Audio);add(332.,162.,294.,"MIDI basics".into(),Action::Midi);}
        for (rect,_,action) in &mut out{if matches!(action,Action::Preset(_)){rect[3]=154.*s;}}
        out
    }
    fn activate(&mut self,a:Action,settings:&mut Settings)->Result<(),String>{
        if self.intro&&matches!(a,Action::Next|Action::Skip){self.intro=false;self.plugins_page=true;return Ok(());}
        if self.plugins_page&&matches!(a,Action::Back){self.plugins_page=false;self.intro=true;return Ok(());}
        if self.plugins_page&&matches!(a,Action::Next|Action::Skip){self.plugins_page=false;return Ok(());}
        match a {
            Action::SystemVst=>super::plugin_discovery::set(!super::plugin_discovery::enabled())?,
            Action::Music=>{self.music=!self.music;self.music_request=Some(self.music);},
            Action::KeepSkip=>return self.keep_and_skip(settings),
            Action::SkipAll=>return self.skip_all(settings),
            Action::NoFuture=>{let value=!self.dont_show_again;let path=settings::preferences_path().ok_or("Settings location is unavailable")?;write_opt_out(&path,value)?;self.dont_show_again=value;return Ok(());},
            Action::Language(i)=>{if let Some(language)=super::localization::languages().get(i){super::localization::set(language["id"].as_str(),None,None,None)?;}},
            Action::LanguagePage(next)=>{self.language_page=if next{(self.language_page+1)%super::localization::languages().len().div_ceil(15)}else{self.language_page.saturating_sub(1)};},
            Action::FeedbackSound(i)=>{settings.toggle_feedback_sound(i)?;},
            Action::Keyboard=>{let c=super::localization::config();super::localization::set_keyboard(!c.keyboard_navigation)?;},
            Action::Reader=>{let c=super::localization::config();super::localization::set(None,Some(!c.screen_reader),None,None)?;},
            Action::Speech=>{let c=super::localization::config();super::localization::set(None,None,Some(!c.spoken_guidance),None)?;},
            Action::BackgroundModern=>{self.background=super::background::modern_pinwheel(self.background!="pinwheel")?;},
            Action::BackgroundPinwheel=>{let mut values=super::background::parameters();values[0]=if values[0]>0.5{0.}else{1.};super::background::set_parameters(values);super::background::save_parameters(&self.background)?;},
            Action::PianoStyle(i)=>super::piano_appearance::preview_style(i),
            Action::Camera(piano)=>super::piano_appearance::cycle_camera(piano),
            Action::PianoBackground(i)=>{if let Some(e)=super::piano_appearance::backgrounds().get(i){super::piano_appearance::preview_background(&e.id)?;}},
            Action::PianoPage(i)=>self.piano_page=i,
            Action::Sound(id)=>{if self.sounds.action(id,settings)?{self.page=5;}},
            Action::Background(i)=>{if let Some(e)=super::background::entries().get(i){settings.choose_background(&e.id)?;self.background=e.id.clone();}},
            Action::BackgroundPage(page)=>self.background_page=page,
            Action::EditBackground=>super::background::edit(&self.background)?,
            Action::ReloadBackground=>settings.choose_background(&self.background)?,
            Action::Video=>super::background::choose_video()?,
            Action::AudioInput=>super::background::choose_audio()?,
            Action::OutputInput=>super::background::use_output_audio()?,
            Action::Skip=>{match self.page{0=>{settings.save_background("plain")?;self.background="plain".into();self.page=1;},1=>{settings.restore_preview()?;settings.onboarding_theme("July")?;self.selection=Some("July".into());self.custom=None;self.page=2;self.workspace_step=0;},2=>self.advance_workspace(true)?,3=>{super::piano_appearance::restore();self.page=4;self.music=false;self.music_request=Some(false);},4=>{if self.sounds.advance(true,settings)?{self.page=5;}},_=>self.finish(None,settings)?,}},
            Action::Next=>{match self.page{0=>{if !super::background::parameter_sliders(&self.background).is_empty(){super::background::save_parameters(&self.background)?;}settings.save_background(&self.background)?;super::piano_appearance::save()?;self.page=1;},1=>{if let Some(step)=self.custom{if step<8{self.custom=Some(step+1);if step+1==1{self.picker.set(self.colors[self.color_target]);}else if step+1==2{self.picker.set(self.panels[self.panel_target].colors[self.gradient_color]);}else if step+1==6{self.picker.set(self.colors[3]);}self.sync_picker();return Ok(());}}self.save_theme(settings)?;self.page=2;self.workspace_step=0;},3=>{super::piano_appearance::save()?;self.page=4;self.music=false;self.music_request=Some(false);},4=>{if self.sounds.advance(false,settings)?{self.page=5;}},_=>self.advance_workspace(false)?,}},
            Action::Back=>{if self.page==2&&self.workspace_step==1{self.origami=self.saved_origami;self.origami_request=Some(self.origami);}if self.page==2&&self.workspace_step==2{super::track_handles::restore();}if self.page==4{if self.sounds.back(settings){return Ok(());}self.sounds.cancel(settings);self.page=3;return Ok(());}if self.page==2&&self.workspace_step>0{self.workspace_step-=1;}else if self.page==1&&self.custom.is_some(){let step=self.custom.unwrap();self.custom=if step>0{Some(step-1)}else{None};}else if self.page>0{self.page-=1;if self.page==2{self.workspace_step=2;}}if self.custom==Some(1){self.picker.set(self.colors[self.color_target]);}else if self.custom==Some(6){self.picker.set(self.colors[3]);}self.workspace_time=0.;self.sync_picker();},
            Action::Preset(i)=>{self.selection=self.presets.get(i).cloned();if let Some(name)=&self.selection{super::cardinal_theme::select(&super::cardinal_theme::root(),name)?;}},
            Action::PresetPage=>{let n=self.presets.len().div_ceil(6).max(1);self.preset_page=(self.preset_page+1)%n;},
            Action::PresetPrevious=>self.preset_page=self.preset_page.saturating_sub(1),
            Action::Custom=>{self.custom=Some(0);self.clip_style=match settings.clip_finish(){"aluminum"=>0,"black-aluminum"=>1,"porcelain-bare"=>3,"classic-tape"=>4,_=>2};self.waveform=match settings.waveform_palette(){"pcm24-rgb"=>0,"rainbow"=>1,"liquid-ink"=>3,_=>2};self.picker.set(self.colors[self.color_target]);},
            Action::ClipStyle(i)=>{self.clip_style=i;if i==2||i==3{self.picker.set(self.clip_color);}},
            Action::Waveform(i)=>self.waveform=i,
            
            Action::IndicatorTarget(i)=>{self.indicator_target=i;self.picker.set(self.indicator_colors[i]);},
            Action::ColorTarget(i)=>{self.color_target=i;self.picker.set(self.colors[i]);},
            Action::StyleTarget(i)=>self.style_target=i,
            Action::Style(i)=>{self.styles[self.style_target]=i;if i<2{for style in &mut self.styles{if *style<2{*style=i;}}}},
            Action::TextStyle(i)=>{self.text_style=i;self.picker.set(self.colors[3]);},
            Action::Gradient=>self.panels[self.panel_target].gradient=!self.panels[self.panel_target].gradient,
            Action::Anchor=>{let p=&mut self.panels[self.panel_target];p.anchors[1]=(p.anchors[1]+1)%5;},
            Action::AnchorStart=>{let p=&mut self.panels[self.panel_target];p.anchors[0]=(p.anchors[0]+1)%5;},
            Action::Panel(i)=>{self.panel_target=i;self.light_target=0;self.picker.set(if self.custom==Some(3){self.panels[i].lights.first().map(|l|l.color).unwrap_or([255,210,174])}else{self.panels[i].colors[self.gradient_color]});},
            Action::GradientColor(i)=>{self.gradient_color=i;self.picker.set(self.panels[self.panel_target].colors[i]);},
            Action::AddLight=>{let p=&mut self.panels[self.panel_target];if p.lights.len()<4{p.lights.push(PaintLight::default());self.light_target=p.lights.len()-1;self.picker.set(p.lights[self.light_target].color);}},
            Action::RemoveLight=>{let p=&mut self.panels[self.panel_target];if self.light_target<p.lights.len(){p.lights.remove(self.light_target);}self.light_target=0;},
            Action::Light(i)=>{self.light_target=i;self.picker.set(self.panels[self.panel_target].lights[i].color);},
            Action::LightAzimuth=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.azimuth=(l.azimuth+15.)%360.;}},
            Action::LightElevation=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.elevation=if l.elevation>=90.{0.}else{l.elevation+15.};}},
            Action::LightScale=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.gobo_scale=if l.gobo_scale>=32.{1.}else{l.gobo_scale+1.};}},
            Action::LightGobo=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.gobo=(l.gobo+1)%4;}},
            Action::LightRotate=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.rotation=(l.rotation+15.)%360.;}},
            Action::LightShape=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.shape=1-l.shape;}},

            Action::WorkspaceChoice(value)=>{if self.workspace_step==0{self.fit=value;}else if self.workspace_step==1{self.origami=if value{1}else{0};self.origami_request=Some(self.origami);}else{super::track_handles::preview(value);}self.restore_preferences=true;},
            Action::Audio=>self.finish(Some(false),settings)?,Action::Midi=>self.finish(Some(true),settings)?,
        }
        if self.page==4{self.sounds.begin(settings);}
        if self.guiding(){settings.preview_custom(self.custom_document(),self.finish_name(),self.palette_name())?;}
        else if matches!(a,Action::Back)&&self.page==1{settings.restore_preview()?;}
        Ok(())
    }
    fn keep_and_skip(&mut self,settings:&mut Settings)->Result<(),String>{
        // Commit the active step as well as preserving every completed step.
        if !self.intro&&!self.plugins_page{match self.page{
            0=>{if !super::background::parameter_sliders(&self.background).is_empty(){super::background::save_parameters(&self.background)?;}settings.save_background(&self.background)?;super::piano_appearance::save()?;},
            1=>self.save_theme(settings)?,
            2=>{super::track_handles::save()?;self.restore_preferences=true;},
            3=>super::piano_appearance::save()?,
            4=>{self.sounds.advance(false,settings)?;settings.clear_sound_choices_preview();},
            _=>{},
        }}
        self.finish(None,settings)?;self.dismiss_all();Ok(())
    }
    fn skip_all(&mut self,settings:&mut Settings)->Result<(),String>{
        // Keep completed choices; discard only the active step's unsaved previews.
        settings.restore_preview()?;self.sounds.cancel(settings);
        super::piano_appearance::restore();super::track_handles::restore();
        self.fit=self.saved_preferences[0];self.follow=self.saved_preferences[1];self.inputs=self.saved_preferences[2];
        self.origami=self.saved_origami;self.origami_request=Some(self.origami);self.restore_preferences=true;
        self.persist(true)?;self.dismiss_all();
        Ok(())
    }
    fn dismiss_all(&mut self){
        self.open=false;self.intro=false;self.plugins_page=false;self.lesson=None;self.selection=None;self.custom=None;
        self.music=false;self.music_request=Some(false);self.captured=None;self.down=false;
    }
    fn finish(&mut self,lesson:Option<bool>,settings:&mut Settings)->Result<(),String>{
        if let Some(selected)=self.selection.as_deref(){
            if self.custom.is_some()&&std::path::Path::new(selected).is_absolute(){
                // Extend the saved snapshot, never reconstruct panel styles from a later wizard step.
                let mut theme=super::cardinal_theme::load_choice(&super::cardinal_theme::root(),selected)?;
                theme.document["workspace_background"]=json!(super::background::selected());
                theme.document["background_parameters"]=json!(super::background::parameters());
                theme.document["piano_appearance"]=serde_json::to_value(super::piano_appearance::config()).map_err(|e|e.to_string())?;
                let path=std::path::Path::new(selected);let temp=path.with_extension("json.tmp");theme.save_copy(&temp)?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;
            }
            settings.onboarding_theme(selected)?;
        }
        self.persist(true)?;self.open=false;self.lesson=lesson;self.music=false;self.music_request=Some(false);Ok(())
    }
    pub fn preview_error(&mut self,e:String){self.selection=Some(super::cardinal_theme::label(&super::cardinal_theme::root()));self.notice=Some(e);}
    pub fn sound_error(&mut self,e:String){if self.open&&self.page==4{self.sounds.notice=Some(e);}}
    pub fn presentation_music(&self)->bool{self.open&&self.music}
    pub fn music_error(&mut self,e:String){self.music=false;self.notice=Some(e);}
    pub fn soundtrack_command(&mut self,audio:&Value,visible:bool)->Option<bool>{
        // Native audio starts after the first DAW frame and permission flow.
        // Keep autoplay pending until a real transport is available.
        if self.music_request==Some(false){self.music_request=None;return Some(false);}
        if !visible||!self.open||!self.music||!audio["transport"].is_object(){return None;}
        let preview=&audio["browser_preview"];
        let ended=preview["length_frames"].as_u64().is_some_and(|n|n>0&&preview["position_frame"].as_u64().unwrap_or(0)>=n);
        let idle=preview["path"].is_null()&&preview["loading"]!=true&&preview["playing"]!=true;
        if self.music_request==Some(true)||ended||idle{self.music_request=None;return Some(true);}
        None
    }
    fn sync_picker(&mut self){match self.custom{Some(1)=>self.picker.set(self.colors[self.color_target]),Some(2)=>self.picker.set(self.panels[self.panel_target].colors[self.gradient_color]),Some(3)=>{if let Some(l)=self.panels[self.panel_target].lights.get(self.light_target){self.picker.set(l.color);}},Some(4)=>self.picker.set(self.clip_color),Some(6)=>self.picker.set(self.colors[3]),Some(7)=>self.picker.set(self.indicator_colors[self.indicator_target]),_=>{}}}
    fn picker_rect(&self,x:f64,y:f64,s:f64)->[f64;4]{let (top,height)=match self.custom{Some(2)=>(262.,112.),Some(3)=>(262.,96.),Some(4)=>(390.,112.),Some(7)=>(228.,134.),_=>(180.,134.)};[x+24.*s,y+top*s,602.*s,height*s]}
    fn picker_enabled(&self)->bool{match self.custom{Some(1|7)=>true,Some(2)=>(2..5).contains(&self.styles[self.panel_target])&&self.panels[self.panel_target].gradient,Some(3)=>(2..5).contains(&self.styles[self.panel_target])&&self.light_target<self.panels[self.panel_target].lights.len(),Some(4)=>self.clip_style==2,Some(6)=>self.text_style>0,_=>false}}
    pub fn guard_input(&mut self,raw:&Value,view:Viewport,settings:&mut Settings)->Option<Value>{
        if !self.open {self.down=false;self.captured=None;return None;}
        if self.page==4{self.sounds.begin(settings);self.sounds.poll(settings);if self.sounds.input(raw,view,settings){self.captured=None;self.down=false;let mut guarded=raw.clone();guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true});return Some(guarded);}}
        let focused=raw["editor"]["focused"]!=false&&raw["editor"]["transport_pointer_cancelled"]!=true;
        let mut samples:Vec<_>=raw["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16).filter_map(|e|Some((e["left"].as_bool()?,serde_json::from_value::<[f64;2]>(e["pointer"].clone()).ok()?))).collect();
        let input=super::piano_roll_scene::input(&raw["editor"]);
        samples.push((input.left,input.pointer.unwrap_or([f64::NAN;2])));
        let mut owns=!self.guiding()||self.view_hint().is_some_and(|h|h.piano)||self.captured.is_some();
        for (down,p) in samples {
            owns|=inside(self.geometry(view).0,p);
            if !focused{self.captured=None;self.picker.cancel();self.slider=None;self.background_slider=None;self.down=down;continue;}
            let ([x,y,_,_],scale)=self.geometry(view);
            if self.page==0&&!self.intro&&!self.plugins_page{
                let top=if super::background::is_pinwheel(&self.background){482.}else{444.};
                if down&&!self.down{self.background_slider=super::background::parameter_sliders(&self.background).iter().enumerate().find(|(row,_)|inside([x+160.*scale,y+(top+*row as f64*34.)*scale,466.*scale,24.*scale],p)).map(|(_,v)|v.0);}
                if down{if let Some(index)=self.background_slider{let mut values=super::background::parameters();values[index]=((p[0]-x-160.*scale)/(466.*scale)).clamp(0.,1.)as f32;super::background::set_parameters(values);owns=true;}}
                else if self.background_slider.take().is_some(){if let Err(e)=super::background::save_parameters(&self.background){self.notice=Some(e);}}
            }
            if self.guiding()&&self.picker_enabled(){
                let target=if self.custom==Some(6){3}else{self.color_target};
                if let Some(color)=self.picker.input(p,down,down&&!self.down,self.picker_rect(x,y,scale)){
                    match self.custom{Some(7)=>self.indicator_colors[self.indicator_target]=color,Some(2)=>self.panels[self.panel_target].colors[self.gradient_color]=color,Some(3)=>self.panels[self.panel_target].lights[self.light_target].color=color,Some(4)=>self.clip_color=color,_=>{self.colors[target]=color;if target==0{for p in &mut self.panels{p.colors[0]=color;}}}}owns=true;
                    if let Err(e)=settings.preview_custom(self.custom_document(),self.finish_name(),self.palette_name()){self.notice=Some(e);}
                }
            }
            if self.guiding()&&(2..5).contains(&self.styles[self.panel_target])&&matches!(self.custom,Some(2|3)){
                let count=if self.custom==Some(2){4}else if self.light_target<self.panels[self.panel_target].lights.len(){5}else{0};let top=if self.custom==Some(2){424.}else{404.};
                if down&&!self.down{self.slider=(0..count).find(|i|inside([x+210.*scale,y+(top+*i as f64*32.)*scale,416.*scale,24.*scale],p));}
                if down{if let Some(i)=self.slider{let v=((p[0]-x-210.*scale)/(416.*scale)).clamp(0.,1.);if self.custom==Some(2){self.panels[self.panel_target].effects[i]=v;}else{let l=&mut self.panels[self.panel_target].lights[self.light_target];match i{0|1=>l.position[i]=v,2|3=>l.size[i-2]=v.max(0.03),_=>l.strength=v}}owns=true;if let Err(e)=settings.preview_custom(self.custom_document(),self.finish_name(),self.palette_name()){self.notice=Some(e);}}}else{self.slider=None;}
            }
            let hit=self.buttons(view).into_iter().find(|(r,_,_)|inside(*r,p)).map(|(_,_,a)|a);
            if down&&!self.down{self.captured=hit;}
            if !down&&self.down {if let Some(a)=self.captured.take().filter(|a|Some(*a)==hit){self.notice=None;if let Err(e)=self.activate(a,settings){self.notice=Some(e);}}}
            self.down=down;if !self.open{break;}
        }
        if !owns{return None;}
        // Card ownership includes the release; guided customization leaves the DAW interactive.
        let mut guarded=raw.clone();guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true});guarded["keys"]=json!([false,false,false,false,false]);Some(guarded)
    }
    pub fn surface(&self,view:Viewport,settings:&Settings,target:Rect)->Value{
        if !self.open{return Value::Null;}if self.page==4&&self.sounds.picker_open(){return self.sounds.picker_surface(view);}let ([x,y,w,h],s)=self.geometry(view);
        let mut faces=Vec::new();
        if self.view_hint().is_some_and(|h|h.dim){
            let [tx,ty,tw,th]=target;let x0=tx.clamp(0.,view.width);let y0=ty.clamp(0.,view.height);let x1=(tx+tw).clamp(x0,view.width);let y1=(ty+th).clamp(y0,view.height);
            let alpha=0.62*(self.stage_age/0.35).clamp(0.,1.);
            for r in [[0.,0.,view.width,y0],[0.,y1,view.width,view.height-y1],[0.,y0,x0,y1-y0],[x1,y0,view.width-x1,y1-y0]]{if r[2]>0.&&r[3]>0.{faces.push(json!({"rect":r,"color":[0,0,0],"alpha":alpha,"radius":0.}));}}
        }
        faces.push(json!({"rect":[x,y,w,h],"color":[35,55,67],"alpha":0.72,"radius":12.}));
        let mut labels=Vec::new();let mut extra_labels=Vec::new();let mut images=Vec::new();let mut artwork=Vec::new();
        let mut text=|a:f64,b:f64,width:f64,t:&str,size:f64,color:[u8;3]|labels.push(json!({"rect":[x+a*s,y+b*s,width*s,30.*s],"text":super::plugin_surface::label_text(t,1024),"size":size*s,"color":color,"center":false}));
        if self.plugins_page {
            text(24.,18.,602.,"Plug-in discovery",22.,[238,241,242]);
            text(24.,88.,602.,"Would you like Mirror to scan your system VST folders?",16.,[218,231,239]);
            text(24.,230.,602.,"Off by default. Your Mirror library and enabled mods remain available.",13.,[218,231,239]);
            text(24.,274.,602.,"You can change this in Settings. Turning it off requires a restart to unload discovered plug-ins.",13.,[218,231,239]);
            if let Some(e)=&self.notice{text(24.,332.,602.,e,12.,[255,173,158]);}
            let mut accessibility=vec![];
            for(i,(r,title,_))in self.buttons(view).into_iter().enumerate(){faces.push(json!({"rect":r,"color":[55,76,89],"alpha":0.9,"radius":6.}));labels.push(json!({"rect":r,"text":title,"size":13.*s,"color":[244,237,229],"center":true}));accessibility.push(super::localization::button(format!("plugins-{i}"),title,r));}
            return json!({"clip":[0.,0.,view.width,view.height],"frosted_glass":[[x,y,w,h]],"browser_faces":faces,"labels":labels,"accessibility":accessibility});
        }
        if self.intro {
            text(24.,18.,602.,"Language & accessibility",22.,[238,241,242]);
            text(24.,64.,602.,"Control-Tab navigates when Keyboard navigation is on. Point at controls for spoken labels.",12.,[218,231,239]);
            text(24.,104.,602.,"Language",14.,[238,241,242]);
            text(24.,580.,602.,"Some text is still in English.",12.,[238,241,242]);
            let mut accessibility=vec![];
            for(i,(r,title,_))in self.buttons(view).into_iter().enumerate(){faces.push(json!({"rect":r,"color":[55,76,89],"alpha":0.9,"radius":6.}));labels.push(json!({"rect":r,"text":title,"size":13.*s,"color":[244,237,229],"center":true}));accessibility.push(super::localization::button(format!("intro-{i}"),title,r));}
            return json!({"clip":[0.,0.,view.width,view.height],"frosted_glass":[[x,y,w,h]],"browser_faces":faces,"labels":labels,"accessibility":accessibility});
        }
        text(24.,18.,602.,&format!("WELCOME TO WORMWOOD   /   {} of 6",self.page+1),13.,[201,162,172]);
        let (title,desc)=match (self.page,self.custom){
            (1,None)=>("Make this space yours","Choose a theme, or build one. Skip keeps the default Ruby."),
            (1,Some(1))=>("2. Mix your palette","Watch the DAW change as you mix colors. Try the controls around you."),
            (1,Some(0))=>("1. Shape your workspace","Choose a style per panel or for buttons. Try silver or black brushed aluminum."),
            (1,Some(3))=>("4. Paint your panel lights","Add colored light shapes to each 2D panel. Drag to set their position and size."),
            (1,Some(4))=>("5. Choose your clip material","Watch your timeline change. Click a material, then try your clips."),
            (1,Some(5))=>("6. Color your waveforms","Compare the real recording below and watch your audio clips update."),
            (1,Some(2))=>("3. Tune each panel","Pick a panel, enable its gradient if wanted, then choose its colors and anchors."),
            (1,Some(6))=>("7. Choose your lettering","Etched uses the gem. Flat and outlined text use your chosen color."),
            (1,Some(7))=>("8. Indicators and holograms","Choose each color separately. The playhead and holograms update live."),
            (1,Some(_))=>("9. Try your workspace","Move panels, inspect your clips, then save your theme to keep it in Settings."),
            (0,_)=>("Choose your background","Preview Plain, Passthrough, or an editable custom shader. Continue keeps it."),
            (3,_)=>("Shape your piano roll","Choose note styles and a piano background independently of the main workspace."),
            (4,_)=>("Make the workstation sound right","Choose each sound independently. Preview the action, keep it quiet, or make your own."),
            (2,_)=>match self.workspace_step{
                0=>("1. Fit Timeline","Keep clips visible between panels as you open and close them."),
                1=>("2. Origami panels","Let panels share corners and adapt as you open and close them."),
                _=>("3. Track handles","Thin handles follow track height. Squares stay fixed while you resize the track."),
            },
            _=>("Learn by making something","Choose a hands-on lesson in your current project, or skip for now."),
        };
        text(24.,48.,602.,title,25.,[246,234,225]);text(24.,88.,602.,desc,13.,[204,211,219]);
        if self.guiding(){
            if self.picker_enabled(){faces.extend(self.picker.draw(self.picker_rect(x,y,s)));}
            if self.custom==Some(6)&&self.text_style==0{text(24.,210.,602.,"Etched lettering keeps the original baked gem appearance.",14.,[220,232,240]);}
            if matches!(self.custom,Some(2|3)){
                if !(2..5).contains(&self.styles[self.panel_target]){text(24.,240.,602.,"Choose Classic, Modern or Pill to edit gradients and colored lights. Metal keeps its baked finish.",14.,[220,232,240]);}
                else{let panel=&self.panels[self.panel_target];let names:&[&str]=if self.custom==Some(2){&["Gradient warp","Grain","Specular","Gloss"]}else if self.light_target<panel.lights.len(){&["Position X","Position Y","Width","Height","Brightness"]}else{&[]};let top=if self.custom==Some(2){424.}else{404.};
                    for(i,name)in names.iter().enumerate(){let value=if self.custom==Some(2){panel.effects[i]}else{let l=&panel.lights[self.light_target];match i{0|1=>l.position[i],2|3=>l.size[i-2],_=>l.strength}};text(24.,top+i as f64*32.,180.,name,13.,[225,236,241]);let r=[x+210.*s,y+(top+i as f64*32.)*s,416.*s,24.*s];faces.push(json!({"rect":r,"color":[48,73,89],"alpha":1.0,"radius":6.}));faces.push(json!({"rect":[r[0],r[1],r[2]*value,r[3]],"color":[126,189,210],"alpha":1.0,"radius":6.}));}
                }
            }
            if matches!(self.custom,Some(4|5)){
                let count=if self.custom==Some(5){4}else{5};
                for i in 0..count{
                    let finish=if self.custom==Some(4){["aluminum","black-aluminum","porcelain","porcelain-bare","classic-tape"][i]}else{self.finish_name()};
                    let palette=if self.custom==Some(5){["pcm24-rgb","rainbow","cardinal","liquid-ink"][i]}else{self.palette_name()};
                    let (xx,yy,ww)=if count==4{(24.+(i%2)as f64*308.,218.+(i/2)as f64*64.,294.)}else{(24.+(i%3)as f64*204.,220.+(i/3)as f64*64.,194.)};
                    artwork.push(settings.clip_preview([x+xx*s,y+yy*s,ww*s,60.*s],finish,palette));
                }
            }
            if self.custom==Some(8){text(24.,150.,602.,"Your changes are live. Try the DAW, then Save theme & continue.",16.,[230,240,244]);}
        }
        if self.page==3{text(24.,236.,602.,"PIANO BACKGROUND",14.,[225,236,241]);text(24.,570.,602.,"Your timeline keeps its own background and clip appearance.",14.,[205,222,230]);}
        if self.page==4{for(r,label)in self.sounds.labels(){text(r[0],r[1],r[2],&label,13.,[219,231,238]);}let (demo,caption)=self.sounds.illustration([x,y],s);faces.extend(demo);extra_labels.extend(caption);}
        if self.page==0{
            let top=if super::background::is_pinwheel(&self.background){482.}else{444.};let values=super::background::parameters();
            for(row,(index,name))in super::background::parameter_sliders(&self.background).iter().enumerate(){let yy=top+row as f64*34.;text(24.,yy,130.,name,13.,[225,236,241]);let r=[x+160.*s,y+yy*s,466.*s,24.*s];faces.push(json!({"rect":r,"color":[48,73,89],"alpha":1.0,"radius":6.}));faces.push(json!({"rect":[r[0],r[1],r[2]*values[*index]as f64,r[3]],"color":[126,189,210],"alpha":1.0,"radius":6.}));}
        }
        if self.page==2&&self.workspace_step<3{
            text(24.,114.,602.,"RUBY WORKSPACE  /  OFF AND ON",11.,[186,210,224]);
            let caption=match self.workspace_step{
                0=>"Watch the panels open. On keeps the timeline inside the available space.",
                1=>"On lets panels stretch into free corners. Off keeps their fixed layout.",
                _=>"Resize a track: the square stays the same size, and the timeline makes room for it.",
            };
            text(24.,298.,602.,caption,12.,[218,231,239]);
            text(24.,380.,602.,&format!("Preference {} of 3 · choose, continue, or skip this setting",self.workspace_step+1),12.,[186,210,224]);
        }
        if self.page==5{text(24.,224.,602.,"Audio: import, move, mix and listen. MIDI: draw and edit notes.",14.,[219,224,230]);text(24.,262.,602.,"Every lesson step can be skipped. Your project stays yours.",14.,[219,224,230]);text(24.,300.,602.,"Open LEARN on right-panel page 2 to revisit setup and lessons.",13.,[186,197,209]);}
        if self.choosing_theme(){text(332.,494.,294.,&format!("Page {} of {}",self.preset_page+1,self.presets.len().div_ceil(6).max(1)),11.,[186,197,209]);}
        if self.page!=2{text(24.,if self.choosing_theme(){520.}else{380.},300.,"Komiku - Morning's chill / Cardinal",11.,[186,197,209]);}
        for (r,t,action) in self.buttons(view){
            let selected=match action{Action::Preset(i)=>self.presets.get(i).is_some_and(|name|name==self.selection.as_deref().unwrap_or(super::cardinal_theme::DEFAULT_THEME)),Action::WorkspaceChoice(value)=>value==self.workspace_choice(),_=>false};
            faces.push(json!({"rect":r,"color":if selected{[101,159,180]}else{[62,86,99]},"alpha":0.55,"radius":4.}));
            let mut label_rect=[r[0]+7.*s,r[1]+7.*s,r[2]-14.*s,r[3]];
            let card=matches!(action,Action::Preset(_));
            if let Action::Preset(i)=action{
                label_rect[3]=30.*s;
                let preview=[r[0]+8.*s,r[1]+40.*s,r[2]-16.*s,r[3]-48.*s];
                if let Some(png)=self.presets.get(i).and_then(|name|self.theme_thumbnails.get(name)){
                    images.push(json!({"rect":preview,"png":png}));
                }else{labels.push(json!({"rect":preview,"text":"Preview unavailable","size":12.*s,"color":[204,211,219],"center":true}));}
            }
            labels.push(json!({"rect":label_rect,"text":t,"size":if card{11.*s}else{13.*s},"color":[244,237,229],"center":card}));
        }
        if self.guiding(){
            let [tx,ty,tw,th]=target;
            for r in [[tx,ty,tw,2.],[tx,ty+th-2.,tw,2.],[tx,ty,2.,th],[tx+tw-2.,ty,2.,th]]{faces.push(json!({"rect":r,"color":[153,218,240],"alpha":0.72,"radius":1.}));}
            let px=(x+w+20.).min(view.width-220.).max(0.);let pw=(view.width-px-20.).clamp(1.,440.);
            artwork.push(settings.clip_preview([px,view.height*0.48,pw,100.],self.finish_name(),self.palette_name()));
            labels.push(json!({"rect":[px,view.height*0.48-30.,pw,26.],"text":if settings.preview_ready(){"Live clip · actual soundtrack waveform"}else{"Loading soundtrack waveform..."},"size":12.,"color":[224,242,249],"center":false}));
        }
        if let Some(e)=&self.notice{labels.push(json!({"rect":[x+24.*s,y+(if self.choosing_theme(){548.}else{408.})*s,602.*s,18.*s],"text":super::plugin_surface::label_text(e,1024),"size":11.*s,"color":[255,173,158],"center":false}));}
        let demo=if self.page==2&&self.workspace_step<3{self.theme_thumbnails.get("July").map(|png|json!({"rect":[x+24.*s,y+140.*s,602.*s,152.*s],"png":png,"option":if self.workspace_step==0{0}else if self.workspace_step==1{1}else{3},"seconds":self.workspace_time,"selected":self.workspace_choice()}))}else{None};
        labels.extend(extra_labels);
        let mut accessibility=self.buttons(view).iter().enumerate().map(|(i,(r,t,_))|super::localization::button(format!("onboarding-{i}"),t,*r)).collect::<Vec<_>>();
        if self.guiding()&&self.picker_enabled(){accessibility.extend(self.picker.accessibility(self.picker_rect(x,y,s)));}
        if self.page==0{let top=if super::background::is_pinwheel(&self.background){482.}else{444.};for(row,(index,name))in super::background::parameter_sliders(&self.background).iter().enumerate(){accessibility.push(super::localization::slider(format!("background-{index}"),name,[x+160.*s,y+(top+row as f64*34.)*s,466.*s,24.*s],super::background::parameters()[*index]as f64,true));}}
        json!({"clip":[0.,0.,view.width,view.height],"frosted_glass":[[x,y,w,h]],"browser_faces":faces,"labels":labels,"preview_images":images,"preview_artwork":artwork,"workspace_demo":demo,"accessibility":accessibility})
    }
}

// Completion records tutorial history; only the explicit checkbox disables future worlds.
fn show_for_world(value:&Value)->bool{value["onboarding_skip_new_worlds"]!=true}
fn write_opt_out(path:&std::path::Path,disabled:bool)->Result<(),String>{
 let mut value=match std::fs::read(path){Ok(bytes)=>serde_json::from_slice::<Value>(&bytes).map_err(|e|e.to_string())?,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>json!({"version":2}),Err(e)=>return Err(e.to_string())};
 if !value.is_object(){return Err("Settings must contain an object".into());}
 value["onboarding_skip_new_worlds"]=json!(disabled);
 std::fs::create_dir_all(path.parent().ok_or("Missing settings directory")?).map_err(|e|e.to_string())?;
 let temp=path.with_extension(format!("onboarding-choice.{}.tmp",crate::platform_runtime::process_id()));
 std::fs::write(&temp,serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
 std::fs::rename(temp,path).map_err(|e|e.to_string())
}

#[cfg(test)]
mod new_world_onboarding_tests {
 use super::*;
 fn view()->Viewport{Viewport{width:1280.,height:900.,canvas_scale:1.}}
 #[test]
 #[ignore="Run with an isolated WORMWOOD_SETTINGS_PATH"]
 fn keep_changes_skip_preserves_completed_steps(){
  let path=settings::preferences_path().unwrap();assert!(path.starts_with(std::env::temp_dir())||path.starts_with("/tmp"));
  std::fs::create_dir_all(path.parent().unwrap()).unwrap();
  let original=json!({"version":2,"theme":"Incandescent Stage","background":"pinwheel","untouched":{"value":7}});
  std::fs::write(&path,serde_json::to_vec(&original).unwrap()).unwrap();
  let mut guide=Onboarding::default();guide.loaded=true;guide.open=true;guide.music=true;guide.page=5;
  guide.saved_preferences=[true,false,false];guide.fit=false;guide.follow=true;guide.inputs=true;guide.origami=2;
  let mut settings=Settings::default();guide.keep_and_skip(&mut settings).unwrap();
  let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
  assert_eq!(saved["theme"],original["theme"]);assert_eq!(saved["background"],original["background"]);assert_eq!(saved["untouched"],original["untouched"]);
  assert_eq!(saved["onboarding_preferences"]["fit_timeline"],false);assert_eq!(saved["onboarding_preferences"]["follow_playhead"],true);
  assert!(!guide.open);assert!(!guide.music);assert!(guide.lesson.is_none());
  std::fs::remove_file(path).unwrap();
 }
 #[test]fn plugin_choice_is_a_separate_onboarding_step(){let mut guide=Onboarding::default();guide.open=true;guide.intro=true;let mut settings=Settings::default();guide.activate(Action::Next,&mut settings).unwrap();assert!(!guide.intro&&guide.plugins_page);let buttons=guide.buttons(view());assert!(buttons.iter().any(|(_,_,a)|matches!(a,Action::SystemVst)));guide.activate(Action::Next,&mut settings).unwrap();assert!(!guide.plugins_page);assert_eq!(guide.page,0);}
 #[test]fn song_toggle_is_independent_of_cue_choices(){
  let mut guide=Onboarding::default();guide.open=true;guide.music=true;
  let mut settings=Settings::default();let before=settings.sound_choices();
  guide.activate(Action::Music,&mut settings).unwrap();assert!(!guide.presentation_music());assert_eq!(guide.music_request,Some(false));
  guide.activate(Action::Music,&mut settings).unwrap();assert!(guide.presentation_music());assert_eq!(guide.music_request,Some(true));
  for(a,b)in before.iter().zip(settings.sound_choices()){assert_eq!(a.muted,b.muted);assert_eq!(a.volume,b.volume);}
 }
 #[test]fn completed_onboarding_repeats_until_explicitly_disabled(){
  assert!(show_for_world(&Value::Null));assert!(show_for_world(&json!({"onboarding_version":1})));
  assert!(!show_for_world(&json!({"onboarding_version":1,"onboarding_skip_new_worlds":true})));
  assert!(show_for_world(&json!({"onboarding_skip_new_worlds":false})));
 }
 #[test]fn skip_all_and_opt_out_are_available_on_every_step_and_fit_the_card(){
  let mut guide=Onboarding::default();guide.open=true;
  for intro in [false,true]{guide.intro=intro;for page in 0..6{guide.page=page;
   let card=guide.geometry(view()).0;let buttons=guide.buttons(view());
   for action in [Action::SkipAll,Action::NoFuture,Action::KeepSkip,Action::Music]{let (rect,_,_)=buttons.iter().find(|(_,_,a)|*a==action).expect("Missing global onboarding control");assert!(inside(card,[rect[0],rect[1]]));assert!(rect[0]+rect[2]<=card[0]+card[2]+0.01);assert!(rect[1]+rect[3]<=card[1]+card[3]+0.01);}
  }}
 }
 #[test]fn opt_out_round_trip_preserves_theme_and_does_not_commit_wizard_preferences(){
  let folder=std::env::temp_dir().join(format!("mirror-onboarding-choice-{}",crate::platform_runtime::process_id()));std::fs::create_dir_all(&folder).unwrap();let path=folder.join("settings.json");
  let original=json!({"version":2,"theme":"Incandescent Stage","background":"plain","onboarding_version":1,"onboarding_preferences":{"fit_timeline":false},"untouched":{"value":7}});
  std::fs::write(&path,serde_json::to_vec(&original).unwrap()).unwrap();
  for disabled in [true,false]{write_opt_out(&path,disabled).unwrap();let mut loaded:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();assert_eq!(show_for_world(&loaded),!disabled);loaded.as_object_mut().unwrap().remove("onboarding_skip_new_worlds");assert_eq!(loaded,original);}
  std::fs::remove_file(path).unwrap();std::fs::remove_dir(folder).unwrap();
 }
 #[test]fn skip_all_closes_every_stage_stops_music_and_does_not_opt_out_implicitly(){
  for page in 0..6 {let mut guide=Onboarding::default();guide.loaded=true;guide.open=true;guide.intro=true;guide.page=page;guide.music=true;guide.lesson=Some(true);guide.dismiss_all();
   assert!(!guide.open);assert_eq!(guide.music_request,Some(false));assert!(guide.lesson.is_none());assert!(!guide.dont_show_again);assert!(guide.view_hint().is_none());
   guide.load();assert!(!guide.open,"Re-entering the DAW in this world must not restart setup");
  }
 }
 #[test]
 #[ignore="Run alone with an isolated WORMWOOD_SETTINGS_PATH (shared theme renderer)"]
 fn onboarding_starts_with_july_once_and_respects_opt_out() {
     let path = settings::preferences_path().unwrap();
     assert!(path.starts_with(std::env::temp_dir()) && !path.exists());
     let root = super::super::cardinal_theme::root();
     let current = || super::super::cardinal_theme::label(&root);
     let mut prefs = Settings::default();
     prefs.load();
     prefs.onboarding_theme("January").unwrap();
     let mut old:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
     old["onboarding_preferences"]=json!({"fit_timeline":false,"follow_playhead":true,"input_monitoring":true,"origami_mode":0});
     std::fs::write(&path,serde_json::to_vec(&old).unwrap()).unwrap();
     let saved = std::fs::read(&path).unwrap();
     let mut guide = Onboarding::default();
     assert!(guide.start_if_needed(&mut prefs));
     assert_eq!(guide.saved_preferences,[true,false,false]);
     assert_eq!(guide.origami_request,Some(2));
     assert!(std::mem::take(&mut guide.reset_workspace));
     guide.fit=false;
     assert!(!guide.start_if_needed(&mut prefs));
     assert!(!guide.fit && !guide.reset_workspace);
     assert_eq!(current(), "July");
     assert_eq!(std::fs::read(&path).unwrap(), saved);
     guide.intro = false;
     guide.page = 1;
     let january = guide.presets.iter().position(|s| s == "January").unwrap();
     guide.activate(Action::Preset(january), &mut prefs).unwrap();
     assert!(!guide.start_if_needed(&mut prefs));
     assert_eq!(current(), "January");
     guide.activate(Action::Next, &mut prefs).unwrap();
     guide.dismiss_all();
     assert!(!guide.start_if_needed(&mut prefs));
     assert_eq!(current(), "January");
     write_opt_out(&path, true).unwrap();
     let mut skipped = Onboarding::default();
     assert!(!skipped.start_if_needed(&mut prefs));
     assert_eq!(current(), "January");
     assert!(!skipped.reset_workspace);
     assert!(!skipped.fit);
     super::super::panel_pages::preset(2);
     super::super::panel_pages::onboarding_defaults();
     let pages = super::super::panel_pages::config();
     assert_eq!(pages.active,[0,1,6,8]);
     assert_eq!(pages.hidden,[false;4]);
     skipped.reopen(&mut prefs);
     assert!(skipped.fit && skipped.reset_workspace);
     assert_eq!(current(), "July");
     assert!(skipped.dont_show_again);
     write_opt_out(&path, false).unwrap();
     prefs.onboarding_theme("January").unwrap();
     assert!(Onboarding::default().start_if_needed(&mut prefs));
     assert_eq!(current(), "July");
 }
 #[test]fn manual_redo_remains_available_with_automatic_onboarding_disabled(){
  let mut guide=Onboarding::default();guide.loaded=true;guide.dont_show_again=true;
  guide.reopen(&mut Settings::default());assert!(guide.open&&guide.intro&&guide.dont_show_again);assert_eq!(guide.page,0);
 }
}
