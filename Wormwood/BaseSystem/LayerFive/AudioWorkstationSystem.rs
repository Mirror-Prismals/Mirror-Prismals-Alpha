//! Workstation application and floating bubble-note editing. Layer five owns
//! input, document edits and Audicle lifetime; layer four owns mesh presentation.
use crate::{
    host::Host,
    workstation::{panel_motion::{Edge, MobilePage, State as Motion},
        panel_layout::{Options, Viewport}, piano_roll::Editor, piano_roll_scene, spatial_mix,
        arrangement::{self, Arrangement, Action}, browser},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
#[path="../../Workstation/EdgeHover.rs"]
mod edge_hover;

// Application world entry owns this reset; DAW/session and theatre re-entry do not.
pub(super) fn begin_world_onboarding(host:&mut Host){
 let state=&mut host.audio_workstation;
 let stop_music=state.onboarding.open;
 state.settings.set_onboarding_sounds(false);
 state.onboarding.sounds_cancel_for_world(&mut state.settings);
 if state.onboarding.started(){
    if let Err(e)=crate::workstation::settings::session::next_world(&mut state.settings){state.settings.notice=Some(e);}
 }
 state.onboarding=Default::default();
 state.tutorial.open=false;
 if stop_music{state.onboarding.music_request=Some(false);}
}

fn ensure_drum_pad(host:&mut Host,index:usize)->Result<(),String>{
 if index>=16{return Err("Drum pad index must be 0..15".into());}
 loop {let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
 let count=doc["drum_rack"]["channels"].as_array().map_or(0,Vec::len);
 if count>index{return Ok(());}
 host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":doc["revision"],"action":"add","track":format!("groovebox-pad-{}-{}",doc["revision"],count),"name":format!("Pad {:02}",count+1)}))?;
 }
}

// Drum artwork is centered on the physical front facet, before page-tab gutters.
fn drum_facet(view:Viewport,motion:&crate::workstation::panel_motion::Snapshot,options:Options)
    ->Result<crate::workstation::piano_roll::Rect,String>{
    use crate::workstation::{panel_layout,panel_pages};
    let edge=if panel_pages::enabled(){panel_pages::config().location[5]}else{1};
    let surface=panel_layout::resolved_surface(view,motion,options,edge)?;
    let bounds=panel_layout::visual_bounds(view,motion,options)?[edge];
    let center=bounds.center();let pixels=view.height/1.3;
    // resolved_surface for the top edge reserves its tabs; the gem itself does not.
    let size=if edge==0 {panel_layout::panel_shape(view,motion,options,edge)?.safe_rectangle_m}else{surface.size};
    Ok(crate::workstation::piano_roll::Rect{left:center[0]-size[0]*pixels*0.5,
        top:center[1]-size[1]*pixels*0.5,width:size[0]*pixels,height:size[1]*pixels})
}

// The requested overview mode is distinct from its current rendered pose.
// Use the existing panel slide response so reversing a zoom retains continuity.
fn advance_canvas_scale(current: f64, target: f64, dt: f64, animate: bool) -> f64 {
    if !animate || !(0.25..=1.).contains(&current) { return target; }
    let next=current+(target-current)*(dt*4.).clamp(0.,1.);
    if (target-next).abs()<1e-6 {target}else{next}
}

#[cfg(target_os="ios")]
static RETURN_TO_GAME:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
#[cfg(target_os="ios")]
static TRANSPORT_TAPS:std::sync::Mutex<Vec<[f64;2]>>=std::sync::Mutex::new(Vec::new());
#[cfg(target_os="ios")]
#[unsafe(no_mangle)]
pub extern "C" fn ww_workstation_transport_tap(x:f64,y:f64){
    if x.is_finite() && y.is_finite() {if let Ok(mut taps)=TRANSPORT_TAPS.lock(){if taps.len()<8{taps.push([x,y]);}}}
}
#[cfg(target_os="ios")]
#[unsafe(no_mangle)]
pub extern "C" fn ww_workstation_return_to_game(){RETURN_TO_GAME.store(true,std::sync::atomic::Ordering::Release);}
#[cfg(target_os="ios")]
fn take_return_to_game()->bool {RETURN_TO_GAME.swap(false,std::sync::atomic::Ordering::AcqRel)}
#[cfg(target_os="ios")]
unsafe extern "C" {fn ww_ios_workstation_focus(active:bool);}

// Match the authored ruby control poses, including Origami animation and
// overview scaling. A transparent point between buttons is never a hit.
fn transport_hit(state:&State,viewport:[f64;2],pointer:[f64;2])->Option<usize> {
    use crate::workstation::panel_layout;
    if !pointer.iter().all(|p|p.is_finite()) || pointer[0]<0. || pointer[1]<0. || pointer[0]>=viewport[0] || pointer[1]>=viewport[1]{return None;}
    let view=Viewport {width:viewport[0],height:viewport[1],canvas_scale:state.canvas_scale};
    let options=state.origami_control.mode.options(state.swap_sides,state.swap_horizontal);
    let surface=panel_layout::resolved_surface(view,&state.motion.snapshot(),options,0).ok()?;
    let mpp=1.3/view.height;
    let safe=surface.size;
    let scale=crate::workstation::transport_controls::layout_scale(safe,state.motion.snapshot().slim[0]);
    let center=[view.width*0.5+surface.origin[0]/mpp,view.height*0.5-surface.origin[1]/mpp];
    (0..4).find(|i| {
        let x=center[0]+(*i as f64-1.5)*0.055*scale/mpp;
        (pointer[0]-x).abs()<=0.020*scale/mpp && (pointer[1]-center[1]).abs()<=0.020*scale/mpp
    })
}

// Desktop needs a visible pointer. On iOS InputMode is the gameplay pause
// switch, so the workstation must not request it at all.
fn workstation_pointer_mode(target: crate::platform_profile::Target) -> Option<bool> {
    target.workstation_pointer_mode()
}

fn wearable_player_view(kind:Option<&str>,frozen:&Value,live:&Value,passthrough:bool,cameras:bool,aspect:f64)->Option<Value>{
    let mut view=match kind {Some("ar")=>frozen.clone(),Some("vr") if passthrough && !cameras=>live.clone(),_=>return None};
    // The wearable may move its observer while the game world remains paused.
    if kind==Some("vr") {for key in ["time","time_override_minutes","water_instances","instances"]{if let Some(value)=frozen.get(key){view[key]=value.clone();}}}
    view["aspect"]=json!(aspect);view["id"]=json!("player");Some(view)
}

// Explicit continuous-world research alternative only. Production baked DAW
// holds water with its paused image and refreshes on observer/world changes.
fn animate_wearable_water(host:&mut Host,view:&mut Value,dt:f64)->Result<(),String>{
    if !view["entity"].is_u64() || !host.system_enabled("WaterSystem"){return Ok(());}
    let status=host.invoke("WaterSystem.Frame",Value::Null)?;
    if status["configured"]!=true {host.invoke("WaterSystem.Configure",Value::Null)?;}
    if status["paused"]==true {host.invoke("WaterSystem.Pause",json!({"paused":false}))?;}
    let water=host.invoke("WaterSystem.Step",json!({"position":view["position"],"forward":view["forward"],"dt":dt.min(0.1)}))?;
    view["water_instances"]=water["instances"].clone();
    view["time"]=water["time"].clone();
    Ok(())
}

const STEP_STAGE_NAMES:[&str;9]=["input_motion_canvas","before_presentations","audio_status_document_snapshot",
    "arrangement_spatial_sync","browser_plugins","gestures_editor","after_presentation_caption_change",
    "view_lifecycle","status_and_value_cleanup"];
struct StepClock {last:Option<Instant>,values:[f64;9],next:usize}
impl StepClock {
    fn new(enabled:bool)->Self {Self{last:enabled.then(Instant::now),values:[0.;9],next:0}}
    fn mark(&mut self){if let Some(last)=&mut self.last {let now=Instant::now();
        self.values[self.next]=now.duration_since(*last).as_secs_f64()*1000.;*last=now;self.next+=1;}}
}

#[derive(Default)]
pub(crate) struct State {
    choice:crate::workstation::choice_menu::Menu,
    choice_origin:[f64;2],
    choice_reply:Option<Value>,
    summer_shortcut:bool,
    summer_visible:bool,
    rhythm:crate::workstation::rhythm_performance::Game,
    galaxy: crate::workstation::sample_galaxy::State,
    galaxy_analysis: crate::workstation::sample_galaxy_analysis::Analysis,
    project:crate::workstation::project::Runtime,
    visual: Option<Value>,
    style_animated: bool,
    style_time: f64,
    retry_audio: bool,
    restart_audio: bool,
    style_next_draw: f64,
    bottom:crate::workstation::bottom_panel_runtime::Runtime,
    side_mixer:crate::workstation::bottom_panel_runtime::Runtime,
    bottom_open_requested:bool,
    plugins: crate::workstation::plugin_inserts::Ui,
    track_io: crate::workstation::track_io::Ui,
    track_io_error: Option<String>,
    midi_sender:crate::workstation::midi_keyboard::Sender,
    midi_sender_error:Option<String>,
    keyboard_controls:crate::workstation::keyboard_toggle::Ui,
    keyboard_popout:crate::workstation::keyboard_popout::Popout,
    event: Option<Value>,
    motion: Motion,
    hover: edge_hover::Hover,
    previous: [bool; 5],
    sfx_pointer_down: bool,
    sfx_button_down:bool,
    sfx_hover:Option<String>,
    sfx_semantic_press:bool,
    sfx_started: bool,
    onboarding_audio_state:Option<(bool,bool)>,
    sfx_gains: Option<Value>,
    viewport: Option<[f64; 2]>,
    framebuffer: Option<[f64; 2]>,
    canvas_scale: f64,
    piano_revision:u64,
    canvas_scale_target: Option<f64>,
    swap_sides: bool,
    swap_horizontal: bool,
    frames: u64,
    presentation_keys:bool,
    shared_snapshot:bool,
    step_timings:Option<Vec<[f64;9]>>,
    step_timings_omitted:u64,
    editor: Editor,
    editor_error: Option<String>,
    editor_left_held: bool,
    retained: bool,
    spatial_mix: spatial_mix::State,
    spatial_error: Option<String>,
    arrangement: Arrangement,
    track_freeze:crate::workstation::track_freeze::Workflow,
    arrangement_error: Option<String>,
    piano_workspace:crate::workstation::piano_workspace::Workspace,
    drum_ui:crate::workstation::drum_rack_ui::Ui,
    drum_sample_picker:crate::workstation::file_picker::Picker,
    drum_sample_channel:Option<usize>,
    drum_sample_selection:Option<(Vec<std::path::PathBuf>,bool)>,
    spatial_view: bool,
    view_held: bool,
    playhead_seconds: Option<f64>,
    browser_capture: bool,
    browser_selection: browser::Selection,
    plugin_browser: crate::workstation::plugin_browser::Ui,
    audio_import: crate::workstation::audio_import::Importer,
    rate_import: crate::workstation::rate_import::Dialog,
    plugin_surface: Value,
    insert_holograms: Vec<Value>,
    browser_ghost: Value,
    localization_revision:u64,
    range_overlay:Value,
    cc_picker_surface:Value,
    caption: String,
    transport_controls:crate::workstation::transport_controls::Controls,
    transport_notice:Option<String>,
    loop_control:crate::workstation::loop_control::Control,
    audio_startup_error:Option<String>,
    origami_control:crate::workstation::origami_control::Control,
    settings:crate::workstation::settings::Settings,
    tutorial:crate::workstation::tutorial::Tutorial,
    onboarding:crate::workstation::onboarding::Onboarding,
    onboarding_stage:crate::workstation::onboarding_stage::Stage,
    camera_view:Value,
    embedded:bool,
    pub(crate) audio_rays:bool,
    eyewear:Option<String>,
    frozen_view:Value,
    headset_camera:bool,
    computer_screen:bool,
    computer_camera:Value,
    resident:bool,
    parked:bool,
    background_next:Option<Instant>,
    camera_cycle_down:bool,
}

impl State {
    #[cfg(test)]
    pub(crate) fn enter_timeline_fixture(&mut self) {
        // Arrangement gestures run after onboarding has released input.
        // Keep this session-local so onboarding tests retain their defaults.
        self.onboarding.load();
        self.onboarding.open=false;
        self.onboarding.music_request=None;
    }
    fn showing_piano(&self)->bool{self.onboarding_stage.piano.is_some()||self.piano_workspace.active}
    fn passthrough(&self)->bool{
        if self.showing_piano(){crate::workstation::piano_appearance::editor_passthrough(self.piano_workspace.active && self.editor.is_cc())}else{self.settings.passthrough()}
    }

    pub(crate) fn saved_session_path(&self)->Option<std::path::PathBuf>{self.project.selected_path().map(std::path::Path::to_owned)}
    pub(crate) fn noise_canceling_active(&self) -> bool {
        self.visual.is_some() && !self.parked && !self.track_io.noise_canceling_off
    }
    fn browser_enabled(&self)->bool { crate::workstation::panel_pages::shown(6) }
    fn browser_groups(&self,view:Viewport,motion:&crate::workstation::panel_motion::Snapshot,options:crate::workstation::panel_layout::Options)->Result<Value,String>{
        let mut catalog=self.plugins.catalog();catalog.extend(self.plugin_browser.library.entries.iter().cloned());catalog.extend(self.arrangement.browser_midi_clips());
        let groups=crate::workstation::plugin_browser::layout_sections(view,motion,options,&catalog,self.plugin_browser.category,self.plugin_browser.scroll,&self.plugin_browser.query,self.plugin_browser.error.as_deref().or(self.audio_import.notice.as_deref()),&self.plugin_browser.collapsed)?.search_focus(self.plugin_browser.search_active).presentation(self.plugin_browser.category,self.plugin_browser.selected());
        self.arrangement.viewports.presentation(view,motion,options,if self.browser_enabled(){groups}else{json!([])})
    }
    #[cfg(test)]
    pub(crate) fn enable_edge_hover_fixture(&mut self) {
        self.settings.enable_edge_hover_fixture();
    }
    #[cfg(test)] pub(crate) fn frozen_observer(&self)->&Value { &self.frozen_view }
    #[cfg(test)] pub(crate) fn mobile_test_layout(&mut self){self.motion.set_mobile_page(Some(MobilePage::Timeline));self.viewport=None;}
    fn desktop_panel_navigation(&mut self, window:&Value, editor_input:&mut Value)->([bool;5],bool) {
        // A loaded clip survives Tab/Escape so its viewport can be restored.
        // Only the visible piano workspace owns the panel navigation keys.
        let editing=self.summer_visible || self.summer_shortcut || self.piano_workspace.active || self.plugin_browser.search_active || self.galaxy.active()
            || (editor_input["shift"]==true && editor_input["arrows"][2]==true);
        let pointer=editor_input["pointer"].as_array().and_then(|p|Some([p.first()?.as_f64()?,p.get(1)?.as_f64()?]));
        let bar_shift=self.arrangement.wants_bar_shift(pointer);
        let mut overview=self.canvas_scale_target.unwrap_or(self.canvas_scale)<0.999;
        if !editing && !bar_shift && window["flight"]["workstation"]["overview"]==true {
            let wheel=editor_input["wheel"][1].as_f64().unwrap_or(0.);
            if (!overview && wheel<0.) || (overview && wheel>0.) {
                overview=wheel<0.;
            }
            // Own the complete Shift-wheel gesture, including repeated ticks
            // at either overview limit. Leaking those ticks pans the timeline
            // away from its clips after the first tick changes the layout.
            editor_input["wheel"]=json!([0.,0.]);
        }
        if editing {overview=false;}
        let keys=std::array::from_fn(|i| !editing && i<4 && window["flight"]["workstation"]["panels"][i]==true);
        // Space remains the shared audio transport.
        (keys,overview)
    }
    fn consumes_escape(&self)->bool {
        self.plugin_browser.search_active || self.motion.fullscreen_target().is_some() || self.motion.fullscreen_animating() || self.settings.open || self.piano_workspace.active || self.spatial_mix.is_interacting()
            || self.arrangement.is_interacting() || (!self.spatial_view && self.arrangement.has_range()) || (self.browser_selection.owns_pointer() || self.plugin_browser.owns_pointer())
    }
    fn status(&self) -> Value {
        let panels=Edge::ALL.map(|edge| json!({"edge":edge.name(),
            "open":self.motion.is_open(edge),"extension":self.motion.extension(edge),
            "slim":self.motion.is_slim(edge),"visual_extension":self.motion.effective_extension(edge),"expanded":self.motion.is_expanded(edge)}));
        let mut status=json!({"open":self.visual.is_some(),"visual":self.visual,"animating":self.event.is_some(),
            "drum_rack_open":self.drum_ui.open,"drum_rack_notice":self.drum_ui.notice,
            "quick_search":{"open":self.plugin_browser.quick.open,"query":self.plugin_browser.query},"browser":self.browser_selection.status(),"browser_enabled":self.browser_enabled(),"viewports":self.arrangement.viewports.status(),"bottom_panel":self.bottom.packet,"track_io":self.track_io.presentation(),"track_io_error":self.track_io_error,
            "mix_preview":{"phase":self.piano_workspace.mix_preview["phase"],"revision":self.piano_workspace.mix_preview["revision"],"generation":self.piano_workspace.mix_preview["generation"],"progress":self.piano_workspace.mix_preview["progress"],"error":self.piano_workspace.mix_preview["error"]},
            "computer_midi_keyboard":self.midi_sender.status(),
            "computer_keyboard_controls":self.keyboard_controls.presentation(self.midi_sender.enabled()),"midi_sender_error":self.midi_sender_error,
            "tutorial":self.tutorial.status(),"security_camera":self.camera_view,"settings_open":self.settings.open,"clip_finish":self.settings.clip_finish(),"lightbox":self.settings.packet(),
            "fullscreen_panel":self.motion.fullscreen_target().map(Edge::name),"panel_view":self.motion.panel_view(),"origami_mode":self.origami_control.mode.caption(),"mobile_page":self.motion.mobile_page().map(MobilePage::name),"mobile_animating":self.motion.mobile_animating(),
            "transport_pressure":self.transport_controls.pressure,
                "loop_control":{"enabled":self.arrangement.loop_enabled(),"pressure":self.loop_control.pressure},"transport_notice":self.transport_notice,
            "audio_startup_error":self.audio_startup_error,
            "frames":self.frames,"piano_roll":self.editor.status(),"piano_workspace":self.piano_workspace.status(),"editor_error":self.editor_error,
            "spatial_mix":{"enabled":false,"status":"disabled"},"spatial_error":self.spatial_error,
            "arrangement":self.arrangement.status(),"arrangement_error":self.arrangement_error,
            "spatial_view":self.spatial_view,"playhead_seconds":self.playhead_seconds,
            "panels":panels});
        // The mixer can live on a different edge from the inserts/editor.
        // Report the same mounted controls as the renderer for hit testing.
        status["mixer_panel"]=self.side_mixer.packet.clone();
        status["panel_animations"]=json!(self.motion.animations_enabled());
        status["audio_library_entries"]=json!(self.plugin_browser.library.entries.len());
        status["sample_galaxy"]=self.galaxy.status();
        status["audio_import_notice"]=json!(self.audio_import.notice);
        status["sample_rate_choice_open"]=json!(self.rate_import.active());
        status["audio_library_error"]=json!(self.plugin_browser.error);
        status["noise_canceling"]=json!(!self.track_io.noise_canceling_off);status["resident"]=json!(self.resident);status["parked"]=json!(self.parked);status["computer_screen"]=json!(self.computer_screen);status["computer_camera"]=self.computer_camera.clone();status["audio_rays"]=json!(self.audio_rays);status["eyewear"]=json!(self.eyewear);status["headset_camera"]=json!(self.headset_camera);status
    }
    fn begin_event(&mut self, host: &mut Host) -> Result<(), String> {
        if let Some(event) = &self.event {
            host.invoke("AudicleSystem.Resume", event.clone())?;
        } else {
            let event = host.invoke("AudicleSystem.Create", Value::Null)?;
            self.event = Some(event.clone());
            host.invoke("AudicleSystem.Ready", event.clone())?;
            host.invoke("AudicleSystem.Go", event)?;
        }
        Ok(())
    }
    fn view(
        &mut self,
        host: &mut Host,
        viewport: [f64; 2],
        framebuffer: [f64; 2],
        capture: bool,
    ) -> Result<(), String> {
        let motion = self.motion.snapshot();
        let view=Viewport {width:viewport[0],height:viewport[1],canvas_scale:self.canvas_scale};
        let options=self.origami_control.mode.options(self.swap_sides,self.swap_horizontal);
        let preview=self.onboarding_stage.piano.as_ref();
        let piano_workspace=preview.map(|p|&p.workspace).unwrap_or(&self.piano_workspace);
        let piano_editor=preview.map(|p|&p.editor).unwrap_or(&self.editor);
        let piano_active=preview.is_some()||self.piano_workspace.active;

        let rect=if piano_active {crate::workstation::piano_workspace::outer(view)}else{piano_roll_scene::timeline_canvas(view,&motion,options,self.keyboard_controls.timeline_unfitted,true)?};
        let rack_visible=self.drum_ui.open && !piano_active && if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::visible(5,&motion)}else{motion.panel_visible(Edge::Bottom)};
        let panel=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::rect(crate::workstation::panel_pages::active_bottom().unwrap_or(2),view,&motion,options)?}else{crate::workstation::panel_layout::visual_bounds(view,&motion,options)?[1]};
        let layout=self.bottom.controls.layout(crate::workstation::bottom_panel::Rect{x:panel.x,y:panel.y,w:panel.width,h:panel.height},&Default::default());
        self.drum_ui.set_reference_height(view.height*view.canvas_scale);
        self.drum_ui.set_panel_bounds(crate::workstation::piano_roll::Rect{left:panel.x,top:panel.y,width:panel.width,height:panel.height});
        self.drum_ui.center_pads_on(drum_facet(view,&motion,options)?);
        self.drum_ui.place(crate::workstation::piano_roll::Rect{left:layout.content.x,top:layout.content.y,width:layout.content.w,height:layout.content.h});

        let bubbles=if rack_visible {self.drum_ui.bubbles(view)}else{piano_workspace.presentation(piano_editor,rect,view)};
        let mut timeline=if piano_active {piano_workspace.timeline(piano_editor,rect)} else if rack_visible && (!motion.timeline_visible() || self.spatial_view) {self.drum_ui.timeline()} else if self.spatial_view {Value::Null} else {
            let mut packet=self.arrangement.presentation(self.drum_ui.timeline_rect(rect),self.playhead_seconds,Value::Null);
            packet["rack_controls"]=if rack_visible {self.drum_ui.packet()}else{json!([])};
            packet["rack_pads"]=if rack_visible {self.drum_ui.pads()}else{json!([])};
            packet["rack_clip"]=self.drum_ui.clip();packet
        };
        if timeline.is_object(){timeline["clip_finish"]=json!(self.settings.clip_finish());timeline["liquid_ink_color"]=json!(self.settings.liquid_ink_color());timeline["waveform_palette"]=json!(self.settings.waveform_palette());}
        let mut request=json!({
                "entity":self.visual.as_ref().ok_or("workstation is closed")?["entity"],
                "preamp_split":motion.preamp_split,"slim":motion.slim,"fullscreen":motion.fullscreen,"extensions":motion.extensions,"open":motion.open,"opening_order":motion.opening_order,"mobile_page":motion.mobile_page.map(MobilePage::name),"mobile_progress":motion.mobile_progress,
                "left_width_scale":motion.left_width_scale,"bottom_height_scale":motion.bottom_height_scale,
                "overview_hide":motion.overview_hide,"canvas_scale":self.canvas_scale,
                "swap_sides":self.swap_sides,"swap_horizontal":self.swap_horizontal,"origami":options.origami,"fixed_top":options.fixed_top,
                "width":viewport[0],"height":viewport[1],"framebuffer":framebuffer,"capture":capture,"style_time":self.style_time,
                "camera_view":self.camera_view,"computer_camera":self.computer_camera,"audio_rays":self.audio_rays,
                "computer_screen":self.computer_screen,"passthrough":self.passthrough(),"standalone":!self.embedded,
                "piano_scene":piano_workspace.scene(piano_editor,rect),
                "lightbox":self.settings.packet(),
                "transport_pressure":self.transport_controls.pressure,
                "computer_keyboard_controls":self.keyboard_controls.presentation(self.midi_sender.enabled()),
                "browser_disabled":false,
                "browser_labels":self.browser_groups(view,&motion,options)?,
                "track_io":self.track_io.presentation(),"loop_control":{"enabled":self.arrangement.loop_enabled(),"pressure":self.loop_control.pressure},"plugins":({let mut packet=self.plugins.presentation();packet["navigation"]=json!(false);packet["hide_mixer"]=json!(true);packet}),"bottom_panel":self.bottom.packet,"bubbles":bubbles,"spheres":if self.spatial_view && !piano_active {
                    self.spatial_mix.presentation(rect,view)
                } else { Value::Null },
                "timeline":timeline
            });
        if !self.insert_holograms.is_empty() && !self.galaxy.active() && !piano_active {
            request["track_io"]["insert_holograms"]=json!(self.insert_holograms);
        }
        request["mixer_panel"]=self.side_mixer.packet.clone();
        self.galaxy.section_layout(viewport);
        let galaxy=self.galaxy.frame(viewport[0],viewport[1]);
        if galaxy.active {
            request["timeline"]=Value::Null;
            request["bubbles"]=Value::Null;
            request["spheres"]=Value::Null;
            request["piano_scene"]=Value::Null;
            request["browser_labels"]=Value::Null;
        }
        request["sample_galaxy"]=json!(galaxy);
        if request["plugins"].is_object() {
            request["plugins"]["edison_style"]=json!(self.settings.edison_style());
        }
        // Housing is a theme appearance choice. Bind it to both mixer layouts
        // after their packet preparation, including live Settings previews.
        for key in ["bottom_panel", "mixer_panel"] {
            if request[key].is_object() {
                request[key]["meter_housing"]=json!(self.settings.meter_housing());
                request[key]["fader_housing"]=json!(self.settings.fader_housing());
            }
        }
        host.invoke("WorkstationPanelSystem.View",request)?;
        Ok(())
    }
    fn flush_midi(&mut self,host:&mut Host)->Result<(),String>{
        let events=self.midi_sender.events();
        let controllers=self.midi_sender.controller_events();
        if (!events.is_empty()||!controllers.is_empty())&&!host.system_enabled("EnvironmentAudioSystem"){return Err("MIDI audio connection is unavailable".into());}
        for (track,cc,value) in controllers {
            host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":track,"controller":cc,"value":value}))?;
            self.midi_sender.acknowledge_controller(track,cc,value);
        }
        for event in events{
            let mut request=event.request();
            if let Some(ms)=self.midi_sender.browser_release_ms(&event) {
                request["browser_gate_ms"]=json!(ms);
            }
            // Keep the physical key as release identity; cents carry the clip's
            // retuning into the native-clock renderer and recording adapter.
            if self.piano_workspace.active {
                let edo=self.editor.status()["edo"].as_u64().unwrap_or(12)as u16;
                request["tuning_cents"]=json!((crate::workstation::piano_tuning::semitones(event.pitch,edo)-f64::from(event.pitch))*100.);
            }
            host.invoke("EnvironmentAudioSystem.MidiInput",request)?;
            self.midi_sender.acknowledge(&event);
        }
        Ok(())
    }
    fn close(&mut self, host: &mut Host, retain: bool) -> Result<(), String> {
        for event in self.settings.midi.close(){
            let _=host.invoke("EnvironmentAudioSystem.MidiInput",event);
        }
        self.rhythm.close();
        crate::workstation::sample_galaxy::publish(Default::default());
        crate::workstation::localization::clear_input();
        self.audio_import.close();
        self.drum_sample_picker.close();
        self.rate_import.close();
        self.track_freeze.close(host)?;
        self.drum_ui.cancel(retain);
        if host.system_enabled("WorkstationDataSystem") {
            let snapshot=host.workstation_snapshot_shared()?.document;
            if snapshot["drum_rack"]["preview"]==true {
                host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":snapshot["revision"],"action":"preview","enabled":false}))?;
            }
        }
        // Commit the final recorded take before persisting a normal close.
        let recording=host.workstation_snapshot_shared()?.live["recording"]["recording"]==true;
        if recording && host.system_enabled("EnvironmentAudioSystem") {
            host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;
        }
        let project_save=self.project.flush(host);
        self.bottom.cancel(false);
        self.midi_sender.release_all();
        let midi_cleanup=self.flush_midi(host);
        crate::native_services::stock_performance_keyboard(false);
        if host.system_enabled("EnvironmentAudioSystem") {
            let _=host.invoke("EnvironmentAudioSystem.PreviewAudio",json!({"stop":true}));
        }
        if crate::workstation::onboarding_audio::native(){crate::workstation::onboarding_audio::presentation(host.root(),false,false);self.onboarding_audio_state=None;}
        self.transport_controls.cancel_pointer();
        self.track_io.cancel();
        self.loop_control.cancel();
        self.origami_control.cancel();
        self.settings.cancel();
        crate::workstation::background::set_vr_available(false);
        self.tutorial.cancel_pointer();
        self.camera_view=Value::Null;
        self.keyboard_controls.cancel();
        self.keyboard_popout.cancel();
        // A plugin-window failure must not strand this scene's Entity/Audicle.
        // Report it after releasing the workstation's own resources.
        let plugin_cleanup=if crate::platform_profile::CURRENT.desktop_plugins() {
            host.invoke("PluginConnectionSystem.Command",json!({"op":"hide"})).map(|_|())
        } else {Ok(())};
        if host.system_enabled("WorkstationExportSystem") {
            host.invoke("WorkstationExportSystem.Close", Value::Null)?;
        }
        // Retain handles on a failed release so Close can be retried.
        if let Some(visual) = self.visual.clone() {
            if !self.parked && !self.browser_ghost.is_null() {
                host.invoke("GraphicsConnectionSystem.CursorLabel",json!({"entity":visual["entity"],"label":null}))?;
            }
            if !self.parked && !self.plugin_surface.is_null(){host.invoke("GraphicsConnectionSystem.PluginSurface",json!({"entity":visual["entity"],"surface":null}))?;}
            if retain && self.resident {
                if !self.parked {host.invoke("GraphicsConnectionSystem.ParkWorkstation",visual)?;}
                self.parked=true;
            }else{
                host.invoke("AppearanceSystem.Release", visual.clone())?;
                host.invoke("EntitySystem.Remove", visual)?;
                self.visual = None;self.resident=false;self.parked=false;
            }
        }
        host.invoke(if retain && self.resident {"WorkstationPanelSystem.Suspend"}else{"WorkstationPanelSystem.Release"}, Value::Null)?;
        if let Some(event) = self.event.clone() {
            host.invoke("AudicleSystem.Cancel", event)?;
            self.event = None;
        }
        self.previous = [false; 5];
        self.viewport = None;
        self.framebuffer = None;
        if retain {
            // The editor's zero-sized canvas path cancels an uncommitted
            // gesture while retaining the open clip, selection and viewport.
            self.editor.update(&Default::default(),crate::workstation::piano_roll::Rect {
                left:0.,top:0.,width:0.,height:0.},0.)?;
        } else {
            self.motion = Motion::default();
            self.canvas_scale = 1.;
            self.canvas_scale_target = None;
            self.editor.close();
            self.piano_workspace=Default::default();
            self.arrangement=Arrangement::default();
            self.spatial_view=false;
        }
        self.arrangement.cancel_interaction();
        self.arrangement_error=None;
        self.view_held=false;
        self.playhead_seconds=None;
        self.audio_startup_error=None;
        self.browser_capture=false;
        self.browser_selection.cancel();
        self.plugin_browser.cancel();
        self.plugin_browser.close_quick();
        self.plugin_browser.quick=Default::default();
        self.plugin_surface=Value::Null;self.insert_holograms.clear();
        self.browser_ghost=Value::Null;
        self.range_overlay=Value::Null;
        self.caption.clear();
        self.retained=retain;
        self.editor_error=None;
        self.editor_left_held=false;
        self.spatial_mix.close();
        self.spatial_error=None;
        if let Some(frames)=self.step_timings.take(){
            let report=json!({"stage_names":STEP_STAGE_NAMES,"frames_ms":frames,"omitted":self.step_timings_omitted,
                "presentation_keys":self.presentation_keys,"shared_snapshot":self.shared_snapshot,"scope":"Adjacent Step wall intervals through status and large Value cleanup; excludes timing append, remaining local drops and outer Host invocation."});
            std::fs::write(host.output_root().join("workstation-step-stages.json"),serde_json::to_vec(&report).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        }
        plugin_cleanup.and(midi_cleanup).and(project_save)
    }

    fn open_roll(&mut self, host:&mut Host, id:Option<&str>) -> Result<(),String> {
        self.open_roll_inner(host,id)?;
        self.arrangement.cancel_interaction();
        self.browser_capture |= self.editor_left_held;
        self.editor_error=None;
        self.arrangement_error=None;
        Ok(())
    }

    fn open_roll_inner(&mut self, host:&mut Host, id:Option<&str>) -> Result<(),String> {
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let id=id.or_else(||self.arrangement.selected_clip())
            .ok_or("Select and double-click an existing MIDI or CC clip to edit it")?;
        // Patterns share the note scheduler for playback only. Open their
        // owning bank instead of ever passing generated notes to the editor.
        if let Some(index)=snapshot["drum_rack"]["instances"][id].as_u64() {
            let page=snapshot["drum_rack"]["instance_pages"][id].as_u64().unwrap_or(0);
            if snapshot["drum_rack"]["page"]!=page {
                host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":snapshot["revision"],"action":"page","page":page}))?;
            }
            self.drum_ui.open_pattern(index as usize);
            self.bottom.follow_pad(snapshot["drum_rack"]["channels"][index as usize]["track"].as_str().map(str::to_owned),None);
            self.bottom.controls.set_page(crate::workstation::bottom_panel::Page::DrumRack,false);
            crate::workstation::panel_pages::activate(5);
            self.bottom_open_requested=true;
            self.piano_workspace.active=false;self.spatial_view=false;self.viewport=None;
            return Ok(());
        }
        self.editor.open(&snapshot,id)?;
        self.drum_ui.cancel(false);
        self.piano_workspace.focus_clip(&snapshot,id);
        self.editor.workspace_time();
        self.spatial_view=false;
        Ok(())
    }

    /// Frame-based consumers need a representable start before arming a
    /// punch or uploading PCM. Reuse the same clock change as a seek.
    fn prepare_timeline_start(&mut self, host:&mut Host, start:f64)->Result<f64,String> {
        if let Some(Action::Rebase{request,revision})=self.arrangement.extension_before(start) {
            self.arrangement_action(host,Action::Rebase{request,revision})?;
            return Ok(request.shift);
        }
        Ok(0.)
    }
    fn change_punch(&mut self,host:&mut Host,range:Option<[f64;2]>,toggle:bool)->Result<String,String>{
        if toggle && host.workstation.with(|s| Ok(s.audio_punch().is_some()))? {
            return host.workstation.with(|s|s.set_audio_punch(None));
        }
        let range=if let Some([a,b])=range {
            let shift=self.prepare_timeline_start(host,a)?;
            Some([a+shift,b+shift])
        } else {None};
        host.workstation.with(|s|if toggle{s.toggle_audio_punch(range)}else{s.set_audio_punch(range)})
    }
    fn timeline_choice(&mut self,host:&mut Host,item:&Value)->Result<(),String>{
        let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        if item["revision"]!=doc["revision"] {return Err("Timeline changed. Reopen the menu.".into());}
        let track=item["track"].as_str().unwrap_or("");
        let action=item["timeline"].as_str().ok_or("Missing timeline action")?;
        let mut request=json!({"document_revision":doc["revision"],"ids":item["ids"]});
        let hook=match action {
            "copy"|"cut"|"delete"=>{
                if action!="delete" {
                    host.workstation.with(|s|s.copy_timeline(&request))?;
                    if action=="copy" {return Ok(());}
                }
                request["undo_label"]=json!(if action=="cut"{"Cut clips"}else{"Delete clips"});
                "WorkstationDataSystem.RemoveClip"
            }
            "paste"=>{
                request=json!({"action":"paste","document_revision":doc["revision"],"start_seconds":item["seconds"],"track":track,"undo_label":"Paste clips"});
                "WorkstationDataSystem.EditClip"
            }
            "create"=>return self.arrangement_action(host,arrangement::create_clip(&doc,track,item["seconds"].as_f64().ok_or("Missing time")?)?),
            "freeze"=>{
                if !doc["tracks"].as_array().is_some_and(|rows|rows.iter().any(|t|t["id"]==track&&t["frozen"]!=true)){return Err("Choose an unfrozen track".into());}
                return self.track_freeze.start(host,track)
            }
            "remove_track"=>{
                request=json!({"id":track,"document_revision":doc["revision"],"undo_label":"Delete track"});
                "WorkstationDataSystem.RemoveTrack"
            }
            "track_option"=>{
                if let Some(children)=item["children"].as_array(){
                    let mut rows=children.clone();
                    for row in &mut rows {
                        row["timeline"]=json!("track_option");row["track"]=json!(track);row["revision"]=doc["revision"].clone();
                    }
                    self.choice.context("TRACK COLOR",rows,self.choice_origin);
                }else{
                    crate::workstation::track_color::apply(host,track,item["value"].as_i64().ok_or("Missing track option")?)?;
                    self.arrangement.sync(&host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?)?;
                }
                return Ok(())
            }
            "rename_bus" => {
                let bus = doc["buses"].as_array().into_iter().flatten()
                    .find(|b| b["id"] == track).ok_or("Bus no longer exists")?;
                let reply = host.invoke("PluginConnectionSystem.Menu",
                    json!({"text_entry":{"title":"RENAME BUS","value":bus["name"]}}))?;
                if reply["cancelled"] == true { return Ok(()); }
                let name = reply["name"].as_str().unwrap_or("").trim();
                if name.is_empty() { return Err("Enter a bus name".into()); }
                if bus["name"] == name { return Ok(()); }
                self.begin_event(host)?;
                host.invoke("WorkstationDataSystem.SetBus",json!({
                    "document_revision":doc["revision"],"id":track,"name":name,"undo_label":"Rename bus"
                }))?;
                self.viewport=None;
                return Ok(());
            }
            _=>return Err("Unknown timeline action".into())
        };
        self.begin_event(host)?;
        let result=host.invoke(hook,request)?;
        self.arrangement.sync(&host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?)?;
        if let Some(ids)=result["selected_clips"].as_array(){self.arrangement.select_copies(ids);}
        else if let Some(id)=result["selected_clip"].as_str(){self.arrangement.select_clip(id);}
        else {self.arrangement.deselect();}
        Ok(())
    }
    fn paste_row(&self,host:&Host,track:&str,seconds:f64,revision:&Value)->Result<Value,String>{
        let enabled=seconds>=0. && host.workstation.with(|s|Ok(s.can_paste_timeline(Some(track))))?;
        Ok(json!({"timeline":"paste","label":"Paste here","track":track,"seconds":seconds,"enabled":enabled,"revision":revision}))
    }
    fn arrangement_action(&mut self, host:&mut Host, action:Action)->Result<(),String> {
        self.begin_event(host)?;
        match action {
            Action::Document{hook,request}=>{
                let selected=request["id"].as_str().map(str::to_owned);
                let result=host.invoke(hook,request);
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let old_zero=self.arrangement.timeline_zero();
                self.arrangement.sync(&snapshot)?;
                let delta=self.arrangement.timeline_zero()-old_zero;
                if delta!=0. {self.playhead_seconds=self.playhead_seconds.map(|p|(p+delta).max(0.));}
                let response=result?;
                if hook=="WorkstationDataSystem.CreateRangeClips"{
                    if let Some(id)=response["selected_clip"].as_str(){self.arrangement.select_clip(id);}
                    let notice=response["rejected"].as_array().filter(|a|!a.is_empty()).map(|a|a.iter().map(|v|format!("{}: {}",v["kind"].as_str().unwrap_or("clip"),v["reason"].as_str().unwrap_or("range rejected"))).collect::<Vec<_>>().join("; "));
                    self.arrangement.set_notice(notice);
                }
                if let Some(id)=selected {
                    if hook=="WorkstationDataSystem.PutTrack" {self.arrangement.select_track(&id);}
                    if hook=="WorkstationDataSystem.PutClip" {self.arrangement.select_clip(&id);}
                }
            }
            Action::MeterClipMenu(id)=>{
                crate::workstation::meter_track::open_menu(host,&id)?;
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;self.arrangement.sync(&snapshot)?;
            }
            Action::TimeMenu(t,target)=>{
                let ((count,bytes,revision),punch)=host.workstation.with(|s|Ok((s.unused_audio_summary(),s.audio_punch())))?;
                let mut rows=self.arrangement.time_choices(t,punch);
                if count>0 {
                    rows.push(json!({"label":format!("Remove {count} unused sources from project ({:.1} MiB) · Keep files",bytes as f64/1048576.),
                        "edit":{"action":"clear_unused","reviewed_revision":revision,"undo_label":"Remove unused sources"}}));
                }
                if let Some(track)=target {
                    let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                    if doc["tracks"].as_array().is_some_and(|ts|ts.iter().any(|tr|tr["id"]==track&&tr["kind"]=="midi"&&tr["frozen"]!=true)) {
                        rows.insert(0,json!({"label":"Create MIDI clip","timeline":"create","track":track,"seconds":t,"revision":doc["revision"],"enabled":t>=0.}));
                    }
                    rows.insert(0,self.paste_row(host,&track,t,&doc["revision"])?);
                }
                self.choice.context("TIMELINE",rows,self.choice_origin)
            },
            Action::ClipMenu(id)=>{
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;let clip=snapshot["clips"].as_array().and_then(|a|a.iter().find(|c|c["id"]==id)).cloned().ok_or("clip disappeared")?;
                let group=self.arrangement.selection_ids().len()>1;
                let audio=clip["kind"]=="audio";let musical=clip["kind"]=="midi";let mut items=vec![json!({"label":if group{"Duplicate selection"}else{"DUPLICATE CLIP"},"value":2})];
                if audio||musical{items.insert(0,json!({"label":if audio{"OPEN AUDIO EDITOR..."}else{"OPEN PIANO ROLL..."},"value":0}));items.push(json!({"label":if clip["loop_range"].is_array(){"DISABLE CLIP LOOP"}else{"ENABLE CLIP LOOP"},"value":1}));items.push(json!({"label":"SOURCE START...","value":3}));
                    if musical || crate::workstation::WARP_EDITOR_ENABLED {
                        items.push(json!({"label":"STRETCH TO HALF LENGTH","value":4}));
                        items.push(json!({"label":"STRETCH TO DOUBLE LENGTH","value":5}));
                    }
                }
                if audio||musical {
                    items.push(json!({"label":match (group,clip["clip_style"]["muted"]==true){(true,true)=>"Unmute selection",(true,false)=>"Mute selection",(false,true)=>"Unmute clip",_=>"Mute clip"},"value":6}));
                }
                items.push(json!({"label":if group{"Selection color…"}else{"Clip color…"},"value":7}));
                if audio {
                    items.push(json!({"label":"Fade in curve…","value":8}));
                    items.push(json!({"label":"Fade out curve…","value":10}));
                    if self.arrangement.selection_ids().len()==2 {
                        items.push(json!({"label":"Equal power crossfade","value":11}));
                    }
                }
                if self.arrangement.selection_ids().len()>1{
                    let same_lane=snapshot["clips"].as_array().into_iter().flatten()
                        .filter(|c|c["id"].as_str().is_some_and(|key|self.arrangement.selection_ids().contains(key)))
                        .all(|c|c["track"]==clip["track"] && c["lane"]==clip["lane"] && c["output"]==clip["output"]);
                    items.insert(0,json!({"label":"Consolidate selected clips","value":9,"enabled":same_lane}));
                }
                let Some(choice)=self.choice_reply.take() else {
                    for item in &mut items {item["clip"]=json!(id);}
                    let ids=if group {json!(self.arrangement.selection_ids())}else{json!([id])};
                    let command=|label:&str,op:&str|json!({"label":label,"timeline":op,"ids":ids,"revision":snapshot["revision"]});
                    let mut rows=vec![command("Cut","cut"),command("Copy","copy"),self.paste_row(host,clip["track"].as_str().unwrap_or(""),self.arrangement.menu_time,&snapshot["revision"])?];
                    rows.extend(items);
                    rows.push(command(if group{"Delete selection"}else{"Delete clip"},"delete"));
                    self.choice.context(if group{"SELECTED CLIPS"}else{"CLIP"},rows,self.choice_origin);return Ok(())
                };
                let choice=json!({"selection":choice["value"]});
                let mut edit=None;match choice["selection"].as_u64(){
                    Some(0)=>{self.arrangement.select_clip(&id);if audio{self.bottom.follow_pad(None,None);self.bottom.controls.open_clip_editor(false);self.bottom_open_requested=true;}else{self.open_roll(host,Some(&id))?;}},
                    Some(1)=>{edit=Some(("WorkstationDataSystem.SetClipLoop",json!({"id":id,"enabled":!clip["loop_range"].is_array()})));},
                    Some(2)=>{edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"duplicate"})));},
                    Some(3)=>{
                        let source=if audio{clip["source_offset_seconds"].as_f64().unwrap_or(0.)}else{clip["clip_window"]["offset"].as_f64().unwrap_or(0.)};
                        self.choice.context("SOURCE START",[-1.,-0.1,-0.01,-0.001,0.001,0.01,0.1,1.,-source].iter().enumerate().map(|(i,d)|json!({"label":format!("Source start  {:.6} s",(source+d).max(0.)),"clip":id,"value":300+i})).collect(),self.choice_origin);
                    },
                    Some(i @ 300..=308)=>{
                        let source=if audio{clip["source_offset_seconds"].as_f64().unwrap_or(0.)}else{clip["clip_window"]["offset"].as_f64().unwrap_or(0.)};
                        let d=[-1.,-0.1,-0.01,-0.001,0.001,0.01,0.1,1.,-source][i as usize-300];
                        edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"source_start","seconds":(source+d).max(0.)})));
                    },
                    Some(9)=>edit=Some(("WorkstationDataSystem.EditClip",json!({"action":"consolidate","ids":self.arrangement.selection_ids()}))),
                    Some(6)=>edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"style","muted":clip["clip_style"]["muted"]!=true}))),
                    Some(7)=>{
                        let mut colors=vec![json!({"label":"Follow lane color","clip":id,"value":99})];
                        for (i,(label,color)) in crate::workstation::track_color::PRESETS.iter().enumerate(){colors.push(json!({"label":label,"clip":id,"value":100+i,"color":color}));}
                        self.choice.context("CLIP COLOR",colors,self.choice_origin);
                    },
                    Some(11)=>edit=Some(("WorkstationDataSystem.EditClip",json!({"action":"crossfade","ids":self.arrangement.selection_ids(),"undo_label":"Crossfade clips"}))),
                    Some(which @ (8|10))=>{
                        let offset=if which==8 {200}else{210};
                        let selected=if which==10{clip["clip_style"]["out_curve"].as_u64()}else{None}.or_else(||clip["clip_style"]["curve"].as_u64()).unwrap_or(0);
                        self.choice.context("FADE CURVE",["Linear","Quadratic","Square root","Smooth S","Equal power"].iter().enumerate().map(|(i,label)|json!({"label":if selected==i as u64{format!("✓ {label}")}else{label.to_string()},"clip":id,"value":offset+i})).collect(),self.choice_origin)
                    },
                    Some(i @ 99..=109)=>edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"style","color":if i==99{None}else{Some(crate::workstation::track_color::PRESETS[i as usize-100].1)}}))),
                    Some(i @ (200..=204|210..=214))=>edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"style","edge":if i>=210{"out"}else{"in"},"curve":i%10}))),
                    Some(i @ 4..=5) if musical || crate::workstation::WARP_EDITOR_ENABLED =>{edit=Some(("WorkstationDataSystem.EditClip",json!({"id":id,"action":"stretch","duration_seconds":clip["duration_seconds"].as_f64().unwrap()*if i==4{0.5}else{2.}})));},_=>{}
                }
                if let Some((hook,mut request))=edit{
                    if group && (request["action"]=="duplicate" || (request["action"]=="style" && request.get("curve").is_none())) {
                        request["ids"]=json!(self.arrangement.selection_ids());
                        if request["action"]=="style" {request["action"]=json!("selection_style");}
                    }
                    request["document_revision"]=snapshot["revision"].clone();match host.invoke(hook,request){Ok(result)=>{let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;self.arrangement.sync(&fresh)?;if let Some(ids)=result["selected_clips"].as_array(){self.arrangement.select_copies(ids);}else if let Some(id)=result["selected_clip"].as_str(){self.arrangement.select_clip(id);}},Err(e)=>self.arrangement.set_notice(Some(e))}}
            }
            Action::OpenAudioPlaylistMenu(id)=>{
                self.arrangement.cancel_interaction();
                let result=crate::workstation::audio_playlist_menu::open(host,&id);
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                self.arrangement.sync(&snapshot)?;
                result?;
            }
            Action::TrackMenu(id)=>{
                self.arrangement.cancel_interaction();
                let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let track=doc["tracks"].as_array().and_then(|ts|ts.iter().find(|t|t["id"]==id)).ok_or("Track disappeared")?;
                let mut rows=crate::workstation::track_color::menu(track);
                for row in &mut rows {row["timeline"]=json!("track_option");}
                if matches!(track["kind"].as_str(),Some("audio"|"midi")) {
                    rows.push(json!({"label":if track["frozen"]==true{"Track frozen"}else{"Freeze track"},"timeline":"freeze","enabled":track["frozen"]!=true}));
                }
                rows.push(json!({"label":"Delete track","timeline":"remove_track"}));
                for row in &mut rows {row["track"]=json!(id);row["revision"]=doc["revision"].clone();}
                self.choice.context("TRACK",rows,self.choice_origin);
            }
            Action::OpenWaveform(id)=>{self.arrangement.select_clip(&id);self.bottom.follow_pad(None,None);self.bottom.controls.open_clip_editor(false);self.bottom_open_requested=true;}
            Action::OpenTrackPlugins(id)=>{
                self.arrangement.select_track(&id);
                self.bottom.selected_bus=None;self.plugins.selected=Some(id);self.plugins.scroll=0.;
                self.bottom.controls.page=crate::workstation::bottom_panel::Page::Plugins;
                self.plugins.set_bottom_page(self.bottom.controls.page.index());
                self.bottom_open_requested=true;
            }
            Action::OpenMida(id)=>{
                crate::workstation::mida::edit(host,&id)?;
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                self.arrangement.sync(&snapshot)?;
            }
            Action::OpenPianoRoll(id)=>{self.open_roll(host,Some(&id))?;}
            Action::Rebase{request,revision}=>{
                let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                if let Some(rate)=audio["transport"]["sample_rate"].as_u64().filter(|r|*r>0){
                    let frame=|seconds:f64|(seconds*rate as f64).round() as u64;
                    let mut command=json!({"action":"rebase","shift_frames":frame(request.shift),
                        "document_revision":revision,"enabled":request.range.enabled,
                        "loop_start_frame":frame(request.range.start),"loop_end_frame":frame(request.range.end)});
                    if let Some(seek)=request.seek{command["start_frame"]=json!(frame(seek));}
                    host.invoke("EnvironmentAudioSystem.Transport",command)?;
                }else{
                    host.invoke("WorkstationDataSystem.RebaseTimeline",json!({"document_revision":revision,"shift_seconds":request.shift}))?;
                }
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                self.arrangement.accept_rebase(&snapshot,request)?;
                self.playhead_seconds=request.seek.or_else(||self.playhead_seconds.map(|p|p+request.shift));
            }
            Action::SetLoop(range)=>{
                let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                let rate=audio["transport"]["sample_rate"].as_u64().filter(|r|*r>0).ok_or("audio transport is not prepared")?;
                host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"loop","enabled":range.enabled,
                    "loop_start_frame":(range.start*rate as f64).round() as u64,
                    "loop_end_frame":(range.end*rate as f64).round() as u64}))?;
            }
            Action::Seek(seconds)=>{
                let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                let rate=audio["transport"]["sample_rate"].as_u64()
                    .filter(|r|*r>0).ok_or("audio transport is not prepared")?;
                host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"seek",
                    "start_frame":(seconds*rate as f64).round() as u64}))?;
                self.playhead_seconds=Some(seconds);
            }
        }
        Ok(())
    }

    fn apply_piano_input(&mut self,host:&mut Host,input:&crate::workstation::piano_roll::Input,rect:crate::workstation::piano_roll::Rect,dt:f64)->Result<bool,String>{
        if let Some(request)=self.editor.update(input,rect,dt)? {
            self.begin_event(host)?;
            let result=host.invoke("WorkstationDataSystem.PutClip",request);
            let authoritative=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let sync_error=self.editor.sync(&authoritative).err();
            self.piano_workspace.sync(&authoritative,self.arrangement.selected_track());
            self.editor_error=result.err().or(sync_error);
            if self.editor_error.is_some(){return Ok(false);}
        }
        Ok(true)
    }
    fn browser_action(&mut self,host:&mut Host,action:browser::Action)->Result<(),String> {
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let action=match action {
            browser::Action::NewTrack(kind)=>browser::Action::InsertTrack(kind,self.arrangement.selected_insertion_row()),
            action=>action,
        };
        let action=match action {
            browser::Action::NewTrack(_)=>unreachable!(),
            browser::Action::InsertTrack(kind,_) if matches!(kind,"matrix"|"mix"|"channel")=>{
                let occupied:Vec<Value>=snapshot["buses"].as_array().into_iter().flatten().chain(snapshot["tracks"].as_array().into_iter().flatten()).cloned().chain(snapshot["plugins"]["inserts"].as_array().into_iter().flatten().map(|p|json!({"id":p["track"]}))).collect();
                let id=unused_id(&json!(occupied),kind);
                host.invoke("WorkstationDataSystem.PutBus",json!({"document_revision":snapshot["revision"],"id":id,"kind":kind,"name":crate::workstation::buses::next_name(&snapshot["buses"],kind)}))?;
                self.bottom.selected_bus=Some(id.clone());self.side_mixer.selected_bus=Some(id.clone());if kind!="matrix"{self.plugins.selected=Some(id);}self.bottom.controls.page=crate::workstation::bottom_panel::Page::Mixer;self.bottom_open_requested=true;
                return Ok(());
            }
            browser::Action::InsertTrack("comp",index)=>self.arrangement.create_comp_at(index)?,
            browser::Action::InsertTrack(kind,index)=>arrangement::create_track_at(&snapshot,kind,self.arrangement.parent_insertion_index(index))?,
        };
        self.arrangement_action(host,action)?;
        self.editor.close();self.piano_workspace=Default::default();self.editor_error=None;self.spatial_view=false;
        Ok(())
    }
}

fn unused_id(items:&Value,prefix:&str)->String {
    // Capacities are bounded; this always finds an unused caller-owned identity.
    (1..).map(|i|format!("{prefix}-{i}")).find(|id| !items.as_array()
        .is_some_and(|a|a.iter().any(|v|v["id"].as_str()==Some(id.as_str())))).unwrap()
}

fn feedback(state: &mut State, host: &mut Host, cue: &str) {
    if state.onboarding.open&&crate::workstation::onboarding_audio::native(){let(script,gain)=state.settings.sound(cue);crate::workstation::onboarding_audio::cue(host.root(),script,gain);return;}
    if host.chuck.prepared_entity().is_none() { return; }
    let gains = state.sfx_gains.get_or_insert_with(|| {
        let path = host.root().join("Procedures/chuck/daw/gains.json");
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| serde_json::from_str(include_str!("../../Procedures/chuck/daw/gains.json")).unwrap())
    });
    let (script, preference_gain)=state.settings.sound(cue);
    let gain = gains[cue].as_f64().unwrap_or(1.0).clamp(0.,1.)*preference_gain;
    if gain == 0.0 { return; }
    let result = state.begin_event(host).and_then(|()| host.invoke("ChuckConnectionSystem.Compile",
        json!({"script":script,"feedback_gain":gain})));
    if let Err(error) = result { eprintln!("Workstation SFX {cue}: {error}"); }
}

// Semantic UI feedback is resolved before modal input guards consume clicks.
fn semantic_button_at(surface:&Value,point:[f64;2])->Option<String>{
 surface["groups"].as_array().into_iter().flatten().rev()
 .filter(|g|g["accessibility_hidden"]!=true)
 .flat_map(|g|g["accessibility"].as_array().into_iter().flatten())
 .find(|c|c["role"]=="button"&&c["enabled"]!=false&&serde_json::from_value::<[f64;4]>(c["rect"].clone()).is_ok_and(|r|point[0]>=r[0]&&point[1]>=r[1]&&point[0]<r[0]+r[2]&&point[1]<r[1]+r[3]))
 .and_then(|c|c["id"].as_str().map(str::to_owned))
}
fn semantic_feedback(state:&mut State,host:&mut Host,input:&Value){
 let focused=input["editor"]["focused"]!=false&&input["editor"]["transport_pointer_cancelled"]!=true;
 let hovered=if focused{serde_json::from_value::<[f64;2]>(input["editor"]["pointer"].clone()).ok().and_then(|p|semantic_button_at(&state.plugin_surface,p))}else{None};
 if hovered!=state.sfx_hover{if hovered.is_some(){feedback(state,host,"button_hover");}state.sfx_hover=hovered.clone();}
 state.sfx_semantic_press=false;
 let mut samples:Vec<_>=input["editor"]["transport_pointer_events"].as_array().into_iter().flatten().filter_map(|e|Some((e["left"].as_bool()?,serde_json::from_value::<[f64;2]>(e["pointer"].clone()).ok()?))).collect();
 if let Ok(point)=serde_json::from_value::<[f64;2]>(input["editor"]["pointer"].clone()){samples.push((input["editor"]["left"]==true,point));}
 for (down,point) in samples{if focused&&down&&!state.sfx_button_down{if let Some(id)=semantic_button_at(&state.plugin_surface,point){if !id.starts_with("transport-"){feedback(state,host,"button_click");state.sfx_semantic_press=true;}}}state.sfx_button_down=down;}
 if !focused{state.sfx_button_down=input["editor"]["left"]==true;}
}

fn step(state: &mut State, host: &mut Host, input: &Value) -> Result<Value, String> {
    let was_summer=state.summer_visible;
    let up=input["editor"]["arrows"][2]==true;
    let down=input["editor"]["arrows"][3]==true;
    let navigation=input["editor"]["shift"]==true && (up||down);
    let edge=navigation && !state.summer_shortcut;
    state.summer_shortcut=navigation;
    let can_enter=!state.galaxy.active() && !state.piano_workspace.active && !state.rhythm.active()
        && !state.settings.open && !state.onboarding.open && !state.plugin_browser.search_active
        && input["modal_open"]!=true && input["text_input_active"]!=true && !host.workstation_export.blocks_timeline_commands();
    let toggle=edge && if was_summer { up && !down } else { down && !up && can_enter };
    if toggle||was_summer{
        match host.workstation.with(|s|s.summer_editor(toggle)){Ok(open)=>state.summer_visible=open,Err(e)=>{state.summer_visible=false;state.piano_workspace.notice=Some(e);}}
    }
    let mut section_input;
    let input=if was_summer || state.summer_visible || (navigation && !edge && !state.galaxy.active()) {
        section_input=input.clone();
        section_input["editor"]=json!({"focused":false,"transport_pointer_cancelled":true});
        section_input["keys"]=json!([false,false,false,false,false]);
        &section_input
    }else{input};
    // Full-QWERTY performance owns typing; pointer controls and MIDI remain live.
    let full_guard=if state.midi_sender.capture_typing() && !state.settings.open && !state.onboarding.open
        && input["text_input_active"]!=true && input["browser_search_active"]!=true
        && !state.plugin_browser.search_active && input["editor"]["command"]!=true && input["editor"]["alt"]!=true {
        let mut guarded=input.clone();
        guarded["editor"]=crate::workstation::midi_keyboard::performance_editor(&input["editor"]);
        Some(guarded)
    }else{None};
    let input=full_guard.as_ref().unwrap_or(input);
    let accessible_input=crate::workstation::localization::input(input);let input=&accessible_input;
    let mut stages=StepClock::new(state.step_timings.is_some());
    if state.visual.is_none() {
        return Err("begin the workstation before advancing it".into());
    }
    let dt = input["dt"]
        .as_f64()
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or("workstation dt must be 0..1 seconds")?;
    let aspect = input["aspect"]
        .as_f64()
        .filter(|v| v.is_finite() && (0.2..=8.).contains(v))
        .ok_or("invalid workstation viewport aspect")?;
    let viewport: [f64; 2] = if input["viewport"].is_null() {
        [720. * aspect, 720.]
    } else {
        serde_json::from_value(input["viewport"].clone())
            .map_err(|_| "invalid workstation logical viewport")?
    };
    let framebuffer: [f64; 2] = if input["framebuffer"].is_null() {
        viewport
    } else {
        serde_json::from_value(input["framebuffer"].clone())
            .map_err(|_| "invalid workstation framebuffer")?
    };
    if viewport
        .iter()
        .chain(&framebuffer)
        .any(|v| !v.is_finite() || !(1.0..=16384.).contains(v))
    {
        return Err("workstation viewport dimensions must be within 1..16384".into());
    }
    // The embedded export settings own the same pointer as the timeline.
    // Consume the entire gesture so editing cannot leak through the panel.
    let export_guard=host.workstation_export.panel.as_mut().map(|panel|{
        panel.input(&piano_roll_scene::input(&input["editor"]),viewport);
        let mut guard=input.clone();
        guard["editor"]=json!({"focused":false});
        guard["keys"]=json!([false,false,false,false,false]);
        guard
    });
    let input=export_guard.as_ref().unwrap_or(input);
    let choice_input=piano_roll_scene::input(&input["editor"]);
    if let Some(p)=choice_input.pointer{state.choice_origin=p;}
    let choice_guard=if state.choice.captures_input() {
        if let Some(item)=state.choice.update(&choice_input,viewport){
            if item["timeline"].is_string(){
                if let Err(error)=state.timeline_choice(host,&item){state.arrangement.set_notice(Some(error));}
            }else if item["automation"].is_object(){
                let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let id=unused_id(&doc["tracks"],"automation");
                let mut spec=item["automation"].clone();
                spec["clip"]=json!(unused_id(&doc["clips"],"curve"));
                spec["span"]=json!(state.arrangement.automation_span());
                let label=spec["name"].as_str().unwrap_or("Automation").chars().filter(|c|!c.is_control()).take(30).collect::<String>();
                let at=doc["tracks"].as_array().and_then(|rows|rows.iter().position(|t|t["id"]==spec["track"])).map(|i|i+1);
                let result=host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":doc["revision"],"id":id,
                    "kind":"cc","name":if label.is_empty(){"Automation"}else{&label},"insert_index":at,"automation":spec}));
                if let Err(error)=result{state.arrangement.set_notice(Some(error));}
            }else if item["stock_change"].is_object(){
                match host.invoke("PluginConnectionSystem.Command",item["stock_change"].clone()){
                    Ok(status)=>state.plugins.refresh(status),
                    Err(error)=>state.arrangement.set_notice(Some(error))
                }
            }else if let Some(range)=item.get("audio_punch"){
                // Pass the menu's explicit range. A changed selection must
                // never turn a request to disarm back into a new punch.
                let range=serde_json::from_value::<Option<[f64;2]>>(range.clone())
                    .map_err(|_|"Invalid audio punch selection")?;
                let notice=state.change_punch(host,range,false).unwrap_or_else(|e|e);
                state.arrangement.set_notice(Some(notice));
            }else if let Some(seconds)=item["seek_marker"].as_f64(){
                match state.arrangement_action(host,Action::Seek(seconds)){
                    Ok(())=>state.arrangement.reveal_marker(seconds),
                    Err(e)=>state.arrangement.set_notice(Some(e))
                }
            }else if item["edit"].is_object(){
                let mut request=item["edit"].clone();
                request["document_revision"]=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                match host.invoke("WorkstationDataSystem.EditClip",request){
                    Ok(_)=>{state.arrangement.deselect();state.arrangement.sync(&host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?)?;}
                    Err(e)=>state.arrangement.set_notice(Some(e))
                }
            }else if let Some(id)=item["clip"].as_str(){
                state.choice_reply=Some(item.clone());
                state.arrangement_error=state.arrangement_action(host,Action::ClipMenu(id.into())).err();
                state.choice_reply=None;
            }else if let Some(id)=item["inserts"].as_str(){
                state.plugins.selected=Some(id.into());state.plugins.scroll=0.;
                state.bottom.selected_bus=(item["bus"]==true).then(||id.into());
                if item["bus"]!=true {state.arrangement.select_track(id);}
            }else if let Some(id)=item["input"].as_str(){
                if let Some(l)=item["left"].as_u64(){
                    state.choice.open(crate::workstation::choice_menu::inputs(id,item["count"].as_u64().unwrap() as usize,Some(l as usize)),state.choice_origin);
                }else{
                    let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                    state.track_io_error=host.invoke("WorkstationDataSystem.SetTrackMix",json!({
                        "document_revision":doc["revision"],"id":id,"stereo_pair":item["pair"],
                        "physical_input_index":item["index"].as_u64().unwrap_or(0),"stereo_input_pair_12":false,
                        "desktop_audio":item["desktop"]==true,"use_virtual_input":item["virtual"]==true
                    })).err();
                }
            }
        }
        let mut guard=input.clone();guard["editor"]=json!({"focused":false});guard["keys"]=json!([false,false,false,false,false]);Some(guard)
    }else{None};
    let input=choice_guard.as_ref().unwrap_or(input);
    if std::mem::take(&mut state.piano_workspace.rhythm_request){
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let id=state.editor.status()["clip_id"].clone();
        if let Some(clip)=snapshot["clips"].as_array().into_iter().flatten().find(|c|c["id"]==id){
            if let Err(e)=state.rhythm.open(clip.clone()){state.piano_workspace.notice=Some(e);}
            else{host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;}
        }
    }
    let rhythm_was_active=state.rhythm.active();
    if rhythm_was_active{
        let commands=state.rhythm.update(&input["editor"],viewport[0],viewport[1]);
        for command in commands{
            let Some(session)=state.rhythm.session.as_ref()else{break};
            let track=session.course.track.clone();
            match command["action"].as_str(){
                Some("play")=>{
                    let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                    let rate=audio["transport"]["sample_rate"].as_u64().unwrap_or(48000);
                    let start=session.original["start_seconds"].as_f64().unwrap_or(0.);
                    host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"play","start_frame":(start*rate as f64).round()as u64}))?;
                }
                Some("pause")=>{host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;}
                Some("note")=>{
                    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                    let channel=snapshot["drum_rack"]["channels"].as_array().and_then(|c|c.iter().position(|c|c["track"]==track&&c["source"].is_string()));
                    if let Some(channel)=channel{
                        host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":snapshot["revision"],"action":"trigger","channel":channel,"pitch":command["pitch"],"velocity":command["velocity"]}))?;
                    }else{host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":track,"pitch":command["pitch"],"velocity":command["velocity"],"source":"preview"}))?;}
                }
                Some("apply"|"close")=>{
                    let proposal=if command["action"]=="apply"{
                        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                        let original=snapshot["clips"].as_array().into_iter().flatten().find(|c|c["id"]==session.course.clip).ok_or("Performance clip was deleted")?;
                        Some(session.take.proposal(&session.course,original)?)
                    }else{None};
                    for tone in session.course.targets.iter().flat_map(|t|&t.tones){let _=host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":track,"pitch":tone.pitch,"velocity":0.,"source":"preview"}));}
                    host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;
                    state.rhythm.close();
                    if let Some(mut proposal)=proposal{state.begin_event(host)?;let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;proposal["document_revision"]=snapshot["revision"].clone();host.invoke("WorkstationDataSystem.PutClip",proposal)?;}
                }
                _=>{}
            }
        }
    }
    let mut guarded=input.clone();
    if rhythm_was_active{guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true});}
    let input=&guarded;
    state.settings.load();
    state.onboarding.start_if_needed(&mut state.settings);
    let fresh_guide=std::mem::take(&mut state.onboarding.reset_workspace);
    if fresh_guide {
        // Restore UI state only. Leave the session, hardware, transport,
        // routing data and any running library operations alone.
        state.settings.onboarding_panel_defaults();
        state.arrangement.lane_layout=0;
        crate::workstation::panel_pages::onboarding_defaults();
        state.plugin_browser.onboarding_home();
        state.track_io=Default::default();
        state.keyboard_controls=Default::default();
        state.audio_rays=false;
        state.bottom.controls.set_page(crate::workstation::bottom_panel::Page::Mixer,false);
        state.hover=Default::default();
        state.motion.onboarding_defaults();
        state.viewport=None;
    }
    let motion_before=state.motion.snapshot();
    state.motion.set_animations_enabled(state.settings.panel_animations());
    // The galaxy owns its canvas input, while the original workstation and
    // document remain resident. Escape is left to the shared navigation owner.
    let galaxy_was_active=state.galaxy.active();
    if state.galaxy.active() || (input["editor"]["shift"]==true && input["editor"]["arrows"][2]==true) {
        if let Err(error)=state.galaxy_analysis.request_waveform(state.galaxy.waveform_request()){state.galaxy.notice(error);}
        if let Err(error)=state.galaxy_analysis.refresh(&state.plugin_browser.library.entries){state.galaxy.notice(error);}
        state.galaxy.sync_library(&state.galaxy_analysis.entries);
        let (completed,total)=state.galaxy_analysis.progress();
        state.galaxy.set_loading_progress(completed,total);
    }
    state.galaxy.section_layout(viewport);
    let mut galaxy_input=input["editor"].clone();
    galaxy_input["up"]=galaxy_input["arrows"][2].clone();
    galaxy_input["down"]=galaxy_input["arrows"][3].clone();
    galaxy_input["space"]=galaxy_input["transport_toggle_pressed"].clone();
    let galaxy_modal=state.settings.open || state.onboarding.open || input["modal_open"]==true;
    if galaxy_modal {galaxy_input=json!({"focused":false});}
    galaxy_input["navigation_allowed"]=json!(host.backend()=="WebGPU"&&!was_summer&&!state.summer_visible&&!galaxy_modal&&!state.piano_workspace.active&&!state.plugin_browser.search_active&&!host.workstation_export.blocks_timeline_commands());
    let galaxy_action=state.galaxy.update_packet(&galaxy_input,viewport[0],viewport[1],dt);
    if let Some(action)=galaxy_action {
        use crate::workstation::sample_galaxy::Action;
        match action {
            Action::Audition(path)=>{match host.invoke("EnvironmentAudioSystem.PreviewAudio",json!({"path":path,"restart":true})){
                Ok(status)=>state.galaxy.set_audio_status(true,status["path"].as_str(),0.,false,1),
                Err(error)=>state.galaxy.notice(error),
            }},
            Action::StopAudition=>{let _=host.invoke("EnvironmentAudioSystem.PreviewAudio",json!({"stop":true}));},
            Action::RecordNote|Action::SelectInput=>state.galaxy.notice("Library recording is not yet ported; use the existing capture workflow"),
        }
    }
    let galaxy_guard=if state.galaxy.active() && !galaxy_modal {
        let mut guarded=input.clone();guarded["keys"]=json!([false,false,false,false,false]);
        let frame=state.galaxy.frame(viewport[0],viewport[1]);
        let canvas=frame.clip;
        let in_canvas=serde_json::from_value::<[f64;2]>(input["editor"]["pointer"].clone()).ok().is_none_or(|p|
            p[0]>=canvas[0]as f64&&p[0]<(canvas[0]+canvas[2])as f64&&p[1]>=canvas[1]as f64&&p[1]<(canvas[1]+canvas[3])as f64);
        let sidebar=crate::workstation::panel_pages::rect(6,Viewport{width:viewport[0],height:viewport[1],canvas_scale:state.canvas_scale},&state.motion.snapshot(),state.origami_control.mode.options(state.swap_sides,state.swap_horizontal))?;
        let in_sidebar=serde_json::from_value::<[f64;2]>(input["editor"]["pointer"].clone()).ok().is_some_and(|p|
            p[0]>=sidebar.x&&p[0]<sidebar.x+sidebar.width&&p[1]>=sidebar.y&&p[1]<sidebar.y+sidebar.height);
        if in_canvas||in_sidebar{guarded["editor"]=json!({"focused":false,"escape":input["editor"]["escape"]});}
        else{for key in ["arrows","numbers"]{guarded["editor"][key]=json!([]);}guarded["editor"]["transport_toggle_pressed"]=json!(false);}
        Some(guarded)
    }else{None};
    let input=galaxy_guard.as_ref().unwrap_or(input);
    let placement = state.settings.panel_placement.unwrap_or([state.swap_sides, state.swap_horizontal]);
    let requested_scale = input["canvas_scale"].as_f64()
        .unwrap_or(state.canvas_scale_target.unwrap_or(state.canvas_scale));
    if !requested_scale.is_finite() || !(0.25..=1.).contains(&requested_scale) {
        return Err("canvas scale must be within 0.25..1".into());
    }
    state.canvas_scale_target=Some(requested_scale);
    let overview_requested=requested_scale<0.999;
    let canvas_scale=advance_canvas_scale(state.canvas_scale,requested_scale,dt,
        state.motion.animations_enabled() && state.motion.mobile_page().is_none());
    let swap_sides = input["swap_sides"].as_bool().unwrap_or(placement[0]);
    let swap_horizontal = input["swap_horizontal"]
        .as_bool()
        .unwrap_or(placement[1]);
    // Promote only at the frame boundary, before hit testing or presentation.
    // This changes pure layout code; project, undo, audio and GPU owners stay put.
    if crate::workstation::ui_reload::poll(
        Viewport{width:viewport[0],height:viewport[1],canvas_scale},
        &state.motion.snapshot(), state.origami_control.mode.options(swap_sides,swap_horizontal)) {
        state.viewport=None;
    }
    // Tutorial input is consumed before every existing workstation controller.
    // Only card clicks are captured; the lesson stays nonmodal while practicing.
    if let Err(e)=state.track_freeze.pump(host){state.arrangement_error=Some(e);}
    let tutorial_document=host.workstation_snapshot_shared()?.document;
    let tutorial_view=Viewport{width:viewport[0],height:viewport[1],canvas_scale};
    crate::workstation::background::poll_editor();
    let locale_revision=crate::workstation::localization::revision();
    if state.localization_revision!=locale_revision{state.localization_revision=locale_revision;state.viewport=None;}
    if state.onboarding.animate_workspace(dt){state.viewport=None;}
    if let Some(error)=crate::workstation::cardinal_theme::take_preview_error(){
        state.settings.notice=Some(error.clone());state.onboarding.preview_error(error);state.viewport=None;
    }
    if (state.onboarding.open||state.settings.open)&&state.settings.prepare_previews(){state.viewport=None;}
    if let Some(mode)=state.onboarding.origami_request.take(){
        state.origami_control.mode=match mode{0=>crate::workstation::origami_control::Mode::Off,1=>crate::workstation::origami_control::Mode::On,_=>crate::workstation::origami_control::Mode::FixedTop};
        state.origami_control.cancel();state.origami_control.changed_once=true;state.viewport=None;
    }
    if state.onboarding.restore_preferences {
        state.keyboard_controls.timeline_unfitted=!state.onboarding.fit;
        state.track_io.follow_playhead=state.onboarding.follow;
        state.track_io.input_monitoring_visible=state.onboarding.inputs;
        state.arrangement.input_monitoring_visible=state.onboarding.inputs;
        state.onboarding.restore_preferences=false;
    }
    if let Some(p)=piano_roll_scene::input(&input["editor"]).pointer{crate::workstation::background::set_pointer([(p[0]/tutorial_view.width)as f32,(p[1]/tutorial_view.height)as f32]);}
    state.settings.set_onboarding_sounds(state.onboarding.open);
    if crate::workstation::onboarding_audio::native(){let audio_state=(state.onboarding.open,state.onboarding.presentation_music());if state.onboarding_audio_state!=Some(audio_state){crate::workstation::onboarding_audio::presentation(host.root(),audio_state.0,audio_state.1);state.onboarding_audio_state=Some(audio_state);}}
    semantic_feedback(state,host,input);
    let onboarding_guard=if state.computer_screen {None}else{state.onboarding.guard_input(input,tutorial_view,&mut state.settings)};
    if onboarding_guard.is_some(){state.viewport=None;}
    let input=onboarding_guard.as_ref().unwrap_or(input);
    let preview=state.onboarding.view_hint().or_else(||state.settings.piano_preview().then_some(
        crate::workstation::onboarding_stage::Hint{key:[3,99,0,0],panels:[false;4],panel:None,page:None,piano:true,dim:false}));
    if state.onboarding_stage.update(preview,&mut state.motion,&mut state.piano_workspace.active,&mut state.spatial_view,&tutorial_document,dt)?{state.viewport=None;}

    if let Some(midi)=state.onboarding.lesson.take(){state.tutorial.begin_lesson(midi,&tutorial_document);}
    let tutorial_blocked=state.arrangement.cc3d_editor_open() || state.settings.open || state.arrangement.is_interacting() || state.spatial_mix.is_interacting()
        || state.editor.status()["gesture_active"]==true || state.plugins.consumes_input()
        || state.browser_selection.owns_pointer() || state.plugin_browser.owns_pointer() || state.track_io.owns_pointer()
        || state.bottom.controls.consumes_pointer() || state.transport_controls.owns_pointer() || state.loop_control.owns_pointer()
        || host.workstation_export.blocks_timeline_commands();
    let tutorial_guard=state.tutorial.guard_input(input,tutorial_view,&tutorial_document,tutorial_blocked);
    let input=tutorial_guard.as_ref().unwrap_or(input);
    let mut picker_editor=input["editor"].clone();
    if state.computer_screen && picker_editor.get("quick_search_pointer").is_some() {
        picker_editor["pointer"]=picker_editor["quick_search_pointer"].clone();
    }
    let rate_owns=state.rate_import.input(&picker_editor,tutorial_view,host.root());
    let drum_sample_owns=state.drum_sample_picker.input(&picker_editor,tutorial_view);
    if let Some(selection)=state.drum_sample_picker.take_selection(){state.drum_sample_selection=Some(selection);}
    else if !state.drum_sample_picker.open{state.drum_sample_channel=None;}
    let picker_owns=rate_owns || drum_sample_owns || state.plugins.deck_input(host,&picker_editor,tutorial_view) || state.audio_import.input(&picker_editor,tutorial_view);
    if picker_owns {state.viewport=None;}
    let picker_guard=if picker_owns {
        let mut guarded=input.clone();guarded["keys"]=json!([false,false,false,false,false]);
        guarded["editor"]=json!({"focused":false});Some(guarded)
    }else{None};
    let input=picker_guard.as_ref().unwrap_or(input);
    let quick_drop_editor=input["editor"].clone();
    let mut quick_editor=quick_drop_editor.clone();
    if state.computer_screen && quick_editor.get("quick_search_pointer").is_some() {
        quick_editor["pointer"]=quick_editor["quick_search_pointer"].clone();
    }
    let mut quick_catalog=state.plugins.catalog();
    quick_catalog.extend(state.plugin_browser.library.entries.iter().cloned());
    quick_catalog.extend(state.arrangement.browser_midi_clips());
    let quick_query_before=state.plugin_browser.query.clone();
    let desktop_presentation = crate::platform_profile::CURRENT.presentation() == crate::platform_profile::Presentation::Desktop;
    let quick_owns=desktop_presentation && state.motion.mobile_page().is_none() && state.plugin_browser.quick_input(&quick_editor,tutorial_view,&quick_catalog,
        !state.browser_enabled()||state.settings.open||state.piano_workspace.active||state.spatial_view
        ||state.arrangement.is_interacting()||state.plugins.consumes_input()||state.track_freeze.active()
        ||host.workstation_export.blocks_timeline_commands()||input["modal_open"]==true||input["loading"]==true||input["text_input_active"]==true)?;
    if quick_query_before!=state.plugin_browser.query {state.viewport=None;}
    let search_before=(state.plugin_browser.query.clone(),state.plugin_browser.search_active);
    let search_layout=crate::workstation::plugin_browser::layout_sections(tutorial_view,&state.motion.snapshot(),state.origami_control.mode.options(state.swap_sides,state.swap_horizontal),&[],state.plugin_browser.category,state.plugin_browser.scroll,&state.plugin_browser.query,state.plugin_browser.error.as_deref().or(state.audio_import.notice.as_deref()),&state.plugin_browser.collapsed)?;
    let browser_disabled=!state.browser_enabled();
    let (audio_error_owns,open_audio)=state.plugin_browser.audio_error_input(&input["editor"],&search_layout,state.settings.open||!state.browser_enabled());
    if open_audio{state.settings.show_audio();state.viewport=None;}

    let search_owns=!quick_owns && desktop_presentation && state.motion.mobile_page().is_none() && state.plugin_browser.search_input(&input["editor"],&search_layout,browser_disabled||state.settings.open||state.piano_workspace.active);
    if search_before!=(state.plugin_browser.query.clone(),state.plugin_browser.search_active){state.viewport=None;}
    let search_guard=if search_owns || quick_owns || audio_error_owns {
        let mut guarded=input.clone();
        guarded["keys"]=json!([false,false,false,false,false]);guarded["browser_search_active"]=json!(true);guarded["text_input_active"]=json!(true);
        let pointer=guarded["editor"]["pointer"].clone();let focused=guarded["editor"]["focused"].clone();
        let wheel=guarded["editor"]["wheel"].clone();
        guarded["editor"]=if quick_owns {json!({"focused":focused})}else{json!({"pointer":pointer,"focused":focused,"wheel":wheel})};Some(guarded)
    }else{None};
    let input=search_guard.as_ref().unwrap_or(input);
    let keys = input["keys"]
        .as_array()
        .filter(|a| a.len() == 5 && a.iter().all(Value::is_boolean))
        .ok_or("workstation needs four edge keys and one all-panels key")?;
    let pressed: [bool; 5] = std::array::from_fn(|i| !state.piano_workspace.active && !state.settings.open && keys[i] == true);
    // iOS navigation is resolved before any shared control sees this sample.
    // The native classifier withholds primary-down until a swipe/drag decision;
    // a navigation sample is cancelled, never a click through the new page.
    let mut mobile_changed=false;
    if let Some(edge)=input["editor"]["mobile_panel_request"].as_str().and_then(Edge::parse).filter(|_|!state.settings.open) {
        mobile_changed=state.motion.mobile_swipe(edge);
        if mobile_changed {
        state.arrangement.cancel_interaction();state.browser_selection.cancel();state.plugin_browser.cancel();
        state.bottom.cancel(false);state.track_io.cancel();state.transport_controls.cancel_pointer();
        state.loop_control.cancel();state.origami_control.cancel();state.keyboard_controls.cancel();
        state.browser_capture=false;
        }
    }
    // A full-screen browser has no simultaneous timeline drop region. Continue
    // its existing held component drag onto the timeline once it passes the
    // middle of the screen; release still performs the ordinary ordered drop.
    let mobile_component_transfer=state.motion.mobile_page()==Some(MobilePage::Panel(Edge::Left))
        && state.browser_selection.owns_pointer() && input["editor"]["left"]==true
        && input["editor"]["focused"]!=false
        && input["editor"]["pointer"].as_array().and_then(|p|p.first()?.as_f64()).is_some_and(|x|x>viewport[0]*0.55);
    if mobile_component_transfer {mobile_changed|=state.motion.set_mobile_page(Some(MobilePage::Timeline));}
    // Do not start an edit against a moving hit target. Navigation was already
    // consumed above, so an opposite swipe can still reverse an opening panel.
    let guarded_input=if state.motion.mobile_animating(){
        let mut guarded=input.clone();guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true,"left":false});Some(guarded)
    }else{None};
    let input=guarded_input.as_ref().unwrap_or(input);
    let mut motion = state.motion.clone();
    state.hover.set_mode(&mut motion, overview_requested);
    if !overview_requested {
        for edge in Edge::ALL { motion.set_overview_hidden(edge,false); }
    }
    let edge_options=state.origami_control.mode.options(swap_sides,swap_horizontal);
    let editor=&input["editor"];
    let manual=std::array::from_fn(|i|pressed[i] && !state.previous[i]);
    // Arrow toggles operate on the manual layout. A temporary reveal
    // counts as retracted, so its first arrow press pins it without moving.
    let preview = state.hover.preview();
    if state.settings.edge_hover() && desktop_presentation && motion.mobile_page().is_none()
        && (overview_requested || canvas_scale>=0.999) && motion.fullscreen_target().is_none()
        && !motion.fullscreen_animating() && !state.galaxy.active() && !state.summer_visible
        && !state.piano_workspace.active && !state.rhythm.active() && !state.onboarding.open
        && !state.spatial_view && editor["focused"]!=false {
        let busy=editor["left"]==true || editor["right"]==true || editor["middle"]==true
            || input["modal_open"]==true || input["text_input_active"]==true || state.settings.open
            || state.choice.active() || state.tutorial.open || state.arrangement.is_interacting()
            || state.browser_capture || state.plugin_browser.owns_pointer() || state.plugins.owns_pointer()
            || state.track_io.owns_pointer() || state.bottom.controls.consumes_pointer()
            || state.transport_controls.owns_pointer() || host.workstation_export.blocks_timeline_commands();
        let pointer=editor["pointer"].as_array().and_then(|p|Some([p.first()?.as_f64()?,p.get(1)?.as_f64()?]));
        state.hover.update(&mut motion,Viewport{width:viewport[0],height:viewport[1],canvas_scale},
            edge_options,pointer,dt,manual,busy)?;
    } else {
        state.hover.cancel(&mut motion);
    }
    let fullscreen_escape=!state.piano_workspace.active && input["editor"]["escape"]==true && !state.settings.open && motion.fullscreen_target().is_some();
    if fullscreen_escape {motion.set_fullscreen(motion.fullscreen_target().unwrap(),false);}
    for edge in Edge::ALL {
        let index = edge as usize;
        if pressed[index] && !state.previous[index] {
            let logical = edge_hover::logical(edge,edge_options);
            if input["expand"] == true {
                // The Shift overview changes the camera, not the panel size cycle.
                motion.set_overview_hidden(logical,false);
                motion.cycle_panel_view(logical);
            } else if motion.fullscreen_target()==Some(logical) {
                motion.set_fullscreen(logical,false);motion.set_expanded(logical,false);
            } else if overview_requested {
                // Overview presents every panel at its outer edge, independently
                // of the remembered native slide/size. One arrow hides that
                // visible panel without changing the layout restored on zoom-in.
                let hidden = preview != Some(logical) && !motion.is_overview_hidden(logical);
                motion.set_overview_hidden(logical, hidden);

            } else if preview == Some(logical) {
                motion.set_open(logical, true);
            } else if motion.is_slim(logical) {
                motion.set_slim(logical,false);
            } else if motion.is_expanded(logical) {
                motion.set_expanded(logical,false);
            } else {
                motion.toggle(logical);
            }
        }
    }
    if pressed[4] && !state.previous[4] {
        let open = preview.is_some() || !Edge::ALL.iter().all(|edge| motion.is_open(*edge));
        motion.set_all_open(open);
    }
    // A hover preview can move a panel without a key event. Compare the
    // target pose once, so dwell frames and animation frames stay silent.
    let hover_motion = preview != state.hover.preview()
        && Edge::ALL.iter().any(|&edge| motion.is_open(edge) != state.motion.is_open(edge));
    if hover_motion || pressed.iter().zip(state.previous).any(|(held,previous)| *held && !previous) {
        feedback(state,host,"panel_motion");
    }
    // Overview follows the original silent Shift+wheel navigation.
    if motion.fullscreen_target()==Some(Edge::Bottom) && state.motion.fullscreen_target()!=Some(Edge::Bottom) && state.bottom.controls.page!=crate::workstation::bottom_panel::Page::Plugins {
        state.bottom.controls.page=crate::workstation::bottom_panel::Page::Mixer;
    }
    // Resolve one animation pose for layout, input, and uploaded geometry.
    // Advancing only at View left attached controls one frame behind panels.
    let preamp_track=state.arrangement.selected_track().or(state.plugins.selected.as_deref());
    motion.set_preamp(!crate::workstation::panel_pages::enabled() && crate::platform_profile::CURRENT.desktop_plugins() && state.bottom.controls.page==crate::workstation::bottom_panel::Page::Plugins && preamp_track.is_some_and(|id|tutorial_document["tracks"].as_array().is_some_and(|ts|ts.iter().any(|t|t["id"]==id&&t["kind"]=="audio"))));
    let motion_was_active = !motion.settled();
    motion.set_canonical_left_context(canvas_scale>=0.999 && crate::workstation::benchmark::motion_input::context(state.embedded,state.settings.passthrough(),state.style_animated,host.backend()));
    motion.advance(dt);
    let fullscreen_guard=if motion.fullscreen_animating() || fullscreen_escape {
        let mut guarded=input.clone();
        if motion.fullscreen_animating() {guarded["editor"]=json!({"focused":false,"transport_pointer_cancelled":true,"left":false});}
        else {guarded["editor"]["escape"]=json!(false);}
        Some(guarded)
    } else {None};
    let input=fullscreen_guard.as_ref().unwrap_or(input);
    let capture = input["capture"] == true;
    let view=Viewport {width:viewport[0],height:viewport[1],canvas_scale};
    let key_page=crate::workstation::panel_pages::rect(10,view,&motion.snapshot(),state.origami_control.mode.options(swap_sides,swap_horizontal))?;
    let key_view=state.keyboard_popout.mount(key_page,&state.midi_sender);
    let popout_blocked=state.bottom.controls.consumes_pointer() || state.computer_screen || state.settings.open || state.onboarding.open || state.track_freeze.active()
        || state.arrangement.is_interacting() || state.plugins.consumes_input() || state.browser_selection.owns_pointer()
        || state.plugin_browser.owns_pointer() || state.transport_controls.owns_pointer() || state.track_io.owns_pointer()
        || input["text_input_active"]==true || input["modal_open"]==true;
    let popout_owns=state.keyboard_popout.update(&input["editor"],key_view,&mut state.midi_sender,popout_blocked);
    state.keyboard_controls.chord_mode=state.midi_sender.chord_mode;
    let popout_guard=if popout_owns {
        let mut guarded=input.clone();
        guarded["editor"]["pointer"]=Value::Null;
        guarded["editor"]["left"]=json!(false);guarded["editor"]["right"]=json!(false);
        guarded["editor"]["wheel"]=json!([0.,0.]);
        guarded["editor"]["transport_pointer_events"]=json!([]);
        Some(guarded)
    }else{None};
    let input=popout_guard.as_ref().unwrap_or(input);

    if let Some(page)=input["right_panel_page"].as_u64().filter(|p|*p<=2){state.track_io.page=(page as usize).min(1);}
    state.settings.routing.sync(&tutorial_document);
    state.settings.theme_supported=state.embedded||host.backend()=="WebGPU";
    let settings_was_open=state.settings.open;
    let settings_surface_before=state.settings.surface(view,None);
    let lightbox_before=state.settings.packet();
    state.settings.load();
    let capturing_shortcut=state.settings.capture_shortcut(&input["editor"]);
    let mut settings_input=piano_roll_scene::input(&input["editor"]);
    if capturing_shortcut {settings_input.escape=false;}
    let settings_blocked=state.arrangement.cc3d_editor_open() ||state.arrangement.is_interacting()||state.plugins.consumes_input()
        ||state.browser_selection.owns_pointer()||state.plugin_browser.owns_pointer()||state.keyboard_controls.owns_pointer()
        ||state.track_io.owns_pointer()||state.transport_controls.owns_pointer()||state.loop_control.owns_pointer()
        ||state.spatial_mix.is_interacting()||host.workstation_export.blocks_timeline_commands();
    let settings_focused=input["editor"]["focused"]!=false && input["editor"]["transport_pointer_cancelled"]!=true;
    let mut modal_owns_input=state.settings.open;
    // Keep complete clicks even when an optical refresh spans both callbacks.
    for event in input["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16){
        if let (Some(left),Ok(pointer))=(event["left"].as_bool(),serde_json::from_value::<[f64;2]>(event["pointer"].clone())){
            let mut sample=settings_input.clone();sample.left=left;sample.pointer=Some(pointer);sample.wheel=[0.;2];
            modal_owns_input|=state.settings.update(&sample,view,false,settings_blocked,settings_focused);
        }
    }
    modal_owns_input|=state.settings.update(&settings_input,view,false,settings_blocked,settings_focused);
    if let Some((script,gain))=state.settings.sound_preview.take() {
        if gain>0. {
            let result=if state.onboarding.open&&crate::workstation::onboarding_audio::native(){crate::workstation::onboarding_audio::cue(host.root(),script,gain);Ok(Value::Null)}else if host.chuck.prepared_entity().is_some(){state.begin_event(host).and_then(|()|host.invoke("ChuckConnectionSystem.Compile",json!({"script":script,"feedback_gain":gain})))}else{Err("Audio is not ready. Choose an audio device in Settings.".into())};
            if let Err(error)=result {let message=format!("Could not preview sound: {error}");state.onboarding.sound_error(message.clone());state.settings.notice=Some(message);}
        }
    }
    if std::mem::take(&mut state.settings.create_theme) {
        state.tutorial.open=false;
        state.tutorial.cancel_pointer();
        state.onboarding.open_theme_builder(&mut state.settings);
        state.viewport=None;
    }
    if std::mem::take(&mut state.settings.redo_onboarding) {
        state.tutorial.open=false;
        state.tutorial.cancel_pointer();
        state.onboarding.reopen(&mut state.settings);
        state.viewport=None;
    }
    if let Some(rx)=&state.plugin_browser.trash_worker {
        match rx.try_recv() {
            Ok(result)=>{state.plugin_browser.trash_worker=None;match result {
                Ok(names)=>{state.settings.trash_entries=names;state.settings.notice=None;state.plugin_browser.error=None;state.plugin_browser.library.invalidate();},
                Err(error)=>{state.settings.notice=Some(error.clone());state.plugin_browser.error=Some(error);},
            }state.viewport=None;},
            Err(std::sync::mpsc::TryRecvError::Disconnected)=>{state.plugin_browser.trash_worker=None;state.settings.notice=Some("Sample trash worker stopped".into());},
            _=>{},
        }
    }
    if state.plugin_browser.trash_worker.is_none() {
        if let Some(operation)=state.settings.trash_request.take(){
            let root=host.root().to_owned();let(tx,rx)=std::sync::mpsc::channel();
            state.plugin_browser.trash_worker=Some(rx);
            std::thread::spawn(move||{let _=tx.send(crate::workstation::audio_library::trash_operation(&root,operation,None));});
        }
    }
    for mut patch in state.settings.routing.take_patches() {
        let current = host.workstation_snapshot_shared()?.document;
        patch["document_revision"] = current["revision"].clone();
        if let Err(error) = host.invoke("WorkstationDataSystem.SetBus", patch) {
            state.settings.notice = Some(error);
        } else {
            state.settings.notice = None;
        }
        state.viewport = None;
    }
    if !state.sfx_started && host.chuck.prepared_entity().is_some() {
        feedback(state,host, if state.embedded { "daw_open" } else { "daw_startup" });
        state.sfx_started = true;
    }
    if settings_focused {
        if input["editor"]["sfx_key_press"] == true { feedback(state,host,"keyswitch"); }
        let left = input["editor"]["left"] == true;
        let pressed = input["editor"]["transport_pointer_events"].as_array()
            .is_some_and(|events| events.iter().any(|event| event["left"] == true));
        if !state.sfx_semantic_press && (pressed || (left && !state.sfx_pointer_down)) { feedback(state,host,"cursor_click"); }
        if mobile_changed { feedback(state,host,"workspace_swoosh"); }
        if state.settings.open != settings_was_open {
            feedback(state,host, if state.settings.open { "daw_open" } else { "daw_close" });
        }
    }
    state.sfx_pointer_down = input["editor"]["left"] == true;
    let lightbox_changed=lightbox_before!=state.settings.packet() || settings_surface_before!=state.settings.surface(view,None);
    let settings_owns_input=modal_owns_input;
    let options=state.origami_control.mode.options(swap_sides,swap_horizontal);
    let page_hit=if !state.settings.open&&!state.onboarding.open&&!state.piano_workspace.active {
        crate::workstation::panel_pages::input(&input["editor"],view,&motion.snapshot(),options)
    } else {
        crate::workstation::panel_pages::cancel_pointer();false
    };
    let mut page_input=input.clone();if page_hit{state.viewport=None;page_input["editor"]=json!({"left":false,"focused":false,"transport_pointer_cancelled":true});}
    let input=if page_hit{&page_input}else{input};
    let settings_owns_input=settings_owns_input||page_hit;
    if crate::workstation::panel_pages::enabled(){
        state.bottom.controls.external_pages=true;
        if let Some(page)=crate::workstation::panel_pages::active_bottom(){let page=match page{2=>1,3=>3,4=>2,_=>4};if state.bottom.controls.page.index()!=page{state.bottom.controls.set_page(crate::workstation::bottom_panel::Page::from_index(page),false);}}
        state.arrangement.viewports.properties=crate::workstation::panel_pages::shown(7);
        if crate::workstation::panel_pages::shown(8){state.track_io.page=0;}else if crate::workstation::panel_pages::shown(9){state.track_io.page=1;}
    }else{state.bottom.controls.external_pages=false;}

    if motion.snapshot().mobile_page.is_none() {
        state.arrangement.set_overview_scale(canvas_scale);
    }
    let rect=if state.piano_workspace.active{crate::workstation::piano_workspace::outer(view)}else{piano_roll_scene::timeline_canvas(view,&motion.snapshot(),options,state.keyboard_controls.timeline_unfitted,false)?};
    let rack_panel=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::rect(crate::workstation::panel_pages::active_bottom().unwrap_or(2),view,&motion.snapshot(),options)?}else{crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)?[1]};
    let rack_layout=state.bottom.controls.layout(crate::workstation::bottom_panel::Rect{x:rack_panel.x,y:rack_panel.y,w:rack_panel.width,h:rack_panel.height},&Default::default());
    let rack_canvas=crate::workstation::piano_roll::Rect{left:rack_layout.content.x,top:rack_layout.content.y,width:rack_layout.content.w,height:rack_layout.content.h};
    state.drum_ui.open=state.bottom.controls.page==crate::workstation::bottom_panel::Page::DrumRack;

    let rack_shared=host.workstation_snapshot_shared()?;
    let mut rack_snapshot=rack_shared.document;
    state.drum_ui.sync(&rack_shared.live);
    let piano_spectrum=crate::workstation::SPECTRAL_EDITING && state.piano_workspace.active;
    let spectrum=if piano_spectrum{state.piano_workspace.spectrum_window_request(&state.editor)}else{json!({"kind":"both"})};
    let mix_preview=host.invoke("WorkstationDataSystem.MixPreview",json!({"root":host.root().to_string_lossy(),"known_generation":state.piano_workspace.mix_preview["generation"],"enabled":piano_spectrum||(!state.piano_workspace.active && state.arrangement.viewports.visible(crate::workstation::mix_preview::ID)),"track":spectrum["track"],"kind":spectrum["kind"],"start_seconds":spectrum["start_seconds"],"end_seconds":spectrum["end_seconds"],"coalesce":piano_spectrum}))?;
    if mix_preview["unchanged"]!=true {
        if state.piano_workspace.mix_preview["phase"]!=mix_preview["phase"] || state.piano_workspace.mix_preview["generation"]!=mix_preview["generation"] {state.viewport=None;}
        state.arrangement.set_mix_preview(mix_preview.clone());
        state.piano_workspace.mix_preview=mix_preview;
    }
    state.arrangement.sync(&rack_snapshot)?;
    if let Some((paths,folders))=state.drum_sample_selection.take(){
        let channel=state.drum_sample_channel.take();
        match (channel,folders,paths.into_iter().next()) {
            (Some(channel),false,Some(path)) if channel<rack_snapshot["drum_rack"]["channels"].as_array().map_or(0,Vec::len)=>{
                let path=path.to_string_lossy().into_owned();
                if path.len()>4096 {state.drum_ui.notice=Some("Sample path exceeds the 4096 byte limit".into());}
                else {
                    let source=format!("drum-sample-{}-{}-{channel}",rack_snapshot["revision"],state.frames);
                    state.begin_event(host)?;
                    state.drum_ui.notice=host.invoke("WorkstationDataSystem.DrumRack",json!({
                        "document_revision":rack_snapshot["revision"],"action":"import","channel":channel,
                        "source":source,"path":path
                    })).err();
                    rack_snapshot=host.workstation_snapshot_shared()?.document;
                    state.drum_ui.sync(&rack_snapshot);state.arrangement.sync(&rack_snapshot)?;
                    state.drum_ui.select_pad(channel);
                    if state.drum_ui.notice.is_none(){state.bottom.follow_pad(rack_snapshot["drum_rack"]["channels"][channel]["track"].as_str().map(str::to_owned),state.arrangement.selected_clip().map(str::to_owned));}

                }
            },
            _=>state.drum_ui.notice=Some("Choose one WAV sample for the selected pad".into()),
        }
        state.viewport=None;
    }
    let rack_input=piano_roll_scene::input(&input["editor"]);
    let rack_blocked=state.arrangement.cc3d_editor_open() || modal_owns_input||host.workstation_export.blocks_timeline_commands()||state.piano_workspace.active||state.spatial_view
        ||state.arrangement.is_interacting()||state.editor.status()["gesture_active"]==true
        ||state.browser_selection.owns_pointer()||state.plugin_browser.owns_pointer()||state.plugins.owns_pointer()
        ||input["editor"]["focused"]==false||input["editor"]["transport_pointer_cancelled"]==true||!(if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::visible(5,&motion.snapshot())}else{motion.snapshot().panel_visible(Edge::Bottom)});
    state.drum_ui.set_reference_height(view.height*view.canvas_scale);
    state.drum_ui.set_panel_bounds(crate::workstation::piano_roll::Rect{left:rack_panel.x,top:rack_panel.y,width:rack_panel.width,height:rack_panel.height});
    state.drum_ui.center_pads_on(drum_facet(view,&motion.snapshot(),options)?);
    let rack_before=(state.drum_ui.packet(),state.drum_ui.pads());
    let (rack_owns_input,rack_commands,rack_drop)=state.drum_ui.update_events(&rack_input,rack_canvas,rack_blocked,&input["editor"]["transport_pointer_events"]);
    for mut command in rack_commands {
        if matches!(command["action"].as_str(),Some("select_sample"|"edit_sample")){
            let channel=command["channel"].as_u64().unwrap_or(0)as usize;
            let track=rack_snapshot["drum_rack"]["channels"][channel]["track"].as_str().map(str::to_owned).unwrap_or_else(||format!("empty-pad:{channel}"));
            {
                state.bottom.follow_pad(Some(track),state.arrangement.selected_clip().map(str::to_owned));
                if command["action"]=="edit_sample" && rack_snapshot["drum_rack"]["channels"][channel]["source"].is_string(){
                    state.bottom.controls.open_clip_editor(false);crate::workstation::panel_pages::activate(3);state.bottom_open_requested=true;
                }
            }
            continue;
        }

        if command["action"]=="instrument_note"{
            let channel=command["channel"].as_u64().unwrap_or(0)as usize;
            if let Some(track)=rack_snapshot["drum_rack"]["channels"][channel]["track"].as_str(){
                state.drum_ui.notice=host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":track,"pitch":command["pitch"],"velocity":command["velocity"],"source":"preview"})).err();
            }
            continue;
        }
        if command["action"]=="choose_sample" {
            ensure_drum_pad(host,command["channel"].as_u64().unwrap_or(0)as usize)?;
            state.drum_sample_channel=command["channel"].as_u64().map(|channel|channel as usize);
            state.drum_sample_selection=None;
            state.drum_sample_picker.open_wav_sample();
            state.viewport=None;
            continue;
        }
        if command["action"]=="steps" {
            let channel=command["channel"].as_u64().unwrap_or(0)as usize;
            ensure_drum_pad(host,channel)?;
            rack_snapshot=host.workstation_snapshot_shared()?.document;
        }
        state.begin_event(host)?;
        command["document_revision"]=rack_snapshot["revision"].clone();
        state.drum_ui.notice=host.invoke("WorkstationDataSystem.DrumRack",command).err();
        rack_snapshot=host.workstation_snapshot_shared()?.document;
        state.drum_ui.sync(&rack_snapshot);state.arrangement.sync(&rack_snapshot)?;
    }
    let rect=if !state.piano_workspace.active&&!state.spatial_view{state.drum_ui.timeline_rect(rect)}else{rect};
    if let Some((channel,point))=rack_drop {
        let result=(||->Result<(),String>{
            let (track,time)=state.arrangement.drum_pattern_drop(rect,point)?;
            if !track.is_empty() && rack_snapshot["drum_rack"]["channels"][channel]["track"]!=track{return Err("Drop the pattern on its linked MIDI lane".into());}
            state.begin_event(host)?;
            host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":rack_snapshot["revision"],"action":"place","channel":channel,
                "id":format!("rack-pattern-{}-{}",rack_snapshot["revision"],channel),"start_seconds":time}))?;
            Ok(())
        })();
        state.drum_ui.notice=result.err();rack_snapshot=host.workstation_snapshot_shared()?.document;
        state.drum_ui.sync(&rack_snapshot);state.arrangement.sync(&rack_snapshot)?;
    }
    let rack_changed=rack_before!=(state.drum_ui.packet(),state.drum_ui.pads());
    if mobile_component_transfer {state.browser_selection.transfer_mobile_canvas(browser_gesture_canvas(view));}
    stages.mark();
    let before=state.piano_workspace.presentation(&state.editor,rect,view);
    let workspace_before=state.piano_workspace.status();
    let piano_scene_before=state.piano_workspace.scene(&state.editor,rect);
    let spheres_before=state.spatial_mix.presentation(rect,view);
    let (arrangement_before,arrangement_key)=if state.presentation_keys {
        (Value::Null,Some(state.arrangement.presentation_key(rect,state.playhead_seconds)))
    }else{(state.arrangement.presentation(rect,state.playhead_seconds,Value::Null),None)};
    stages.mark();
    let previous_view=state.spatial_view;
    let mut editor_input=piano_roll_scene::input(&input["editor"]);
    // Export owns timeline commands and gestures. Native cancellation also
    // covers a blur and regain delivered in the same callback batch.
    let timeline_input_blocked=state.track_freeze.active()||modal_owns_input||host.workstation_export.blocks_timeline_commands()
        || input["editor"]["focused"]==false || input["editor"]["transport_pointer_cancelled"]==true;
    editor_input.deselect_pressed &= !timeline_input_blocked && input["text_input_active"]!=true && input["browser_search_active"]!=true;
    editor_input.create_range_pressed &= !timeline_input_blocked;
    editor_input.split_clip_pressed &= !timeline_input_blocked;
    let shortcuts_active=!timeline_input_blocked && input["text_input_active"]!=true && input["browser_search_active"]!=true;
    editor_input.loop_range_pressed &= shortcuts_active;
    editor_input.copy_notes &= shortcuts_active;
    editor_input.paste_notes &= shortcuts_active;
    editor_input.mute_selection &= shortcuts_active;
    editor_input.select_all &= shortcuts_active;
    if input["editor"]["audio_punch_pressed"] == true && !timeline_input_blocked
        && input["text_input_active"]!=true && input["browser_search_active"]!=true
        && !state.settings.open && !state.piano_workspace.active && !state.spatial_view
        && !state.arrangement.is_interacting() && !state.plugins.consumes_input() {
        let range=state.arrangement.audio_punch_range();
        let message=state.change_punch(host,range,true).unwrap_or_else(|error|error);
        state.arrangement.set_notice(Some(message));
    }
    // In the source, musical Return belongs to QWERTY unless keyboard
    // navigation explicitly owns the piano roll.
    if state.midi_sender.enabled() && input["daw_keyboard_navigation"]!=true && !editor_input.command && !editor_input.alt {
        editor_input.enter=false;editor_input.enter_pressed=false;
        if state.midi_sender.chord_mode {
            editor_input.draw=false;editor_input.paint=false;editor_input.snap_toggle=false;
        }
    }
    if !state.midi_sender.chord_mode && input["editor"]["freeze_track_pressed"]==true && input["text_input_active"]!=true && input["loading"]!=true && input["browser_search_active"]!=true && !timeline_input_blocked && !state.settings.open && !state.piano_workspace.active && !state.spatial_view && !state.arrangement.is_interacting() && !state.plugins.consumes_input() && state.arrangement.selected_clip().is_none(){
        if let Some(id)=state.arrangement.selected_track().map(str::to_owned){state.arrangement_error=state.track_freeze.start(host,&id).err();}
    }
    if state.track_freeze.active(){editor_input=Default::default();}
    if editor_input.deselect_pressed && !timeline_input_blocked && input["text_input_active"]!=true && input["browser_search_active"]!=true {
        state.arrangement.deselect();state.track_io.cancel();state.settings.routing.cancel();
        state.browser_selection.deselect();state.plugin_browser.deselect();state.plugins.selected=None;state.bottom.selected_bus=None;
    }
    let raw_editor_input=editor_input.clone();
    if search_owns {editor_input.wheel=[0.;2];}
    let editor_was_open=state.piano_workspace.active;
    let raw_left=editor_input.left;
    state.keyboard_controls.input_allowed=state.midi_sender.input_allowed;
    let keyboard_controls_before=state.keyboard_controls.presentation(state.midi_sender.enabled());
    let keyboard_was_captured=state.keyboard_controls.owns_pointer();
    let keyboard_panel=crate::workstation::panel_pages::rect(9,view,&motion.snapshot(),options)?;
    let keyboard_blocked=state.arrangement.cc3d_editor_open() || state.piano_workspace.active||settings_owns_input||state.arrangement.is_interacting()||state.spatial_mix.consumes_pointer()
        ||state.editor.status()["gesture_active"]==true||state.plugins.consumes_input()||state.browser_selection.owns_pointer()
        ||state.transport_controls.owns_pointer()||state.track_io.owns_pointer()
        ||input["editor"]["focused"]==false||input["editor"]["transport_pointer_cancelled"]==true;
    // Resolve scene-only options before either half of the panel handles input.
    let io_audio=if host.system_enabled("EnvironmentAudioSystem"){host.invoke("EnvironmentAudioSystem.Status",Value::Null)?}else{Value::Null};
    state.track_io.set_theatre((state.embedded && host.system_enabled("SecurityCameraSystem") && host.theatre.venue.is_some() && io_audio["transport"].is_object()).then_some(io_audio["transport"]["mode"]=="world" && io_audio["transport"]["speakers_enabled"]==true));
    state.track_io.set_headset_view((state.eyewear.as_deref()==Some("vr")).then_some(state.headset_camera));
    state.keyboard_controls.grid=state.track_io.options_grid();
    state.keyboard_controls.ui_scale=view.ui_scale();
    if state.keyboard_controls.update(&input["editor"],keyboard_panel,&mut state.track_io.page,state.midi_sender.enabled(),keyboard_blocked,dt){
        state.midi_sender.allow_input(!state.midi_sender.input_allowed);
        state.keyboard_controls.input_allowed=state.midi_sender.input_allowed;
        state.keyboard_controls.chord_mode = state.midi_sender.chord_mode;
        state.midi_sender_error=state.flush_midi(host).err();
    }
    state.arrangement.set_lane_controls(state.keyboard_controls.timeline);
    let keyboard_owns_input=keyboard_was_captured||state.keyboard_controls.owns_pointer();
    let keyboard_controls_changed=keyboard_controls_before!=state.keyboard_controls.presentation(state.midi_sender.enabled());
    if settings_owns_input||keyboard_owns_input||rack_owns_input {
        let tab=editor_input.tab;let alt=editor_input.alt;
        editor_input=Default::default();
        if !settings_owns_input && !keyboard_owns_input {editor_input.tab=tab;editor_input.alt=alt;}
    }
    let transport_before=state.transport_controls.pressure;
    let loop_before=state.loop_control.pressure;
    // Native key callbacks retain short taps that begin and end between frames.
    let queued_tab=input["editor"]["shortcut_presses"].as_array().into_iter().flatten()
        .find(|press|press[0].as_i64()==Some(258));
    let tab_pressed=queued_tab.is_some() || (editor_input.tab && !state.view_held);
    let tab_alt=queued_tab.map_or(editor_input.alt,|press|press[1].as_i64().unwrap_or(0)&4!=0);
    // Spatial Mix is deliberately dormant. Keep its implementation for later,
    // but do not let its former shortcut change the active workspace.
    if tab_pressed && !tab_alt && !timeline_input_blocked && !settings_owns_input && !keyboard_owns_input
        && input["text_input_active"]!=true && input["browser_search_active"]!=true {
        if state.arrangement.cc3d_editor_open() {
            state.arrangement.close_cc3d_editor();
            state.piano_workspace.active=false;
            state.spatial_view=false;
        } else {
            let was_piano=state.piano_workspace.active;
            state.piano_workspace.active=!was_piano;
            state.spatial_view=false;
        }
        state.viewport=None;
        // Suspend a draft on departure, retaining the accepted clip and viewport.
        state.editor.update(&Default::default(),crate::workstation::piano_roll::Rect{width:0.,height:0.,..rect},0.)?;
        state.arrangement.cancel_interaction();
    }
    state.view_held=editor_input.tab;
    editor_input.tab=false;
    // External workspace requests cannot reactivate the dormant view either.
    state.spatial_view=false;
    if previous_view!=state.spatial_view {
        state.arrangement.cancel_interaction();
        state.spatial_mix.close();
        state.browser_capture|=raw_left;
    }
    let mut tutorial_transport=Value::Null;
    let mut playback_visualization=None;
    if host.system_enabled("EnvironmentAudioSystem") {
        let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
        if state.settings.audio.open&&(state.settings.audio.status["active"]!=audio["active"]||state.settings.audio.status["sample_rate"]!=audio["sample_rate"]||state.settings.audio.runtime_error!=state.audio_startup_error){state.viewport=None;}
        state.settings.audio.status=audio.clone();state.settings.audio.runtime_error=state.audio_startup_error.clone();
        if std::mem::take(&mut state.settings.audio.restart){state.restart_audio=true;state.retry_audio=true;}
        if std::mem::take(&mut state.settings.audio.test_sound){
            let path=host.root().join("Procedures/soundtrack/onboarding/Mornings-chill.wav");
            if let Err(e)=host.invoke("EnvironmentAudioSystem.PreviewAudio",json!({"path":path.to_string_lossy()})){state.settings.audio.error=Some(e);}
        }
        if let Some(play)=(!crate::workstation::onboarding_audio::native()).then(||state.onboarding.soundtrack_command(&audio,!state.computer_screen)).flatten(){
            let command=if play {json!({"path":host.root().join("Procedures/soundtrack/onboarding/Mornings-chill.wav").to_string_lossy()})}else{json!({"fade_out_seconds":1.5})};
            if let Err(e)=host.invoke("EnvironmentAudioSystem.PreviewAudio",command){if play{state.onboarding.music_error(e);}}
        }
        let transport=&audio["transport"];
        crate::workstation::theme_studio::activity(transport,rack_snapshot["musical_time"]["bpm"].as_f64().unwrap_or(120.),dt);
        tutorial_transport=transport.clone();
        if transport.is_object() {
            state.arrangement.set_loop_from_transport(transport);
            state.transport_controls.sync_playing(transport["playing"]==true);
            // Consume metrics from the already rendered audio block. Replaying
            // a range for visualization would advance stateful plugins twice.
            playback_visualization=Some(transport["visualization"].clone());
        }
        state.playhead_seconds=transport["position_frame"].as_u64().zip(
            transport["sample_rate"].as_u64().filter(|r|*r>0))
            .map(|(frame,rate)|frame as f64/rate as f64);
    }
    // Loop is handled by the managed controls on right-panel page two.
    state.loop_control.cancel();
    let loop_owns_pointer=false;
    // Existing transport models now use Cardinal managed-button semantics.
    // Do not steal a note/clip/plugin gesture that began elsewhere.
    let transport_blocked=state.arrangement.cc3d_editor_open() || keyboard_owns_input || loop_owns_pointer || settings_owns_input || state.track_io.owns_pointer() || state.browser_selection.owns_pointer() || state.plugin_browser.owns_pointer() || state.piano_workspace.active || state.arrangement.is_interacting()
        || state.spatial_mix.is_interacting() || state.plugins.owns_pointer()
        || input["editor"]["focused"]==false || input["editor"]["transport_pointer_cancelled"]==true;
    let transport_events:Vec<_>=input["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16)
        .filter_map(|e|Some((e["left"].as_bool()?,serde_json::from_value::<[f64;2]>(e["pointer"].clone()).ok()
            .filter(|p|p.iter().all(|v|v.is_finite())).and_then(|p|transport_hit(state,viewport,p))))) .collect();
    let transport_hit=editor_input.pointer.and_then(|p|transport_hit(state,viewport,p));
    let transport_was_captured=state.transport_controls.owns_pointer();
    let (transport_action,_)=state.transport_controls.update_events(raw_left,transport_hit,transport_blocked,dt,&transport_events);
    let transport_owns_pointer=loop_owns_pointer||transport_was_captured||state.transport_controls.owns_pointer()||state.loop_control.owns_pointer()||state.transport_controls.has_pending()||transport_action.is_some();
    if transport_owns_pointer{editor_input=Default::default();}
    if let Some(action)=transport_action {
        use crate::workstation::transport_controls::{self,Action as TransportAction};
        state.transport_notice=None;
        if let Some(request)=transport_controls::request(action) {
            if input["transport_available"]==true {
                match host.invoke("EnvironmentAudioSystem.Transport",request) {
                    Ok(_)=>{feedback(state,host,"button_click");state.transport_controls.accepted(action);if action==TransportAction::Rewind{state.arrangement.rewind_view();state.playhead_seconds=Some(state.arrangement.timeline_zero());}},
                    Err(error)=>state.transport_notice=Some(error),
                }
            }else{
                if matches!(action,TransportAction::Play|TransportAction::Record){state.retry_audio=true;}
                state.transport_notice=Some("Enable audio, then press Play again.".into());
            }
        }else{state.transport_notice=Some("Transport action unavailable".into());}
    }
    // Cardinal DawTransportSystem:775-785 makes Space the final decision
    // after the managed-button action, including when both arrive together.
    let toggle_requested=input["editor"]["transport_toggle_pressed"]==true
        && (state.piano_workspace.active || input["editor"]["transport_toggle_timeline_pressed"].as_bool()
            .unwrap_or(input["editor"]["command"]!=true && input["editor"]["alt"]!=true));
    if toggle_requested&&input["transport_available"]!=true&&!modal_owns_input&&input["editor"]["focused"]!=false&&input["editor"]["transport_pointer_cancelled"]!=true{
        state.retry_audio=true;state.transport_notice=Some("Enable audio, then press Play again.".into());
    }
    let toggle=state.transport_controls.take_toggle(toggle_requested&&input["transport_available"]==true,
        modal_owns_input || input["editor"]["focused"]==false || input["editor"]["transport_pointer_cancelled"]==true);
    if toggle && input["transport_available"]==true {
        let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
        let playing=audio["transport"]["playing"]==true;
        match host.invoke("EnvironmentAudioSystem.Transport",json!({"action":if playing{"pause"}else{"play"}})) {
            Ok(_)=>{state.transport_controls.sync_playing(!playing);state.transport_notice=None;},
            Err(error)=>state.transport_notice=Some(error),
        }
    }
    let (mut snapshot,live)=if state.shared_snapshot {let shared=host.workstation_snapshot_shared()?;(shared.document,Some(shared.live))}
        else{(std::sync::Arc::new(host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?),None)};
    let observation=if input["diagnostic_spheres"]!=true {playback_visualization.as_ref()}else{None}
        .or_else(||live.as_ref().map(|metadata|&metadata["visualization"]))
        .filter(|value|value.is_null() || value["revision"]==snapshot["revision"]);
    stages.mark();
    state.piano_workspace.sync(&snapshot,state.arrangement.selected_track());
    if let Err(error)=state.arrangement.sync(&snapshot) {state.arrangement_error=Some(error);}
    if let Err(error)=state.spatial_mix.sync_with_visualization(&snapshot,observation,dt) {state.spatial_error=Some(error);}
    stages.mark();
    // Cardinal components select on down; creation happens only at a valid drop.
    let component_was_captured=state.browser_selection.owns_pointer();
    let mut theatre_camera_requested=fresh_guide;
    let io_before=state.track_io.presentation();
    let preview=&io_audio["browser_preview"];
    state.galaxy.set_audio_status(io_audio["active"]==true,if preview["playing"]==true{preview["path"].as_str()}else{None},preview["envelope"].as_f64().unwrap_or(0.)as f32,false,1);
    if let Some(error)=io_audio["browser_preview"]["error"].as_str(){state.plugin_browser.error=Some(error.into());}
    let physical_inputs=io_audio["physical_input_ports"].as_array().map_or(0,Vec::len);
    state.track_io.matrix_colors=state.settings.matrix_colors();
    state.track_io.set_loop_enabled(state.arrangement.loop_enabled());
    state.track_io.options_scroll=state.keyboard_controls.scroll/view.ui_scale();
    state.track_io.set_origami_mode(state.origami_control.mode);
    state.track_io.set_panel_animations(state.settings.panel_animations());
    state.track_io.edge_hover=state.settings.edge_hover();
    state.track_io.set_audio_rays(state.audio_rays);
    state.track_io.set_virtual_mic_available(io_audio["virtual_mic_available"]==true);
    state.track_io.set_desktop_status(io_audio["desktop_audio_available"]==true,io_audio["desktop_audio_error"].as_str().map(str::to_owned));
    let io_blocked=state.arrangement.cc3d_editor_open() || rack_owns_input || keyboard_owns_input || settings_owns_input||transport_owns_pointer||state.piano_workspace.active||state.browser_capture||state.browser_selection.owns_pointer()||state.plugin_browser.owns_pointer()
        ||state.arrangement.is_interacting()||state.spatial_mix.consumes_pointer()||state.plugins.owns_pointer()||timeline_input_blocked;
    state.track_io.lane_layout=state.arrangement.lane_layout;
    // Capture changes without document edits. Shared snapshots keep it in live metadata.
    let active_tracks=&live.as_ref().unwrap_or(snapshot.as_ref())["recording"]["active_record_tracks"];
    state.arrangement.lane_record_tracks=active_tracks.clone();
    state.track_io.active_record_tracks=active_tracks.clone();
    state.arrangement.lane_recording=io_audio["transport"]["recording"]==true;

    let io_was_captured=state.track_io.owns_pointer();
    let io_events:Vec<_>=input["editor"]["transport_pointer_events"].as_array().into_iter().flatten().take(16)
        .filter_map(|event|Some((event["left"].as_bool()?,serde_json::from_value::<[f64;2]>(event["pointer"].clone()).ok()
            .filter(|point|point.iter().all(|v|v.is_finite()))?))).collect();
    if let Some(request)=state.track_io.update_events(&snapshot,&raw_editor_input,view,&motion.snapshot(),options,physical_inputs,io_blocked,
        io_audio["transport"]["recording"]==true,state.style_time,&io_events)? {
        state.begin_event(host)?;
        state.track_io_error=if let Some(n)=request["choose_input"].as_u64(){
            state.choice.open(crate::workstation::choice_menu::inputs(request["id"].as_str().unwrap(),n as usize,None),state.choice_origin);None
        }else if let Some(save)=request["project_save"].as_bool(){
            let result=state.project.action(host,save);if result.is_ok()&&!save{state.editor=Default::default();state.arrangement.deselect();state.piano_workspace.active=false;}state.viewport=None;result.err()
        }else if request["open_settings"]==true {
            state.settings.show();
            state.viewport=None;
            feedback(state,host,"daw_open");
            None
        }else if request["origami_cycle"]==true {
            state.origami_control.mode=state.origami_control.mode.next();state.origami_control.changed_once=true;state.viewport=None;None
        }else if request["lane_layout_cycle"]==true {
            state.arrangement.cycle_lane_layout();state.track_io.lane_layout=state.arrangement.lane_layout;None
        }else if request["import_audio_files"]==true {
            {state.viewport=None;state.audio_import.open(crate::workstation::audio_import::Kind::Audio).err()}
        }else if request["import_plugin_files"]==true {
            {state.viewport=None;state.audio_import.open(crate::workstation::audio_import::Kind::Plugins).err()}
        }else if request["learn_toggle"]==true {
            if state.tutorial.open {state.tutorial.toggle_open();}else{state.onboarding.reopen(&mut state.settings);}state.viewport=None;None
        }else if let Some(enabled)=request["input_monitoring_visible"].as_bool(){
            state.track_io.input_monitoring_visible=enabled;
            state.arrangement.input_monitoring_visible=enabled;None
        }else if let Some(enabled)=request["follow_playhead"].as_bool(){
            state.track_io.follow_playhead=enabled;None
        }else if let Some(enabled)=request["edge_hover"].as_bool(){
            let result=state.settings.set_edge_hover(enabled);
            if result.is_ok(){
                state.track_io.edge_hover=enabled;
                state.viewport=None;
            }
            result.err()
        }else if let Some(enabled)=request["panel_animations"].as_bool(){
            let result=state.settings.set_panel_animations(enabled);
            if result.is_ok() {
                motion.set_animations_enabled(enabled);
                state.track_io.set_panel_animations(enabled);
                state.viewport=None;
            }
            result.err()
        }else if request["loop_toggle"]==true {
            if input["transport_available"]==true {
                let action=state.arrangement.loop_toggle_action();
                let error=state.arrangement_action(host,action).err();
                state.track_io.set_loop_enabled(state.arrangement.loop_enabled());
                error
            }else{Some("Audio transport unavailable".into())}
        }else if let Some(enabled)=request["noise_canceling"].as_bool(){
            state.track_io.noise_canceling_off=!enabled;state.viewport=None;None
        }else if let Some(enabled)=request["audio_rays"].as_bool(){
            state.audio_rays=enabled;state.viewport=None;None
        }else if let Some(camera)=request["headset_camera"].as_bool(){
            state.headset_camera=camera;state.settings.enable_camera_passthrough();state.viewport=None;None
        }else if request["drum_rack_open"]==true {
            state.bottom.controls.set_page(crate::workstation::bottom_panel::Page::DrumRack,false);
            state.bottom_open_requested=true;
            state.editor.update(&Default::default(),crate::workstation::piano_roll::Rect{left:0.,top:0.,width:0.,height:0.},0.)?;
            state.arrangement.cancel_interaction();
            state.piano_workspace.active=false;state.spatial_view=false;
            state.viewport=None;
            None
        }else if let Some(enabled)=request["theatre_output"].as_bool(){
            let result=host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"speakers","enabled":enabled,"mode":if enabled{"world"}else{"stereo"}}));
            if result.is_ok(){
                state.track_io.set_theatre(Some(enabled));
                if enabled {state.settings.enable_camera_passthrough();theatre_camera_requested=state.eyewear.as_deref()!=Some("ar");if state.eyewear.as_deref()==Some("vr"){state.headset_camera=true;}}
            }
            result.err()
        }else if request["bus_edit"]==true{let mut patch=request;patch.as_object_mut().unwrap().remove("bus_edit");host.invoke("WorkstationDataSystem.SetBus",patch).err()}else{host.invoke("WorkstationDataSystem.SetTrackMix",request).err()};
        snapshot=std::sync::Arc::new(host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?);
        state.arrangement.sync(&snapshot)?;
        // The edit invalidates the pre-edit playback observation. Reconcile
        // from the authoritative snapshot until audio publishes its new revision.
        state.spatial_mix.sync(&snapshot,0.)?;
        state.track_io.set_routing_error(state.track_io_error.clone());
        state.track_io.refresh(&snapshot,view,&motion.snapshot(),options,physical_inputs,
            io_audio["transport"]["recording"]==true,state.style_time)?;
    }
    let io_owns_input=io_was_captured||state.track_io.owns_pointer();
    let io_changed=io_before!=state.track_io.presentation();
    if io_owns_input {editor_input=Default::default();}
    let browser_blocked=state.arrangement.cc3d_editor_open() || rack_owns_input || keyboard_owns_input || io_owns_input || settings_owns_input || transport_owns_pointer || state.browser_capture
        ||state.arrangement.consumes_pointer()||state.spatial_mix.consumes_pointer()
        ||state.plugins.owns_pointer()||timeline_input_blocked;
    // Finite graphics-only diagnostics do not open audio. Preserve discovery
    // there; normal audio startup has already prepared this catalog.
    let browser_disabled=!state.browser_enabled();
    let browser_feedback_before=(state.audio_import.notice.clone(),state.plugin_browser.error.clone());
    prepare_plugin_catalog(state, host);
    match state.audio_import.poll(host.root()) {
        Ok(Some(crate::workstation::audio_import::Kind::Audio))=>{
            state.plugin_browser.library.invalidate();state.plugin_browser.category=3;state.plugin_browser.scroll=0.;state.plugin_browser.query.clear();state.viewport=None;
        },
        Ok(Some(kind @ (crate::workstation::audio_import::Kind::Plugins | crate::workstation::audio_import::Kind::Mixed)))=>{
            if kind == crate::workstation::audio_import::Kind::Mixed {
                state.plugin_browser.library.invalidate();state.plugin_browser.category=0;state.plugin_browser.scroll=0.;state.plugin_browser.query.clear();state.viewport=None;
            }
            state.plugin_browser.cancel();
            match host.invoke("PluginConnectionSystem.Command",json!({"op":"scan","refresh":true})) {
                Ok(status)=>{state.plugins.refresh(status);state.plugin_browser.scanned=true;},
                Err(error)=>state.audio_import.notice=Some(format!("Plugins copied, but library refresh failed: {error}")),
            }
        },
        Ok(None)=>{},
        Err(error)=>state.audio_import.notice=Some(error),
    }
    if !state.audio_import.midi_lanes.is_empty() {
        let lanes=std::mem::take(&mut state.audio_import.midi_lanes);
        let count=lanes.len();
        state.begin_event(host)?;
        let current=host.workstation_snapshot_shared()?.document;
        let start=state.playhead_seconds.unwrap_or(0.).max(0.);
        let result=host.invoke("WorkstationDataSystem.ImportMidi",json!({
            "document_revision":current["revision"],"start_seconds":start,
            "lanes":lanes,"undo_label":"Import MIDI"
        }));
        let message=match result {
            Ok(report)=>{
                let fresh=host.workstation_snapshot_shared()?.document;
                state.arrangement.sync(&fresh)?;
                if let Some(id)=report["first_clip"].as_str() { state.arrangement.select_clip(id); }
                format!("Imported {count} MIDI lane(s) at {start:.2} s")
            },
            Err(e)=>format!("MIDI import failed: {e}")
        };
        let notice=state.audio_import.notice.get_or_insert_default();
        if !notice.is_empty(){notice.push_str(" · ");}
        notice.push_str(&message);
        state.viewport=None;
    }
    let library_before=state.plugin_browser.library.entries.clone();
    if !browser_disabled && crate::native_services::workstation_access_ready() {if let Err(error)=state.plugin_browser.library.refresh(host.root()){state.plugin_browser.error=Some(error);}}
    let mut catalog=state.plugins.catalog();
    catalog.extend(state.plugin_browser.library.entries.iter().cloned());
        catalog.extend(state.arrangement.browser_midi_clips());
    let mut catalog_layout=crate::workstation::plugin_browser::layout_sections(view,&motion.snapshot(),options,&catalog,state.plugin_browser.category,state.plugin_browser.scroll,&state.plugin_browser.query,state.plugin_browser.error.as_deref().or(state.audio_import.notice.as_deref()),&state.plugin_browser.collapsed)?;
    if state.plugin_browser.quick.open {catalog_layout=state.plugin_browser.quick_layout(view,&catalog)?;}
    let mut catalog_input=if quick_owns {piano_roll_scene::input(&quick_editor)}else{raw_editor_input.clone()};
    if quick_owns {catalog_input.wheel=[0.,0.];}
    let catalog_drop_input=if quick_owns {piano_roll_scene::input(&quick_drop_editor)}else{raw_editor_input.clone()};
    let quick_choice=state.plugin_browser.quick_chosen(&catalog_layout);
    let quick_component=match &quick_choice {Some(crate::workstation::plugin_browser::Item::Component(kind))=>Some(browser::Action::NewTrack(*kind)),_=>None};
    let quick_command=match quick_choice {
        Some(crate::workstation::plugin_browser::Item::Plugin(entry))=>{
            let selected=state.plugins.selected.as_deref().or(state.arrangement.selected_track());
            let target=selected.and_then(|id|snapshot["tracks"].as_array().into_iter().flatten().chain(snapshot["buses"].as_array().into_iter().flatten()).find(|t|t["id"]==id));
            if let Some(track)=target.filter(|t|matches!(t["kind"].as_str(),Some("audio"|"midi"|"mix"|"channel"))&&(entry["instrument"]!=true||t["kind"]=="midi")) {
                Some(if entry["stock"].is_string() {json!({"op":"add","track":track["id"],"stock":entry["stock"]})}else{json!({"op":"add","track":track["id"],"index":entry["index"]})})
            }else{state.plugin_browser.error=Some("Select a compatible track to insert this plugin.".into());None}
        },
        Some(crate::workstation::plugin_browser::Item::Audio(entry))=>Some(json!({"op":"preview_audio","path":entry["path"]})),
        Some(crate::workstation::plugin_browser::Item::Midi(entry))=>Some(json!({"op":"open_midi_preview","id":entry["id"]})),
        _=>None,
    };
    if !browser_disabled && (!state.arrangement.viewports.properties||crate::workstation::panel_pages::enabled()) && !browser_blocked && !raw_editor_input.left {
        let allow_native=!matches!(state.transport_controls.latch,Some(crate::workstation::transport_controls::Action::Play|crate::workstation::transport_controls::Action::Record));
        if state.plugin_browser.previews.update(&catalog_layout,allow_native,|q|host.invoke("PluginConnectionSystem.Command",q)) {state.viewport=None;}
    }else if state.plugin_browser.previews.cancel_native(){
        let _=host.invoke("PluginConnectionSystem.Command",json!({"op":"browser_preview_cancel"}));
    }
    let trash_menu_before=state.plugin_browser.trash_surface();
    let browser_before=(state.plugin_browser.category,state.plugin_browser.scroll,state.plugin_browser.collapsed.len());
    let catalog_was_captured=state.plugin_browser.owns_pointer();
    let (viewport_owns,viewport_changed)=state.arrangement.viewports.update(&raw_editor_input,view,&motion.snapshot(),options,catalog_was_captured||(browser_disabled&&!crate::workstation::panel_pages::enabled())||browser_blocked || state.piano_workspace.active || input["editor"]["focused"]==false,&io_events)?;
    for mut command in std::mem::take(&mut state.arrangement.viewports.pending_take_commands){
        let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        if command["operation"]=="rename" {
            let index=command["list"].as_u64().unwrap_or(0) as usize;
            let reply=host.invoke("PluginConnectionSystem.Menu",json!({"text_entry":{"title":"RENAME TAKE LIST","value":fresh["take_lists"][index]["name"]}}))?;
            if reply["cancelled"]==true {continue;}
            command["name"]=reply["name"].clone();
        }
        command["document_revision"]=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
        if let Err(error)=host.invoke("WorkstationDataSystem.AudioPlaylist",command){state.arrangement.notice=Some(error);}
    }
    if viewport_changed {let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;state.arrangement.cancel_interaction();state.arrangement.sync(&fresh)?;state.viewport=None;}
    let properties_page=state.arrangement.viewports.properties&&!crate::workstation::panel_pages::enabled();
    let mix_target=state.plugins.selected.as_ref().and_then(|id|snapshot["buses"].as_array().into_iter().flatten().find(|b|b["id"]==*id&&(b["kind"]=="mix"||b["kind"]=="channel")));
    let bottom_drop=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::rect(crate::workstation::panel_pages::active_bottom().unwrap_or(2),view,&motion.snapshot(),options)?}else{crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)?[1]};
    // The mobile classifier and quick search own separate pointer spaces.
    // Normal desktop browser input can use the already-mapped native edges.
    let mobile_browser=crate::platform_profile::CURRENT.touch() && motion.mobile_page()==Some(MobilePage::Panel(Edge::Left));
    let catalog_blocked=browser_disabled||(quick_owns&&!state.plugin_browser.quick.open)||browser_blocked
        ||viewport_owns||(properties_page&&!quick_owns)||state.piano_workspace.active||state.spatial_view
        ||state.browser_selection.owns_pointer();
    let events=if desktop_presentation && !quick_owns {&input["editor"]["transport_pointer_events"]}else{&Value::Null};
    let (plugin_drop, drop_position, catalog_sample_owned)=if mobile_browser || (desktop_presentation && motion.mobile_page().is_none()) {
        let arrangement=&state.arrangement;
        let canvas=browser_gesture_canvas(view);
        state.plugin_browser.update_events(&catalog_input,&catalog_layout,snapshot["revision"].as_u64().unwrap_or(0),
            [canvas.left,canvas.top,canvas.width,canvas.height],events,catalog_blocked,|browser,point| {
                // A tap in the mobile browser uses the selected track.
                if mobile_browser && matches!(catalog_layout.hit(point),Some(crate::workstation::plugin_browser::Item::Plugin(_))) {
                    if let Some(track)=arrangement.selected_track().or(state.plugins.selected.as_deref()).and_then(|id|
                        snapshot["tracks"].as_array().into_iter().flatten().chain(snapshot["buses"].as_array().into_iter().flatten()).find(|t|t["id"]==id))
                    {
                        return Some(track.clone());
                    }
                }
                let p=if quick_owns {catalog_drop_input.pointer?}else{point};
                if !browser.dragging_audio()&&state.drum_ui.sample_pad_at(p).is_some(){return Some(json!({"id":"groovebox","kind":"midi"}));}
                if browser.dragging_audio() {
                    if state.drum_ui.sample_pad_at(p).is_some(){return Some(json!({"id":"groovebox","kind":"audio"}));}
                    return arrangement.audio_drop(rect,p).ok().map(|(id,_,_)|json!({"id":id,"kind":"audio"}));
                }
                if state.bottom.controls.page==crate::workstation::bottom_panel::Page::Plugins
                    && p[0]>=bottom_drop.x&&p[0]<bottom_drop.x+bottom_drop.width&&p[1]>=bottom_drop.y&&p[1]<bottom_drop.y+bottom_drop.height
                    && let Some(bus)=mix_target
                {
                    return Some(bus.clone());
                }
                if browser.dragging_stock(){arrangement.browser_stock_target(rect,p)}else{arrangement.browser_plugin_target(rect,p)}.cloned()
            })
    }else{(None,None,false)};
    let drop_position=if quick_owns{catalog_drop_input.pointer}else{drop_position.or(catalog_drop_input.pointer)};
    let audio_target=drop_position.and_then(|p|state.arrangement.audio_drop(rect,p).ok());
    let plugin_drop=quick_command.or(plugin_drop);
    let plugin_drop=if let Some(command)=&plugin_drop {
        if command["op"]=="open_midi_preview" {
            if let Some(id)=command["id"].as_str(){state.plugin_browser.close_quick();state.open_roll(host,Some(id))?;}
            None
        }else{plugin_drop}
    }else{None};
    let plugin_drop=match plugin_drop {
        Some(command) if command["op"]=="trash_audio"=>{
            if state.plugin_browser.trash_worker.is_none(){
                let root=host.root().to_owned();let path=std::path::PathBuf::from(command["path"].as_str().unwrap_or(""));
                let(tx,rx)=std::sync::mpsc::channel();state.plugin_browser.trash_worker=Some(rx);
                let _=host.invoke("EnvironmentAudioSystem.PreviewAudio",json!({"stop":true}));
                state.plugin_browser.deselect();
                std::thread::spawn(move||{let _=tx.send(crate::workstation::audio_library::trash_operation(&root,"move",Some(&path)));});
            }
            None
        },other=>other,
    };
    state.plugin_browser.advance_feedback(dt);
    let mut plugin_loaded=false;
    let plugin_drop=match plugin_drop {
        Some(command) if command["op"]=="choose_import"||command["op"]=="choose_audio"||command["op"]=="choose_plugins"=>{
            let kind=if command["op"]=="choose_import"{crate::workstation::audio_import::Kind::Mixed}else if command["op"]=="choose_audio"{crate::workstation::audio_import::Kind::Audio}else{crate::workstation::audio_import::Kind::Plugins};
            state.viewport=None;
            if let Err(error)=state.audio_import.open(kind){state.audio_import.notice=Some(error);}
            None
        },other=>other
    };
    if let Some(mut command)=state.rate_import.poll().or_else(||plugin_drop.clone()){
        if command["op"]=="add"&&command["track"]=="groovebox"{
            if let Some(channel)=drop_position.and_then(|p|state.drum_ui.sample_pad_at(p)){
                state.begin_event(host)?;ensure_drum_pad(host,channel)?;
                let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":doc["revision"],"action":"connect","channel":channel}))?;
                let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                command["track"]=doc["drum_rack"]["channels"][channel]["track"].clone();command["document_revision"]=doc["revision"].clone();
            }
        }
        let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
        if let Some(rate)=audio["transport"]["sample_rate"].as_u64().filter(|r|*r>=8000){command["sample_rate"]=json!(rate);}
        if snapshot["musical_time"]["allow_rate_conversion"]==true {
            if let Some(rate)=snapshot["musical_time"]["sample_rate"].as_f64(){command["sample_rate"]=json!(rate as u32);}
        }
        let imported=command["op"]=="import_audio";
        let preview=command["op"]=="preview_audio";
        let pad_target=if imported{drop_position.and_then(|p|state.drum_ui.sample_pad_at(p))}else{None};
        let result=if let Some(channel)=pad_target {
            state.begin_event(host)?;ensure_drum_pad(host,channel)?;
            let doc=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            host.invoke("WorkstationDataSystem.DrumRack",json!({"document_revision":doc["revision"],"action":"import","channel":channel,
                "path":command["path"],"source":format!("groovebox-sample-{}-{channel}",doc["revision"])}))
        }else if preview {host.invoke("EnvironmentAudioSystem.PreviewAudio",command)}else if imported {
            state.begin_event(host)?;
            command["document_revision"]=snapshot["revision"].clone();
            if command["rate_policy"].is_null(){
            command["start_seconds"]=json!(audio_target.as_ref().map(|(_,time,_)|*time).unwrap_or(0.));
            command["lane"]=json!(drop_position.map(|p|state.arrangement.free_lane_at(rect,p)).unwrap_or(0.));
            command["comp_lane"]=json!(drop_position.map(|p|state.arrangement.comp_lane_at(rect,p)).unwrap_or(0));
            }
            if command.get("sample_rate").is_none(){command["sample_rate"]=json!(48000);}
            let source_rate=crate::workstation::rate_import::file_rate(command["path"].as_str().unwrap_or(""));
            if let Ok(source_rate)=source_rate {
                let target=command["sample_rate"].as_u64().unwrap_or(48000) as u32;
                if source_rate!=target && command["rate_policy"].is_null(){
                    state.rate_import.open(command,source_rate,target);
                    Ok(json!({"rate_choice_pending":true}))
                }else{host.invoke("WorkstationDataSystem.ImportAudio",command)}
            }else{host.invoke("WorkstationDataSystem.ImportAudio",command)}
        }else{host.invoke("PluginConnectionSystem.Command",command)};
        match result{
            Ok(status)=>{
                if let Some(channel)=pad_target{let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;state.drum_ui.sync(&fresh);state.drum_ui.select_pad(channel);state.bottom.follow_pad(fresh["drum_rack"]["channels"][channel]["track"].as_str().map(str::to_owned),state.arrangement.selected_clip().map(str::to_owned));}

                if status["rate_choice_pending"]==true {state.viewport=None;}
                else if imported {
                    snapshot=std::sync::Arc::new(host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?);
                    state.arrangement.sync(&snapshot)?;
                    if let Some(id)=status["clip"].as_str(){state.arrangement.select_clip(id);}
                    state.spatial_mix.sync(&snapshot,0.)?;
                }else if !preview{state.plugins.refresh(status);}
                plugin_loaded=true;if !preview{state.plugin_browser.close_quick();}state.plugin_browser.error=None;if !preview{state.plugin_browser.acknowledge_drop(drop_position);}
            },
            Err(error)=>{
                let unavailable=preview&&audio["active"]!=true;
                state.plugin_browser.audio_error=unavailable;
                state.plugin_browser.error=Some(if unavailable{"No active audio device. Double-click here for Audio device settings.".into()}else{error});
            },
        }
    }
    let catalog_owns_pointer=catalog_was_captured||catalog_sample_owned||state.plugin_browser.owns_pointer();
    let browser_hit=catalog_input.pointer.filter(|_|!browser_disabled&&(!properties_page||quick_owns)&&!viewport_owns).and_then(|p|if mobile_browser || (desktop_presentation && motion.mobile_page().is_none()){
        state.plugin_browser.component_hit(&catalog_layout,p)
    }else{browser::hit(view,&motion.snapshot(),options,p)});
    let comp=matches!(browser_hit,Some(browser::Action::NewTrack("comp")))||state.browser_selection.selected_component()==Some("comp");
    let bus_kind=match browser_hit{Some(browser::Action::NewTrack(kind))=>Some(kind),_=>state.browser_selection.selected_component()};
    let bus_drop=matches!(bus_kind,Some("matrix"|"mix"|"channel"));
    let bus_panel=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::rect(1,view,&motion.snapshot(),options)?}else{crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)?[1]};
    let slot=catalog_drop_input.pointer.and_then(|p|if bus_drop{(p[0]>=bus_panel.x&&p[0]<bus_panel.x+bus_panel.width&&p[1]>=bus_panel.y&&p[1]<bus_panel.y+bus_panel.height).then_some(0)}else if comp{state.arrangement.comp_drop_slot(rect,p)}else{state.arrangement.browser_drop_slot(rect,p)});
    let component_action=state.browser_selection.update(&catalog_input,browser_hit,slot,
        snapshot["revision"].as_u64().unwrap_or(0),browser_gesture_canvas(view),
        browser_disabled||(quick_owns&&!state.plugin_browser.quick.open)||browser_blocked||viewport_owns||(properties_page&&!quick_owns)||catalog_owns_pointer||state.piano_workspace.active||state.spatial_view);
    let browser_owns_pointer=viewport_owns||catalog_owns_pointer||component_was_captured||state.browser_selection.owns_pointer()||state.plugin_browser.owns_pointer()
        ||state.browser_capture;
    state.browser_capture&=raw_left;
    let browser_action=quick_component.or(component_action);
    if let Some(action)=browser_action {
        state.arrangement_error=state.browser_action(host,action).err();
        if state.arrangement_error.is_none() {state.plugin_browser.close_quick();state.arrangement.reveal_selected(rect);}
    }
    if browser_owns_pointer {editor_input=Default::default();}
    // Cardinal bottom pages share one owner; release frames stay consumed.
    let bottom_rect=if crate::workstation::panel_pages::enabled(){
        let page=crate::workstation::panel_pages::active_bottom().unwrap_or(2);
        let edge=crate::workstation::panel_pages::config().location[page];
        // The inserts selector shares the upper bevel with the page gems;
        // the insert chain itself still uses the inset page-content rectangle.
        if page==2 && edge<2 && crate::workstation::panel_pages::visible(page,&motion.snapshot()){
            crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)?[edge]
        }else{crate::workstation::panel_pages::rect(page,view,&motion.snapshot(),options)?}
    }else{crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)?[1]};
    let bottom_clip=state.arrangement.selected_clip().map(str::to_owned);
    let bottom_track=state.arrangement.selected_track().map(str::to_owned);
    let bottom_plugin=state.plugins.selected.clone();
    let bottom_blocked=state.arrangement.cc3d_editor_open() || input["text_input_active"]==true || input["browser_search_active"]==true || input["modal_open"]==true || input["loading"]==true || state.piano_workspace.active || rack_owns_input || io_owns_input || timeline_input_blocked || settings_owns_input || transport_owns_pointer || browser_owns_pointer
        || state.arrangement.is_interacting() || state.editor.status()["gesture_active"]==true
        || state.spatial_mix.consumes_pointer();
    if raw_editor_input.left&&raw_editor_input.pointer.is_some_and(|p|p[0]>=rect.left&&p[0]<rect.left+rect.width&&p[1]>=rect.top&&p[1]<rect.top+rect.height)&&!browser_owns_pointer{state.bottom.selected_bus=None;state.side_mixer.selected_bus=None;}
    let (mut bottom_owns_pointer,mut bottom_changed)=state.bottom.update(host,&input["editor"],
        crate::workstation::bottom_panel::Rect{x:bottom_rect.x,y:bottom_rect.y,w:bottom_rect.width,h:bottom_rect.height},
        bottom_clip.as_deref(),bottom_plugin.as_deref(),dt,bottom_blocked||(crate::workstation::panel_pages::enabled()&&crate::workstation::panel_pages::active_bottom().is_none()),observation,bottom_track.as_deref(),state.settings.waveform_palette(),state.settings.liquid_ink_color())?;

    if crate::workstation::panel_pages::enabled()&&crate::workstation::panel_pages::shown(1){
        let p=crate::workstation::panel_pages::rect(1,view,&motion.snapshot(),options)?;
        state.side_mixer.controls.external_pages=true;state.side_mixer.controls.horizontal=crate::workstation::panel_pages::config().location[1]>=2;
        let (owned,changed)=state.side_mixer.update(host,&input["editor"],crate::workstation::bottom_panel::Rect{x:p.x,y:p.y,w:p.width,h:p.height},bottom_clip.as_deref(),bottom_plugin.as_deref(),dt,bottom_blocked||!motion.snapshot().panel_visible(Edge::ALL[crate::workstation::panel_pages::config().location[1]]),observation,bottom_track.as_deref(),state.settings.waveform_palette(),state.settings.liquid_ink_color())?;
        bottom_owns_pointer|=owned;bottom_changed|=changed;
        for a in &state.side_mixer.pending{if let crate::workstation::bottom_panel::Action::SelectTrack(id)=a{state.bottom.selected_bus=None;state.arrangement.select_track(id);state.plugins.selected=Some(id.clone());}if let crate::workstation::bottom_panel::Action::SelectBus(id)=a{state.bottom.selected_bus=Some(id.clone());state.plugins.selected=Some(id.clone());}}
    }else{if !state.side_mixer.packet.is_null(){bottom_changed=true;}state.side_mixer.packet=Value::Null;}
    if let Some(id) = state.side_mixer.bus_menu.take().or(state.bottom.bus_menu.take()) {
        state.choice.context("BUS",vec![json!({"label":"Rename","timeline":"rename_bus",
            "track":id,"revision":snapshot["revision"]})],state.choice_origin);
    }
    if let Some(id)=state.bottom.recalled_clip.take(){let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;state.arrangement.sync(&fresh)?;state.arrangement.select_clip(&id);}
    let pending = std::mem::take(&mut state.bottom.pending);
    for action in &pending {
        if let crate::workstation::bottom_panel::Action::RackTool(tool)=action {
            let index=state.bottom.pad_track.as_deref().and_then(|track|snapshot["drum_rack"]["channels"].as_array().and_then(|rows|rows.iter().position(|r|r["track"]==track)).or_else(||track.strip_prefix("empty-pad:")?.parse().ok())).unwrap_or(0);
            if let Some(mut command)=state.drum_ui.editor_tool(*tool,index){
                if command["action"]=="choose_sample"{ensure_drum_pad(host,index)?;state.drum_sample_channel=Some(index);state.drum_sample_selection=None;state.drum_sample_picker.open_wav_sample();}
                else{let fresh=host.workstation_snapshot_shared()?.document;command["document_revision"]=fresh["revision"].clone();state.bottom.notice=host.invoke("WorkstationDataSystem.DrumRack",command).err();}
            }
        }

        if let crate::workstation::bottom_panel::Action::SelectTrack(id)=action {state.arrangement.select_track(id);state.plugins.selected=Some(id.clone());}
        if let crate::workstation::bottom_panel::Action::SelectBus(id)=action{if snapshot["buses"].as_array().into_iter().flatten().any(|b|b["id"]==*id&&(b["kind"]=="mix"||b["kind"]=="channel")){state.plugins.selected=Some(id.clone());}}
        if let crate::workstation::bottom_panel::Action::CopyLoopback{audio,pointer,snap}=action {
            let result=(||->Result<Value,String>{
                let(track,raw,span)=state.arrangement.loopback_drop(rect,*pointer)?;
                let audio_status=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                let rate=audio_status["sample_rate"].as_u64().filter(|r|(8000..=192000).contains(r)).ok_or("Audio output is not prepared.")? as u32;
                let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let timing=crate::workstation::musical_time::Timing::from_snapshot(&fresh["musical_time"]);
                let map=timing.for_clock(rate as f64,fresh["timeline_zero_seconds"].as_f64().unwrap_or(0.));
                let time=if *snap{map.snap_seconds_signed(raw,span,0.,&timing.grid_choice,timing.quantum())}else{raw};
                let shift=state.prepare_timeline_start(host,time)?;
                crate::workstation::retrospective_runtime::insert_copy(host,audio,&track,((time+shift)*rate as f64).round() as u64,rate)
            })();
            match result{Ok(result)=>{let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;state.arrangement.sync(&fresh)?;if let Some(id)=result["selected_clip"].as_str(){state.arrangement.select_clip(id);}state.bottom.notice=Some("Copied loopback audio.".into());},Err(error)=>state.bottom.notice=Some(error)}
        }

        if let crate::workstation::bottom_panel::Action::SelectPluginTrack(_)=action {
            let rows=snapshot["tracks"].as_array().into_iter().flatten()
                .filter(|t|matches!(t["kind"].as_str(),Some("audio"|"midi")))
                .chain(snapshot["buses"].as_array().into_iter().flatten().filter(|t|matches!(t["kind"].as_str(),Some("channel"|"mix"))))
                .map(|t|json!({"label":t["name"],"inserts":t["id"],"bus":matches!(t["kind"].as_str(),Some("mix"|"channel"))})).collect();
            state.choice.open(rows,state.choice_origin);
        }
    }
    state.bottom.pending = pending;
    state.plugins.set_bottom_page(state.bottom.controls.page.index());
    if bottom_owns_pointer {editor_input=Default::default();}
    let plugin_preferred=if state.bottom.selected_bus.as_ref().is_some_and(|id|snapshot["buses"].as_array().into_iter().flatten().any(|b|b["id"]==*id&&(b["kind"]=="mix"||b["kind"]=="channel"))){state.bottom.selected_bus.clone()}else if state.piano_workspace.active{
        let id=state.editor.status()["clip_id"].clone();
        snapshot["clips"].as_array().and_then(|a|a.iter().find(|c|c["id"]==id))
            .and_then(|c|c["track"].as_str()).map(str::to_owned)
    }else if state.spatial_view {
        state.spatial_mix.status()["selected_track"].as_str().map(str::to_owned)
    }else{state.arrangement.selected_track().map(str::to_owned)};
    let plugin_blocked=state.arrangement.cc3d_editor_open() || input["text_input_active"]==true || input["browser_search_active"]==true || input["modal_open"]==true || input["loading"]==true || state.piano_workspace.active || keyboard_owns_input || bottom_owns_pointer || state.bottom.controls.page!=crate::workstation::bottom_panel::Page::Plugins || io_owns_input || settings_owns_input || transport_owns_pointer || browser_owns_pointer || state.arrangement.is_interacting()
        || state.editor.status()["gesture_active"]==true || state.spatial_mix.consumes_pointer()
        || timeline_input_blocked;
    // Sync/picking above only read the document. Browser actions can mutate it
    // even before returning an error, so let the plugin UI re-read on that path.
    let plugin_snapshot=(browser_action.is_none()&&!bottom_changed&&!io_changed).then_some(&*snapshot);
    let plugin_changed=state.plugins.update(host,plugin_snapshot,if keyboard_owns_input || io_owns_input || settings_owns_input || transport_owns_pointer {&Value::Null}else{&input["editor"]},dt,view,&motion.snapshot(),options,
        plugin_preferred,plugin_blocked)? || plugin_loaded;

    if let Some(items)=state.plugins.parameter_choices.take().filter(|v|!v.is_empty()){state.choice.open(items,state.choice_origin);}
    let plugin_owns_input=state.plugins.consumes_input()||state.choice.active();
    stages.mark();
    // An insert Delete must not also delete a selected tape/note. A captured
    // insert drag retains ownership when the cursor crosses the arrangement.
    if plugin_owns_input {editor_input=Default::default();}
    let sphere_input=if io_owns_input || !state.spatial_view || state.piano_workspace.active || browser_owns_pointer || plugin_owns_input {
        crate::workstation::piano_roll::Input {left:raw_left,..Default::default()}
    }else{editor_input.clone()};
    if let Some(request)=state.spatial_mix.input(&sphere_input,rect,view) {
        state.begin_event(host)?;
        let result=host.invoke("WorkstationDataSystem.SetTrackMix",request);
        let authoritative=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let sync_error=state.spatial_mix.acknowledge(&authoritative).err();
        state.spatial_error=result.err().or(sync_error);
    }
    let sphere_owns_pointer=state.spatial_view && state.spatial_mix.consumes_pointer();
    if sphere_owns_pointer {editor_input=Default::default();}
    // Cardinal timeline gestures own clip creation and MIDI double-click opening.
    // Browser rows only create tracks; no fixed-duration clip shortcut.
    let mut arrangement_opened=false;
    // The vertical zoom rail is temporarily disabled; retain its implementation
    // for later use without reserving canvas space or accepting rail gestures.
    state.arrangement.set_screen_height(viewport[1]);
    if state.track_io.follow_playhead && !state.piano_workspace.active && !state.spatial_view {
        state.arrangement.follow_playhead(state.playhead_seconds,tutorial_transport["playing"]==true);
    }
    // Panels retain pointer priority over the full-size background timeline.
    let timeline_panel_covered = state.keyboard_controls.timeline_unfitted
        && !state.arrangement.is_interacting()
        && raw_editor_input.pointer.is_some_and(|p| {
            crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options)
                .is_ok_and(|panels| panels.iter().any(|r| p[0]>=r.x && p[0]<r.x+r.width && p[1]>=r.y && p[1]<r.y+r.height))
        });
    if !state.piano_workspace.active && !state.spatial_view && !browser_owns_pointer
        && !io_owns_input && !settings_owns_input && !transport_owns_pointer && !plugin_owns_input && !timeline_input_blocked && (!timeline_panel_covered || editor_input.loop_range_pressed) {
        state.arrangement.set_playhead(state.playhead_seconds);
        state.arrangement.set_screen_height(viewport[1]);
        let actions=state.arrangement.update(&editor_input,rect);
        for action in actions {
            arrangement_opened|=matches!(action,Action::OpenPianoRoll(_)|Action::OpenTrackPlugins(_)|Action::OpenWaveform(_));
            state.arrangement_error=state.arrangement_action(host,action).err();
        }
    } else {
        // Cancel captured gestures but retain the physical held-button history.
        // Focus/export/other-owner release must not manufacture a new press.
        state.arrangement.update(&crate::workstation::piano_roll::Input {
            left:raw_left,..Default::default()
        },rect);
    }
    if !state.piano_workspace.active && !state.spatial_view {
        if let Err(error)=state.arrangement.refresh_waveforms(host,rect,state.settings.spectral_clips(),state.settings.waveform_palette()){state.arrangement_error=Some(error);}
    }
    state.drum_ui.open=state.bottom.controls.page==crate::workstation::bottom_panel::Page::DrumRack;
    if state.drum_ui.open {
        state.drum_ui.place(rack_canvas);
    }
    if state.bottom_open_requested {
        if crate::workstation::panel_pages::enabled(){let p=match state.bottom.controls.page.index(){0=>1,1=>2,2=>4,3=>3,_=>5};crate::workstation::panel_pages::activate(p);let edge=crate::workstation::panel_motion::Edge::ALL[crate::workstation::panel_pages::config().location[p]];motion.set_expanded(edge,true);}
        if !crate::workstation::panel_pages::enabled(){if motion.mobile_page().is_some(){mobile_changed|=motion.set_mobile_page(Some(MobilePage::Panel(Edge::Bottom)));}
        else{motion.set_expanded(Edge::Bottom,true);}}
        state.bottom_open_requested=false;
    }
    if arrangement_opened {editor_input=Default::default();state.browser_capture&=raw_left;}
    state.editor_left_held=raw_left;
    let mut piano_edit_rect=rect;
    if state.piano_workspace.active {
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        state.piano_workspace.sync(&snapshot,state.arrangement.selected_track());
        if let Err(error)=state.editor.sync(&snapshot) {state.editor_error=Some(error);}
        if editor_input.escape {
            state.piano_workspace.active=false;
        } else {
            editor_input.escape=false;
            state.piano_workspace.sync_transport(&tutorial_transport);
            state.piano_workspace.update(&mut editor_input,rect,&mut state.editor,dt)?;
            for action in std::mem::take(&mut state.piano_workspace.bar_actions){state.arrangement_action(host,action)?;}
            if let Some(mut request)=state.piano_workspace.sound_request.take(){
                request["document_revision"]=snapshot["revision"].clone();
                state.begin_event(host)?;
                host.invoke("WorkstationDataSystem.SetTrackMix",request)?;
                let fresh=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                state.piano_workspace.sync(&fresh,state.arrangement.selected_track());
            }
            if let Some(request)=state.piano_workspace.settings.take(){
                state.midi_sender.release_all();let _=state.flush_midi(host);
                state.begin_event(host)?;
                let result=host.invoke("WorkstationDataSystem.PutClip",request);
                let authoritative=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                state.editor_error=result.err().or(state.editor.sync(&authoritative).err());
                state.piano_workspace.sync(&authoritative,state.arrangement.selected_track());
            }
            if let Some(track)=state.piano_workspace.track.as_deref(){
                if state.arrangement.selected_track()!=Some(track){state.arrangement.select_track(track);}
            }
            piano_edit_rect=state.piano_workspace.edit_rect(&state.editor,rect);
            if state.editor.is_open() {
                let pointer_blocked=state.piano_workspace.pointer_consumed || timeline_input_blocked || settings_owns_input || keyboard_owns_input
                    || rack_owns_input || io_owns_input || bottom_owns_pointer || transport_owns_pointer || plugin_owns_input
                    || browser_owns_pointer || sphere_owns_pointer || arrangement_opened || !editor_was_open;
                let edges=piano_roll_scene::pointer_edges(&input["editor"]["transport_pointer_events"]);
                if pointer_blocked || edges.is_err() {
                    // Blur/cancellation/another owner must cancel a draft, not
                    // turn a masked held sample into an intentional release.
                    state.editor.update(&Default::default(),crate::workstation::piano_roll::Rect{width:0.,height:0.,..piano_edit_rect},dt)?;
                    state.editor.prime_input(&raw_editor_input);
                    if let Err(error)=edges {state.editor_error=Some(error);}
                } else {
                    let mut samples=Vec::new();
                    for (point,left) in edges.unwrap() {
                        // Toolbar/keyboard activations belong to their own
                        // controllers. A captured note may release outside.
                        if piano_roll_scene::contains(piano_edit_rect,point) || state.editor.status()["gesture_active"]==true
                            || samples.last().is_some_and(|(_,held):&([f64;2],bool)|*held) {
                            samples.push((point,left));
                        }
                    }
                    let mut rejected=false;
                    for (point,left) in samples {
                        let edge=state.editor.pointer_edge(&editor_input,point,left);
                        if !state.apply_piano_input(host,&edge,piano_edit_rect,0.)? {rejected=true;break;}
                    }
                    if !rejected {state.apply_piano_input(host,&editor_input,piano_edit_rect,dt)?;}
                }
            }
        }
    }
    if state.piano_workspace.active && (!editor_was_open
        || browser_owns_pointer || sphere_owns_pointer) {
        // Opening a tape consumes its activating pointer release. Retain
        // actual held input after a masked update so it cannot become a fresh
        // note action on the next frame or on release of a browser capture.
        state.editor.prime_input(&raw_editor_input);
    }
    stages.mark();
    let midi_snapshot=&*snapshot;
    let roll_id=state.editor.status()["clip_id"].clone();
    let roll_track=midi_snapshot["clips"].as_array().and_then(|clips|clips.iter().find(|c|c["id"]==roll_id))
        .and_then(|clip|clip["track"].as_str());
    let target=state.midi_sender.target(midi_snapshot,state.arrangement.selected_track(),roll_track);
    let hardware_target=if state.track_freeze.active() || host.workstation_export.blocks_timeline_commands() || input["loading"]==true {None}else{target.as_deref()};
    let midi_before=state.settings.open.then(||(state.settings.midi.status.clone(),state.settings.midi.last.clone(),state.settings.midi.learn,state.settings.midi.error.clone()));
    let batch=state.settings.midi.poll(hardware_target);
    for event in batch.notes{
        if let Err(err)=host.invoke("EnvironmentAudioSystem.MidiInput",event){state.settings.midi.error=Some(err);}
    }
    if let Some(mut patch)=batch.mix{
        patch["document_revision"]=midi_snapshot["revision"].clone();
        state.begin_event(host)?;
        match host.invoke("WorkstationDataSystem.SetTrackMix",patch){
            Ok(_)=>snapshot=std::sync::Arc::new(host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?),
            Err(err)=>state.settings.midi.error=Some(err),
        }
    }
    let mut keys=crate::workstation::midi_keyboard::Keys::parse(&input["editor"]);
    let midi_blocked=state.arrangement.cc3d_editor_open() || state.track_freeze.active() || host.workstation_export.blocks_timeline_commands() || input["daw_keyboard_navigation"]==true
        || input["loading"]==true || input["text_input_active"]==true || input["modal_open"]==true
        || modal_owns_input || input["settings_menu_open"]==true || input["browser_search_active"]==true;
    if let Some(enabled)=input["piano_roll_audition_enabled"].as_bool(){state.midi_sender.preview_enabled=enabled;}
    let preview=if plugin_owns_input||browser_owns_pointer||sphere_owns_pointer{None}else{if state.piano_workspace.active {state.piano_workspace.preview.clone().or_else(||state.editor.audition_note(&editor_input,piano_edit_rect))}else{None}};
    let popout_midi_blocked=midi_blocked || !keys.focused || keys.modifier || keys.cancelled;
    state.keyboard_popout.merge_keys(&mut keys,popout_midi_blocked,&state.midi_sender);
    // Ownership follows Input On across all three playing modes. Momentary
    // blur or a modifier must not change what the next editor click does.
    crate::native_services::stock_performance_keyboard(state.midi_sender.enabled());
    state.midi_sender.update(&keys,target.as_deref(),midi_blocked,dt,
        preview.as_ref().map(|(track,pitch,velocity)|(track.as_str(),*pitch,*velocity)));
    state.midi_sender_error=state.flush_midi(host).err();
    let after=state.piano_workspace.presentation(&state.editor,rect,view);
    if !before.is_null() && after.is_null() {state.browser_capture|=raw_left;}
    if state.tutorial.status()["lesson"].is_string() {
        let committed=host.workstation_snapshot_shared()?.document;
        state.tutorial.observe(&committed,&state.editor.status(),&tutorial_transport);
    }
    let arrangement_status=state.arrangement.status();
    let caption=if let Some(notice)=&state.bottom.notice {format!("Mirror — {notice}")} else if let Some(notice)=&state.transport_notice {format!("Mirror — {notice}")} else if let Some(error)=state.arrangement_error.as_ref().or(state.editor_error.as_ref()) {
        format!("Mirror — {error}")
    } else if state.piano_workspace.active {
        state.piano_workspace.caption()
    } else if state.spatial_view {
        let spatial=state.spatial_mix.status();
        let notice=state.spatial_error.as_deref().or(spatial["message"].as_str());
        match notice {
            Some(notice)=>format!("Mirror — Spatial mix | {notice} | Alt-Tab returns to tracks"),
            None=>"Mirror — Spatial mix | Alt-Tab returns to tracks".into(),
        }
    } else if let Some(notice)=arrangement_status["notice"].as_str() {
        format!("Mirror — {notice}")
    } else {
        "Mirror — Tracks | Double-click MIDI clip: piano roll | Cmd-Shift-M: clip from selection | Tab: piano roll / timeline".into()
    };
    let caption=if !state.piano_workspace.active && !state.spatial_view && state.arrangement_error.is_none(){
        state.browser_selection.caption().map(|b|format!("{b} | {caption}")).unwrap_or(caption)
    }else{caption};
    let caption=if let Some(notice)=&state.audio_import.notice{format!("{caption} | {notice}")}else{caption};
    let caption=if let Some(error)=&state.plugin_browser.error{format!("{caption} | Browser: {error}")}else{caption};
    let caption=if state.origami_control.changed_once {format!("{} | {caption}",state.origami_control.mode.caption())}else{caption};
    let caption=if crate::platform_profile::CURRENT.desktop_plugins() {format!("{caption} | {}",state.plugins.caption())}else{caption};
    let caption=state.drum_ui.caption().unwrap_or(caption);
    let caption=state.track_io.input_notice().map(|notice|format!("{notice} | {caption}")).unwrap_or(caption);
    let caption=match &state.audio_startup_error{Some(error)=>format!("Audio unavailable: {error} | {caption}"),None=>caption};
    let caption=crate::workstation::ui_reload::notice().map_or_else(||caption.clone(),|notice|format!("{notice} | {caption}"));
    // Device errors may include long native diagnostic paths. Keep the title
    // within CaptionRequest's byte limit without hiding the full status error.
    let mut caption=caption;
    if caption.len()>512 {let mut end=509;while !caption.is_char_boundary(end){end-=1;}caption.truncate(end);caption.push('…');}
    if caption!=state.caption {
        host.invoke("GraphicsConnectionSystem.Caption",json!({"entity":state.visual.as_ref().unwrap()["entity"],"text":caption}))?;
        state.caption=caption;
    }
    // Baked drag artwork and native inertial motion never invalidate the scene.
    {
        let mut catalog=state.plugins.catalog();
        catalog.extend(state.plugin_browser.library.entries.iter().cloned());
        catalog.extend(state.arrangement.browser_midi_clips());
        let layout=crate::workstation::plugin_browser::layout_sections(view,&motion.snapshot(),options,&catalog,state.plugin_browser.category,state.plugin_browser.scroll,&state.plugin_browser.query,state.plugin_browser.error.as_deref().or(state.audio_import.notice.as_deref()),&state.plugin_browser.collapsed)?.search_focus(state.plugin_browser.search_active);
        let hover=if settings_owns_input||state.piano_workspace.active||state.spatial_view||input["editor"]["focused"]==false{None}else{raw_editor_input.pointer};
        let mut groups=if state.browser_enabled(){layout.presentation_with_hover(state.plugin_browser.category,state.plugin_browser.selected(),hover).as_array().unwrap().clone()}else{Vec::new()};
        if state.browser_enabled() {
            let preview=state.plugin_browser.previews.presentation(&layout);
            if !preview.is_null(){groups.push(preview);}
        }
        if state.browser_enabled()||crate::workstation::panel_pages::enabled(){groups=state.arrangement.viewports.presentation(view,&motion.snapshot(),options,json!(groups))?.as_array().unwrap().clone();}
        if !state.piano_workspace.active&&!state.settings.open&&!state.spatial_view&&!state.galaxy.active()&&motion.snapshot().timeline_visible(){
            let exposed=piano_roll_scene::timeline_canvas(view,&motion.snapshot(),options,false,false)?;
            let glass=crate::workstation::clip_overview::clip_to_opening(state.arrangement.lane_glass_surface(rect),
                [exposed.left,exposed.top,exposed.width,exposed.height]);
            if !glass.is_null(){groups.insert(0,glass);}
        }
        // AUTHOR POLICY: all panel lettering uses the existing embedded etched/
        // laser style, including Browser/Properties. Strip native duplicate text
        // only after the header is added. Keep the shader's authored font and
        // size; never "fix" a duplicate by changing typography or adding overlays.
        // The untouched browser_labels packet in View still feeds the shader.
        if !crate::platform_profile::CURRENT.browser_host() {
            crate::workstation::plugin_surface::strip_embedded_panel_text(&mut groups);
        }
        let sparkle=state.plugin_browser.drop_feedback(layout.screen);
        let mut holograms=Vec::new();
        let baked=host.backend()=="WebGPU" && !crate::platform_profile::CURRENT.browser_host()
            && std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()!=Ok("1");
        let inserts=if crate::platform_profile::CURRENT.insert_controls()&&(!crate::workstation::panel_pages::enabled()||crate::workstation::panel_pages::visible(2,&motion.snapshot())){state.plugins.panel_surface(view,&motion.snapshot(),options,baked.then_some((&mut holograms,raw_editor_input.pointer)))?}else{Value::Null};
        if let Some(inserts)=inserts.as_array(){groups.extend(inserts.iter().cloned());}
        if !sparkle.is_null(){groups.push(sparkle);}
        let bottom_visible=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::active_bottom().is_some_and(|page|crate::workstation::panel_pages::visible(page,&motion.snapshot()))}else{motion.snapshot().panel_visible(Edge::Bottom)};
        let bottom_packet=if bottom_visible{&state.bottom.packet}else{&Value::Null};
        if baked {
            if let Some(selector)=crate::workstation::bottom_overlay::insert_selector_hologram(bottom_packet){
                holograms.push(selector);
            }
        }
        let bottom_feedback=crate::workstation::bottom_overlay::surface_with_selector(bottom_packet,
            if input["editor"]["focused"]==false{None}else{raw_editor_input.pointer},!baked);
        if !bottom_feedback.is_null(){groups.push(bottom_feedback);}
        if !state.settings.open&&!state.piano_workspace.active&&!state.spatial_view&&motion.snapshot().timeline_visible(){
            // Punch is transport state. Its live range can change without a document revision.
            let punch = &live.as_ref().unwrap_or(&snapshot)["recording"]["punch_seconds"];
            let warp=state.arrangement.warp_surface(rect,punch);if !warp.is_null(){groups.push(warp);}
        }
        if host.backend()!="WebGPU" || std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()==Ok("1") {
            let mut routing=crate::workstation::routing_rack::surface(&state.track_io.presentation(),bottom_packet);
            // The rack and mixer share this overlay. All nonempty groups
            // need a viewport or the renderer rejects the entire timeline.
            routing["clip"]=json!([0.,0.,view.width,view.height]);
            groups.push(routing);
        }
        #[cfg(target_arch="wasm32")]
        {
            let mut routing=crate::workstation::routing_rack::surface(&state.track_io.presentation(),&Value::Null);
            routing["faces"]=json!([]);
            routing["clip"]=json!([0.,0.,view.width,view.height]);
            if let Some(labels)=routing["labels"].as_array_mut(){for label in labels{if let Some(size)=label["size"].as_f64(){label["size"]=json!(size.min(98.));}}}
            groups.push(routing);
        }
        // Routing rack and mixer mute use the same document packet on each backend.
        // Timeline panels do not exist in the separate piano room. Clear all
        // panel overlays together, including browser faces/icons.
        if crate::workstation::panel_pages::enabled(){
            groups.push(crate::workstation::panel_pages::navigation(view,&motion.snapshot(),options,
                host.backend()=="WebGPU" && std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()!=Ok("1")));
            if crate::workstation::panel_pages::visible(1,&motion.snapshot())&&!state.side_mixer.packet.is_null(){groups.push(crate::workstation::panel_pages::mixer_labels(&state.side_mixer.packet,host.backend()=="WebGPU" && std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()!=Ok("1")));}
        }
        if state.piano_workspace.active||state.onboarding_stage.piano.is_some() { groups.clear(); }
        if state.piano_workspace.active&&!state.settings.open{let ink=state.piano_workspace.ink_surface(&state.editor,rect,view);if !ink.is_null(){groups.push(ink);}}
        if !state.computer_screen && !state.settings.open && state.onboarding_stage.piano.is_none() && (state.piano_workspace.active || (!state.spatial_view && motion.snapshot().timeline_visible())) {
            let overview=if state.piano_workspace.active {
                state.piano_workspace.overview_surface(&state.editor,rect)
            }else{
                let opening=piano_roll_scene::timeline_canvas(view,&motion.snapshot(),options,false,false)?;
                crate::workstation::clip_overview::clip_to_opening(state.arrangement.overview_surface(rect),
                    [opening.left,opening.top,opening.width,opening.height])
            };
            if !overview.is_null(){groups.push(overview);}
        }
        let trash_surface=state.plugin_browser.trash_surface();
        if !trash_surface.is_null(){groups.push(trash_surface);}
        let settings_surface=state.settings.surface(view,raw_editor_input.pointer);
        if !settings_surface.is_null(){groups.push(settings_surface);}
        if !state.settings.open {
            groups.push(state.tutorial.surface(view));
        }
        if state.computer_screen {groups.clear();}
        if !state.computer_screen {
            let mut target=[rect.left,rect.top,rect.width,rect.height];
            if let Some(hint)=state.onboarding_stage.hint(){
                let focus=if hint.piano{let r=crate::workstation::piano_workspace::field(crate::workstation::piano_workspace::outer(view));Some(crate::workstation::panel_layout::Rect{x:0.,y:r.top,width:view.width,height:view.height-r.top})}
                    else if let Some(page)=hint.page{crate::workstation::panel_pages::rect(page,view,&motion.snapshot(),options).ok()}
                    else if let Some(edge)=hint.panel{crate::workstation::panel_layout::visual_bounds(view,&motion.snapshot(),options).ok().and_then(|p|p.get(edge as usize).copied())}else{None};
                if let Some(panel)=focus{let x=panel.x.clamp(0.,view.width);let y=panel.y.clamp(0.,view.height);let w=(panel.x+panel.width).min(view.width)-x;let h=(panel.y+panel.height).min(view.height)-y;if w>2.&&h>2.{target=[x,y,w,h];}}
            }
            let setup=state.onboarding.surface(view,&state.settings,target);if !setup.is_null(){groups.push(setup);}
        }
        let quick_surface=state.plugin_browser.quick_surface(view,&catalog)?;
        if !quick_surface.is_null(){groups.push(quick_surface);}
        let rate_surface=state.rate_import.surface(view);
        if !rate_surface.is_null(){groups.push(rate_surface);}
        let deck_surface=state.plugins.deck_picker.surface(view);
        if !deck_surface.is_null(){groups.clear();groups.push(deck_surface);}
        let import_surface=state.audio_import.picker.surface(view);
        if !import_surface.is_null(){groups.push(import_surface);}
        #[cfg(target_os="ios")]
        if !state.computer_screen && !state.settings.open && !state.piano_workspace.active && !state.spatial_view
            && !state.rate_import.active() && !state.audio_import.picker.open && !state.plugins.deck_picker.open
            && groups.len()<8 {
            let plugins=snapshot.get("plugins").or_else(||live.as_ref().map(|metadata|&metadata["plugins"])).unwrap_or(&Value::Null);
            let status=if motion.snapshot().timeline_visible(){
                state.arrangement.desktop_insert_surface(rect,plugins)
            }else{
                crate::workstation::bottom_overlay::offline_insert_surface(bottom_packet,plugins,&snapshot,bottom_plugin.as_deref())
            };
            if !status.is_null(){groups.push(status);}
        }
        if !state.computer_screen && !state.settings.open && !state.piano_workspace.active && !state.spatial_view {
            let editor=state.arrangement.cc3d_editor_surface(rect);
            if !editor.is_null(){groups.push(editor);}
        }
        if !state.computer_screen && !state.settings.open && !state.onboarding.open {
            state.keyboard_popout.mount(crate::workstation::panel_pages::rect(10,view,&motion.snapshot(),options)?,&state.midi_sender);
            let instrument=state.keyboard_popout.surface(view,&state.midi_sender);
            if !instrument.is_null(){groups.push(instrument);}
        }
        if state.drum_sample_picker.open {
            let sample_surface=state.drum_sample_picker.surface(view);
            if !sample_surface.is_null(){groups.clear();groups.push(sample_surface);}
        }
        // Every native overlay shares the same user-selected text scale.
        for group in &mut groups {if let Some(labels)=group["labels"].as_array_mut(){for label in labels {if let Some(size)=label["size"].as_f64(){label["size"]=json!((size*crate::workstation::settings::font_scale()).min(128.));}}}}
        if !state.settings.open&&!state.onboarding.open&&!state.computer_screen {
            let mut accessible=Vec::new();
            if crate::workstation::panel_pages::visible(0,&motion.snapshot()){
                if let Ok(panel)=crate::workstation::panel_layout::resolved_surface(view,&motion.snapshot(),options,0){
                    let mpp=1.3/view.height;let scale=crate::workstation::transport_controls::layout_scale(panel.size,motion.snapshot().slim[0]);
                    let center=[view.width*0.5+panel.origin[0]/mpp,view.height*0.5-panel.origin[1]/mpp];
                    for(i,name)in ["Rewind","Stop","Record","Play"].iter().enumerate(){let half=0.020*scale/mpp;let x=center[0]+(i as f64-1.5)*0.055*scale/mpp;accessible.push(crate::workstation::localization::button(format!("transport-{i}"),name,[x-half,center[1]-half,half*2.,half*2.]));}
                }
            }
            accessible.push(crate::workstation::localization::button("settings","DAW Settings",[view.width-34.,4.,30.,30.]));
            if state.browser_enabled(){
                for(i,row)in layout.rows.iter().enumerate(){accessible.push(crate::workstation::localization::button(format!("browser-{i}"),&row.text,row.rect));}
                accessible.push(crate::workstation::localization::button("browser-search","Search",layout.search));
                accessible.push(crate::workstation::localization::button("browser-import","Import audio",layout.imports[0]));
                accessible.push(crate::workstation::localization::button("browser-back","Back",layout.back));
                for(i,name)in (if state.plugin_browser.category==1 {["Core","Other","",""]}else{["All","Components","Plugins","Audio"]}).iter().enumerate(){accessible.push(crate::workstation::localization::button(format!("browser-category-{i}"),name,layout.categories[i]));}
            }
            if crate::workstation::panel_pages::visible(1,&motion.snapshot()){
                for(i,fader)in state.side_mixer.packet["faders"].as_array().into_iter().flatten().enumerate(){if let Ok(rect)=serde_json::from_value::<[f64;4]>(fader["housing"].clone()){accessible.push(crate::workstation::localization::slider(format!("fader-{i}"),format!("Volume {}",i+1),rect,fader["normalized"].as_f64().unwrap_or(0.),state.side_mixer.packet["horizontal"]==true));}}
                for(i,control)in state.side_mixer.packet["controls"].as_array().into_iter().flatten().enumerate(){if let (Some(label),Ok(rect))=(control["label"].as_str(),serde_json::from_value::<[f64;4]>(control["rect"].clone())){if !control["id"].as_str().unwrap_or("").starts_with("Fader("){accessible.push(crate::workstation::localization::button(format!("mixer-control-{i}"),label,rect));}}}
            }
            if groups.len()<16{groups.push(json!({"clip":[0.,0.,view.width,view.height],"labels":[],"accessibility":accessible}));}
        }
        if state.onboarding.open||state.settings.open {
            let prefix=if state.onboarding.open {if groups.iter().any(|g|g["accessibility"].as_array().is_some_and(|a|a.iter().any(|v|v["id"].as_str().is_some_and(|s|s.starts_with("intro-"))))){"intro-"}else{"onboarding-"}}else{"settings-"};
            for group in &mut groups{group["accessibility_hidden"]=json!(!group["accessibility"].as_array().is_some_and(|a|a.iter().any(|v|v["id"].as_str().is_some_and(|s|s.starts_with(prefix) || (state.settings.open && (s.starts_with("theme-studio-") || s.starts_with("color-")))))));}
        }
        if state.galaxy.active()&&!galaxy_modal{
            groups=state.galaxy.overlay(view.width,view.height)["groups"].as_array().cloned().unwrap_or_default();
        }
        if state.rhythm.active(){groups=state.rhythm.overlay(view.width,view.height).as_array().cloned().unwrap_or_default();}
        if std::env::var("WORMWOOD_CAPTURE_LIGHTBOX").as_deref()==Ok("1"){groups=vec![crate::workstation::theme_studio::Editor::lightbox_capture(view)];}
        // Discard empty optional overlays before the bounded renderer checks
        // their clip rectangles. A no-op overlay must never reject the frame.
        groups.retain(|g|g["clip"].is_array() || g["browser_faces"].as_array().is_some_and(|a|!a.is_empty()) || g["labels"].as_array().is_some_and(|a|!a.is_empty()));
        if state.choice.active(){groups.truncate(15);groups.push(state.choice.surface(viewport));}
        if let Some(panel)=&host.workstation_export.panel {
            groups.clear();
            groups.push(panel.surface(viewport));
        }
        if host.workstation_export.panel.is_some(){holograms.clear();}
        if holograms!=state.insert_holograms {state.insert_holograms=holograms;state.viewport=None;}
        let mut surface=json!({"groups":groups});crate::workstation::localization::decorate(&mut surface);
        if surface!=state.plugin_surface {
            if !crate::workstation::plugin_surface::valid(&surface) {
                for (index, group) in surface["groups"].as_array().into_iter().flatten().enumerate() {
                    if !crate::workstation::plugin_surface::valid(&json!({"groups":[group]})) {
                        eprintln!("Invalid workstation surface group {index}: {group}");
                    }
                }
            }
            host.invoke("GraphicsConnectionSystem.PluginSurface",json!({"entity":state.visual.as_ref().unwrap()["entity"],"surface":surface}))?;
            state.plugin_surface=surface;
        }
    }
    {
        let plugin_ghost=state.plugin_browser.ghost(catalog_drop_input.pointer);
        let mut ghost=if state.piano_workspace.active || state.galaxy.active() {Value::Null}else if plugin_ghost.is_null(){state.browser_selection.ghost(catalog_drop_input.pointer)}else{plugin_ghost};
        if state.computer_screen && !ghost.is_null() {
            ghost=host.theatre.computer_position().map_or(Value::Null,|computer|{
                let m=crate::workstation::computer_screen::map(&state.frozen_view,computer,view.width/view.height);
                crate::workstation::computer_screen::project_ghost(m,ghost.clone(),[view.width,view.height])
            });
        }
        if ghost["preview"]=="tape"{ghost["clip_finish"]=json!(state.settings.clip_finish());ghost["liquid_ink_color"]=json!(state.settings.liquid_ink_color());}
        crate::workstation::plugin_inserts::style_drag(&mut ghost,state.settings.edison_style());
        if !ghost.is_object(){ghost=json!({});}
        let cursor_role=if state.piano_workspace.active&&!state.settings.open {
            state.editor.cursor_texture(crate::workstation::piano_workspace::field(crate::workstation::piano_workspace::outer(view)))
        }else{None};
        ghost["cursor"]=json!({"active":!state.computer_screen||cursor_role.is_some(),"request":state.settings.cursor_request,"role":cursor_role,
            "root":crate::workstation::cardinal_theme::root(),
            "path":crate::workstation::settings::preferences_path().map(|p|p.with_file_name("cursor-appearance.json"))});
        if ghost!=state.browser_ghost {
            host.invoke("GraphicsConnectionSystem.CursorLabel",json!({"entity":state.visual.as_ref().unwrap()["entity"],"label":ghost}))?;
            state.browser_ghost=ghost;
        }
    }
    #[cfg(any(target_os="macos",target_os="ios",target_arch="wasm32"))]{
        let mut overlay=if state.galaxy.active()||state.computer_screen||state.settings.open||state.spatial_view {Value::Null}
        else if state.piano_workspace.active && crate::platform_profile::CURRENT.native_desktop(){
            crate::workstation::automation_workspace::overlay(&state.editor,rect)
        }else if state.piano_workspace.active||!motion.snapshot().timeline_visible(){Value::Null}else{state.arrangement.range_overlay_with_ribbons(rect,crate::platform_profile::CURRENT.native_desktop())};
        // The native fade/CC/selection view sits above GPU content and cannot
        // share its depth buffer. Clip it to the current exposed editor area,
        // while retaining the unfitted canvas for every curve coordinate.
        if !overlay.is_null() && !state.piano_workspace.active && state.keyboard_controls.timeline_unfitted {
            let exposed=piano_roll_scene::canvas(view,&motion.snapshot(),options)?;
            overlay["clip"]=json!([exposed.left,exposed.top,exposed.width,exposed.height]);
        }
        if overlay!=state.range_overlay{
            host.invoke("GraphicsConnectionSystem.SelectionRange",json!({"entity":state.visual.as_ref().unwrap()["entity"],"range":overlay}))?;
            state.range_overlay=overlay;
        }
    }
    #[cfg(any(target_os="macos",target_os="ios",target_arch="wasm32"))]{
        let picker=if state.galaxy.active()||state.computer_screen||state.settings.open||state.piano_workspace.active||state.spatial_view||!motion.snapshot().timeline_visible(){Value::Null}else{state.track_io.presentation()["parameter_picker"].clone()};
        if picker!=state.cc_picker_surface{
            host.invoke("GraphicsConnectionSystem.CcParameterPicker",json!({"entity":state.visual.as_ref().unwrap()["entity"],"picker":picker}))?;
            state.cc_picker_surface=picker;
        }
    }
    let camera_before=state.camera_view.clone();
    let computer_camera_before=state.computer_camera.clone();
    update_camera_view(state,host,input,viewport,dt,settings_owns_input,theatre_camera_requested)?;
    if state.eyewear.is_some() && state.camera_view["id"]=="player"
        && !crate::workstation::paused_world::enabled(host.backend()) {
        animate_wearable_water(host,&mut state.camera_view,dt)?;
    }
    crate::workstation::benchmark::camera::apply(&mut state.camera_view,&input["benchmark_camera_fraction"])?;
    let camera_changed=camera_before!=state.camera_view || computer_camera_before!=state.computer_camera;
    // Keep one zoom pose for this complete input/presentation sample. A change
    // to the animation preference snaps at the next frame's layout boundary.
    let canvas_zoom_animating=canvas_scale!=requested_scale;
    state.style_time += dt;
    let style_due = state.style_animated && state.style_time >= state.style_next_draw;
    let revision=crate::workstation::piano_appearance::revision();
    if revision!=state.piano_revision{state.piano_revision=revision;state.viewport=None;}
    let midi_changed=midi_before.is_some_and(|(status,last,learn,error)|{
        let midi=&state.settings.midi;
        status!=midi.status || last!=midi.last || learn!=midi.learn || error!=midi.error
    });
    let changed_view = midi_changed || galaxy_was_active != state.galaxy.active() || state.galaxy.active() || trash_menu_before!=state.plugin_browser.trash_surface() || state.rate_import.active() || browser_feedback_before!=(state.audio_import.notice.clone(),state.plugin_browser.error.clone()) || library_before!=state.plugin_browser.library.entries || browser_before!=(state.plugin_browser.category,state.plugin_browser.scroll,state.plugin_browser.collapsed.len()) || piano_scene_before!=state.piano_workspace.scene(&state.editor,rect) || rack_changed || workspace_before!=state.piano_workspace.status() || mobile_changed || camera_changed || (state.audio_rays && state.camera_view.is_object()) || lightbox_changed || keyboard_controls_changed || bottom_changed || io_changed || loop_before!=state.loop_control.pressure || transport_before!=state.transport_controls.pressure || style_due || plugin_changed || before!=after || previous_view!=state.spatial_view
        || arrangement_key.as_ref().map_or_else(
            ||arrangement_before!=state.arrangement.presentation(rect,state.playhead_seconds,Value::Null),
            |key|*key!=state.arrangement.presentation_key(rect,state.playhead_seconds))
        || (state.spatial_view && !state.piano_workspace.active && (spheres_before!=state.spatial_mix.presentation(rect,view)
            || state.spatial_mix.is_animating())) || state.framebuffer != Some(framebuffer)
        || state.viewport != Some(viewport)
        || state.canvas_scale != canvas_scale
        || state.swap_sides != swap_sides
        || state.swap_horizontal != swap_horizontal
        || capture;
    stages.mark();
    // A snapped transition is already settled, but its new geometry still
    // needs one presentation. Reconcile ownership once after all input.
    if !motion.animations_enabled() { motion.advance(0.); }
    let motion_changed=motion_before!=motion.snapshot();
    if motion_changed || motion_was_active || !motion.settled() || changed_view || (state.event.is_some() && !state.style_animated) {
        state.begin_event(host)?;
        state.motion = motion;
        state.canvas_scale = canvas_scale;
        state.swap_sides = swap_sides;
        state.swap_horizontal = swap_horizontal;
        state.view(host, viewport, framebuffer, capture)?;
        state.style_next_draw = state.style_time + 1.0/30.0;
        state.viewport = Some(viewport);
        state.framebuffer = Some(framebuffer);
        if !canvas_zoom_animating && !state.style_animated && !state.galaxy.active() && state.motion.settled() && (!state.spatial_view || state.piano_workspace.active || !state.spatial_mix.is_animating())
            && (!state.spatial_view || state.piano_workspace.active || !state.spatial_mix.is_interacting())
            && !state.arrangement.is_interacting()
            && !state.editor.notes().iter().any(|n|n.placement_age<1.35) {
            host.invoke("AudicleSystem.Finish", state.event.clone().unwrap())?;
            state.event = None;
        }
    }
    state.previous = pressed;
    state.frames += 1;
    stages.mark();
    let status=state.status();
    drop((snapshot,live,before,after,spheres_before,arrangement_before,arrangement_key));
    stages.mark();
    if let Some(frames)=&mut state.step_timings {
        if frames.len()<8192 {frames.push(stages.values);}else{state.step_timings_omitted+=1;}
    }
    Ok(status)
}

// Resolve the current observer before constructing a packet, including the
// first packet after a resident focus switch. Reusing a plain interim frame
// would discard the world GPU resources before immediately recreating them.
fn update_camera_view(state:&mut State,host:&mut Host,input:&Value,viewport:[f64;2],dt:f64,settings_owns_input:bool,theatre_camera_requested:bool)->Result<(),String>{
    let cycle=input["editor"]["security_camera"]["cycle"]==true || input["editor"]["security_camera"]["cycle_pressed"]==true;
    if !crate::workstation::background::vr_active() && state.eyewear.as_deref()==Some("vr") && cycle && !state.camera_cycle_down && input["editor"]["focused"]!=false && !settings_owns_input && !state.midi_sender.enabled(){state.headset_camera=!state.headset_camera;state.settings.enable_camera_passthrough();}
    if crate::workstation::background::vr_active()&&(!state.showing_piano()||crate::workstation::piano_appearance::inherit()){
        crate::workstation::background::observe_vr(host.environment.view(),&state.frozen_view);
        state.headset_camera=false;state.camera_view=Value::Null;state.camera_cycle_down=cycle;return Ok(());
    }
    if state.computer_screen {
        let camera_blocked=state.arrangement.cc3d_editor_open() || settings_owns_input || state.midi_sender.enabled() || input["editor"]["focused"]==false
            || state.arrangement.is_interacting() || state.editor.status()["gesture_active"]==true
            || host.workstation_export.blocks_timeline_commands() || input["editor"]["command"]==true || input["editor"]["alt"]==true;
        if cycle && !state.camera_cycle_down && !camera_blocked && !state.showing_piano() {state.settings.enable_camera_passthrough();}
        state.computer_camera=if host.system_enabled("SecurityCameraSystem"){host.invoke("SecurityCameraSystem.View",json!({
            "preferred_camera":crate::workstation::piano_appearance::camera(state.showing_piano()),
            "enabled":state.passthrough(),"embedded":state.embedded,
            "page":if state.showing_piano(){"piano_roll"}else if state.spatial_view{"mixer"}else{"timeline"},
            "keys":if theatre_camera_requested{json!({"theatre":true})}else{input["editor"]["security_camera"].clone()},"dt":dt,"aspect":viewport[0]/viewport[1],
            "blocked":camera_blocked}))?}else{Value::Null};
        state.camera_view=state.frozen_view.clone();state.camera_view["id"]=json!("player");state.camera_view["aspect"]=json!(viewport[0]/viewport[1]);
    }else if state.eyewear.as_deref()==Some("ar") || (state.eyewear.as_deref()==Some("vr") && !state.headset_camera && state.settings.passthrough()) {
        if state.eyewear.as_deref()==Some("ar"){state.settings.enable_camera_passthrough();}
        state.camera_view=wearable_player_view(state.eyewear.as_deref(),&state.frozen_view,host.environment.view(),state.settings.passthrough(),state.headset_camera,viewport[0]/viewport[1]).unwrap();
    }else if host.system_enabled("SecurityCameraSystem") {
        state.camera_view=host.invoke("SecurityCameraSystem.View",json!({
            "preferred_camera":crate::workstation::piano_appearance::camera(state.showing_piano()),
            "enabled":state.passthrough(),"embedded":state.embedded,"animate_water":state.eyewear.is_some() && !crate::workstation::paused_world::enabled(host.backend()),
            "page":if state.showing_piano(){"piano_roll"}else if state.spatial_view{"mixer"}else{"timeline"},
            "keys":if theatre_camera_requested{json!({"theatre":true})}else{let mut k=input["editor"]["security_camera"].clone();if state.eyewear.as_deref()==Some("vr"){k["cycle"]=json!(input["editor"]["security_camera"]["next_camera"]==true);k["cycle_pressed"]=json!(input["editor"]["security_camera"]["next_camera_pressed"]==true);}k},"dt":dt,"aspect":viewport[0]/viewport[1],
            "blocked":settings_owns_input || state.midi_sender.enabled() || state.editor.status()["gesture_active"]==true
                || state.arrangement.is_interacting() || host.workstation_export.blocks_timeline_commands()
                || input["editor"]["focused"]==false || input["editor"]["command"]==true || input["editor"]["alt"]==true}))?;
    }else{state.camera_view=Value::Null;}
    state.camera_cycle_down=cycle;
    Ok(())
}

// Resource discovery is gated independently of rendering. Finite fixtures
// retain their existing behavior and never open native permission dialogs.
fn prepare_plugin_catalog(state: &mut State, host: &mut Host) {
    if crate::workstation::plugin_discovery::take_rescan(){state.plugin_browser.scanned=false;}
    #[cfg(test)] let skip_plugin_scan=host.graphics.test_driver;
    #[cfg(not(test))] let skip_plugin_scan=false;
    if crate::native_services::workstation_access_ready() && crate::platform_profile::CURRENT.desktop_plugins() && state.browser_enabled() && !state.plugin_browser.scanned && !skip_plugin_scan {
        // Enumerate the Application Support library on a worker before native
        // plugin discovery, keeping filesystem work off the event loop.
        if let Err(error)=state.plugin_browser.library.refresh(host.root()){state.plugin_browser.error=Some(error);return;}
        if state.plugin_browser.library.scan_pending(){return;}
        state.plugin_browser.scanned=true;
        match host.invoke("PluginConnectionSystem.Command",json!({"op":"scan","refresh":true})) {
            Ok(status)=>state.plugins.refresh(status),
            Err(error)=>state.plugin_browser.error=Some(error),
        }
    }
}

pub(crate) fn enter_world(host: &mut Host, world: crate::worlds::WorldLaunch) -> Result<(), String> {
    let mut project = std::mem::take(&mut host.audio_workstation.project);
    let opened = project.open_world_session(host, &world, &world.project);
    if opened.is_ok()&&world.ephemeral{project.detach_unsaved();}
    host.audio_workstation.project = project;
    opened.map_err(|e| format!("Could not open {}: {e}", world.name))?;
    host.world = Some(world);
    Ok(())
}

pub(crate) fn dispatch(host: &mut Host, hook: &str, input: &Value) -> Result<Value, String> {
    if hook=="ConfirmQuit"{
        let mut project=std::mem::take(&mut host.audio_workstation.project);let result=project.confirm_quit(host);host.audio_workstation.project=project;
        if !matches!(&result,Ok(true)){crate::native_services::cancel_restart();}
        return result.map(|quit|json!({"quit":quit}));
    }
    if hook=="PrimeWorld" {
        if !host.audio_workstation.resident {return Ok(Value::Null);}
        let game=json!({"entity":host.graphics.prepared_entity().ok_or("game preload scene missing")?});
        host.invoke("GraphicsConnectionSystem.Suspend",game.clone())?;
        let prepared=host.invoke("AudioWorkstationSystem.Resume",json!({"computer_screen":true})).and_then(|status| {
            let entity=&status["visual"]["entity"];
            host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":entity,"hidden_scene":true}))?;
            // Complete the native window's first presentation while still loading,
            // before the application accepts gameplay input. Prewarm itself stays
            // hidden; this last startup view pays Cocoa/surface activation once.
            host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":entity,"force_draw":true}))
        });
        let cleanup=if host.audio_workstation.resident && !host.audio_workstation.parked {host.invoke("AudioWorkstationSystem.Suspend",Value::Null)}else{Ok(Value::Null)};
        let restored=host.invoke("GraphicsConnectionSystem.Resume",game);
        return prepared.and(cleanup).and(restored).map(|_|Value::Null);
    }
    // Complete the first DAW frame before the game creates/presents its scene.
    // Subsequent entry borrows this resident Entity, GPU client and panel kit.
    if hook=="Prewarm" && crate::platform_profile::CURRENT.residency(host.backend()) != crate::platform_profile::Residency::Disabled {
        if host.audio_workstation.resident {return Ok(Value::Null);}
        host.invoke("GraphicsConnectionSystem.PrewarmWorkstation",Value::Null)?;
        host.invoke("AudioWorkstationSystem.Begin",Value::Null)?;
        host.invoke("AudioWorkstationSystem.PreparePlugins",Value::Null)?;
        host.audio_workstation.resident=true;
        for _ in 0..120 {host.audio_workstation.motion.advance(1./60.);}
        let visual=host.audio_workstation.visual.clone().ok_or("resident DAW has no visual")?;
        let prepared=host.invoke("AudioWorkstationSystem.Step",json!({"dt":0.,"aspect":16./9.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],"canvas_scale":1.,"keys":[false,false,false,false,false]}))
            .and_then(|_|host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":visual["entity"],"background":true})));
        let cleanup=host.invoke(if prepared.is_ok(){"AudioWorkstationSystem.Suspend"}else{"AudioWorkstationSystem.Close"},Value::Null);
        return prepared.and(cleanup).map(|_|Value::Null);
    }
    let mut state = std::mem::take(&mut host.audio_workstation);
    if hook=="Step" {
        state.project.pump(host);
        if let Some(error)=state.project.error.take(){state.track_io_error=Some(error);}
    }
    let result = (|| match hook {
        "Status" => Ok(state.status()),
        "Prewarm" => {
            host.invoke("WorkstationPanelSystem.Load",Value::Null)?;
            host.invoke("GraphicsConnectionSystem.PrewarmWorkstation",Value::Null)?;
            Ok(Value::Null)
        },
        "Background" => {
            if !state.resident || !state.parked || state.background_next.is_some_and(|at|Instant::now()<at) {return Ok(Value::Null);}
            state.background_next=Some(Instant::now()+Duration::from_millis(100));
            state.style_time+=0.1;
            if state.galaxy.active(){let _=state.galaxy.update(&Value::Null,1280.,720.,0.1);}
            state.begin_event(host)?;
            let result=(|| {
                let snapshot=host.workstation_snapshot_shared()?.document;
                state.arrangement.sync(&snapshot)?;
                if host.system_enabled("EnvironmentAudioSystem") {
                    let audio=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                    let transport=&audio["transport"];
                    state.transport_controls.sync_playing(transport["playing"]==true);
                    state.arrangement.set_loop_from_transport(transport);
                    state.spatial_mix.sync_with_visualization(&snapshot,Some(&transport["visualization"]),0.1)?;
                    state.playhead_seconds=transport["position_frame"].as_u64().zip(transport["sample_rate"].as_u64().filter(|r|*r>0)).map(|(f,r)|f as f64/r as f64);
                }
                let camera=std::mem::take(&mut state.camera_view);
                let physical=state.computer_screen;state.computer_screen=false;
                let view=state.view(host,[1280.,720.],[1280.,720.],false);
                state.camera_view=camera;state.computer_screen=physical;
                view?;
                host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":state.visual.as_ref().ok_or("resident visual missing")?["entity"],"background":true}))?;
                Ok::<_,String>(Value::Null)
            })();
            let cleanup=state.event.take().map(|event|host.invoke("AudicleSystem.Finish",event)).unwrap_or(Ok(Value::Null));
            result.and(cleanup)
        },
        "PreparePlugins" => {
            // Discovery owns the document while loading native factories. Run
            // before callbacks begin, retaining the existing visible error and
            // once-per-session behavior if discovery fails.
            prepare_plugin_catalog(&mut state, host);
            Ok(Value::Null)
        },
        "Begin" | "Resume" => {
            if (state.visual.is_some() && !(hook=="Resume" && state.resident && state.parked))
                || state.event.is_some()
                || host.graphics.prepared_entity().is_some()
                || host.active_audicle.is_some()
            {
                return Err("close the existing scene before opening the workstation".into());
            }
            // Initial assets are parked offscreen; this scene requests all four
            // open so the first view demonstrates the source slide animation.
            let had_retained=state.retained;
            let event = host.invoke("AudicleSystem.Create", Value::Null)?;
            state.event = Some(event.clone());
            let prepared = (|| {
                let visual=if state.resident && state.parked {
                    let visual=state.visual.clone().ok_or("resident DAW visual missing")?;
                    host.invoke("GraphicsConnectionSystem.FocusWorkstation",visual.clone())?;
                    state.parked=false;
                    visual
                }else{
                    let spec=host.invoke("WorkstationPanelSystem.Load",Value::Null)?;
                    let visual=host.invoke("EntitySystem.Create",spec)?;
                    state.visual=Some(visual.clone());
                    host.invoke("AppearanceSystem.Prepare",visual.clone())?;
                    visual
                };
                if let Some(pointer) = workstation_pointer_mode(crate::platform_profile::CURRENT) {
                    host.invoke(
                        "GraphicsConnectionSystem.InputMode",
                        json!({"entity":visual["entity"],"pointer":pointer}),
                    )?;
                }
                host.invoke(
                    "GraphicsConnectionSystem.Caption",
                    json!({"entity":visual["entity"],"text":"Mirror — Audio workstation"}),
                )?;
                host.invoke("AudicleSystem.Ready", event.clone())?;
                host.invoke("AudicleSystem.Go", event)?;
                state.embedded=hook=="Resume";
                state.computer_screen=state.embedded && input["computer_screen"]==true;
                if state.computer_screen && (host.backend()!="WebGPU" || (!crate::platform_profile::CURRENT.resident_workstation() || std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()==Ok("1"))) {return Err("Physical computer display requires the baked WebGPU renderer".into());}
                state.eyewear=if state.embedded {input["eyewear"].as_str().filter(|k|["ar","vr"].contains(k)).map(str::to_owned)}else{None};
                state.frozen_view=if state.eyewear.is_some() || state.computer_screen {host.environment.view().clone()}else{Value::Null};
                // Computer focus freezes the actual observer, independently of furniture.
                state.settings.ar_backdrop=state.eyewear.as_deref()==Some("ar");
                crate::workstation::background::set_vr_available(state.eyewear.as_deref()==Some("vr"));
                if state.computer_screen {state.camera_view=state.frozen_view.clone();state.camera_view["id"]=json!("player");}
                state.computer_camera=Value::Null;
                state.headset_camera=false;state.camera_cycle_down=true;
                let restore=hook=="Resume" && state.retained;
                if !restore {
                    state.motion = Motion::default();
                state.hover=Default::default();
                    if crate::platform_profile::CURRENT.touch() {
                        state.motion.set_mobile_page(Some(MobilePage::Timeline));
                    }
                    state.canvas_scale = 1.;
                    state.canvas_scale_target = None;
                    state.swap_sides = false;
                    state.swap_horizontal = false;
                }
                state.previous = [false; 5];
                state.sfx_pointer_down = false;
                state.sfx_started = false;
                state.frames = 0;
                state.presentation_keys=crate::workstation::render_defaults::enabled("WORMWOOD_WORKSTATION_PRESENTATION_KEYS");
                state.shared_snapshot=crate::workstation::render_defaults::enabled("WORMWOOD_WORKSTATION_SHARED_SNAPSHOT");
                state.step_timings=(std::env::var("WORMWOOD_WORKSTATION_CPU_STAGES").as_deref()==Ok("1")).then(Vec::new);
                state.step_timings_omitted=0;
                state.style_animated = crate::workstation::user_style::selected()?.is_some_and(|s|s.animated);
                state.style_time = 0.;
                state.style_next_draw = 0.;
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                state.arrangement.sync(&snapshot)?;
                state.settings.load();
                state.motion.set_animations_enabled(state.settings.panel_animations());
                state.track_io.set_panel_animations(state.settings.panel_animations());
                state.track_io.edge_hover=state.settings.edge_hover();
                state.settings.enter_backdrop(!state.embedded);
                // A resident window can retain a different size from the initial
                // 1280x720 layout. Build its first packet at the actual hidden
                // dimensions instead of preparing a throwaway camera scene.
                let window=host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":visual["entity"],"viewport_only":true}))?;
                let viewport=[window["logical_width"].as_f64().unwrap_or(1280.),window["logical_height"].as_f64().unwrap_or(720.)];
                let framebuffer=[window["width"].as_f64().unwrap_or(viewport[0]),window["height"].as_f64().unwrap_or(viewport[1])];
                if state.embedded && host.environment.view()["entity"].is_u64() {
                    update_camera_view(&mut state,host,&json!({"editor":{"focused":false}}),viewport,0.,true,false)?;
                    state.camera_cycle_down=true;
                }
                state.view(host, viewport, framebuffer, false)?;
                if !restore && state.motion.mobile_page().is_none() {state.motion.set_all_open(true);}
                state.motion.enable_canonical_left(crate::workstation::benchmark::motion_input::enabled() && crate::workstation::benchmark::motion_input::context(state.embedded,state.settings.passthrough(),state.style_animated,host.backend()));
                state.retained=false;
                Ok::<_, String>(state.status())
            })();
            if let Err(error) = prepared {
                let cleanup = state.close(host,hook=="Resume" && had_retained);
                return Err(format!(
                    "workstation preparation: {error}; cleanup: {:?}",
                    cleanup.err()
                ));
            }
            prepared
        }
        "ComputerKeyboard" => {
            let enabled=match input["action"].as_str(){
                Some("toggle")=>!state.midi_sender.input_allowed,
                Some("set")=>input["enabled"].as_bool().ok_or("computer keyboard enabled must be boolean")?,
                _=>return Err("computer keyboard action must be toggle or set".into()),
            };
            state.midi_sender.allow_input(enabled);
            state.keyboard_controls.input_allowed=enabled;
            crate::native_services::stock_performance_keyboard(state.midi_sender.enabled());
            state.flush_midi(host)?;
            Ok(state.status())
        },
        "Step" => step(&mut state, host, input),
        "DrumRack"=>{
            if state.visual.is_none(){return Err("workstation is closed".into());}
            state.begin_event(host)?;
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            if input["action"]=="open"{
                state.editor.update(&Default::default(),crate::workstation::piano_roll::Rect{left:0.,top:0.,width:0.,height:0.},0.)?;
                state.arrangement.cancel_interaction();
                state.bottom.controls.set_page(crate::workstation::bottom_panel::Page::DrumRack,false);
                state.bottom_open_requested=true;state.drum_ui.open=true;state.piano_workspace.active=false;state.spatial_view=false;
            }else{
                let mut command=input.clone();command["document_revision"]=snapshot["revision"].clone();
                host.invoke("WorkstationDataSystem.DrumRack",command)?;
            }
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            state.drum_ui.sync(&snapshot);state.arrangement.sync(&snapshot)?;state.viewport=None;
            Ok(state.status())
        },
        "OpenPianoRoll" => {
            if state.visual.is_none() {return Err("workstation is closed".into());}
            state.begin_event(host)?;
            state.open_roll(host,input["id"].as_str())?;
            state.editor_error=None;
            state.viewport=None;
            Ok(state.status())
        }
        "SetPanel" => {
            if state.visual.is_none() {
                return Err("workstation is closed".into());
            }
            let edge = input["edge"]
                .as_str()
                .and_then(Edge::parse)
                .ok_or("panel edge must be top, bottom, left or right")?;
            let open = input["open"].as_bool();
            let expanded = input["expanded"].as_bool();
            let fullscreen = input["fullscreen"].as_bool();
            let slim = input["slim"].as_bool();
            if open.is_none() && expanded.is_none() && fullscreen.is_none() && slim.is_none() {
                return Err("panel requires an open, expanded, slim or fullscreen boolean".into());
            }
            if expanded.is_some() && !matches!(edge, Edge::Left | Edge::Bottom) {
                return Err("only the browser and piano-roll panels expand".into());
            }
            let mut motion = state.motion.clone();
            let mut changed = false;
            if let Some(slim)=slim { changed |= motion.set_slim(edge,slim); }
            if let Some(fullscreen)=fullscreen {
                changed|=motion.set_fullscreen(edge,fullscreen);
                if fullscreen && edge==Edge::Bottom && !matches!(state.bottom.controls.page,crate::workstation::bottom_panel::Page::DrumRack|crate::workstation::bottom_panel::Page::Plugins) {state.bottom.controls.page=crate::workstation::bottom_panel::Page::Mixer;}
            }
            if let Some(expanded) = expanded {
                changed |= motion.set_expanded(edge, expanded);
            }
            if let Some(open) = open {
                changed |= motion.set_open(edge, open);
            }
            if changed {
                if !motion.animations_enabled() { motion.advance(0.); }
                state.begin_event(host)?;
                state.motion = motion;
            }
            state.hover.take_over(edge);
            Ok(state.status())
        }
        "Close" | "Suspend" => {
            state.close(host,hook=="Suspend")?;
            Ok(Value::Null)
        }
        _ => Err("unknown audio workstation hook".into()),
    })();
    #[cfg(target_os="wasi")]
    if hook=="Step" {
        use crate::workstation::project::BrowserApplyError;
        let update=crate::browser_bridge::apply_request();
        if update!=0 {
            let applied=(||{
                result.as_ref().map_err(|e|BrowserApplyError::Failed(e.clone()))?;
                if state.visual.is_none() || state.parked || state.editor_left_held
                    || input["editor"]["right"]==true || input["modal_open"]==true
                    || input["text_input_active"]==true || input["loading"]==true
                    || state.arrangement.is_interacting() || state.editor.status()["gesture_active"]==true
                    || state.piano_workspace.active || state.spatial_mix.is_interacting()
                    || state.plugins.consumes_input() || state.plugin_browser.quick.open || state.plugin_browser.owns_pointer()
                    || state.plugin_browser.search_active || state.browser_selection.owns_pointer()
                    || state.settings.open || state.track_freeze.active() || state.rate_import.active()
                    || host.workstation_export.blocks_timeline_commands() {
                    return Err(BrowserApplyError::Busy);
                }
                if host.system_enabled("EnvironmentAudioSystem") {
                    let status=host.invoke("EnvironmentAudioSystem.Status",Value::Null).map_err(BrowserApplyError::Failed)?;
                    if status["transport"]["playing"]==true || status["transport"]["recording"]==true {
                        return Err(BrowserApplyError::Busy);
                    }
                }
                let (expected,bytes)=crate::browser_bridge::read_apply(update)?;
                crate::workstation::project::apply_browser_project(&mut state.project,host,expected,&bytes,
                    ||crate::browser_bridge::commit_apply(update,&bytes))?;
                state.editor=Default::default();
                state.arrangement.deselect();
                state.viewport=None;
                Ok(())
            })();
            crate::browser_bridge::apply_result(update,applied);
        }
        let checkpoint=crate::browser_bridge::checkpoint_request();
        if checkpoint!=0 {
            // Flush after this frame's input has edited the document. A save
            // at the start of Step would acknowledge the preceding frame.
            let saved=result.as_ref().map_err(Clone::clone).and_then(|_|state.project.checkpoint(host));
            crate::browser_bridge::checkpoint_result(checkpoint,saved);
        }
    }
    host.audio_workstation = state;
    result
}

// Browser payloads are independent of animated panel geometry. Only a real
// viewport/scale change invalidates their coordinate space; drop targets still
// use the current timeline and panel bounds on every sample.
fn browser_gesture_canvas(view: Viewport) -> crate::workstation::piano_roll::Rect {
    crate::workstation::piano_roll::Rect {
        left: view.canvas_scale, top: 0., width: view.width, height: view.height,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hover_sfx_hits_only_enabled_visible_buttons(){
        let surface=serde_json::json!({"groups":[{"accessibility":[{"id":"continue","role":"button","enabled":true,"rect":[10,20,100,30]}]},{"accessibility_hidden":true,"accessibility":[{"id":"hidden","role":"button","rect":[10,20,100,30]}]}]});
        assert_eq!(super::semantic_button_at(&surface,[20.,25.]).as_deref(),Some("continue"));
        assert_eq!(super::semantic_button_at(&surface,[0.,0.]),None);
        let mut disabled=surface.clone();disabled["groups"][0]["accessibility"][0]["enabled"]=serde_json::json!(false);
        assert_eq!(super::semantic_button_at(&disabled,[20.,25.]),None);
    }

    #[test]
    fn browser_drags_survive_panel_refresh_but_cancel_on_resize() {
        use super::*;
        use crate::workstation::{browser, plugin_browser, panel_motion, piano_roll};
        let view=Viewport{width:1280.,height:720.,canvas_scale:1.};
        for resize in [false,true] {
            let mut selection=browser::Selection::default();
            let mut samples=plugin_browser::Ui::default();
            samples.library.entries.push(json!({"name":"sample.wav","format":"WAV","path":"sample.wav"}));
            let catalog=samples.library.entries.clone();
            let mut motion=panel_motion::Snapshot::default();
            motion.extensions=[1.;4];
            let layout=plugin_browser::layout(view,&motion,Options::default(),&catalog,3,0.).unwrap();
            let row=layout.rows.iter().find(|row|matches!(row.item,Some(plugin_browser::Item::Audio(_)))).unwrap();
            let down=piano_roll::Input{pointer:Some([row.rect[0]+5.,row.rect[1]+5.]),left:true,..Default::default()};
            let canvas=browser_gesture_canvas(view);
            selection.update(&down,Some(browser::Action::NewTrack("audio")),None,1,canvas,false);
            samples.update(&down,&layout,1,[canvas.left,canvas.top,canvas.width,canvas.height],None,false);
            assert!(samples.dragging_audio());
            let before=piano_roll_scene::canvas(view,&motion,Options::default()).unwrap();
            motion.extensions=[0.8;4];
            let after=piano_roll_scene::canvas(view,&motion,Options::default()).unwrap();
            assert_ne!([before.left,before.top,before.width,before.height],[after.left,after.top,after.width,after.height]);
            let view=Viewport{width:if resize{1300.}else{1280.},..view};
            let canvas=browser_gesture_canvas(view);
            let layout=plugin_browser::layout(view,&motion,Options::default(),&catalog,3,0.).unwrap();
            let up=piano_roll::Input{pointer:Some([600.,300.]),..Default::default()};
            let component=selection.update(&up,None,Some(0),1,canvas,false);
            let sample=samples.update(&up,&layout,1,[canvas.left,canvas.top,canvas.width,canvas.height],Some(&json!({"id":"audio","kind":"audio"})),false);
            assert_eq!(component.is_some(),!resize);
            assert_eq!(sample.is_some(),!resize);
        }
    }

    #[test]
    fn embedded_startup_preserves_physical_screen_selection() {
        use super::*;
        let request=embedded_resume_input(&json!({"computer_screen":true}));
        assert_eq!(request["computer_screen"],true);
        assert!(request["eyewear"].is_null());
        let wearable=embedded_resume_input(&json!({"eyewear":"ar"}));
        assert_eq!(wearable["eyewear"],"ar");
        assert_eq!(wearable["computer_screen"],false);
    }

    #[test]
    fn timeline_panel_navigation_returns_with_retained_midi_clip() {
        use super::*;
        let mut state=State::default();
        let doc=json!({"revision":1,"tracks":[{"id":"keys","kind":"midi"}],"clips":[{"id":"solo","track":"keys","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":8.,"meter":{"numerator":4,"denominator":4},"notes":[]}]});
        state.canvas_scale=1.;state.editor.open(&doc,"solo").unwrap();
        state.piano_workspace.focus_clip(&doc,"solo");
        let window=json!({"flight":{"workstation":{"panels":[true,true,true,true],"overview":true,"all":true}}});
        assert_eq!(state.desktop_panel_navigation(&window,&mut json!({"wheel":[0.,-1.]})),([false;5],false));
        // Both Tab and Escape leave the accepted clip loaded on departure.
        state.piano_workspace.active=false;
        assert!(state.editor.is_open());
        assert_eq!(state.desktop_panel_navigation(&window,&mut json!({"wheel":[0.,-1.]})),([true,true,true,true,false],true));
        state.piano_workspace.active=true;
        assert_eq!(state.desktop_panel_navigation(&window,&mut json!({"wheel":[0.,-1.]})),([false;5],false));
    }
    #[test]
    fn vr_observer_moves_without_advancing_the_paused_scene(){
        use super::*;
        let frozen=json!({"position":[0.,0.,0.],"time":7.,"instances":[1],"water_instances":[2]});
        let live=json!({"position":[2.,0.,0.],"time":9.,"instances":[3],"water_instances":[4]});
        let view=super::wearable_player_view(Some("vr"),&frozen,&live,true,false,1.6).unwrap();
        assert_eq!(view["position"],live["position"]);assert_eq!(view["time"],frozen["time"]);
        assert_eq!(view["instances"],frozen["instances"]);assert_eq!(view["water_instances"],frozen["water_instances"]);
    }
    #[test]
    fn overview_requires_wheel_and_persists_after_shift_release(){
        use super::*;
        let mut s=State::default();s.canvas_scale=1.;
        let held=json!({"flight":{"workstation":{"overview":true}}});
        assert!(!s.desktop_panel_navigation(&held,&mut json!({"wheel":[0.,0.]})).1);
        let mut down=json!({"wheel":[0.,-1.]});assert!(s.desktop_panel_navigation(&held,&mut down).1);assert_eq!(down["wheel"],json!([0.,0.]));
        s.canvas_scale=0.61;assert!(s.desktop_panel_navigation(&Value::Null,&mut Value::Null).1);
        assert!(!s.desktop_panel_navigation(&held,&mut json!({"wheel":[0.,1.]})).1);
    }
    #[test]
    fn overview_target_survives_the_first_frame_and_can_reverse_during_zoom() {
        use super::*;
        let mut state=State::default();state.canvas_scale=1.;
        state.canvas_scale_target=Some(0.61);
        // No elapsed time has moved the rendered pose yet; releasing Shift
        // must still retain the requested zoom instead of reversing it.
        assert!(state.desktop_panel_navigation(&Value::Null,&mut Value::Null).1);
        state.canvas_scale=0.9;
        let held=json!({"flight":{"workstation":{"overview":true}}});
        let mut wheel=json!({"wheel":[0.,1.]});
        assert!(!state.desktop_panel_navigation(&held,&mut wheel).1);
        assert_eq!(wheel["wheel"],json!([0.,0.]));
        state.canvas_scale_target=Some(1.);
        assert!(!state.desktop_panel_navigation(&Value::Null,&mut Value::Null).1);
    }
    #[test]
    fn overview_scale_moves_continuously_and_disabled_animation_snaps() {
        use super::advance_canvas_scale;
        let first=advance_canvas_scale(1.,0.61,1./60.,true);
        assert!(first<1. && first>0.61);
        let second=advance_canvas_scale(first,0.61,1./60.,true);
        assert!(second<first && second>0.61);
        let reversed=advance_canvas_scale(second,1.,1./60.,true);
        assert!(reversed>second && reversed<1.);
        let mut scale=1.;
        for _ in 0..240 {scale=advance_canvas_scale(scale,0.61,1./60.,true);}
        assert_eq!(scale,0.61);
        for _ in 0..240 {scale=advance_canvas_scale(scale,1.,1./60.,true);}
        assert_eq!(scale,1.);
        assert_eq!(advance_canvas_scale(first,0.61,0.,false),0.61);
        assert_eq!(advance_canvas_scale(first,1.,0.,false),1.);
    }
    #[test]
    fn repeated_shift_zoom_ticks_cannot_pan_the_timeline_at_either_limit(){
        use super::*;
        let held=json!({"flight":{"workstation":{"overview":true}}});
        for (scale,wheel,overview) in [(0.61,-1.,true),(1.,1.,false)] {
            let mut state=State::default();state.canvas_scale=scale;
            for _ in 0..8 {
                let mut editor=json!({"wheel":[0.,wheel]});
                assert_eq!(state.desktop_panel_navigation(&held,&mut editor).1,overview);
                assert_eq!(editor["wheel"],json!([0.,0.]),"Shift-wheel remains overview input even when already at its limit");
            }
        }
    }
    #[test]
    fn workstation_input_mode_does_not_activate_ios_pause_menu() {
        use crate::platform_profile::Target;
        for target in [Target::Ios,Target::Android] {assert_eq!(super::workstation_pointer_mode(target), None);}
        for target in [Target::MacOS,Target::Linux,Target::Windows,Target::Web] {
            assert_eq!(super::workstation_pointer_mode(target), Some(true));
        }
    }
    #[test]
    fn browser_drag_consumes_desktop_escape_through_cancelled_release() {
        use super::*;use crate::workstation::piano_roll::{Input,Rect};
        let mut state=State::default();let rect=Rect{left:0.,top:0.,width:500.,height:300.};
        assert!(!state.consumes_escape());
        let mut input=Input{pointer:Some([20.,30.]),left:true,..Default::default()};
        state.browser_selection.update(&input,Some(browser::Action::NewTrack("midi")),None,0,rect,false);
        assert!(state.consumes_escape());input.escape=true;
        state.browser_selection.update(&input,None,Some(0),0,rect,false);
        assert!(state.consumes_escape());input.left=false;
        state.browser_selection.update(&input,None,Some(0),0,rect,false);
        assert!(!state.consumes_escape());
    }
    #[test]
    fn slim_transport_hits_follow_compact_row_and_exclude_gaps() {
        use super::*;
        let mut state=State::default();state.canvas_scale=1.;
        state.motion.set_all_open(true);state.motion.set_slim(Edge::Top,true);state.motion.advance(1.);
        let view=Viewport{width:1280.,height:720.,canvas_scale:1.};
        let options=state.origami_control.mode.options(false,false);
        let surface=crate::workstation::panel_layout::resolved_surface(view,&state.motion.snapshot(),options,0).unwrap();
        let mpp=1.3/view.height;
        let scale=crate::workstation::transport_controls::layout_scale(surface.size,1.)/mpp;
        let center=[view.width*0.5+surface.origin[0]/mpp,view.height*0.5-surface.origin[1]/mpp];
        for i in 0..4 {
            assert_eq!(transport_hit(&state,[view.width,view.height],[center[0]+(i as f64-1.5)*0.055*scale,center[1]]),Some(i));
        }
        assert_eq!(transport_hit(&state,[view.width,view.height],center),None);
    }
    #[test]
    fn transport_hits_follow_authored_panel_motion_and_leave_gaps_empty() {
        use super::*;
        let mut state=State::default();state.canvas_scale=1.;
        state.motion.set_all_open(true);state.motion.advance(1.);
        let viewport=[1280.,720.];
        let view=Viewport{width:viewport[0],height:viewport[1],canvas_scale:1.};
        let rect=crate::workstation::panel_layout::layout(view,&state.motion.snapshot(),Options::default()).unwrap()[0];
        let mpp=1.3/viewport[1];
        let safe=crate::workstation::panel_layout::optical_shape(rect.width*mpp,rect.height*mpp).unwrap().safe_rectangle_m;
        let scale=(safe[0]*0.88/0.205).min(safe[1]*0.80/0.04)/mpp;
        for i in 0..4 {
            assert_eq!(transport_hit(&state,viewport,[rect.center()[0]+(i as f64-1.5)*0.055*scale,rect.center()[1]]),Some(i));
        }
        assert_eq!(transport_hit(&state,viewport,rect.center()),None);
        let original=[rect.center()[0]+1.5*0.055*scale,rect.center()[1]];
        state.motion.set_all_open(false);state.motion.advance(1.);
        assert_eq!(transport_hit(&state,viewport,original),None);
    }
}

/// Desktop event loop; reusable Begin/Step/Close remain separate entry points
/// for native application adapters. No global scheduler or audio VM is started.
pub(crate) fn run(host: &mut Host, input: &Value) -> Result<Value, String> {
    #[cfg(target_os="macos")]
    if input["headless"]==true {return run_session_host(host,input);}

    run_mode(host,input,false)
}

// Preserve presentation selection through the shared embedded startup boundary.
fn embedded_resume_input(input: &Value) -> Value {
    json!({"eyewear":input["eyewear"],"computer_screen":input["computer_screen"]==true})
}

pub(crate) fn run_embedded(host: &mut Host, input: &Value) -> Result<Value, String> {
    run_mode(host,input,true)
}

// Both finite routes use the same clip. Only standalone may open a device.
// Never put fixture data into a user's existing arrangement.
fn fader_packet(state:&State)->&Value {
    if crate::workstation::panel_pages::enabled(){&state.side_mixer.packet}else{&state.bottom.packet}
}

fn install_benchmark_clip(host: &mut Host, mut snapshot: Value) -> Result<(), String> {
    if ["tracks", "clips"].iter().any(|&key| snapshot[key].as_array().is_none_or(|rows| !rows.is_empty())) {
        return Err("PCM benchmark requires an empty document".into());
    }
    // Finite opt-in fixture exercises continuous audio-clip snapshots,
    // which an empty/MIDI-only performance check cannot cover.
    host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],"id":"benchmark-pcm","name":"PCM playback","kind":"audio"}))?;
    snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    let samples:Vec<f32>=(0..48000*4).flat_map(|i|{let t=i as f32/48000.;let v=(std::f32::consts::TAU*443.*t).sin()*0.35;[v,v*0.8]}).collect();
    host.invoke("WorkstationDataSystem.PutSource",json!({"document_revision":snapshot["revision"],"id":"benchmark-pcm-source","sample_rate":48000,"channels":2,"samples":samples}))?;
    snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],"id":"benchmark-pcm-clip","track":"benchmark-pcm","kind":"audio","source":"benchmark-pcm-source","source_offset_seconds":0.,"start_seconds":0.,"duration_seconds":4.}))?;
    Ok(())
}
fn play_benchmark_clip(host: &mut Host) -> Result<(),String> {
    host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"loop","enabled":true,"loop_start_frame":0,"loop_end_frame":192000}))?;
    host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"play","start_frame":0,"master_gain":0.05}))?;
    Ok(())
}

// Opt-in finite benchmark only, on a fresh process-local document. It uses the
// normal MIDI renderer/native output and does not instrument the audio callback.
fn prepare_benchmark_audio(host: &mut Host, attempted: &mut bool) -> Result<Value, String> {
    if host.invoke("EnvironmentAudioSystem.Status",Value::Null)?["active"] == true {
        return Err("audio benchmark cannot take over an existing audio session".into());
    }
    let mut snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
    if snapshot["tracks"].as_array().is_none_or(|tracks| !tracks.is_empty())
        || snapshot["clips"].as_array().is_none_or(|clips| !clips.is_empty()) {
        return Err("audio benchmark requires a fresh empty document".into());
    }
    if std::env::var("WORMWOOD_WORKSTATION_BENCHMARK_PCM").as_deref()==Ok("1") {
        install_benchmark_clip(host, snapshot)?;
        *attempted=true;
        let opened=host.invoke("EnvironmentAudioSystem.Begin",json!({"mode":"stereo"}))?;
        play_benchmark_clip(host)?;
        return Ok(opened);
    }
    host.invoke("WorkstationDataSystem.PutTrack", json!({"document_revision":snapshot["revision"],
        "id":"benchmark-midi","name":"Benchmark MIDI","kind":"midi"}))?;
    snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
    let notes: Vec<_> = (0..512).map(|i| json!({"id":format!("benchmark-{i}"),
        "quarter":i as f64,"length_quarters":0.75,"pitch":60+i%12,"velocity":0.35})).collect();
    host.invoke("WorkstationDataSystem.PutClip", json!({"document_revision":snapshot["revision"],
        "id":"benchmark-midi-clip","track":"benchmark-midi","kind":"midi","start_seconds":0.,
        "bpm":120.,"length_quarters":512.,"notes":notes}))?;
    *attempted=true;
    let opened = host.invoke("EnvironmentAudioSystem.Begin",json!({"mode":"stereo"}))?;
    host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"play","start_frame":0,
        "master_gain":0.05}))?;
    Ok(opened)
}

// Standalone DAW editing remains usable after a cleanly released audio-start
// failure. A failed cleanup is still fatal: do not hide retained native owners.
pub(super) fn finish_optional_audio_start(start:Result<Value,String>,cleanup:impl FnOnce()->Result<Value,String>)->Result<(bool,Option<String>),String>{
    match start{
        Ok(_)=>Ok((true,None)),
        Err(error)=>{cleanup().map_err(|cleanup|format!("{error}; audio startup cleanup failed: {cleanup}"))?;Ok((false,Some(error)))}
    }
}
fn run_mode(host: &mut Host, input: &Value, embedded: bool) -> Result<Value, String> {
    let bubble_diagnostic=input["diagnostic_bubbles"]==true;
    let controls_diagnostic=input["diagnostic_controls"]==true;
    let limit = if input["frames"].is_null() {
        None
    } else {
        Some(
            input["frames"]
                .as_u64()
                .filter(|n| (1..=if input["benchmark"].is_null() {3600} else {20_120}).contains(n))
                .ok_or("frame limit must be 1..3600, or bounded by 20120 for a benchmark")?,
        )
    };
    let mut benchmark = crate::workstation::benchmark::Benchmark::parse(input, limit)?;
    #[cfg(target_os="macos")]
    let mut live_host: Option<live_session_host::LiveHost> = None;
    // Finite diagnostics neither restore nor overwrite the player's workstation.
    host.audio_workstation.project.set_enabled(limit.is_none() && !cfg!(test));
    // Explicit finite native verification of animated notes over the retained
    // game image. Normal application startup still opens an empty document.
    let benchmark_bubbles=benchmark.is_some() && std::env::var("WORMWOOD_WORKSTATION_BENCHMARK_BUBBLES").as_deref()==Ok("1");
    let mut motion_comparison=crate::workstation::benchmark::motion_comparison::Comparison::selected(benchmark.is_some())?;
    let mut motion_input=crate::workstation::benchmark::motion_input::Replay::selected(benchmark.is_some())?;
    let benchmark_audio = input["benchmark"]["audio"] == true;
    let require_passthrough = input["benchmark"]["require_embedded_passthrough"] == true;
    if require_passthrough && (!embedded || benchmark.is_none()) {return Err("pass-through benchmark requires a finite embedded session".into());}
    let benchmark_camera_fraction=crate::workstation::benchmark::camera::from_environment(require_passthrough)?;
    let benchmark_camera_animate=std::env::var("WORMWOOD_COMBINED_CAMERA_CLOCK_REPLAY").as_deref()==Ok("1");
    if benchmark_camera_animate&&benchmark_camera_fraction.is_none(){return Err("camera clock replay requires explicit fraction in a finite embedded benchmark".into());}
    let capture_validation=benchmark.is_some()&&std::env::var("WORMWOOD_COMBINED_CAPTURE").as_deref()==Ok("1");
    // Opt-in finite photo run uses the normal embedded renderer and baked artwork.
    let photo_camera=std::env::var("WORMWOOD_PHOTO_CAMERA").ok();
    if let Some(name)=photo_camera.as_deref(){
        if !require_passthrough || !crate::theatre::cameras::CAMERA_IDS.contains(&name){return Err("photo camera requires finite embedded run and known camera ID".into());}
    }
    let camera_replay=require_passthrough&&std::env::var("WORMWOOD_COMBINED_CAMERA_REPLAY").as_deref()==Ok("1");
    let track_fixture=std::env::var("WORMWOOD_COMBINED_TRACK_FIXTURE").as_deref()==Ok("1");
    if track_fixture&&!require_passthrough{return Err("combined track fixture requires the finite pass-through benchmark".into());}
    // Finite verification uses the same pointer/controller route in standalone
    // and embedded sessions; embedded retains the real world and game audio.
    let fader_replay=benchmark.is_some() && std::env::var("WORMWOOD_FADER_REPLAY").as_deref()==Ok("1");
    let mut fader_values=Vec::new();
    let mut track_fixture_id=None;
    let playback_fixture=crate::workstation::benchmark::combined_playback_fixture(require_passthrough,std::env::var("WORMWOOD_COMBINED_TRANSPORT_PLAYBACK").ok().as_deref())?;
    let combined_pcm = playback_fixture && benchmark.is_some() && embedded
        && std::env::var("WORMWOOD_WORKSTATION_BENCHMARK_PCM").as_deref() == Ok("1");
    let stage_lighting_replay=std::env::var("WORMWOOD_STAGE_LIGHTING_REPLAY").as_deref()==Ok("1");
    if stage_lighting_replay&&(!require_passthrough||!playback_fixture){return Err("stage lighting replay requires finite embedded transport playback".into());}
    let mut stage_lighting_evidence=Vec::new();
    let mut playback_fixture_started=false;let mut playback_fixture_final=Value::Null;
    let wearable_verify=input["wearable_verify"]==true;
    let observer_motion=input["benchmark"]["observer_motion"]==true;
    if observer_motion && (!require_passthrough || input["eyewear"]!="vr") {
        return Err("observer motion requires a finite embedded VR benchmark".into());
    }
    if wearable_verify && (!require_passthrough || !["ar","vr"].contains(&input["eyewear"].as_str().unwrap_or(""))){return Err("wearable verification requires a finite embedded benchmark".into());}
    let mut wearable_evidence=Vec::new();
    let mut startup_focus=Vec::new();
    let mut passthrough_frames=0u64;
    let mut loop_intervals=Vec::new();
    let mut previous_measured_loop:Option<Instant>=None;
    if benchmark_audio && (embedded || benchmark.is_none() || bubble_diagnostic || controls_diagnostic
        || input["diagnostic_spheres"]==true || input["diagnostic_arrangement"]==true) {
        return Err("audio benchmark requires a standalone finite benchmark without other diagnostics".into());
    }
    if controls_diagnostic && (embedded || limit != Some(4) || benchmark.is_some()
        || bubble_diagnostic || input["diagnostic_spheres"]==true || input["diagnostic_arrangement"]==true) {
        return Err("control diagnostic requires four standalone frames without another diagnostic or benchmark".into());
    }
    // Explicit finite capture runs can settle the same motion state on every
    // backend without letting shader-compilation time advance the animation.
    let capture_dt = if controls_diagnostic {Some(1.)} else if limit.is_some() && benchmark.is_none() {
        std::env::var("WORMWOOD_WORKSTATION_CAPTURE_DT").ok().map(|value| {
            value.parse::<f64>().ok().filter(|dt| dt.is_finite() && *dt>0. && *dt<=1.)
                .ok_or("WORMWOOD_WORKSTATION_CAPTURE_DT must be >0 and <=1 seconds")
        }).transpose()?
    } else { None };
    // Explicit bounded capture fixture, never admitted to interactive sessions.
    let capture_panel=std::env::var("WORMWOOD_WORKSTATION_CAPTURE_PANEL").ok().map(|name| {
        if embedded || limit.is_none() || benchmark.is_some() || capture_dt.is_none() {
            return Err("panel capture requires standalone finite frames and CAPTURE_DT".to_owned());
        }
        Edge::parse(&name)
            .ok_or_else(||"capture panel must be top, bottom, left or right".to_owned())
    }).transpose()?;
    let capture_panel_replay=std::env::var("WORMWOOD_WORKSTATION_CAPTURE_PANEL_REPLAY").as_deref()==Ok("1");
    if capture_panel_replay && (capture_panel.is_none() || limit.is_none_or(|n|n<112)
        || capture_dt.is_none_or(|dt|dt>0.05)) {
        return Err("panel replay requires CAPTURE_PANEL, at least112 finite frames and CAPTURE_DT<=0.05".into());
    }
    let mut capture_panel_frames=Vec::new();
    // A rejected Begin belongs to another live scene and must not close it.
    let opened = host.invoke(if embedded {"AudioWorkstationSystem.Resume"}else{"AudioWorkstationSystem.Begin"}, if embedded{embedded_resume_input(input)}else{Value::Null})?;
    if input["sample_galaxy"]==true{host.audio_workstation.galaxy.open(2);}
    // Select the real mixer page only for this finite optical fixture. Restore
    // its previous selection even when rendering fails or the window closes.
    let previous_mixer=(controls_diagnostic || benchmark_audio || fader_replay).then(||host.audio_workstation.plugins.set_mixer(true));
    // Standalone prewarm and physical-screen priming select a plain backdrop.
    // The explicit full-screen embedded benchmark must establish its required
    // observer itself, independently of that resident state or saved settings.
    // This changes only the process-local fixture; no preferences are saved.
    if require_passthrough && !host.audio_workstation.computer_screen {
        host.audio_workstation.settings.enable_camera_passthrough();
    }
    if wearable_verify{host.audio_workstation.audio_rays=true;}
    let visual = opened["visual"].clone();
    let gpu_draw_offset=if benchmark.is_some(){host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":visual["entity"],"finish_only":true}))?["gpu_draw_offset"].as_u64().unwrap_or(0)}else{0};
    let mut nondrawable_frame=Value::Null;
    let mut frames = 0u64;
    let mut benchmark_started = None;
    let display_aware=(!embedded || crate::workstation::render_defaults::enabled("WORMWOOD_COMBINED_DISPLAY_CADENCE")) && host.backend()=="WebGPU" && crate::workstation::render_defaults::enabled("WORMWOOD_WORKSTATION_PRERENDER")
        && crate::workstation::render_defaults::enabled("WORMWOOD_WORKSTATION_DISPLAY_CADENCE");
    // Keep a native-rate comparison with the same absolute timer, FIFO and
    // input path. Unpaced benchmark runs still bypass all sleeping.
    let adaptive_cadence=display_aware && std::env::var("WORMWOOD_WORKSTATION_ADAPTIVE_CADENCE").as_deref()!=Ok("0");
    let pace_present=adaptive_cadence && std::env::var("WORMWOOD_WORKSTATION_PRESENT_PACING").as_deref()!=Ok("0");
    let benchmark_paced=benchmark.is_some() && std::env::var("WORMWOOD_WORKSTATION_BENCHMARK_PACED").as_deref()==Ok("1");
    let interactive_paced=benchmark.is_none()&&!bubble_diagnostic&&!controls_diagnostic&&capture_dt.is_none();
    let mut cadence=crate::workstation::frame_cadence::Stats::default();
    let frame_attribution = benchmark.is_some()
        && std::env::var("WORMWOOD_WORKSTATION_FRAME_ATTRIBUTION").as_deref() == Ok("1");
    let timeline_enabled=crate::workstation::frame_cadence::timeline_enabled();
    if timeline_enabled&&!frame_attribution{return Err("Frame timeline requires an explicit finite benchmark with FRAME_ATTRIBUTION=1".into());}
    let stamp=crate::workstation::frame_cadence::timeline_stamp;
    let mut benchmark_audio_start = Value::Null;
    let run_started = Instant::now();
    // An embedded editor borrows the application's active audio session. A
    // registered System may have failed startup and released its resources;
    // in that case keep editing without pumping or commanding a missing device.
    let mut audio_available = host.system_enabled("EnvironmentAudioSystem")
        && (!embedded || host.invoke("EnvironmentAudioSystem.Status", Value::Null)?["active"] == true);
    let mut own_audio=false;
    let mut benchmark_audio_report=json!({"requested":benchmark_audio,"started":false,
        "fixture":if benchmark_audio{if std::env::var("WORMWOOD_WORKSTATION_BENCHMARK_PCM").as_deref()==Ok("1"){json!("4-second looping stereo PCM clip, 443Hz, master gain0.05")}else{json!("512 quarter-spaced MIDI notes at120BPM, velocity0.35, master gain0.05")}}else{Value::Null},
        "meter_geometry":"static authored mixer specimens; no audio-driven meter animation",
        "control_gestures_generated":false,"input_to_effect_latency_measured":false,
        "native_pumps":0,"consumed_visualization_observations":0});
    #[cfg(target_os="ios")]
    {
        take_return_to_game();
        if let Ok(mut taps)=TRANSPORT_TAPS.lock(){taps.clear();}
        if embedded {unsafe {ww_ios_workstation_focus(true);}}
    }
    let execution = (|| -> Result<&'static str, String> {
        if std::env::var("WORMWOOD_CAPTURE_LIGHTBOX").as_deref()==Ok("1") && (embedded||limit.is_none()) {return Err("Lightbox capture requires a finite standalone diagnostic".into());}
        if std::env::var("WORMWOOD_CAPTURE_RHYTHM").as_deref()==Ok("1") {
            if embedded || limit.is_none() {return Err("Rhythm capture requires a finite standalone diagnostic".into());}
            let notes:Vec<_>=(0..32).map(|i|json!({"id":format!("capture-{i}"),"quarter":i as f64*0.5,"length_quarters":0.25,"pitch":60+i%7,"velocity":0.8})).collect();
            host.audio_workstation.rhythm.open(json!({"id":"rhythm-capture","track":"rhythm-capture","kind":"midi","bpm":120.,"start_seconds":0.,"length_quarters":16.,"notes":notes}))?;
        }
        if std::env::var("WORMWOOD_CHECK_PREAMP").as_deref()==Ok("1") {
            if limit.is_none(){return Err("Preamp diagnostic requires a finite frame limit".into());}
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let id=unused_id(&snapshot["tracks"],"preamp-check");
            host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],"id":id,"kind":"audio","name":"Preamp check"}))?;
            for chain in ["playback","playback","preamp","preamp"] {host.invoke("PluginConnectionSystem.Command",json!({"op":"add","track":id,"stock":"LShaping","chain":chain,"sample_rate":48000}))?;}
            host.audio_workstation.plugins.selected=Some(id);
            host.audio_workstation.bottom.controls.page=crate::workstation::bottom_panel::Page::Plugins;
            host.audio_workstation.plugins.set_bottom_page(1);
            host.audio_workstation.motion.set_all_open(true);
            host.audio_workstation.motion.set_preamp(true);
            for _ in 0..120{host.audio_workstation.motion.advance(1./60.);}
        }
        if controls_diagnostic {
            // The old six showcase meshes are hidden by the inserts compositor.
            // Exercise three real lane faders and their meters in this four-frame
            // standalone check. Never change a player's onboarding preferences.
            let state=&mut host.audio_workstation;
            state.onboarding.load();
            state.onboarding.open=false;
            state.onboarding.music_request=None;
            state.bottom.controls.page=crate::workstation::bottom_panel::Page::Mixer;
            state.motion.set_open(Edge::Top,true);
            state.motion.set_open(Edge::Bottom,true);
            for i in 1..=crate::workstation::fader_components::CHECK_LANES {
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let id=unused_id(&snapshot["tracks"],"mixer-check");
                host.invoke("WorkstationDataSystem.PutTrack",json!({
                    "document_revision":snapshot["revision"],"id":id,"kind":"audio",
                    "name":format!("Mixer check {i}")
                }))?;
            }
        }
        // The embedded PCM fixture installs the actual sounding lane below.
        // Do not seed an empty lane first or it would absorb the replay gesture.
        if track_fixture || (fader_replay && !benchmark_audio && !combined_pcm) {
            // One ordinary empty audio track exercises the real first I/O page
            // and its authored crosswalk. It is never armed or given a clip.
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let id=unused_id(&snapshot["tracks"],"combined-crosswalk-check");
            host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],
                "id":id,"kind":"audio","name":"Crosswalk performance"}))?;
            track_fixture_id=Some(id);
        }
        if playback_fixture {
            if !audio_available{return Err("combined playback fixture needs the existing game audio session".into());}
            let status=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
            let document=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            if status["active"]!=true||status["transport"]["playing"]==true||document["clips"].as_array().is_none_or(|v|!v.is_empty()){
                return Err("combined playback fixture requires active idle audio and a fresh document without clips".into());
            }
            if combined_pcm {
                install_benchmark_clip(host, document)?;
                play_benchmark_clip(host)?;
            } else {
                host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"play","start_frame":0}))?;
            }
            playback_fixture_started=true;
            if stage_lighting_replay {
                host.audio_workstation.settings.enable_camera_passthrough();
                for (id,param) in [("stage-intensity-check",0),("stage-red-check",1),("stage-blue-check",3)] {
                    let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":revision,"id":id,"kind":"cc","name":id}))?;
                    for patch in [json!({"cc_action":"target_lane"}),json!({"cc_action":"target_param_pick","cc_parameter_slot":param})] {
                        let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                        let mut patch=patch;patch["id"]=json!(id);patch["document_revision"]=revision;
                        host.invoke("WorkstationDataSystem.SetTrackMix",patch)?;
                    }
                    let points:Vec<_>=(0..=120).map(|i|json!({"offset_seconds":i as f64*0.5,"value":if (i+param)%2==0{0.1}else{0.95}})).collect();
                    let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":revision,"id":id,"track":id,"kind":"cc","start_seconds":0.,"duration_seconds":60.,"points":points}))?;
                }
            }

        }
        if benchmark_audio {
            if audio_available {
                let mut attempted=false;
                match prepare_benchmark_audio(host,&mut attempted) {
                    Ok(opened) => {
                        own_audio=true;
                        benchmark_audio_report["started"]=json!(true);
                        benchmark_audio_report["opened"]=opened;
                    }
                    Err(error) => {
                        benchmark_audio_report["unavailable_reason"]=json!(error);
                        // Begin already attempts its own cleanup; retry the normal
                        // close route before continuing a graphics-only fallback.
                        if attempted {
                            benchmark_audio_report["failed_start_cleanup"]=host.invoke("EnvironmentAudioSystem.Close",Value::Null)?;
                        }
                    }
                }
            } else {
                benchmark_audio_report["unavailable_reason"]=json!("EnvironmentAudioSystem is disabled");
            }
        }
        if !crate::platform_profile::CURRENT.devices().deferred_access() && !embedded && audio_available && benchmark.is_none() && limit.is_none() {
            let result=host.invoke("EnvironmentAudioSystem.Begin",json!({"mode":"stereo"}));
            let (started,error)=finish_optional_audio_start(result,||host.invoke("EnvironmentAudioSystem.Close",Value::Null))?;
            own_audio=started;
            host.audio_workstation.audio_startup_error=error;
        }
        if (input["diagnostic_bubbles"]==true || input["diagnostic_arrangement"]==true || benchmark_bubbles) && std::env::var_os("WORMWOOD_WORKSTATION_TRACK_COLOR_CHECK").is_none() {
            // Explicit finite native diagnostic only; normal launch is empty.
            // Unique IDs keep a programmatic invocation from replacing user data.
            let diagnostic_edo=std::env::var("WORMWOOD_PIANO_CHECK_EDO").ok().map(|v|v.parse::<u16>().map_err(|_|"invalid diagnostic EDO")).transpose()?.unwrap_or(12);
            if !(1..=4096).contains(&diagnostic_edo){return Err("diagnostic EDO must be 1..4096".into());}
            let diagnostic_bend=std::env::var("WORMWOOD_PIANO_CHECK_BEND").ok().map(|s|s.parse::<f64>().map_err(|_|"invalid diagnostic bend")).transpose()?.unwrap_or(0.);
            crate::workstation::note_bend::read(&json!(diagnostic_bend))?;
            let diagnostic_notes=json!([{"id":"short","quarter":1.,"length_quarters":0.5,"pitch":60,"velocity":0.8},
                {"id":"medium","quarter":3.,"length_quarters":1.,"pitch":61,"velocity":0.8},
                {"id":"long","quarter":6.,"length_quarters":2.,"pitch":67,"velocity":0.8,"bend_semitones":diagnostic_bend},
                {"id":"sustained","quarter":10.,"length_quarters":4.,"pitch":72,"velocity":0.8,"bend_semitones":-diagnostic_bend}]);
            // Finite timeline preview fixture; never read by normal user sessions.
            let diagnostic_notes=if input["diagnostic_arrangement"]==true && std::env::var("WORMWOOD_TIMELINE_BUBBLE_CHECK").as_deref()==Ok("single") {
                json!([{"id":"single","quarter":0.,"length_quarters":16.,"pitch":60,"velocity":0.8}])
            } else { diagnostic_notes };
            let diagnostic_notes=diagnostic_notes.as_array().unwrap().iter().map(|n|crate::workstation::piano_tuning::note(n,diagnostic_edo)).collect::<Vec<_>>();
            let mut snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let track=unused_id(&snapshot["tracks"],"bubble-check-track");
            let id=unused_id(&snapshot["clips"],"bubble-check-clip");
            host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],
                "id":track,"kind":"midi","name":"Bubble optical check"}))?;
            snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],
                "id":id,"track":track,"kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":16.,
                "edo":diagnostic_edo,"notes":diagnostic_notes}))?;
            if input["diagnostic_bubbles"]==true || benchmark_bubbles {
                host.invoke("AudioWorkstationSystem.OpenPianoRoll",json!({"id":id}))?;
            } else {
                // Explicit finite scene check only. Normal launch remains empty.
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let cc=unused_id(&snapshot["tracks"],"arrangement-check-cc");
                host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],
                    "id":cc,"kind":"cc","name":"Automation"}))?;
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],
                    "id":unused_id(&snapshot["clips"],"arrangement-check-curve"),"track":cc,"kind":"cc",
                    "start_seconds":3.25,"duration_seconds":5.,"points":[{"offset_seconds":0.,"value":0.5}]}))?;
            }
        }
        // Explicit finite arrangement fixture only; never seeds a user session.
        if input["diagnostic_arrangement"]==true&&std::env::var("WORMWOOD_WORKSTATION_COMP_CHECK").as_deref()==Ok("1") {
            let mut snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let track=unused_id(&snapshot["tracks"],"comp-check-audio");
            host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],"id":track,"kind":"audio","name":"Comp lane check"}))?;
            snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let source="comp-check-source";
            let samples=(0..192000).map(|i|((i as f64*440.*std::f64::consts::TAU/48000.).sin()*0.3)as f32).collect::<Vec<_>>();
            host.invoke("WorkstationDataSystem.PutSource",json!({"document_revision":snapshot["revision"],"id":source,"sample_rate":48000,"channels":1,"samples":samples}))?;
            snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],"id":unused_id(&snapshot["clips"],"comp-check-clip"),"track":track,"kind":"audio","source":source,"start_seconds":2.,"source_offset_seconds":0.,"duration_seconds":4.}))?;
            for _ in 0..2 {
                snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                host.invoke("WorkstationDataSystem.AudioPlaylist",json!({"document_revision":snapshot["revision"],"id":track,"action":"duplicate","index":0}))?;
            }
        }
        if input["diagnostic_arrangement"]==true&&std::env::var("WORMWOOD_WORKSTATION_FREE_CANVAS_CHECK").as_deref()==Ok("1") {
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let source=unused_id(&snapshot["sources"],"free-canvas-source");
            let samples=(0..192000).map(|i|((i as f64*330.*std::f64::consts::TAU/48000.).sin()*0.25)as f32).collect::<Vec<_>>();
            host.invoke("WorkstationDataSystem.PutSource",json!({"document_revision":snapshot["revision"],"id":source,"sample_rate":48000,"channels":1,"samples":samples}))?;
            for (i,lane) in [0.15,0.88,1.45].into_iter().enumerate(){
                let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],"id":format!("free-canvas-{i}"),"track":"","kind":"audio","source":source,"lane":lane,"start_seconds":1.+i as f64*2.,"duration_seconds":4.,"source_offset_seconds":0.}))?;
            }
        }
        // Finite graphics-only FFT regression fixture; never seeds a user session.
        if input["diagnostic_arrangement"]==true && std::env::var_os("WORMWOOD_WORKSTATION_FFT_CHECK").is_some() {
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            let source=unused_id(&snapshot["sources"],"fft-check-source");
            let roygbiv_check=std::env::var_os("WORMWOOD_WORKSTATION_ROYGBIV_CHECK").is_some();
            let samples=(0..192000).flat_map(|i|{
                let section=i/48000;let t=i as f64/48000.;
                let frequency=[187.5,375.,750.,1125.][section];
                let amplitude=[0.15,0.5,0.8,0.3][section]*(0.65+0.35*(std::f64::consts::TAU*3.*t).sin());
                let phase=std::f64::consts::TAU*frequency*t;
                let (phase,amplitude)=if roygbiv_check{
                    let rate=400f64.ln()/4.;
                    (std::f64::consts::TAU*40.*((rate*t).exp()-1.)/rate,0.45)
                }else{(phase,amplitude)};
                [(phase.sin()*amplitude)as f32,((phase+0.35).sin()*amplitude*0.65)as f32]
            }).collect::<Vec<_>>();
            host.invoke("WorkstationDataSystem.PutSource",json!({"document_revision":snapshot["revision"],"id":source,"sample_rate":48000,"channels":2,"samples":samples}))?;
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            if std::env::var_os("WORMWOOD_WORKSTATION_TRACK_COLOR_CHECK").is_some() {
                for (i,(name,color)) in [("Burgundy",0x371d2eu32),("Ocean",0x329b9c),("Violet",0x8665bd)].into_iter().enumerate(){
                    let track=format!("color-track-{i}");
                    let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":revision,"id":track,"name":name,"kind":"audio","color":color}))?;
                    let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":revision,"id":format!("color-clip-{i}"),"track":track,"kind":"audio","source":source,"start_seconds":1.,"duration_seconds":4.,"source_offset_seconds":0.}))?;
                }
                if let Ok(path)=std::env::var("WORMWOOD_TRACK_COLOR_PROJECT") {
                    let revision=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.ProjectSave",json!({"document_revision":revision,"path":path}))?;
                }
            }else{
            host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":snapshot["revision"],"id":"fft-check-clip","track":"","kind":"audio","source":source,"lane":0.15,"start_seconds":1.,"duration_seconds":4.,"source_offset_seconds":0.}))?;
            }
        }
        if input["diagnostic_spheres"]==true {
            crate::workstation::sphere_diagnostic::prepare(host)?;
            host.audio_workstation.spatial_view=true;
        }
        // Measure full-view transitions from the ordinary settled layout,
        // rather than mixing the unrelated startup slide into every sample.
        if capture_panel_replay {host.audio_workstation.motion.advance(1.);}
        if let Some(edge)=capture_panel.filter(|_|!capture_panel_replay) {
            host.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":edge.name(),"fullscreen":true}))?;
        }
        // Photo-only sample session: synthetic notes/audio, never personal projects.
        if photo_camera.is_some() && std::env::var("WORMWOOD_PHOTO_CONTENT").as_deref()!=Ok("empty") {
            let mut first_clip=None;
            for (i,(name,kind)) in [("Keys","midi"),("Glass melody","midi"),("Bass","midi"),("Pulse","audio"),("Atmosphere","audio")].into_iter().enumerate() {
                let id=format!("photo-track-{i}");
                let rev=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":rev,"id":id,"kind":kind,"name":name}))?;
                if kind=="midi" {
                    for part in 0..3 {
                        let clip=format!("photo-midi-{i}-{part}");
                        let notes:Vec<_>=(0..12).map(|n|json!({"id":format!("note-{n}"),"quarter":n as f64*0.5,"length_quarters":if i==0{1.4}else{0.4},"pitch":if i==2{36+(n%4)*3}else{60+(n%7)*2+i*7},"velocity":0.7})).collect();
                        let rev=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                        host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":rev,"id":clip,"track":id,"kind":"midi","start_seconds":part as f64*4.,"bpm":120.,"length_quarters":8.,"notes":notes}))?;
                        if first_clip.is_none(){first_clip=Some(clip);}
                    }
                } else {
                    let source=format!("photo-source-{i}");
                    let samples:Vec<f32>=(0..192000).map(|n|{let t=n as f64/48000.;let env=if i==3{(-18.*(t%0.5)).exp()}else{0.2+0.2*(t*1.7).sin()};((t*std::f64::consts::TAU*if i==3{82.}else{330.}).sin()*env*0.5)as f32}).collect();
                    let rev=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();
                    host.invoke("WorkstationDataSystem.PutSource",json!({"document_revision":rev,"id":source,"sample_rate":48000,"channels":1,"samples":samples}))?;
                    for part in 0..3 {let rev=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?["revision"].clone();host.invoke("WorkstationDataSystem.PutClip",json!({"document_revision":rev,"id":format!("photo-audio-{i}-{part}"),"track":id,"kind":"audio","source":source,"start_seconds":part as f64*4.,"source_offset_seconds":0.,"duration_seconds":4.}))?;}
                }
            }
            if std::env::var("WORMWOOD_PHOTO_CONTENT").as_deref()==Ok("piano") {host.invoke("AudioWorkstationSystem.OpenPianoRoll",json!({"id":first_clip}))?;}
        }
        if photo_camera.is_some(){
            for edge in ["top","bottom","left","right"]{host.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":edge,"open":photo_panel_open(edge)}))?;}
            host.audio_workstation.motion.advance(1.);
        }
        let mut keys = [false; 5];
        let mut aspect = 16. / 9.;
        // Use the actual hidden window size before building the first camera
        // scene. A guessed aspect otherwise triggers another terrain rebuild.
        let initial_window = host.invoke("GraphicsConnectionSystem.Pump", json!({"entity":visual["entity"],"viewport_only":true}))?;
        let mut viewport = [
            initial_window["logical_width"].as_f64().unwrap_or(1280.),
            initial_window["logical_height"].as_f64().unwrap_or(720.)
        ];
        let mut framebuffer = [
            initial_window["width"].as_f64().unwrap_or(viewport[0]),
            initial_window["height"].as_f64().unwrap_or(viewport[1])
        ];
        let mut expand = false;
        let mut overview = false;
        let mut editor_input=Value::Null;
        let mut escape_consumed=false;
        let mut pause_open=false;
        let mut navigation=crate::workstation::navigation::Navigation::default();
        let mut pause_state=json!({"workstation":true,"embedded":embedded,"cheats":input["cheats"]==true,"flying":false,"noclip":false});
        let mut transport_held=false;

        let mut headset_window=Value::Null;let mut headset_e_down=true;
        let mut last = Instant::now();
        if input["startup_camera"]==true {
            // The configured camera is already selected by SecurityCameraSystem.
            // A synthetic cycle here would advance past it before the first draw.
            host.audio_workstation.camera_cycle_down=false;
            editor_input=json!({"focused":true});
        }
        if input["daw_only"]==true {host.audio_workstation.settings.use_plain_backdrop();}
        // Deferred permission can become ready without a click. Other
        // adapters already attempted startup and retry only on explicit input.
        let mut deferred_access_handled=!crate::platform_profile::CURRENT.devices().deferred_access();
        loop {
            // Apply devices is a control-thread transaction. Native permission
            // handling is the only adapter step. Always recheck recording here:
            // the transport can have changed since the settings click.
            if benchmark.is_none() && limit.is_none() && std::mem::take(&mut host.audio_workstation.retry_audio) {
                let restart = std::mem::take(&mut host.audio_workstation.restart_audio);
                if host.system_enabled("EnvironmentAudioSystem") {
                    let status = host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                    if restart && status["transport"]["recording"] == true {
                        host.audio_workstation.settings.audio.error = Some("Stop recording before changing audio devices".into());
                    } else if restart || status["active"] != true {
                        if restart && status["active"] == true {
                            host.invoke("EnvironmentAudioSystem.Close", Value::Null)?;
                        }
                        audio_available=false;
                        own_audio=false;
                        deferred_access_handled=false;
                        crate::native_services::request_audio_access();
                    }
                }
            }
            if frames>0 && benchmark.is_none() && limit.is_none() && !deferred_access_handled && crate::native_services::workstation_access_ready() {
                deferred_access_handled=true;
                if host.system_enabled("EnvironmentAudioSystem") && host.invoke("EnvironmentAudioSystem.Status",Value::Null)?["active"] != true {
                    let result=host.invoke("EnvironmentAudioSystem.Begin",json!({"mode":"stereo"}));
                    let (started,error)=finish_optional_audio_start(result,||host.invoke("EnvironmentAudioSystem.Close",Value::Null))?;
                    audio_available=started;
                    own_audio=started && !embedded;
                    host.audio_workstation.audio_startup_error=error;
                    if started{host.audio_workstation.plugin_browser.error=None;host.audio_workstation.plugin_browser.audio_error=false;host.audio_workstation.settings.audio.error=None;}
                }
            }
            #[cfg(target_os="ios")]
            {
                let mobile_pause = crate::ios_touch::workstation_paused();
                if mobile_pause && !pause_open && audio_available {
                    let status = host.invoke("EnvironmentAudioSystem.Status", Value::Null)?;
                    if status["transport"]["playing"] == true && status["transport"]["recording"] != true {
                        host.invoke("EnvironmentAudioSystem.Transport", json!({"action":"pause"}))?;
                    }
                }
                pause_open = mobile_pause;
            }
            if pause_open {editor_input=Value::Null;keys=[false;5];}
            if controls_diagnostic && run_started.elapsed() >= Duration::from_secs(120) {
                return Ok("control_diagnostic_deadline");
            }
            if benchmark.as_ref().is_some_and(|b| frames == b.warmup) && benchmark_started.is_none()
            {
                // Drain the last warmup submission before the measured clock.
                // The completion-only Pump preserves input and redraw state.
                host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":visual["entity"],"finish_only":true}))?;
                // Snapshot counters only after GPU work has completed.
                if (benchmark_audio && own_audio) || (require_passthrough && audio_available) {
                    benchmark_audio_start = benchmark_audio_counter_snapshot(host, run_started);
                }
                host.reset_performance();
                cadence=crate::workstation::frame_cadence::Stats::default();
                benchmark_started = Some(Instant::now());
            }
            let start = Instant::now();
            if benchmark_started.is_some() {
                if let Some(previous)=previous_measured_loop.replace(start){loop_intervals.push(start.duration_since(previous).as_secs_f64()*1000.);}
            }
            let mut frame_checkpoints = frame_attribution.then_some([start; 8]);
            let mut mark_frame = |at: usize| {
                if let Some(times) = &mut frame_checkpoints { times[at] = Instant::now(); }
            };
            let _frame_cpu = crate::host::performance_telemetry::Scope::new(
                crate::host::performance_telemetry::Category::DawGraphics,
            );
            if let Some(benchmark) = &mut benchmark {
                if run_started.elapsed() >= Duration::from_secs(benchmark.deadline_seconds()) {
                    return Ok("benchmark_deadline");
                }
                if let Some((open, expanded, show_overview)) = benchmark.targets(frames).filter(|_|motion_comparison.is_none()&&motion_input.is_none()&&(!fader_replay||frames==0)) {
                    for edge in Edge::ALL {
                        let mut target = json!({"edge":edge.name(),"open":open[edge as usize]});
                        if matches!(edge, Edge::Left | Edge::Bottom) {
                            target["expanded"] = json!(expanded);
                        }
                        host.invoke("AudioWorkstationSystem.SetPanel", target)?;
                    }
                    overview = show_overview;
                }
                keys = [false; 5];
                expand = false;
            }
            if benchmark.is_some()&&std::env::var("WORMWOOD_WORKSTATION_REFRESH_VALIDATION").as_deref()==Ok("content"){
                if let Some(mixer)=match frames{8=>Some(false),40=>Some(true),41=>Some(false),42=>Some(true),110=>Some(false),_=>None}{host.audio_workstation.plugins.set_mixer(mixer);}
            }
            if let Some(replay)=&mut motion_input {
                keys=replay.keys(frames,benchmark.as_ref().unwrap().warmup);overview=false;
                if replay.take_content_change(){
                    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                    host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":snapshot["revision"],"id":"motion-input-content","kind":"midi","name":"Changed live content"}))?;
                }
                if let Some(factor)=replay.take_light_change(){host.audio_workstation.settings.benchmark_light_factor(factor)?;}
            }
            let dt = if pause_open {0.}else if motion_comparison.is_some(){0.}else if motion_input.as_ref().is_some_and(|r|r.gate){if frames<benchmark.as_ref().unwrap().warmup{1.}else{1./30.}}
            else if motion_input.is_some(){if frames<benchmark.as_ref().unwrap().warmup{1.}else{start.duration_since(last).as_secs_f64().min(1.)}}else if let Some(dt)=capture_dt {dt} else if input["diagnostic_bubbles"]==true || input["diagnostic_spheres"]==true || input["diagnostic_arrangement"]==true {1.} else if let Some(benchmark) = &benchmark {
                if frames < benchmark.warmup {
                    1.
                } else {
                    1. / 30.
                }
            } else if frames == 0 {
                1. / 60.
            } else {
                start.duration_since(last).as_secs_f64().min(1.)
            };
            last = start;
            if benchmark.is_some() && host.audio_workstation.computer_screen
                && std::env::var("WORMWOOD_COMPUTER_CAMERA_VERIFY").as_deref()==Ok("1") {
                editor_input["focused"]=json!(true);
                editor_input["security_camera"]=json!({"cycle":frames==2 || frames==6,
                    "pan":[false,frames==4,false,false]});
            }
            if wearable_verify{
                headset_window=json!({"flight":{"focused":true,"move":[true,false,false,false,false,false],"pointer_look":[0.5,0.],"boost":false}});
                // Actual movement and camera controller routes, with deterministic finite input only.
                if frames==4 || frames==8 {editor_input=json!({"focused":true,"security_camera":{"cycle":true}});}else{editor_input=json!({"focused":true,"security_camera":{"pan":[true,false,false,false]}});}
            }
            if observer_motion && frames>=benchmark.as_ref().unwrap().warmup {
                // Repeat bounded forward/back input with a small look sweep.
                // This is normal VR navigation, without camera switching or rays.
                let forward=(run_started.elapsed().as_secs_f64()%8.)<4.;
                headset_window=json!({"flight":{"focused":true,"move":[forward,!forward,false,false,false,false],"pointer_look":[if forward{0.5}else{-0.5},0.],"boost":false}});
            }
            if host.audio_workstation.eyewear.as_deref()==Some("vr") && !host.audio_workstation.headset_camera && headset_window.is_object(){
                let f=&headset_window["flight"];
                let blocked=editor_input["left"]==true || editor_input["right"]==true || host.audio_workstation.bottom.controls.consumes_pointer() || host.audio_workstation.track_io.owns_pointer() || host.audio_workstation.plugins.owns_pointer() || host.audio_workstation.browser_selection.owns_pointer() || f["focused"]==false || host.audio_workstation.arrangement.is_interacting() || host.audio_workstation.editor.status()["gesture_active"]==true || editor_input["command"]==true || editor_input["alt"]==true || host.audio_workstation.settings.open || host.audio_workstation.midi_sender.enabled() || host.workstation_export.blocks_timeline_commands();
                let input_motion=!blocked && (f["move"].as_array().is_some_and(|v|v.iter().any(|x|*x==true)) || f["pointer_look"].as_array().is_some_and(|v|v.iter().any(|x|x.as_f64().is_some_and(|x|x!=0.))));
                if input_motion || host.environment.observer_needs_step() {
                host.invoke("PlanetNavigationSystem.Step",json!({"entity":host.environment.view()["entity"],"dt":dt.min(0.05),"move":if blocked{json!([false,false,false,false,false,false])}else{f["move"].clone()},"look":if blocked{json!([0.,0.])}else{f["pointer_look"].clone()},"reset":false,"boost":!blocked && f["boost"]==true,"aspect":aspect,"defer_presentation":true}))?;
                }
            }
            if host.audio_workstation.eyewear.as_deref()==Some("vr") && host.audio_workstation.headset_camera {host.invoke("PlanetNavigationSystem.Pause",Value::Null)?;}
            let audio_producer_called = audio_available && (embedded || own_audio);
            mark_frame(1);
            if audio_available && (embedded || own_audio) {
                let pumped=host.invoke("EnvironmentAudioSystem.Pump",Value::Null);
                if benchmark_audio {
                    match pumped {
                        Ok(status) => {
                            let count=benchmark_audio_report["native_pumps"].as_u64().unwrap_or(0)+1;
                            benchmark_audio_report["native_pumps"]=json!(count);
                            if !status["visualization"].is_null() {
                                let count=benchmark_audio_report["consumed_visualization_observations"].as_u64().unwrap_or(0)+1;
                                benchmark_audio_report["consumed_visualization_observations"]=json!(count);
                            }
                            benchmark_audio_report["last_transport"]=status;
                        }
                        Err(error) => {
                            benchmark_audio_report["runtime_error"]=json!(error);
                            benchmark_audio_report["failed_pump_cleanup"]=host.invoke("EnvironmentAudioSystem.Close",Value::Null)?;
                            own_audio=false;
                        }
                    }
                } else {pumped?;}
            }
            mark_frame(2);
            if input["diagnostic_spheres"]==true {
                crate::workstation::sphere_diagnostic::publish(host)?;
            }
mark_frame(3);
            let capture_frame=capture_validation&&benchmark.as_ref().is_some_and(|b|frames+1==b.warmup || (frames>=b.warmup&&(frames-b.warmup+1)%30==0));
            let motion_capture=if let Some(comparison)=&mut motion_comparison{
                let warmup=benchmark.as_ref().unwrap().warmup;
                host.audio_workstation.motion=comparison.frame(frames,warmup);overview=false;
                comparison.capture_due(frames,warmup)
            }else{false};
            if camera_replay{let f=frames.saturating_sub(benchmark.as_ref().unwrap().warmup);editor_input=json!({"security_camera":{"pan":[false,(30..60).contains(&f),false,false],"cycle":f==75},"focused":true});}
            if fader_replay && frames>=benchmark.as_ref().unwrap().warmup {
                let b=benchmark.as_ref().unwrap();
                let n=frames-b.warmup;
                // Mounted Mixer owns pointer handling and the authoritative packet.
                // The dormant bottom editor can also publish static fader artwork.
                let packet=fader_packet(&host.audio_workstation);
                let fader=&packet["faders"][0];
                if combined_pcm && fader["track"]!="benchmark-pcm" {
                    return Err("fader replay requires the visible playing PCM lane".into());
                }
                let knob:[f64;4]=serde_json::from_value(fader["knob"].clone())
                    .map_err(|_|"replay requires visible mixer knob")?;
                let mut pointer=[knob[0]+knob[2]*0.5,knob[1]+knob[3]*0.5];
                if n>0 {
                    let housing:[f64;4]=serde_json::from_value(fader["housing"].clone())
                        .map_err(|_|"replay requires mixer housing")?;
                    let sweep=1.-(2.*(n as f64/32.).fract()-1.).abs();
                    // Drag inside the rendered housing, including a rotated mixer.
                    if packet["horizontal"]==true {pointer[0]=housing[0]+housing[2]*(0.40+0.4*sweep);}
                    else {pointer[1]=housing[1]+housing[3]*(0.60-0.4*sweep);}
                }
                editor_input=json!({"left":n+1<b.measured,"pointer":pointer,"focused":true});
            }
            if let Some(camera)=photo_camera.as_deref(){
                if editor_input.is_null(){editor_input=json!({"focused":true});}
                editor_input["security_camera"]=json!({"photo_camera":camera});
            }
            if stage_lighting_replay {editor_input["security_camera"]=json!({"theatre":true});}
            if input["diagnostic_arrangement"]==true && frames==2 {
                if let Ok(mode)=std::env::var("WORMWOOD_WORKSTATION_FFT_CHECK") {
                    host.audio_workstation.arrangement.diagnostic_waveform_view(mode=="close"||mode=="samples");
                    if mode=="samples" {host.audio_workstation.arrangement.diagnostic_sample_view();}
                    host.audio_workstation.viewport=None;
                }
            }
            // Opt-in finite visual fixture for the source editor; never seeds user sessions.
            if input["diagnostic_arrangement"]==true && frames>=2 && std::env::var_os("WORMWOOD_WORKSTATION_EDITOR_CHECK").is_some() {
                host.audio_workstation.arrangement.select_clip("fft-check-clip");
                host.audio_workstation.bottom.controls.open_clip_editor(false);
                host.audio_workstation.bottom_open_requested=true;
                if frames==2 {keys=[false,true,false,false,false];expand=true;}
            }
            // Finite arrangement capture: show the same document before and
            // after the whole-workstation Shift-wheel overview transition.
            if input["diagnostic_arrangement"]==true && std::env::var("WORMWOOD_WORKSTATION_OVERVIEW_CHECK").as_deref()==Ok("1") {
                if frames>=2 {
                    let view=Viewport{width:viewport[0],height:viewport[1],canvas_scale:host.audio_workstation.canvas_scale};
                    let rect=piano_roll_scene::canvas(view,&host.audio_workstation.motion.snapshot(),host.audio_workstation.origami_control.mode.options(false,false))?;
                    editor_input=json!({"pointer":[rect.left+rect.width*0.5,rect.top+rect.height*0.5],"wheel":[0.,-24.],"shift":true});
                    (keys,overview)=host.audio_workstation.desktop_panel_navigation(&json!({"flight":{"workstation":{"overview":true}}}),&mut editor_input);
                }
            }
            if capture_panel_replay {
                keys=[false;5];expand=true;
                keys[capture_panel.unwrap() as usize]=matches!(frames,16|48|80);
            }
            if photo_camera.is_some(){for edge in ["top","bottom","left","right"]{host.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":edge,"open":photo_panel_open(edge)}))?;}host.audio_workstation.motion.advance(1.);}
            if pause_open {editor_input=Value::Null;keys=[false;5];}
            host.invoke(
                "AudioWorkstationSystem.Step",
                json!({"dt":dt,"aspect":aspect,"viewport":viewport,"framebuffer":framebuffer,"keys":keys,"expand":expand,
                "canvas_scale":if crate::platform_profile::CURRENT.touch() { mobile_canvas_scale() } else if overview { 0.61 } else { 1. },
                "capture":motion_input.as_ref().is_some_and(|r|r.capture_due()) || capture_frame || motion_capture || (benchmark.is_none() && limit.is_some_and(|n|frames+1==n)),
                "editor":editor_input,"transport_available":audio_available && (embedded || own_audio),
                "benchmark_camera_fraction":crate::workstation::benchmark::camera::frame_fraction(benchmark_camera_fraction,frames.saturating_sub(benchmark.as_ref().map_or(0,|b|b.warmup)),benchmark_camera_animate),
                "diagnostic_spheres":input["diagnostic_spheres"]==true,
                "spatial_view":if input["diagnostic_spheres"]==true {json!(true)} else {Value::Null}}),
            )?;
            if stage_lighting_replay {
                stage_lighting_evidence.push(json!({"frame":frames,"seconds":host.audio_workstation.playhead_seconds,
                    "camera":host.audio_workstation.camera_view["id"],"levels":host.audio_workstation.camera_view["stage_lighting"],
                    "venue_relights":crate::base_system::layer_four::appearance_system::venue_relights()}));
            }
            if embedded && audio_available && (host.audio_workstation.camera_view.is_object() || (host.audio_workstation.eyewear.as_deref()==Some("vr") && !host.audio_workstation.headset_camera)) {
                let camera=if host.audio_workstation.camera_view.is_object(){&host.audio_workstation.camera_view}else{host.environment.view()};
                host.invoke("EnvironmentAudioSystem.Frame",json!({"position":camera["position"],"forward":camera["forward"],"up":if camera["up"].is_array(){camera["up"].clone()}else{json!([0.,1.,0.])},"dt":dt.min(0.1)}))?;
            }
            if fader_replay && frames>=benchmark.as_ref().unwrap().warmup {
                fader_values.push(fader_packet(&host.audio_workstation)["faders"][0]["normalized"]
                    .as_f64().ok_or("missing applied fader value")?);
                if fader_values.len()==benchmark.as_ref().unwrap().measured as usize && fader_values.len()>=4
                    && !fader_values.windows(2).any(|pair|(pair[0]-pair[1]).abs()>0.001) {
                    return Err("mixer replay finished without changing lane gain".into());
                }
            }
            if wearable_verify || (observer_motion && frames%60==0){wearable_evidence.push(json!({"frame":frames,"player":host.environment.view()["position"],"camera":host.audio_workstation.camera_view["position"],"camera_id":host.audio_workstation.camera_view["id"],"eyewear":host.audio_workstation.eyewear,"camera_mode":host.audio_workstation.headset_camera,"water_time":host.audio_workstation.camera_view["time"],"rays":host.audio_workstation.audio_rays}));}
            if require_passthrough {
                if !host.audio_workstation.embedded || (!host.audio_workstation.settings.passthrough() && !host.audio_workstation.computer_screen)
                    || host.audio_workstation.camera_view["id"].as_str().is_none()
                    || host.theatre.venue.as_ref().is_none_or(|v|v.vertices.is_empty()) {
                    return Err("combined benchmark did not render an embedded theatre observer".into());
                }
                passthrough_frames+=1;
            }
            mark_frame(4);
            if std::env::var("WORMWOOD_WORKSTATION_INPUT_VALIDATION").as_deref()==Ok("1") && keys[..4].iter().any(|v|*v) {
                let motion=host.audio_workstation.motion.snapshot();
                host.emit(json!({"event":"panel_input_applied","keys":keys,"open":motion.open,"extensions":motion.extensions}))?;
            }
            if host.system_enabled("WorkstationExportSystem") {
                host.invoke("WorkstationExportSystem.Pump", json!({"open_pressed":!host.audio_workstation.settings.open && editor_input["export"]==true}))?;
            }
            let update_seconds = start.elapsed().as_secs_f64();
            // Count real rendered frames in finite diagnostics even after the
            // panels settle. This does not request additional readbacks.
            let mut pump = visual.clone();
            pump["force_draw"] = json!(limit.is_some());
            let render_start = Instant::now();
            mark_frame(5);
            let window = {
                // The performance keyboard must be able to interrupt at
                // every Pump. It never waits for the presentation target.
                let _scope=cadence.presentation_scope(start,pace_present && (interactive_paced || benchmark_paced)
                    && !host.audio_workstation.midi_sender.enabled() && !capture_frame);
                host.invoke("GraphicsConnectionSystem.Pump", pump)?
            };
            if frames == 0 && window["drawn"] == true && input["startup_camera"] == true {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()*1000.;
                let launch = std::env::var("WORMWOOD_LAUNCH_STARTED_MS").ok().and_then(|s|s.parse::<f64>().ok());
                let report = json!({"first_daw_frame_unix_ms":now,"launch_to_first_daw_ms":launch.map(|start|now-start),
                    "camera":host.audio_workstation.camera_view["id"],"logical_viewport":viewport,
                    "scope":"Canonical launcher start through first rendered embedded DAW frame"});
                std::fs::write(host.output_root().join("startup-daw.json"),serde_json::to_vec_pretty(&report).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            }
            #[cfg(target_os="macos")]
            if frames==0 && window["drawn"]==true && benchmark.is_none() && limit.is_none() {
                unsafe extern "C" { fn ww_workstation_request_access(); }
                unsafe {ww_workstation_request_access();}
            }
            if startup_focus.len()<8 {startup_focus.push(window["flight"]["workstation"]["native_focus"].clone());}
            headset_window=window.clone();
            mark_frame(6);
            if capture_frame&&window["drawn"]==true{
                for (source,suffix) in [("triangle-WebGPU.ppm","ppm"),("workstation-optical-frame.json","json")]{
                    std::fs::copy(host.output_root().join(source),host.output_root().join(format!("combined-frame-{frames:05}.{suffix}"))).map_err(|e|format!("combined capture: {e}"))?;
                }
            }
            if motion_capture&&window["drawn"]==true{
                let file=format!("motion-{frames:05}.ppm");
                std::fs::copy(host.output_root().join("triangle-WebGPU.ppm"),host.output_root().join(&file)).map_err(|e|format!("motion footage: {e}"))?;
                let comparison=motion_comparison.as_mut().unwrap();comparison.record(file,frames+1);
                std::fs::write(host.output_root().join("motion-footage.json"),serde_json::to_vec_pretty(&comparison.report()).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            }
            if let Some(replay)=&mut motion_input{
                if replay.capture_due()&&window["drawn"]==true {std::fs::copy(host.output_root().join("triangle-WebGPU.ppm"),host.output_root().join(format!("input-{:05}.ppm",replay.measured_frame))).map_err(|e|e.to_string())?;}
                replay.record(&host.audio_workstation.motion, &window, start.elapsed().as_secs_f64()*1000.);
            }
            if capture_panel_replay && window["drawn"]==true {
                capture_panel_frames.push(json!({"frame":frames,"wall_ms":start.elapsed().as_secs_f64()*1000.,
                    "fullscreen":host.audio_workstation.motion.snapshot().fullscreen,
                    "retained":window["device"]["frame_attribution"]["retained_bake"]}));
            }
            cadence.observe(&window);
            if let Some(benchmark) = &mut benchmark {
                benchmark.observe_window(&window);
            }
            if window["drawn"] == true {
                if let Some(benchmark) = &mut benchmark {
                    benchmark.record(
                        frames,
                        update_seconds,
                        render_start.elapsed().as_secs_f64(),
                        start.elapsed().as_secs_f64(),
                        &window,
                    );
                }
                frames += 1;
            }
            mark_frame(7);
            if window["drawn"] == true {
                if let (Some(benchmark),Some(times)) = (&mut benchmark,frame_checkpoints) {
                    let wall_ms: [f64; 7] = std::array::from_fn(|i| (times[i+1]-times[i]).as_secs_f64()*1000.);
                    benchmark.attribute_last(frames-1,json!({"version":1,
                        "stage_names":["pre_audio_hooks","audio_producer_and_report","pre_step_hooks",
                            "step_update","post_step_hooks_and_pump_setup","pump","post_pump_reporting"],
                        "wall_ms":wall_ms,"total_wall_ms":(times[7]-times[0]).as_secs_f64()*1000.,
                        "audio_producer_called":audio_producer_called,
                        "performance_enabled":crate::host::performance_telemetry::enabled(),
                        "scope":"Adjacent CPU wall intervals through benchmark record/observe; excludes this attribution append, later input/exit handling and pacing. Complete-loop elapsed retains all overhead. Audio includes producer status bookkeeping."}));
                }
            }
            let mut loop_trace=if timeline_enabled{frame_checkpoints.map(|times|json!({
                "clock":"shared process-local monotonic milliseconds", "draw_index":frames,
                "stage_names":["loop_start","audio_start","audio_end","step_start","step_end","graphics_pump_start","graphics_pump_end","record_end"],
                "stage_ms":times.map(stamp),"cpu_update_end_ms":stamp(render_start),
                "pump_timeline":window["pump_timeline"],"pacing_enabled":interactive_paced||benchmark_paced,
                "pacing_completed":false,"terminal_before_pacing":true,"pacing":Value::Null
            }))}else{None};
            if let (Some(b),Some(t))=(&mut benchmark,&loop_trace){b.timeline_last(frames-1,t.clone());}
            let e=window["flight"]["glasses"]["open"]==true;
            if (host.audio_workstation.computer_screen || (host.audio_workstation.eyewear.is_some() && !host.audio_workstation.midi_sender.enabled())) && e && !headset_e_down && !host.audio_workstation.plugin_browser.search_active {return Ok("return_to_game");}
            headset_e_down=e;
            let escape=!bubble_diagnostic && window["keys"][1]==true;
            if !escape {escape_consumed=false;}
            if escape && (host.audio_workstation.plugin_browser.quick.open || (!host.audio_workstation.computer_screen && host.audio_workstation.consumes_escape())) {escape_consumed=true;}
            if window["closed"] == true || (!bubble_diagnostic && window["flight"]["quit"] == true) {
                let mut project=std::mem::take(&mut host.audio_workstation.project);
                let quit=project.confirm_quit(host);
                host.audio_workstation.project=project;
                match quit {Ok(true)=>return Ok("window_closed"),Ok(false)=>{crate::native_services::cancel_restart();continue;},Err(error)=>{crate::native_services::cancel_restart();host.audio_workstation.track_io_error=Some(error);continue;}}
            }
            let menu=&window["flight"]["pause_menu"];
            if menu["save_world"]==true{if let Err(e)=host.invoke("ApplicationSystem.SaveWorld",Value::Null){host.audio_workstation.track_io_error=Some(e);}}
            use crate::workstation::navigation::{Action as NavigationAction,Input as NavigationInput};
            let navigation_action=navigation.update(NavigationInput {
                embedded,escape,escape_consumed,pause_open,
                pause_pressed:window["flight"]["workstation"]["pause_pressed"]==true && !host.audio_workstation.midi_sender.capture_typing(),
                resume:menu["resume"]==true,exit_computer:menu["exit_workstation"]==true,
            });
            match navigation_action {
                NavigationAction::ReturnToGame=>return Ok("return_to_game"),
                NavigationAction::CloseWindow=>{
                    let mut project=std::mem::take(&mut host.audio_workstation.project);
                    let quit=project.confirm_quit(host);host.audio_workstation.project=project;
                    match quit {Ok(true)=>return Ok("window_closed"),Ok(false)=>{crate::native_services::cancel_restart();continue;},Err(error)=>{crate::native_services::cancel_restart();host.audio_workstation.track_io_error=Some(error);continue;}}
                },
                _=>{},
            }

            if pause_open && menu["active"]==true {
                pause_state["cheats"]=menu["cheats"]["enabled"].clone();
                pause_state["time_override_minutes"]=menu["time_override_minutes"].clone();
                if menu["quit"]==true {
                    let mut project=std::mem::take(&mut host.audio_workstation.project);
                    let quit=project.confirm_quit(host);host.audio_workstation.project=project;
                    match quit {Ok(true)=>return Ok("window_closed"),Ok(false)=>{crate::native_services::cancel_restart();continue;},Err(error)=>{crate::native_services::cancel_restart();host.audio_workstation.track_io_error=Some(error);continue;}}
                }
                #[cfg(target_os="macos")]
                if menu["host_project"]==true {
                    let ready=if live_host.is_some(){Ok(())}else{
                        live_session_host::LiveHost::start(host).map(|server|{live_host=Some(server);})
                    };
                    match ready {
                        Ok(())=>{
                            pause_open=false;
                            host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true}))?;
                            editor_input=Value::Null;keys=[false;5];
                            if let Some(server)=&live_host {server.show();}
                        },
                        Err(error)=>{host.audio_workstation.track_io_error=Some(error);}
                    }
                }
                if menu["sleep_host"]==true {
                    #[cfg(target_os="macos")]
                    let host_available=live_host.is_none();
                    #[cfg(not(target_os="macos"))]
                    let host_available=true;
                    let result=if host_available {host.invoke("AudioWorkstationSystem.SleepHost",Value::Null)}
                        else {Err("Stop hosting from Manage Hosting before using Sleep (Host).".into())};
                    match result {
                        Ok(_)=>{
                            pause_open=false;
                            host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true}))?;
                            last=Instant::now();
                            editor_input=Value::Null;keys=[false;5];
                        },
                        Err(error)=>{host.audio_workstation.track_io_error=Some(error);}
                    }
                }
                if menu["daw_only"]==true && menu["cheats"]["enabled"]==true {
                    host.audio_workstation.settings.use_plain_backdrop();
                    host.audio_workstation.camera_view=Value::Null;
                    pause_open=false;
                    host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true}))?;
                }
            }
            #[cfg(target_os="macos")]
            if let Some(server)=&mut live_host {
                let state=&host.audio_workstation;
                let next_editor=&window["flight"]["workstation"]["editor"];
                let busy=next_editor["left"]==true || state.editor_left_held
                    || state.arrangement.is_interacting() || state.editor.status()["gesture_active"]==true
                    || state.spatial_mix.is_interacting() || state.bottom.controls.consumes_pointer()
                    || state.track_io.owns_pointer() || state.plugin_browser.owns_pointer()
                    || state.browser_selection.owns_pointer() || state.plugins.owns_pointer()
                    || state.track_freeze.active() || host.workstation_export.blocks_timeline_commands();
                match server.pump(host,busy) {
                    Ok(true)=>{},
                    Ok(false)=>{live_host=None;},
                    Err(error)=>{live_host=None;host.audio_workstation.track_io_error=Some(error);},
                }
            }
            #[cfg(target_os="macos")]
            {pause_state["hosting"]=json!(live_host.is_some());}
            if matches!(navigation_action,NavigationAction::TogglePause|NavigationAction::Resume) {
                pause_open=if navigation_action==NavigationAction::Resume {false}else{!pause_open};
                host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true,"pause_menu":if pause_open {pause_state.clone()}else{Value::Null}}))?;
            }
            #[cfg(target_os="ios")]
            if embedded && take_return_to_game() {return Ok("return_to_game");}
            if benchmark.is_some() && window["drawn"] != true {
                nondrawable_frame=window.clone();
                return Ok("benchmark_nondrawable");
            }
            if controls_diagnostic && window["drawn"] != true {
                return Ok("control_diagnostic_nondrawable");
            }
            if benchmark.as_ref().is_some_and(|b| benchmark_started
                .is_some_and(|started| b.duration_complete(started.elapsed().as_secs_f64()))) {
                return Ok("benchmark_duration_complete");
            }
            if limit.is_some_and(|n| frames >= n) {
                return Ok("frame_limit");
            }
            if let Some(value) = window["aspect"]
                .as_f64()
                .filter(|a| a.is_finite() && (0.2..=8.).contains(a))
            {
                aspect = value;
            }
            if let (Some(w), Some(h)) = (
                window["logical_width"].as_f64(),
                window["logical_height"].as_f64(),
            ) {
                viewport = [w, h];
            }
            if let (Some(w), Some(h)) = (window["width"].as_f64(), window["height"].as_f64()) {
                framebuffer = [w, h];
            }
            let mut keyboard_edge = false;
            if interactive_paced {
                let transport=window["flight"]["workstation"]["all"]==true;
                let next = &window["flight"]["workstation"]["editor"];
                let state = &host.audio_workstation;
                keyboard_edge = !pause_open && state.keyboard_popout.needs_input_step(
                    &editor_input, next, &state.midi_sender);
                editor_input=next.clone();
                if host.audio_workstation.computer_screen {
                    let m=crate::workstation::computer_screen::map(&host.audio_workstation.frozen_view,host.theatre.computer_position().ok_or("missing theatre computer")?,viewport[0]/viewport[1]);
                    let state=&host.audio_workstation;
                    let captured=state.arrangement.is_interacting() || state.plugins.owns_pointer()
                        || state.plugin_browser.owns_pointer() || state.browser_selection.owns_pointer()
                        || state.bottom.controls.consumes_pointer() || state.spatial_mix.is_interacting()
                        || state.editor.status()["gesture_active"]==true;
                    let quick_search_pointer=editor_input["pointer"].clone();
                    crate::workstation::computer_screen::input_for_drag(&mut editor_input,m,viewport,captured);
                    editor_input["quick_search_pointer"]=quick_search_pointer;
                }
                // Native callback events already carry press-time modifiers.
                // Retain sampled fallback only for backends without that path.
                if editor_input.is_object() && editor_input.get("transport_toggle_timeline_pressed").is_none() {
                    editor_input["transport_toggle_pressed"]=json!(editor_input["transport_toggle_pressed"]==true || (transport&&!transport_held));
                }
                transport_held=transport;
                expand = window["flight"]["workstation"]["expand"] == true;
                (keys,overview)=host.audio_workstation.desktop_panel_navigation(&window,&mut editor_input);
            }
            let pacing_entry=timeline_enabled.then(Instant::now);
            // Pump has already delivered the key. Do not sleep for the rest
            // of a display period before the next Step can timestamp it.
            if keyboard_edge { cadence.interrupt(); }
            else if interactive_paced||benchmark_paced { cadence.pace(display_aware,adaptive_cadence,&window,start); }
            if let Some(t)=&mut loop_trace{
                t["pacing_entry_ms"]=json!(pacing_entry.map(stamp));
                t["pacing"]=if keyboard_edge {json!({"requested_sleep_ms":0.,"disabled_by":"performance keyboard input"})}
                    else if interactive_paced||benchmark_paced{cadence.last_pace.clone()}else{json!({"requested_sleep_ms":0.,"sleep_ms":Value::Null,"disabled_by":"existing finite BENCHMARK_PACED=0 override; FIFO unchanged"})};
                t["next_loop_eligible_ms"]=json!(stamp(Instant::now()));t["pacing_completed"]=json!(true);t["terminal_before_pacing"]=json!(false);
                if let Some(b)=&mut benchmark{b.timeline_last(frames-1,t.clone());}
            }
        }
    })();
    #[cfg(target_os="macos")]
    drop(live_host);
    // Include final GPU completion in throughput and audio counter windows;
    // otherwise an overlapped last submission would be counted prematurely.
    let completion_started=Instant::now();
    let completion=if benchmark_started.is_some() {
        host.invoke("GraphicsConnectionSystem.Pump",json!({"entity":visual["entity"],"finish_only":true})).map(|_|())
    }else{Ok(())};
    let completion_ms=completion_started.elapsed().as_secs_f64()*1000.;
    let execution=execution.and_then(|reason|completion.map(|_|reason));
    // Stop before status/cleanup so startup and teardown are not amortized into FPS.
    let benchmark_wall_seconds = benchmark_started.map(|started| started.elapsed().as_secs_f64());
    if let Some(previous)=previous_measured_loop {loop_intervals.push(previous.elapsed().as_secs_f64()*1000.);}
    if (benchmark_audio || require_passthrough) && benchmark_started.is_some() {
        let end = benchmark_audio_counter_snapshot(host, run_started);
        benchmark_audio_report["measured_counter_window"] = json!({
            "version":1,"start":benchmark_audio_start,"end":end,
            "transport_underruns":benchmark_counter_delta(&benchmark_audio_start,&end,
                "/environment/transport/underruns","EnvironmentAudioSystem.Status.transport.underruns"),
            "vm_underrun_periods":benchmark_counter_delta(&benchmark_audio_start,&end,
                "/chuck/underrun_periods","ChuckConnectionSystem.Telemetry.underrun_periods"),
            "boundary_mode":"explicit_completed_gpu_boundaries",
            "scope":"Read-only lifetime counters after explicit completion of warmup GPU work/before the measured clock and after completion of the last measured submission/before cleanup. Final completion is included in measured elapsed time. No atomic reset; sequential counter reads slightly enclose that interval."
        });
    }
    if playback_fixture_started {
        let status=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
        playback_fixture_final=json!({"playing":status["transport"]["playing"],"position_frame":status["transport"]["position_frame"],"sample_rate":status["transport"]["sample_rate"]});
        host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"pause"}))?;
    }
    if let Some(benchmark) = &mut benchmark {benchmark.measured_duration(benchmark_wall_seconds);}
    if let Some(comparison)=&motion_comparison{
        std::fs::write(host.output_root().join("motion-comparison.json"),serde_json::to_vec_pretty(&comparison.report()).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    }
    let benchmark_report = benchmark.as_ref().map(|b| {
        let mut report = b.report(execution.as_ref().copied().unwrap_or("error"));
        report["gpu_draw_offset"]=json!(gpu_draw_offset);
        report["nondrawable_frame"]=nondrawable_frame.clone();
        if let Some(comparison)=&motion_comparison{
            report["scenario"]=json!("finite-original-lighting-motion-comparison-v1");
            report["fixed_simulation_step_seconds"]=Value::Null;
            report["motion_comparison"]=comparison.report();
        }
        if let Some(replay)=&motion_input{report["motion_input"]=replay.report();report["scenario"]=json!("input-driven-stored-pose-candidate");report["fixed_simulation_step_seconds"]=if replay.gate{json!(1./30.)}else{Value::Null};}
        if fader_replay {report["scenario"]=json!("mixer-fader-drag");report["applied_fader_values"]=json!(fader_values);report["workload_limits"]=json!("Pointer down, continuous gain changes and release on a mixer track.");}
        report["combined_transport_playback"]=json!({"requested":playback_fixture,"started":playback_fixture_started,"final_before_pause":playback_fixture_final,"pcm_clip":combined_pcm,"scope":if combined_pcm {"Existing game audio session with the looping stereo PCM benchmark clip."}else{"Existing game audio session with no benchmark clip."}});
        if playback_fixture {report["audio_playback_requested"]=json!(true);}
        report["stage_lighting_replay"]=json!({"enabled":stage_lighting_replay,"samples":stage_lighting_evidence});
        report["capture_validation"]=json!(capture_validation);
        report["bubble_fixture"]=json!({"enabled":benchmark_bubbles,"notes":if benchmark_bubbles{4}else{0},"scope":"Finite process-local MIDI document and ordinary piano-roll rendering; no playback or persistent project edits."});
        report["wearable_verification"]=json!(wearable_evidence);
        report["camera_replay"]=json!(camera_replay);
        report["camera_day_night_fraction"]=json!(benchmark_camera_fraction);
        report["camera_clock_replay"]=json!(benchmark_camera_animate);
        report["track_fixture"]=json!({"enabled":track_fixture,"created_id":track_fixture_id,"scope":"One empty unarmed audio track through the normal document/track-I/O path; no clip, source, recording or playback stress fixture."});
        report["final_gpu_completion_ms"]=json!(completion_ms);
        let mut intervals=loop_intervals.clone();intervals.sort_by(f64::total_cmp);
        let percentile=|p:f64|intervals.get((intervals.len().saturating_sub(1) as f64*p).round() as usize).copied();
        report["complete_loop_timing"]=json!({"samples":intervals.len(),"p50_ms":percentile(0.5),"p95_ms":percentile(0.95),"p99_ms":percentile(0.99),"worst_ms":intervals.last(),
            "scope":"Consecutive measured loop starts, including pacing and reporting; last interval includes final GPU completion. Startup/teardown excluded."});
        report["gpu_completion_boundary"] = json!("warmup drained before clock; final drain included in measured elapsed");
        report["measured_loop_wall_seconds"] = json!(benchmark_wall_seconds);
        report["measured_loop_frames_per_second"] = json!(benchmark_wall_seconds
            .filter(|seconds| *seconds > 0.)
            .map(|seconds| frames.saturating_sub(b.warmup) as f64 / seconds));
        report
    });
    #[cfg(target_os="ios")]
    if embedded {unsafe {ww_ios_workstation_focus(false);}}
    let controls_settled=controls_diagnostic.then(||host.audio_workstation.motion.settled());
    let controls_mixer=previous_mixer.map(|previous|host.audio_workstation.plugins.set_mixer(previous));
    let embedded_evidence=require_passthrough.then(||json!({"embedded":host.audio_workstation.embedded,
        "computer_screen":host.audio_workstation.computer_screen,"eyewear":host.audio_workstation.eyewear,
        "observer_motion":observer_motion,"audio_rays":host.audio_workstation.audio_rays,
        "passthrough":host.audio_workstation.settings.passthrough(),"validated_frames":passthrough_frames,"visual":visual,
        "security_camera":host.audio_workstation.camera_view,"computer_camera":host.audio_workstation.computer_camera,"theatre_vertex_count":host.theatre.venue.as_ref().map(|v|v.vertices.len()),
        "scene_scope":"Shared live player scene at riverbank, mountain or theatre camera pose; normal native world passes and DAW overlay.",
        "audio_source":"Existing game EnvironmentAudioSystem session; no standalone MIDI stress fixture"}));
    host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true}))?;
    let final_status = host.invoke("AudioWorkstationSystem.Status", Value::Null);
    if benchmark_audio && own_audio {
        benchmark_audio_report["final_status"]=host.invoke("EnvironmentAudioSystem.Status",Value::Null)
            .unwrap_or_else(|error|json!({"error":error}));
    }
    let audio_cleanup=if own_audio {host.invoke("EnvironmentAudioSystem.Close",Value::Null)} else {Ok(Value::Null)};
    if benchmark_audio {
        benchmark_audio_report["cleanup"]=audio_cleanup.as_ref().cloned()
            .unwrap_or_else(|error|json!({"error":error}));
    }
    let navigation_cleanup=if host.audio_workstation.eyewear.as_deref()==Some("vr"){host.invoke("PlanetNavigationSystem.Pause",Value::Null)}else{Ok(Value::Null)};
    // Both desktop adapters can park the first successful embedded view.
    // A cancelled or failed first visit must release its partially built resources.
    if embedded && matches!(execution, Ok("return_to_game"))
        && final_status.is_ok() && navigation_cleanup.is_ok() && audio_cleanup.is_ok()
        && crate::platform_profile::CURRENT.residency(host.backend()) != crate::platform_profile::Residency::Disabled
    {
        host.audio_workstation.resident = true;
    }
    let cleanup = host.invoke(if embedded {"AudioWorkstationSystem.Suspend"}else{"AudioWorkstationSystem.Close"}, Value::Null).and(audio_cleanup).and(navigation_cleanup);
    match (execution, final_status, cleanup) {
        (Ok(reason), Ok(status), Ok(_)) => Ok(
            json!({"mode":if controls_diagnostic {"workstation_controls_diagnostic"}else if input["diagnostic_spheres"]==true {"audio_sphere_diagnostic"}else if input["diagnostic_bubbles"]==true {"bubble_piano_roll_diagnostic"}else{"workstation"},"frames":frames,"end_reason":reason,
            "piano_roll":status["piano_roll"],"editor_error":status["editor_error"],
            "spatial_mix":status["spatial_mix"],"spatial_error":status["spatial_error"],
            "arrangement":status["arrangement"],"arrangement_error":status["arrangement_error"],
            "browser_enabled":status["browser_enabled"],"audio_library_entries":status["audio_library_entries"],"audio_library_error":status["audio_library_error"],"audio_import_notice":status["audio_import_notice"],"startup_focus":startup_focus,
            "panels":status["panels"],"entities_remaining":host.entities.len(),"capture_dt":capture_dt,
            "capture_panel_replay":if capture_panel_replay{json!(capture_panel_frames)}else{Value::Null},
            "controls_mixer":controls_mixer,"controls_settled":controls_settled,
            "benchmark":benchmark_report,"embedded_evidence":embedded_evidence,"benchmark_audio":benchmark_audio_report,"cadence":cadence.info(display_aware,benchmark_paced)}),
        ),
        (execution, status, cleanup) => Err(format!(
            "workstation: {:?}; status: {:?}; cleanup: {:?}",
            execution.err(),
            status.err(),
            cleanup.err()
        )),
    }
}

fn benchmark_audio_counter_snapshot(host: &mut Host, run_started: Instant) -> Value {
    let before = run_started.elapsed().as_secs_f64();
    let environment = host.invoke("EnvironmentAudioSystem.Status",Value::Null)
        .unwrap_or_else(|error|json!({"error":error}));
    let chuck = host.invoke("ChuckConnectionSystem.Telemetry",Value::Null)
        .unwrap_or_else(|error|json!({"error":error}));
    json!({"environment":environment,"chuck":chuck,
        "snapshot_begin_seconds_since_run_start":before,
        "snapshot_end_seconds_since_run_start":run_started.elapsed().as_secs_f64()})
}
fn benchmark_counter_delta(start: &Value, end: &Value, path: &str, source: &str) -> Value {
    let before = start.pointer(path).and_then(Value::as_u64);
    let after = end.pointer(path).and_then(Value::as_u64);
    let delta = before.zip(after).and_then(|(before,after)|after.checked_sub(before));
    json!({"source":source,"snapshot_json_pointer":path,
        "unit":"output render blocks containing at least one missing queued frame",
        "start_lifetime_total":before,
        "end_lifetime_total":after,"delta":delta,"complete":delta.is_some(),
        "reason":if before.is_none() || after.is_none() {Some("counter unavailable at a boundary")}
            else if delta.is_none() {Some("counter decreased or reset")} else {None}})
}

#[cfg(test)]
mod benchmark_counter_window_tests {
    use super::benchmark_counter_delta;
    use serde_json::json;
    #[test]
    fn lifetime_totals_are_preserved_while_warmup_is_subtracted() {
        let result=benchmark_counter_delta(&json!({"x":17}),&json!({"x":23}),"/x","fixture");
        assert_eq!(result["delta"],6);
        assert_eq!(result["start_lifetime_total"],17);
        assert_eq!(result["end_lifetime_total"],23);
    }
    #[test]
    fn missing_or_decreasing_counts_do_not_claim_a_zero_delta() {
        assert_eq!(benchmark_counter_delta(&json!({}),&json!({"x":0}),"/x","fixture")["complete"],false);
        assert_eq!(benchmark_counter_delta(&json!({"x":5}),&json!({"x":4}),"/x","fixture")["complete"],false);
    }
}

fn mobile_canvas_scale() -> f64 {
    #[cfg(target_os = "ios")]
    {
        1. // full-screen pages; pinch belongs to the editor, not panel overview
    }
    #[cfg(not(target_os = "ios"))]
    {
        1.
    }
}

#[cfg(test)]mod range_escape_tests{
 use super::*;
 #[test]fn completed_hidden_range_does_not_consume_spatial_view_exit(){
  let mut s=State::default();s.arrangement.sync(&json!({"revision":1,"tracks":[{"id":"m","name":"MIDI","kind":"midi","gain":1.,"mute":false,"solo":false}],"clips":[]})).unwrap();
  let rect=crate::workstation::piano_roll::Rect{left:0.,top:0.,width:985.,height:288.};
  for (x,left) in [(228.,true),(428.,false)]{s.arrangement.update(&crate::workstation::piano_roll::Input{pointer:Some([x,crate::workstation::arrangement::RULER_HEIGHT+32.]),left,..Default::default()},rect);}
  assert!(s.consumes_escape());s.spatial_view=true;assert!(!s.consumes_escape());s.spatial_view=false;assert!(s.consumes_escape());
  s.arrangement.update(&crate::workstation::piano_roll::Input{escape:true,..Default::default()},rect);assert!(!s.consumes_escape());
 }
}

#[cfg(test)]mod audio_startup_failure_tests{
 use super::*;
 #[test]fn failed_audio_start_releases_partial_resources_and_keeps_visual_session(){
  let mut cleaned=0;let outcome=finish_optional_audio_start(Err("Too many servers already active".into()),||{cleaned+=1;Ok(Value::Null)}).unwrap();
  assert_eq!(cleaned,1);assert!(!outcome.0);assert_eq!(outcome.1.as_deref(),Some("Too many servers already active"));
  let mut state=State::default();state.visual=Some(json!({"entity":99}));state.audio_startup_error=outcome.1;
  assert_eq!(state.status()["open"],true);assert!(state.status()["audio_startup_error"].as_str().unwrap().contains("Too many"));
  assert!(!state.consumes_escape());
 }
 #[test]fn successful_audio_start_preserves_ownership_without_cleanup(){
  let outcome=finish_optional_audio_start(Ok(json!({"native_output_attached":true})),||panic!("successful startup must not be closed")).unwrap();assert!(outcome.0);assert!(outcome.1.is_none());
 }
 #[test]fn failed_audio_cleanup_is_not_silently_treated_as_offline(){
  let error=finish_optional_audio_start(Err("start failed".into()),||Err("callback still owned".into())).unwrap_err();assert!(error.contains("start failed"));assert!(error.contains("callback still owned"));
 }
}

#[cfg(test)]mod transport_routing_tests {
 use super::*;
 #[test]fn hit_positions_match_authored_transport_pose_across_layouts(){
  for (width,height) in [(960.,600.),(1280.,720.),(1920.,1200.)] {for scale in [1.,0.5]{for swap in [false,true]{
   let mut state=State::default();state.motion.set_all_open(true);state.motion.advance(1.);state.canvas_scale=scale;state.swap_horizontal=swap;
   let view=Viewport{width,height,canvas_scale:scale};let options=state.origami_control.mode.options(false,swap);
   let surface=crate::workstation::panel_layout::resolved_surface(view,&state.motion.snapshot(),options,0).unwrap();
   let scale=(surface.size[0]*0.88/0.205).min(surface.size[1]*0.80/0.04);let mpp=1.3/height;
   for i in 0..4 {let p=[width*0.5+(surface.origin[0]+(i as f64-1.5)*0.055*scale)/mpp,height*0.5-surface.origin[1]/mpp];assert_eq!(transport_hit(&state,[width,height],p),Some(i));}
  }}}
 }
}

#[cfg(test)] mod wearable_daw_tests {
 use super::*;
 #[test] fn ar_always_uses_frozen_view_while_vr_tracks_the_player_and_allows_other_backdrops(){
  let frozen=json!({"position":[1.,2.,3.],"forward":[0.,0.,1.]});let live=json!({"position":[8.,9.,10.],"forward":[1.,0.,0.]});
  for passthrough in [false,true]{for cameras in [false,true]{let ar=wearable_player_view(Some("ar"),&frozen,&live,passthrough,cameras,2.).unwrap();assert_eq!(ar["position"],frozen["position"]);assert_eq!(ar["forward"],frozen["forward"]);assert_eq!(ar["aspect"],2.);}}
  assert_eq!(wearable_player_view(Some("vr"),&frozen,&live,true,false,1.6).unwrap()["position"],live["position"]);
  assert!(wearable_player_view(Some("vr"),&frozen,&live,false,false,1.6).is_none());
  assert!(wearable_player_view(Some("vr"),&frozen,&live,true,true,1.6).is_none());
  assert!(wearable_player_view(None,&frozen,&live,true,false,1.6).is_none());
 }
}

#[cfg(test)] mod noise_canceling_tests {
    use super::*;
    #[test] fn cancellation_requires_an_open_unparked_daw() {
        let mut state=State::default();
        assert!(!state.noise_canceling_active());
        state.visual=Some(json!({"entity":99}));
        assert!(state.noise_canceling_active());
        state.track_io.noise_canceling_off=true;
        assert!(!state.noise_canceling_active());
        state.track_io.noise_canceling_off=false;
        state.parked=true;
        assert!(!state.noise_canceling_active());
    }
}

fn photo_panel_open(edge:&str)->bool {
    match std::env::var("WORMWOOD_PHOTO_PANELS").as_deref().unwrap_or("all") {
        "closed"=>false,"minimal"=>edge=="bottom","sides"=>edge=="left"||edge=="right",_=>true,
    }
}

// Explicit session-host entry: no graphics preparation, world or UI loop.
#[cfg(target_os="macos")]
#[path="SessionHost.rs"]
mod session_host;
#[cfg(target_os="macos")]
#[path="LiveSessionHost.rs"]
mod live_session_host;
#[cfg(target_os="macos")]
fn run_session_host(host:&mut Host,input:&Value)->Result<Value,String>{session_host::run(host,input)}
pub(crate) fn sleep_host(host:&mut Host)->Result<Value,String>{
    #[cfg(target_os="macos")] {session_host::sleep(host)}
    #[cfg(not(target_os="macos"))] {let _=host;Err("Sleep (Host) currently requires macOS".into())}
}
