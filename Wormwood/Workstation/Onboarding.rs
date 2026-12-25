//! First-run setup. Persistent preferences and theme files are written on the
//! control thread; the card uses the existing inexpensive UIOnly surface.
use super::{panel_layout::Viewport, settings::{self,Settings}};
use serde_json::{json,Value};
#[path="OnboardingTheme.rs"]
mod theme;
use theme::{GEOMETRIES, MATERIALS, TARGETS, LAST_STEP};
type Rect=[f64;4];
#[derive(Clone,Copy,PartialEq)]
enum Action { SystemVst, Language(usize),LanguagePage(bool),Reader,Speech,Keyboard,FeedbackSound(usize), BackgroundModern, BackgroundPinwheel, PianoStyle(usize),Camera(bool),PianoBackground(usize),PianoPage(usize), Sound(usize), Background(usize),BackgroundPage(usize),EditBackground,ReloadBackground,Video,AudioInput,OutputInput, Next, Skip, SkipAll, KeepSkip, Music, NoFuture, Back, Preset(usize), PresetPage, PresetPrevious, Custom, ClipStyle(usize), Waveform(usize), ColorTarget(usize),  StyleTarget(usize), Geometry(usize), Material(usize), Bank(bool), ThemeStep(usize), CopyPanels, TextStyle(usize), Gradient, Anchor, AnchorStart, Panel(usize), GradientColor(usize), AddLight, RemoveLight, Light(usize), LightShape, LightGobo, LightRotate, LightAzimuth, LightElevation, LightScale, ThinHandles(bool), Audio, Midi }

#[derive(Clone)]
struct PaintLight { color:[u8;3],position:[f64;2],size:[f64;2],strength:f64,shape:usize,gobo:usize,rotation:f64,azimuth:f64,elevation:f64,gobo_scale:f64 }
impl Default for PaintLight{fn default()->Self{Self{color:[255,210,174],position:[0.5,0.3],size:[0.55,0.55],strength:0.6,shape:0,gobo:0,rotation:0.,azimuth:315.,elevation:45.,gobo_scale:8.}}}
#[derive(Clone)]
struct PanelLook{gradient:bool,anchors:[usize;2],colors:[[u8;3];2],effects:[f64;4],lights:Vec<PaintLight>}
impl Default for PanelLook{fn default()->Self{Self{gradient:false,anchors:[0,3],colors:[[185,35,61],[239,236,222]],effects:[0.35,0.,0.,0.],lights:Vec::new()}}}

#[derive(Default)]
pub(crate) struct Onboarding {
    scan_choice:Option<bool>,plugins_page:bool,intro:bool,language_page:usize,
    dont_show_again:bool,
    theme_only:bool,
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
    indicator_colors:[[u8;3];4],
    selection:Option<String>, colors:[[u8;3];4], clip_color:[u8;3], color_target:usize, geometry_choice:[usize;8], material_choice:[usize;8], candy:bool, style_target:usize, panels:[PanelLook;4],panel_target:usize,gradient_color:usize,light_target:usize,
    picker:super::theme_picker::Picker, text_style:usize, slider:Option<usize>,
    pub reset_workspace:bool, pub fit:bool, pub follow:bool, pub inputs:bool, pub restore_preferences:bool,
    saved_preferences:[bool;3],
    origami:usize,saved_origami:usize,pub origami_request:Option<usize>,
    thin_handles:bool,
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
    pub(crate) fn started(&self)->bool{self.loaded}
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
        self.background="passthrough".into();
        settings.enable_camera_passthrough();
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
        self.colors=[[185,35,61],[12,29,34],[239,236,222],[239,236,222]];self.picker.set(self.colors[0]);self.text_style=1;self.fit=true;
        let value=settings::preferences_path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        self.dont_show_again=value["onboarding_skip_new_worlds"]==true;
        self.open=show_for_world(&value);self.intro=self.open;
        self.background=value["background"].as_str().unwrap_or("passthrough").into();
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
    pub fn open_theme_builder(&mut self,settings:&mut Settings){
        *self=Self::default();
        self.load();
        self.open=true;
        self.intro=false;
        self.page=1;
        self.theme_only=true;
        self.music=false;
        self.music_request=None;
        self.restore_preferences=false;
        self.origami_request=None;
        self.background=super::background::selected();
        if let Err(error)=self.activate(Action::Custom,settings){self.notice=Some(error);}
    }
    pub fn reopen(&mut self,settings:&mut Settings){
        if let Err(e)=settings::session::restart(settings){self.preview_error(e);return;}
        *self=Self::default();self.load();
        self.plugins_page=false;self.intro=true;self.language_page=0;self.open=true;self.music=true;self.music_request=Some(true);self.page=0;self.background=super::background::selected();self.background_page=0;self.custom=None;self.selection=None;self.notice=None;self.captured=None;self.sounds=Default::default();self.start_defaults(settings);}
    pub fn view_hint(&self)->Option<super::onboarding_stage::Hint>{
        use super::{onboarding_stage::Hint,panel_motion::Edge};
        if !self.open{return None;}
        let mut hint=Hint{key:[self.page,self.custom.unwrap_or(99),self.style_target,self.panel_target],panels:[true;4],panel:None,page:None,piano:self.page==2,dim:false};
        if self.custom==Some(4){hint.key[2]=self.color_target;hint.piano=self.color_target==1;}
        if self.page==0||hint.piano{hint.panels=[false;4];}
        if self.intro||self.plugins_page{hint.panels=[false;4];return Some(hint);}
        if self.guiding(){hint.panel=self.guide_panel();
            match self.custom{Some(0) if self.style_target==4=>hint.page=Some(0),Some(0) if self.style_target==5=>hint.page=Some(1),Some(4) if self.color_target==4=>hint.page=Some(8),_=>{}}
        }
        if let Some(page)=hint.page{hint.panel=Some(Edge::ALL[super::panel_pages::config().location[page]]);}
        Some(hint)
    }
    pub fn animate_workspace(&mut self,dt:f64)->bool{
        let hint=self.view_hint();let changed=hint!=self.last_hint;if changed{self.last_hint=hint;self.stage_age=0.;}
        if self.open{self.stage_age+=if dt.is_finite(){dt.clamp(0.,0.1)}else{0.};}
        let transition=changed||(self.open&&self.stage_age<0.65);
        if self.open&&self.page==3{return self.sounds.tick(dt)||transition;}
        transition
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
        value["piano_roll"]=json!(hex(self.colors[1]));
        value["element_dimensions"]["surface:piano_roll"]=json!("2d");

        for (i, (key, _)) in TARGETS.iter().enumerate(){
            let geometry = self.geometry_choice[i];
            value["element_geometry"][*key] = json!(GEOMETRIES[geometry].0);
            value["element_dimensions"][*key] = json!(if geometry == 0 {"3d"} else {"2d"});
            value["element_shapes"][*key] = json!(match geometry {1=>"classic",4=>"pill",_=>"modern"});
            value["element_materials"][*key] = json!(MATERIALS[self.material_choice[i]].0);
            if i<4{
                let panel=&self.panels[i];let name=["panel_top","panel_bottom","panel_left","panel_right"][i];
                value[name]=json!(hex(panel.colors[0]));
                value["gradients"][*key]=json!({"enabled":panel.gradient,"color_a":hex(panel.colors[0]),"color_b":hex(panel.colors[1]),"anchor_a":panel.anchors[0],"anchor_b":panel.anchors[1],"warp":panel.effects[0]});
                for(field,v)in [("element_grain",panel.effects[1]),("element_specular",panel.effects[2]),("element_gloss",panel.effects[3])]{value[field][*key]=json!(v);}
                value["panel_paint_lights"][name]=json!(panel.lights.iter().map(|l|json!({"color":hex(l.color),"position":l.position,"size":l.size,"strength":l.strength,"shape":if l.shape==0{"ellipse"}else{"rectangle"},"gobo":(["open","stripes","dots","window"][l.gobo]),"gobo_scale":l.gobo_scale,"rotation":l.rotation,"azimuth":l.azimuth,"elevation":l.elevation})).collect::<Vec<_>>());
            }
        }
        value["button"]=json!(hex(self.colors[0]));
        for name in ["transport_play","transport_stop","transport_record","transport_rewind"]{value["button_colors"][name]=json!(hex(self.colors[0]));}
        if self.candy {value["artwork_bank"]=json!("CandyShell");}
        value["text_style"]=json!(["etched","flat","outline"][self.text_style]);
        value["text_colors"]["text"]=json!(hex(self.colors[3]));
        for(i,key)in super::cardinal_theme::INDICATOR_KEYS.iter().enumerate(){value[*key]=json!(hex(self.indicator_colors[i]));}
        value["clip_color"]=json!(hex(self.clip_color));
        value["workspace_background"]=json!(super::background::selected());
        value["background_parameters"]=json!(super::background::parameters());
        value["square_handles"]=json!(!self.thin_handles);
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
            Some(1|2)=>Edge::ALL.get(self.panel_target).copied(),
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
            let parent=settings::library_path().and_then(|p|p.parent().map(std::path::Path::to_path_buf)).ok_or("Settings location is unavailable")?.join("Themes");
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
        let height=if self.theme_only {658.}else{(if self.guiding()||self.page==0||self.page==2||self.page==3||self.intro{658.}else if self.choosing_theme(){618.}else{478.})+88.};
        let docked=self.guiding()||matches!(self.page,0|2);
        let s=if docked{((view.width*0.46)/650.).min((view.height-32.)/height).clamp(0.001,1.)}else{((view.width-24.)/650.).min((view.height-24.)/height).clamp(0.001,1.)};
        let right=self.view_hint().is_some_and(|h|h.piano)||self.guide_panel()==Some(super::panel_motion::Edge::Left);
        let top=self.guide_panel()==Some(super::panel_motion::Edge::Bottom);
        ([if docked{if right{view.width-650.*s-16.}else{16.}}else{(view.width-650.*s)/2.},if docked{if top{16.}else{view.height-height*s-16.}}else{(view.height-height*s)/2.},650.*s,height*s],s)
    }
    fn buttons(&self,view:Viewport)->Vec<(Rect,String,Action)>{
        let ([x,y,_,_],s)=self.geometry(view);let mut out=Vec::new();
        let mut add=|a:f64,b:f64,w:f64,text:String,action|out.push(([x+a*s,y+b*s,w*s,32.*s],text,action));
        if self.theme_only {
            add(24.,606.,172.,"Cancel".into(),Action::Skip);
            add(454.,606.,172.,"Save theme".into(),Action::KeepSkip);
            self.theme_buttons(&mut add);
            return out;
        }
        let footer=if self.guiding()||self.page==0||self.page==2||self.page==3||self.intro{606.}else if self.choosing_theme(){566.}else{426.};
        add(24.,footer,170.,"Skip this step".into(),Action::Skip);
        add(454.,footer,172.,if self.page==4{"Start audio lesson"}else if self.page==1&&self.custom==Some(LAST_STEP){"Save theme & continue"}else{"Continue"}.into(),if self.page==4{Action::Audio}else{Action::Next});
        if self.page>0||self.custom.is_some(){add(214.,footer,110.,"Back".into(),Action::Back);}
        add(24.,footer+44.,414.,format!("[{}] Don't show onboarding for future new worlds",if self.dont_show_again{"x"}else{" "}),Action::NoFuture);
        add(454.,footer+44.,172.,"Skip all onboarding".into(),Action::SkipAll);
        add(24.,footer+88.,602.,"Keep changes & skip the rest".into(),Action::KeepSkip);
        add(454.,18.,172.,if self.music{"Mute song"}else{"Unmute song"}.into(),Action::Music);
        if self.plugins_page {
            add(214.,footer,110.,"Back".into(),Action::Back);
            add(24.,174.,602.,format!("[{}] Scan system VST folders",if self.scan_choice.unwrap_or_else(super::plugin_discovery::enabled){"x"}else{" "}),Action::SystemVst);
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
            }else{
                self.theme_buttons(&mut add);
            }
        }else if self.page==0 {
            let entries=super::background::entries();for (i,e)in entries.iter().enumerate().skip(self.background_page*18).take(18){let n=i%18;add(24.+(n%3)as f64*204.,126.+(n/3)as f64*44.,194.,format!("{}{}",if super::background::same_choice(&e.id,&self.background){"[x] "}else{""},e.name),Action::Background(i));}
            if self.background_page>0{add(24.,404.,144.,"Previous".into(),Action::BackgroundPage(self.background_page-1));}if (self.background_page+1)*18<entries.len(){add(482.,404.,144.,"Next".into(),Action::BackgroundPage(self.background_page+1));}
            let edit_y=if super::background::parameter_sliders(&self.background).is_empty(){456.}else{558.};
            if super::background::is_pinwheel(&self.background){add(24.,438.,294.,format!("[{}] Modern style",if self.background=="pinwheel"{"x"}else{" "}),Action::BackgroundModern);add(332.,438.,294.,format!("[{}] Show pinwheel",if super::background::parameters()[0]>0.5{"x"}else{" "}),Action::BackgroundPinwheel);}
            if self.background=="passthrough"{add(24.,edit_y,500.,super::piano_appearance::camera_label(false),Action::Camera(false));}
            if self.background!="plain"&&self.background!="passthrough"{add(24.,edit_y,190.,"Edit shader".into(),Action::EditBackground);add(234.,edit_y,190.,"Reload shader".into(),Action::ReloadBackground);if super::background::source().is_some_and(|s|s.contains("video_at(")){add(444.,456.,182.,"Choose video".into(),Action::Video);}}
        if super::background::source().is_some_and(|code|code.contains("audio_at(")||code.contains("simulation:")){add(24.,506.,294.,"Choose audio file".into(),Action::AudioInput);add(332.,506.,294.,"Use DAW output".into(),Action::OutputInput);}
        }else if self.page==2{
            for(i,(_,name))in super::piano_appearance::STYLES.iter().enumerate(){add(24.+(i%3)as f64*204.,132.+(i/3)as f64*44.,194.,format!("{}{}",if super::piano_appearance::style_code()==i{"[x] "}else{""},name),Action::PianoStyle(i));}
            let config=super::piano_appearance::config();let entries=super::piano_appearance::backgrounds();
            for(i,e)in entries.iter().enumerate().skip(self.piano_page*18).take(18){let n=i%18;add(24.+(n%3)as f64*204.,276.+(n/3)as f64*40.,194.,format!("{}{}",if config.background==e.id{"[x] "}else{""},e.name),Action::PianoBackground(i));}
            if super::piano_appearance::passthrough(){add(176.,528.,298.,super::piano_appearance::camera_label(true),Action::Camera(true));}
            if self.piano_page>0{add(24.,528.,144.,"Previous".into(),Action::PianoPage(self.piano_page-1));}if(self.piano_page+1)*18<entries.len(){add(482.,528.,144.,"Next".into(),Action::PianoPage(self.piano_page+1));}
        }else if self.page==3{for(r,label,id)in self.sounds.buttons(){add(r[0],r[1],r[2],label,Action::Sound(id));}}else {add(24.,162.,294.,"Audio basics".into(),Action::Audio);add(332.,162.,294.,"MIDI basics".into(),Action::Midi);}
        for (rect,_,action) in &mut out{if matches!(action,Action::Preset(_)){rect[3]=154.*s;}}
        out
    }
    fn activate(&mut self,a:Action,settings:&mut Settings)->Result<(),String>{
        if self.theme_only && matches!(a,Action::Skip|Action::KeepSkip) {
            if a==Action::KeepSkip {self.save_theme(settings)?;} else {settings.restore_preview()?;}
            self.dismiss_all();
            return Ok(());
        }
        if self.intro&&matches!(a,Action::Next|Action::Skip){self.intro=false;self.plugins_page=true;return Ok(());}
        if self.plugins_page&&matches!(a,Action::Back){self.plugins_page=false;self.intro=true;return Ok(());}
        if self.plugins_page&&matches!(a,Action::Next|Action::Skip){
            if a==Action::Next {self.commit_scan()?;}else{self.scan_choice=None;}
            self.plugins_page=false;return Ok(());
        }
        match a {
            Action::SystemVst=>self.scan_choice=Some(!self.scan_choice.unwrap_or_else(super::plugin_discovery::enabled)),
            Action::Music=>{self.music=!self.music;self.music_request=Some(self.music);},
            Action::KeepSkip=>return self.keep_and_skip(settings),
            Action::SkipAll=>return self.skip_all(settings),
            Action::NoFuture=>{let value=!self.dont_show_again;let path=settings::preferences_path().ok_or("Settings location is unavailable")?;write_opt_out(&path,value)?;settings::session::publish(&path)?;self.dont_show_again=value;return Ok(());},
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
            Action::Sound(id)=>{if self.sounds.action(id,settings)?{self.page=4;}},
            Action::Background(i)=>{if let Some(e)=super::background::entries().get(i){settings.choose_background(&e.id)?;self.background=e.id.clone();}},
            Action::BackgroundPage(page)=>self.background_page=page,
            Action::EditBackground=>super::background::edit(&self.background)?,
            Action::ReloadBackground=>settings.choose_background(&self.background)?,
            Action::Video=>super::background::choose_video()?,
            Action::AudioInput=>super::background::choose_audio()?,
            Action::OutputInput=>super::background::use_output_audio()?,
            Action::Skip=>{match self.page{0=>{settings.save_background("passthrough")?;self.background="passthrough".into();super::piano_appearance::restore();self.page=1;},1=>{settings.restore_preview()?;settings.onboarding_theme("July")?;self.selection=Some("July".into());self.custom=None;self.page=2;},2=>{super::piano_appearance::restore();self.page=3;self.music=false;self.music_request=Some(false);},3=>{if self.sounds.advance(true,settings)?{self.page=4;}},_=>self.finish(None,settings)?,}},
            Action::Next=>{match self.page{0=>{if !super::background::parameter_sliders(&self.background).is_empty(){super::background::save_parameters(&self.background)?;}settings.save_background(&self.background)?;super::piano_appearance::save()?;self.page=1;},1=>{if let Some(step)=self.custom{if step<LAST_STEP{self.custom=Some(step+1);self.sync_picker();return Ok(());}}self.save_theme(settings)?;self.page=2;},2=>{super::piano_appearance::save()?;self.page=3;self.music=false;self.music_request=Some(false);},3=>{if self.sounds.advance(false,settings)?{self.page=4;}},_=>self.finish(None,settings)?,}},
            Action::Back=>{if self.page==3{if self.sounds.back(settings){return Ok(());}self.sounds.cancel(settings);self.page=2;return Ok(());}if self.page==1&&self.custom.is_some(){let step=self.custom.unwrap();self.custom=if step>0{Some(step-1)}else{None};}else if self.page>0{self.page-=1;}self.sync_picker();},
            Action::Preset(i)=>{self.selection=self.presets.get(i).cloned();if let Some(name)=&self.selection{super::cardinal_theme::select(&super::cardinal_theme::root(),name)?;}},
            Action::PresetPage=>{let n=self.presets.len().div_ceil(6).max(1);self.preset_page=(self.preset_page+1)%n;},
            Action::PresetPrevious=>self.preset_page=self.preset_page.saturating_sub(1),
            Action::Custom=>{
                self.custom=Some(0);
                self.thin_handles=false;
                self.style_target=0;
                self.panel_target=0;
                self.light_target=0;
                self.clip_style=match settings.clip_finish(){"aluminum"=>0,"black-aluminum"=>1,"porcelain-bare"=>3,"classic-tape"=>4,_=>2};self.waveform=match settings.waveform_palette(){"pcm24-rgb"=>0,"rainbow"=>1,"liquid-ink"=>3,_=>2};self.sync_picker();},
            Action::ClipStyle(i)=>{self.clip_style=i;self.sync_picker();},
            Action::Waveform(i)=>self.waveform=i,
            Action::ColorTarget(i)=>{self.color_target=i;self.sync_picker();},
            Action::ThemeStep(step)=>{self.custom=Some(step);self.sync_picker();},
            Action::StyleTarget(i)=>{
                self.style_target=i;
                if i<4 {self.panel_target=i;self.light_target=0;}
            },
            Action::Bank(candy)=>self.candy=candy,
            Action::Geometry(i)=>self.geometry_choice[self.style_target]=i,
            Action::Material(i)=>{
                let target=if self.custom==Some(1){self.panel_target}else{self.style_target};
                self.material_choice[target]=i;
            },
            Action::CopyPanels=>{
                let target=self.style_target;
                let paint=self.panels[target].clone();
                for i in 0..4 {
                    self.geometry_choice[i]=self.geometry_choice[target];
                    self.material_choice[i]=self.material_choice[target];
                    self.panels[i].colors=paint.colors;
                    self.panels[i].gradient=paint.gradient;
                    self.panels[i].anchors=paint.anchors;
                    self.panels[i].effects=paint.effects;
                }
            },
            Action::TextStyle(i)=>{self.text_style=i;self.color_target=2;self.sync_picker();},
            Action::Gradient=>{
                let panel=&mut self.panels[self.panel_target];
                panel.gradient=!panel.gradient;
                if !panel.gradient {self.gradient_color=0;}
                self.material_choice[self.panel_target]=theme::PAINT;
                self.sync_picker();
            },
            Action::Anchor=>{let p=&mut self.panels[self.panel_target];p.anchors[1]=(p.anchors[1]+1)%5;},
            Action::AnchorStart=>{let p=&mut self.panels[self.panel_target];p.anchors[0]=(p.anchors[0]+1)%5;},
            Action::Panel(i)=>{self.panel_target=i;self.style_target=i;self.light_target=0;self.sync_picker();},
            Action::GradientColor(i)=>{self.gradient_color=i;self.picker.set(self.panels[self.panel_target].colors[i]);},
            Action::AddLight=>{let p=&mut self.panels[self.panel_target];if p.lights.len()<4{p.lights.push(PaintLight::default());self.light_target=p.lights.len()-1;self.picker.set(p.lights[self.light_target].color);}},
            Action::RemoveLight=>{let p=&mut self.panels[self.panel_target];if self.light_target<p.lights.len(){p.lights.remove(self.light_target);}self.light_target=0;self.sync_picker();},
            Action::Light(i)=>{self.light_target=i;self.picker.set(self.panels[self.panel_target].lights[i].color);},
            Action::LightAzimuth=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.azimuth=(l.azimuth+15.)%360.;}},
            Action::LightElevation=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.elevation=if l.elevation>=90.{0.}else{l.elevation+15.};}},
            Action::LightScale=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.gobo_scale=if l.gobo_scale>=32.{1.}else{l.gobo_scale+1.};}},
            Action::LightGobo=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.gobo=(l.gobo+1)%4;}},
            Action::LightRotate=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.rotation=(l.rotation+15.)%360.;}},
            Action::LightShape=>{if let Some(l)=self.panels[self.panel_target].lights.get_mut(self.light_target){l.shape=1-l.shape;}},

            Action::ThinHandles(value)=>self.thin_handles=value,
            Action::Audio=>self.finish(Some(false),settings)?,Action::Midi=>self.finish(Some(true),settings)?,
        }
        if self.page==3{self.sounds.begin(settings);}
        if self.guiding(){settings.preview_custom(self.custom_document(),self.finish_name(),self.palette_name())?;}
        else if matches!(a,Action::Back)&&self.page==1{settings.restore_preview()?;}
        Ok(())
    }
    fn commit_scan(&mut self)->Result<(),String>{
        if let Some(choice)=self.scan_choice {
            super::plugin_discovery::set(choice)?;
            self.scan_choice=None;
        }
        Ok(())
    }
    fn keep_and_skip(&mut self,settings:&mut Settings)->Result<(),String>{
        self.commit_scan()?;
        // Commit the active step as well as preserving every completed step.
        if !self.intro&&!self.plugins_page{match self.page{
            0=>{if !super::background::parameter_sliders(&self.background).is_empty(){super::background::save_parameters(&self.background)?;}settings.save_background(&self.background)?;super::piano_appearance::save()?;},
            1=>self.save_theme(settings)?,
            2=>super::piano_appearance::save()?,
            3=>{self.sounds.advance(false,settings)?;settings.clear_sound_choices_preview();},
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
    pub fn sound_error(&mut self,e:String){if self.open&&self.page==3{self.sounds.notice=Some(e);}}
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
    pub fn guard_input(&mut self,raw:&Value,view:Viewport,settings:&mut Settings)->Option<Value>{
        if !self.open {self.down=false;self.captured=None;return None;}
        if self.page==3{self.sounds.begin(settings);self.sounds.poll(settings);if self.sounds.input(raw,view,settings){self.captured=None;self.down=false;let mut guarded=raw.clone();guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true});return Some(guarded);}}
        let focused=raw["editor"]["focused"]!=false&&raw["editor"]["transport_pointer_cancelled"]!=true;
        let mut samples:Vec<_>=raw["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16).filter_map(|e|Some((e["left"].as_bool()?,serde_json::from_value::<[f64;2]>(e["pointer"].clone()).ok()?))).collect();
        let input=super::piano_roll_scene::input(&raw["editor"]);
        samples.push((input.left,input.pointer.unwrap_or([f64::NAN;2])));
        let mut owns=!self.guiding()||self.view_hint().is_some_and(|h|h.piano)||self.captured.is_some()||self.slider.is_some();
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
            if self.guiding() && self.theme_input(p, down, x, y, scale) {
                owns=true;
                if let Err(e)=settings.preview_custom(self.custom_document(),self.finish_name(),self.palette_name()){self.notice=Some(e);}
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
        if !self.open{return Value::Null;}if self.page==3&&self.sounds.picker_open(){return self.sounds.picker_surface(view);}let ([x,y,w,h],s)=self.geometry(view);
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
        if self.guiding() {
            text(24.,18.,414.,&format!("CREATE A THEME   /   {} of 5",self.custom.unwrap_or(0)+1),13.,[201,162,172]);
        } else {
            text(24.,18.,414.,&format!("WELCOME TO WORMWOOD   /   {} of 5",self.page+1),13.,[201,162,172]);
        }
        let (title,desc)=match (self.page,self.custom){
            (1,None)=>("Make this space yours","Choose a theme, or build one. Skip keeps the default Ruby."),
            (1,Some(step))=>theme::HEADINGS[step],
            (0,_)=>("Choose your background","Preview Plain, Passthrough, or an editable custom shader. Continue keeps it."),
            (2,_)=>("Shape your piano roll","Choose note styles and a piano background independently of the main workspace."),
            (3,_)=>("Make the workstation sound right","Choose each sound independently. Preview the action, keep it quiet, or make your own."),
            _=>("Learn by making something","Choose a hands-on lesson in your current project, or skip for now."),
        };
        text(24.,48.,602.,title,25.,[246,234,225]);text(24.,88.,602.,desc,13.,[204,211,219]);
        if self.guiding(){
            self.theme_art([x,y,w,h],s,settings,&mut faces,&mut extra_labels,&mut artwork);
        }
        if self.page==2{text(24.,236.,602.,"PIANO BACKGROUND",14.,[225,236,241]);text(24.,570.,602.,"Your timeline keeps its own background and clip appearance.",14.,[205,222,230]);}
        if self.page==3{for(r,label)in self.sounds.labels(){text(r[0],r[1],r[2],&label,13.,[219,231,238]);}let (demo,caption)=self.sounds.illustration([x,y],s);faces.extend(demo);extra_labels.extend(caption);}
        if self.page==0{
            let top=if super::background::is_pinwheel(&self.background){482.}else{444.};let values=super::background::parameters();
            for(row,(index,name))in super::background::parameter_sliders(&self.background).iter().enumerate(){let yy=top+row as f64*34.;text(24.,yy,130.,name,13.,[225,236,241]);let r=[x+160.*s,y+yy*s,466.*s,24.*s];faces.push(json!({"rect":r,"color":[48,73,89],"alpha":1.0,"radius":6.}));faces.push(json!({"rect":[r[0],r[1],r[2]*values[*index]as f64,r[3]],"color":[126,189,210],"alpha":1.0,"radius":6.}));}
        }
        if self.page==4{text(24.,224.,602.,"Audio: import, move, mix and listen. MIDI: draw and edit notes.",14.,[219,224,230]);text(24.,262.,602.,"Every lesson step can be skipped. Your project stays yours.",14.,[219,224,230]);text(24.,300.,602.,"Open LEARN on right-panel page 2 to revisit setup and lessons.",13.,[186,197,209]);}
        if self.choosing_theme(){text(332.,494.,294.,&format!("Page {} of {}",self.preset_page+1,self.presets.len().div_ceil(6).max(1)),11.,[186,197,209]);}
        if self.page==4||self.choosing_theme(){text(24.,if self.choosing_theme(){520.}else{380.},300.,"Komiku - Morning's chill / Cardinal",11.,[186,197,209]);}
        if self.guiding() && !self.theme_only && self.notice.is_none(){text(24.,574.,416.,"Komiku - Morning’s chill / Cardinal",10.,[186,197,209]);}
        for (r,t,action) in self.buttons(view){
            let selected=match action{Action::Preset(i)=>self.presets.get(i).is_some_and(|name|name==self.selection.as_deref().unwrap_or(super::cardinal_theme::DEFAULT_THEME)),_=>self.guiding() && self.theme_selected(action)};
            let primary = self.guiding() && matches!(action,Action::Next) ||
                self.theme_only && action==Action::KeepSkip;
            let color=if primary {[26,113,120]}else if selected{[77,139,163]}else{[62,86,99]};
            faces.push(json!({"rect":r,"color":color,"alpha":if selected||primary{1.}else{0.55},"radius":4.}));
            if self.guiding() && selected {
                faces.push(json!({"rect":[r[0]+4.*s,r[1]+r[3]-3.*s,r[2]-8.*s,2.*s],"color":[176,241,255],"alpha":1.,"radius":0.}));
            }
            let mut label_rect=[r[0]+7.*s,r[1],r[2]-14.*s,r[3]];
            if self.guiding(){
                if let Some(color)=self.swatch(action) {
                    faces.push(json!({"rect":[r[0]+9.*s,r[1]+8.*s,16.*s,16.*s],"color":color,"radius":3.*s,"alpha":1.}));
                    label_rect[0]+=20.*s;
                    label_rect[2]-=20.*s;
                }
            }
            let card=matches!(action,Action::Preset(_));
            if let Action::Preset(i)=action{
                label_rect[3]=30.*s;
                let preview=[r[0]+8.*s,r[1]+40.*s,r[2]-16.*s,r[3]-48.*s];
                if let Some(png)=self.presets.get(i).and_then(|name|self.theme_thumbnails.get(name)){
                    images.push(json!({"rect":preview,"png":png}));
                }else{labels.push(json!({"rect":preview,"text":"Preview unavailable","size":12.*s,"color":[204,211,219],"center":true}));}
            }
            labels.push(json!({"rect":label_rect,"text":t,"size":if card{11.*s}else{13.*s},"color":[244,237,229],"center":card||self.guiding()}));
        }
        if self.guiding() && self.view_hint().is_some_and(|hint|hint.panel.is_some()) && target[2]>0. && target[3]>0. {
            let [tx,ty,tw,th]=target;
            for r in [[tx,ty,tw,2.],[tx,ty+th-2.,tw,2.],[tx,ty,2.,th],[tx+tw-2.,ty,2.,th]]{faces.insert(0,json!({"rect":r,"color":[153,218,240],"alpha":0.72,"radius":1.}));}
        }
        if let Some(e)=&self.notice{labels.push(json!({"rect":[x+24.*s,y+(if self.guiding(){573.}else if self.choosing_theme(){548.}else{408.})*s,602.*s,18.*s],"text":super::plugin_surface::label_text(e,1024),"size":11.*s,"color":[255,173,158],"center":false}));}
        labels.extend(extra_labels);
        let mut accessibility=self.buttons(view).iter().enumerate().map(|(i,(r,t,_))|super::localization::button(format!("onboarding-{i}"),t,*r)).collect::<Vec<_>>();
        if self.guiding(){self.theme_accessibility(x,y,s,&mut accessibility);}
        if self.page==0{let top=if super::background::is_pinwheel(&self.background){482.}else{444.};for(row,(index,name))in super::background::parameter_sliders(&self.background).iter().enumerate(){accessibility.push(super::localization::slider(format!("background-{index}"),name,[x+160.*s,y+(top+row as f64*34.)*s,466.*s,24.*s],super::background::parameters()[*index]as f64,true));}}
        json!({"clip":[0.,0.,view.width,view.height],"frosted_glass":[[x,y,w,h]],"browser_faces":faces,"labels":labels,"preview_images":images,"preview_artwork":artwork,"accessibility":accessibility})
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
  let mut guide=Onboarding::default();guide.loaded=true;guide.open=true;guide.music=true;guide.page=4;
  guide.saved_preferences=[true,false,false];guide.fit=false;guide.follow=true;guide.inputs=true;guide.origami=2;
  let mut settings=Settings::default();guide.keep_and_skip(&mut settings).unwrap();
  let saved:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
  assert_eq!(saved["theme"],original["theme"]);assert_eq!(saved["background"],original["background"]);assert_eq!(saved["untouched"],original["untouched"]);
  assert_eq!(saved["onboarding_preferences"]["fit_timeline"],false);assert_eq!(saved["onboarding_preferences"]["follow_playhead"],true);
  assert!(!guide.open);assert!(!guide.music);assert!(guide.lesson.is_none());
  std::fs::remove_file(path).unwrap();
 }
 #[test]
 fn handle_shape_is_offered_only_in_custom_theme_track_controls(){
  let root=super::super::cardinal_theme::root();
  let mut guide=Onboarding{open:true,page:1,base_theme:super::super::cardinal_theme::load_choice(&root,"July").unwrap().document,..Default::default()};
  let handles=|guide:&Onboarding|guide.buttons(view()).iter().filter(|(_,_,a)|matches!(a,Action::ThinHandles(_))).count();
  for page in 0..5{guide.page=page;assert_eq!(handles(&guide),0);}
  guide.page=1;guide.custom=Some(0);
  assert_eq!(handles(&guide),0);
  guide.style_target=7;
  assert_eq!(handles(&guide),2);
  assert!(guide.theme_selected(Action::ThinHandles(false)));
  assert_eq!(guide.custom_document()["square_handles"],true);
  guide.thin_handles=true;
  assert!(guide.theme_selected(Action::ThinHandles(true)));
  assert_eq!(guide.custom_document()["square_handles"],false);
  let theme=super::super::cardinal_theme::Theme::parse(guide.custom_document()).unwrap();
  assert!(!super::super::track_handles::theme_square(&theme.document));
  guide.theme_only=true;
  assert_eq!(handles(&guide),2);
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
  for intro in [false,true]{guide.intro=intro;for page in 0..5{guide.page=page;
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
  for page in 0..5 {let mut guide=Onboarding::default();guide.loaded=true;guide.open=true;guide.intro=true;guide.page=page;guide.music=true;guide.lesson=Some(true);guide.dismiss_all();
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
     assert_eq!(guide.page,2,"Preset confirmation must go directly to piano appearance");
     assert!(guide.view_hint().unwrap().piano);
     guide.activate(Action::Back, &mut prefs).unwrap();
     assert_eq!(guide.page,1);
     guide.activate(Action::Next, &mut prefs).unwrap();
     assert_eq!(guide.page,2);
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
     assert!(!skipped.dont_show_again);
     write_opt_out(&path, false).unwrap();
     prefs.onboarding_theme("January").unwrap();
     assert!(Onboarding::default().start_if_needed(&mut prefs));
     assert_eq!(current(), "July");
 }
 #[test]#[ignore="Run with an isolated WORMWOOD_SETTINGS_PATH"]fn manual_redo_remains_available_with_automatic_onboarding_disabled(){
  let mut guide=Onboarding::default();guide.loaded=true;guide.dont_show_again=true;
  guide.reopen(&mut Settings::default());assert!(guide.open&&guide.intro&&!guide.dont_show_again);assert_eq!(guide.page,0);
 }
}

#[cfg(test)]
mod preference_lifecycle {
    use super::*;
    use crate::workstation::{plugin_discovery as plugins,track_handles as handles,localization};
    #[test]
    fn consecutive_launches(){
        let root=std::env::temp_dir().join(format!("guide-lifecycle-{}-{}",crate::platform_runtime::process_id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let path=root.join("workstation-settings.json");
        std::fs::write(&path,br#"{"version":2,"edge_hover":false}"#).unwrap();
        std::fs::write(root.join("plugin-discovery.json"),br#"{"scan_system_vst":true}"#).unwrap();
        for step in ["skip","retain","restore","fresh"]{
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored","preference_lifecycle::launch_child","--nocapture"])
                .env("WORMWOOD_SETTINGS_PATH",&path).env("MIRROR_TEST_GUIDE_STEP",step).output().unwrap();
            assert!(result.status.success()&&String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "{step}: {} {}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]#[ignore="subprocess fixture"]
    fn launch_child(){
        let step=std::env::var("MIRROR_TEST_GUIDE_STEP").unwrap();
        let restore=step=="restore";
        assert_eq!(plugins::scan_enabled(),restore);
        let mut prefs=Settings::default();prefs.load();
        prefs.enter_backdrop(false);
        assert!(prefs.passthrough());
        let mut guide=Onboarding::default();
        assert_eq!(guide.start_if_needed(&mut prefs),!restore);
        assert_eq!(prefs.edge_hover(),!restore);
        assert!(prefs.passthrough());
        assert!(crate::workstation::piano_appearance::passthrough());
        for page in [true,false]{
            assert_eq!(crate::workstation::piano_appearance::camera(page),crate::theatre::cameras::THEATRE_CAMERA);
        }
        assert_eq!(handles::small(),restore);
        assert_eq!(localization::config().ink_grid,!restore);
        if restore {
            guide.reopen(&mut prefs);
            assert!(guide.open && !guide.dont_show_again);
            assert!(!plugins::scan_enabled() && !handles::small() && prefs.edge_hover());
            assert!(localization::config().ink_grid);
            guide.activate(Action::SkipAll,&mut prefs).unwrap();
            return;
        }
        guide.activate(Action::Next,&mut prefs).unwrap();
        guide.activate(Action::SystemVst,&mut prefs).unwrap();
        assert!(!plugins::scan_enabled());
        if step=="retain" {
            guide.activate(Action::NoFuture,&mut prefs).unwrap();
            guide.activate(Action::KeepSkip,&mut prefs).unwrap();
            assert!(plugins::scan_enabled());
        }else{
            guide.activate(Action::SkipAll,&mut prefs).unwrap();
            prefs.enter_backdrop(false);
            assert!(prefs.passthrough());
            assert!(!plugins::scan_enabled());
            plugins::set(true).unwrap();
        }
        prefs.set_edge_hover(false).unwrap();
        handles::preview_small(true);handles::save().unwrap();
        localization::set_ink_grid(false).unwrap();
    }
}
