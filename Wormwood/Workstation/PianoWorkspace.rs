//! A separate clip-clock instrument room. The arrangement's furniture never
//! participates in the piano roll's projection, drawing or input coordinates.
use super::{
    panel_layout::Viewport,
    piano_roll::{Editor, Input, Rect},
    piano_roll_scene, piano_tuning as tuning,
};
use serde_json::{Value, json};
#[derive(Default)]
pub(crate) struct Workspace {
    ink_pointer:Option<[f64;2]>,ink_fade:f64,
    pub active: bool,
    pub rhythm_request:bool,
    pub track: Option<String>,
    snapshot: Value,
    previous: Input,
    pub settings: Option<Value>,
    pub preview: Option<(String, u8, f64)>,
    pub notice: Option<String>,
    pub mix_preview: Value,
    pub spectrum_track: Option<String>,
    pub spectrum_kind: u8,
    pub sound_request: Option<Value>,
    pub pointer_consumed: bool,
    pub bar_actions: Vec<super::arrangement::Action>,
    bars: super::timeline_bars::Bars,
    playhead: Option<f64>,
    rate: f64,
    spectral_cache:std::cell::RefCell<Option<(Value,Value)>>,
}
pub(crate) fn outer(view: Viewport) -> Rect {
    Rect {
        left: 0.,
        top: 0.,
        width: view.width,
        height: view.height,
    }
}
pub(crate) fn field(rect: Rect) -> Rect {
    let key = keyboard_width(rect);
    Rect {
        left: rect.left + key + 18.,
        top: rect.top + toolbar_height(rect) + super::timeline_bars::HEADER_HEIGHT + 18.,
        width: (rect.width - key - 42.).max(0.),
        height: (rect.height - toolbar_height(rect) - super::timeline_bars::HEADER_HEIGHT - 46.).max(0.),
    }
}
fn keyboard_width(rect: Rect) -> f64 {
    (rect.width * 0.14).clamp(88., 156.)
}
// The experimental performance game remains implemented but has no menu entry.
// Stable action IDs shared by the toolbar and pointer hit tests.
const MIDI_ACTIONS: &[usize] = &[0,1,2,9,10,3,4,5,6,7,8,16,17,20,21];
// Ascending durations in clip-local quarter notes. Interleave straight and
// triplet divisions without changing the existing minimum/maximum grid size.
const MIDI_SNAP_STEPS: &[(f64, &str)] = &[
    (1./64., "1/256"), (1./48., "1/128T"), (1./32., "1/128"),
    (1./24., "1/64T"), (1./16., "1/64"), (1./12., "1/32T"),
    (1./8., "1/32"), (1./6., "1/16T"), (1./4., "1/16"),
    (1./3., "1/8T"), (1./2., "1/8"), (2./3., "1/4T"),
    (1., "1/4"), (4./3., "1/2T"), (2., "1/2"),
    (8./3., "1/1T"), (4., "1/1"),
];
fn midi_snap_step(current:f64,direction:i32)->f64 {
    if direction>0 {
        MIDI_SNAP_STEPS.iter().find(|&&(step,_)|step>current+1e-9).unwrap_or(MIDI_SNAP_STEPS.last().unwrap()).0
    }else{
        MIDI_SNAP_STEPS.iter().rev().find(|&&(step,_)|step<current-1e-9).unwrap_or(&MIDI_SNAP_STEPS[0]).0
    }
}
fn midi_snap_label(step:f64)->String {
    MIDI_SNAP_STEPS.iter().find(|&&(value,_)|(value-step).abs()<1e-9)
        .map_or_else(||format!("{step:.3} q"),|&(_,label)|label.into())
}
pub(crate) const CONTROL_COUNT: usize = MIDI_ACTIONS.len();
pub(crate) fn toolbar_action(cc: bool, index: usize) -> usize {
    if cc { return if index == 4 { 17 } else { index }; }
    MIDI_ACTIONS.get(index).copied().unwrap_or(index)
}
pub(crate) fn control_cell_width(rect:Rect)->f64 { (rect.width/CONTROL_COUNT as f64).min(100.) }
pub(crate) fn toolbar_height(_rect:Rect)->f64 { 98. }
pub(crate) fn control_rect(rect:Rect,i:usize)->Rect {
    let cell=control_cell_width(rect);let side=44f64.min((cell-6.).max(1.));
    let start=rect.left+(rect.width-cell*CONTROL_COUNT as f64)*0.5;
    Rect{left:start+i as f64*cell+(cell-side)*0.5,top:rect.top+38.,width:side,height:side}
}
fn bar_canvas(rect:Rect)->Rect {let top=rect.top+toolbar_height(rect);Rect{top,height:(rect.height-(top-rect.top)).max(0.),..rect}}
impl Workspace {
    pub fn sync(&mut self, snapshot: &Value, preferred: Option<&str>) {
        // Keep the document note budget, including scheduled pattern notes.
        // Waveforms, plugin state and rack sample data do not belong in the editor.
        self.snapshot = json!({"revision":snapshot["revision"],"tracks":snapshot["tracks"],
            "clips":snapshot["clips"],"drum_rack":{"instances":snapshot["drum_rack"]["instances"]}});
        if let Some(clips)=self.snapshot["clips"].as_array_mut() {
            for clip in clips { if clip["kind"]=="cc" { if let Ok(view)=super::piano_roll::cc_projection(clip) { *clip=view; } } }
        }
        if self.spectrum_track.as_ref().is_some_and(|id|!snapshot["tracks"].as_array().into_iter().flatten().any(|t|t["id"]==*id&&t["kind"]!="cc" && t["kind"]!="cc3d")){self.spectrum_track=None;}

        let tracks: Vec<_> = snapshot["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["kind"] == "midi" || t["kind"] == "cc")
            .filter_map(|t| t["id"].as_str())
            .collect();
        if !tracks.iter().any(|id| Some(*id) == self.track.as_deref()) {
            self.track = preferred
                .filter(|id| tracks.contains(id))
                .or_else(|| tracks.first().copied())
                .map(str::to_owned);
        }
    }
    pub fn focus_clip(&mut self, snapshot: &Value, id: &str) {
        if let Some(c) = snapshot["clips"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["id"] == id)
        {
            self.track = c["track"].as_str().map(str::to_owned);
        }
        self.active = true;
        self.sync(snapshot, None);
    }
    fn clips(&self) -> impl Iterator<Item = &Value> {
        self.snapshot["clips"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["kind"] == "midi" && c["track"].as_str() == self.track.as_deref()
                && !c["id"].as_str().is_some_and(|id|self.snapshot["drum_rack"]["instances"][id].is_u64()))
    }
    fn clip(&self, editor: &Editor) -> Option<&Value> {
        let id = editor.status()["clip_id"].clone();
        self.clips().find(|c| c["id"] == id)
    }
    pub fn selected_id(&self, editor: &Editor) -> Option<String> {
        self.clip(editor)?["id"].as_str().map(str::to_owned)
    }
    pub fn edit_rect(&self, _: &Editor, rect: Rect) -> Rect {
        field(rect)
    }
    pub fn update(
        &mut self,
        input: &mut Input,
        rect: Rect,
        editor: &mut Editor,
        dt: f64,
    ) -> Result<bool, String> {
        let old = std::mem::replace(&mut self.previous, input.clone());
        self.preview = None;
        self.pointer_consumed=false;
        let body=field(rect);let pointer=input.pointer.filter(|p|piano_roll_scene::contains(body,*p));
        let moving=pointer.zip(self.ink_pointer).is_some_and(|(a,b)|(a[0]-b[0]).hypot(a[1]-b[1])>0.5);
        let previous_fade=self.ink_fade;self.ink_fade=if moving{1.}else{self.ink_fade*(-dt.max(0.)*5.).exp()};self.ink_pointer=pointer;
        let ink_button=ink_button(rect);
        if input.left&&!old.left&&input.pointer.is_some_and(|p|piano_roll_scene::contains(ink_button,p)){
            if let Err(e)=super::localization::set_ink_grid(!super::localization::config().ink_grid){self.notice=Some(e);}self.pointer_consumed=true;*input=Input::default();return Ok(true);
        }
        let mut changed = (previous_fade>0.005||moving)&&super::localization::config().ink_grid;
        if !editor.is_open() {
            if let Some(id) = self
                .clips()
                .next()
                .and_then(|c| c["id"].as_str())
                .map(str::to_owned)
            {
                editor.open(&self.snapshot, &id)?;
                changed = true;
            }
        }
        if input.command {
            let delta = i32::from(input.arrows[3] && !old.arrows[3])
                - i32::from(input.arrows[2] && !old.arrows[2]);
            if delta != 0 && editor.status()["gesture_active"] != true {
                let tracks: Vec<String> = self.snapshot["tracks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| t["kind"] == "midi" || t["kind"] == "cc")
                    .filter_map(|t| t["id"].as_str().map(str::to_owned))
                    .collect();
                if !tracks.is_empty() {
                    let i = tracks
                        .iter()
                        .position(|t| Some(t) == self.track.as_ref())
                        .unwrap_or(0);
                    let next = (i as i32 + delta).clamp(0, tracks.len() as i32 - 1) as usize;
                    self.track = Some(tracks[next].clone());
                    if let Some(id) = self
                        .clips()
                        .next()
                        .and_then(|c| c["id"].as_str())
                        .map(str::to_owned)
                    {
                        editor.open(&self.snapshot, &id)?;
                    } else {
                        editor.close();
                    }
                    changed = true;
                }
            }
            input.arrows[2] = false;
            input.arrows[3] = false;
        }
        let body = field(rect);
        if editor.status()["gesture_active"]!=true {
            let clock=editor.viewport();let clip=self.clip(editor);
            let bpm=clip.and_then(|c|c["bpm"].as_f64()).unwrap_or(120.);
            let origin=clip.and_then(|c|c["start_seconds"].as_f64()).unwrap_or(0.);
            if input.loop_range_pressed && !editor.is_cc() {
                if let Some(c)=clip {
                    let (a,b)=editor.selected_range().map(|(a,b)|(origin+a*60./bpm,origin+b*60./bpm))
                        .unwrap_or((origin,origin+c["length_quarters"].as_f64().unwrap_or(0.)*60./bpm));
                    let range=self.bars.range;
                    let tick=1./self.rate.max(1.);
                    if range.enabled && (range.start-a).abs()<tick && (range.end-b).abs()<tick {
                        self.bars.range.enabled=false;
                    } else if !self.bars.select_loop(a,b) {return Ok(changed);}
                    self.bar_actions.push(super::arrangement::Action::SetLoop(self.bars.range));
                    return Ok(true);
                }
            }
            let mut start=origin+clock.first_quarter*60./bpm;let mut span=clock.quarters_per_width*60./bpm;
            let clips=self.snapshot["clips"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let seconds_per_point=span/body.width.max(1.);
            let extent=self.clip(editor).map(|c|super::clip_overview::extent(std::slice::from_ref(c),false)).unwrap_or([origin,origin+span]);
            self.bars.set_clip_overview_range(extent[0].min(start),extent[1].max(start+span));
            let update=self.bars.update(input,input.left&&!old.left,bar_canvas(rect),body,&mut start,&mut span,self.playhead,self.rate.max(48000.),dt,rect.height,|t|super::meter_track::snap(clips,t,seconds_per_point,None));
            if update.consumed {
                self.pointer_consumed=true;
                editor.set_workspace_time((start-origin)*bpm/60.,span*bpm/60.);
                if let Some(t)=update.seek{self.bar_actions.push(super::arrangement::Action::Seek(t));}
                if update.loop_changed{self.bar_actions.push(super::arrangement::Action::SetLoop(self.bars.range));}
                if let Some(request)=update.rebase{self.bars.rebased(request.shift,request.range);self.bar_actions.push(super::arrangement::Action::Rebase{request,revision:self.snapshot["revision"].as_u64().unwrap_or(0)});}
                *input=Input::default();return Ok(true);
            }
        }
        if let Some(p) = input.pointer {
            if p[1] >= rect.top
                && p[1] < rect.top + toolbar_height(rect)
                && editor.status()["gesture_active"] != true
            {
                let button = (0..if editor.is_cc(){5}else{CONTROL_COUNT}).find(|&i|piano_roll_scene::contains(control_rect(rect,i),p)).map(|i|toolbar_action(editor.is_cc(),i));
                let pressed = input.left && !old.left;
                let wheel = input.wheel[1];
                if let Some(button)=button.filter(|_|pressed || wheel != 0.) {
                    let direction = if input.shift || wheel < 0. { -1 } else { 1 };
                    if editor.is_cc() && (4..17).contains(&button) {
                        // CC uses a fixed seconds clock and MIDI value rows.
                    } else if button==9 || button==10 {
                        if pressed { editor.select_tool(button==10); }
                    } else if button>=14 {
                        match button {
                            18=>self.rhythm_request=true,
                            20=>input.quantize_selection=pressed,
                            21=>{
                                let delta=if pressed { 10 } else { 5 };
                                let next=i32::from(editor.quantize_percent)+direction*delta;
                                editor.quantize_percent=if pressed && next>100 {10} else {next.clamp(0,100) as u8};
                            },
                            14=>{let tracks:Vec<_>=std::iter::once(None).chain(self.snapshot["tracks"].as_array().into_iter().flatten().filter(|t|t["kind"]!="cc" && t["kind"]!="cc3d").filter_map(|t|t["id"].as_str().map(|id|Some(id.to_owned())))).collect();let i=tracks.iter().position(|t|*t==self.spectrum_track).unwrap_or(0);self.spectrum_track=tracks[(i as i32+direction).rem_euclid(tracks.len()as i32)as usize].clone();},
                            15=>self.spectrum_kind=(self.spectrum_kind as i32+direction).rem_euclid(3)as u8,
                            16=>{if let Some(id)=&self.track{let muted=self.snapshot["tracks"].as_array().into_iter().flatten().find(|t|t["id"]==*id).is_some_and(|t|t["default_sound_muted"]==true);self.sound_request=Some(json!({"id":id,"default_sound_muted":!muted}));}},
                            17=>{self.bars.range.enabled=!self.bars.range.enabled;self.bar_actions.push(super::arrangement::Action::SetLoop(self.bars.range));},
                            _=>{}
                        }
                    } else { match button {
                        0 => {
                            if pressed {
                                self.active = false;
                            }
                        }
                        1 => {
                            input.draw = pressed;
                        }
                        2 => {
                            input.paint = pressed;
                        }
                        3 => {
                            if pressed {
                                input.snap_toggle = true;
                            } else {
                                let value = if editor.is_cc() {
                                    let current = editor.status()["snap_quarters"].as_f64().unwrap_or(0.25);
                                    (current * if direction > 0 { 2. } else { 0.5 }).clamp(1. / 64., 4.)
                                } else {
                                    midi_snap_step(editor.remembered_snap_quarters(),direction)
                                };
                                editor.set_snap_quarters(Some(value))?;
                            }
                        }
                        _ => {
                            if let Some(c) = self.clip(editor) {
                                let mut bpm = c["bpm"].as_f64().unwrap_or(120.);
                                let mut edo = tuning::edo(&c["edo"])?;
                                let mut n = c["meter"]["numerator"].as_u64().unwrap_or(4);
                                let mut d = c["meter"]["denominator"].as_u64().unwrap_or(4);
                                let mut scale = c["scale"].as_u64().unwrap_or(0) as u8;
                                let mut root = c["root"].as_u64().unwrap_or(0) as u8;
                                match button {
                                    4 => {
                                        bpm = (bpm
                                            + f64::from(direction)
                                                * if input.alt { 0.1 } else { 1. })
                                        .clamp(1., 1000.)
                                    }
                                    5 => {
                                        if input.alt {
                                            let choices = [1, 2, 4, 8, 16, 32];
                                            let i =
                                                choices.iter().position(|x| *x == d).unwrap_or(2);
                                            d = choices
                                                [(i as i32 + direction).rem_euclid(6) as usize];
                                        } else {
                                            n = (n as i32 + direction).clamp(1, 32) as u64;
                                        }
                                    }
                                    6 => {
                                        if wheel != 0. {
                                            edo =
                                                (i32::from(edo) + direction).clamp(1, 4096) as u16;
                                        } else {
                                            let i = tuning::PRESETS
                                                .iter()
                                                .position(|v| *v == edo)
                                                .unwrap_or(2);
                                            edo = tuning::PRESETS
                                                [(i as i32 + direction).rem_euclid(10) as usize];
                                        }
                                    }
                                    7 => {
                                        if edo == 12 {
                                            scale =
                                                (i32::from(scale) + direction).rem_euclid(7) as u8;
                                        }
                                    }
                                    8 => root = (i32::from(root) + direction).rem_euclid(12) as u8,
                                    _ => {}
                                }
                                match editor.settings_request(bpm, edo, n, d, scale, root) {
                                    Ok(request) => {
                                        self.settings = Some(request);
                                        self.notice = None;
                                    }
                                    Err(error) => self.notice = Some(error),
                                }
                            }
                        }
                    } }
                    changed = true;
                }
                input.left = false;
                input.right = false;
                input.wheel = [0.; 2];
                input.pointer = None;
            } else if p[0] < body.left
                && p[1] >= body.top
                && p[1] < body.top + body.height
                && editor.status()["gesture_active"] != true
            {
                if input.left {
                    if let Some(c) = self.clip(editor) {
                        let position = editor.viewport().physical_at(p, body);
                        let black_region = p[0]
                            <= 10.
                                + (keyboard_width(rect) - 12.)
                                    * super::piano_key_layout::BLACK_LENGTH;
                        if let Some(key) = super::piano_key_layout::hit(position, black_region).filter(|_|!editor.is_cc()) {
                            self.preview =
                                Some((c["track"].as_str().unwrap_or("").into(), key, 0.8));
                        }
                    }
                }
                input.pitch_ruler = true;
                input.left = false;
                input.right = false;
            } else if !piano_roll_scene::contains(body, p)
                && editor.status()["gesture_active"] != true
            {
                input.left = false;
                input.right = false;
            }
        }
        Ok(changed)
    }
    pub fn ink_surface(&self,editor:&Editor,rect:Rect,view:Viewport)->Value{
        if !self.active{return Value::Null;}let enabled=super::localization::config().ink_grid;let b=ink_button(rect);let body=field(rect);let mut faces=Vec::new();
        if enabled&&body.width>1.&&body.height>1.&&self.ink_fade>0.005{if let Some(mouse)=self.ink_pointer{
            let clock=editor.viewport();let snap=editor.status()["snap_quarters"].as_f64().unwrap_or(0.25);let step=snap*(6./(body.width*snap/clock.quarters_per_width)).ceil().max(1.);
            let lo=clock.first_quarter+((mouse[0]-135.-body.left)/body.width)*clock.quarters_per_width;
            let hi=clock.first_quarter+((mouse[0]+135.-body.left)/body.width)*clock.quarters_per_width;
            for n in ((lo/step).floor()as i64)..=((hi/step).ceil()as i64){let x=body.left+(n as f64*step-clock.first_quarter)/clock.quarters_per_width*body.width;
                for j in -14..14{let y=mouse[1]+j as f64*10.;ink_face(&mut faces,body,mouse,[x,y,0.8,10.],self.ink_fade);}}
            for pitch in 0..=127{let y=clock.project(clock.first_quarter,pitch as f64,body)[1];if (y-mouse[1]).abs()>135.{continue;}for j in -14..14{let x=mouse[0]+j as f64*10.;ink_face(&mut faces,body,mouse,[x,y,10.,0.8],self.ink_fade);}}
        }}
        if let Some([x,y,w,h])=editor.marquee(body) {
            faces.push(json!({"rect":[x,y,w,h],"color":[108,216,255],"alpha":0.16,"radius":0.}));
            for edge in [[x,y,w,1.],[x,y+h-1.,w,1.],[x,y,1.,h],[x+w-1.,y,1.,h]] {
                faces.push(json!({"rect":edge,"color":[170,235,255],"alpha":0.9,"radius":0.}));
            }
        }
        faces.push(json!({"rect":[b.left,b.top,b.width,b.height],"color":[35,62,75],"alpha":0.65,"radius":5.}));let label=if enabled{"Ink grid: On"}else{"Ink grid: Off"};
        json!({"clip":[0.,0.,view.width,view.height],"faces":faces,"labels":[{"rect":[b.left,b.top,b.width,b.height],"text":label,"size":12.,"color":[235,248,255],"center":true}],"accessibility":[super::localization::button("piano-ink-grid",label,[b.left,b.top,b.width,b.height])]})
    }
    pub fn presentation(&self, editor: &Editor, rect: Rect, view: Viewport) -> Value {
        if !self.active {
            return Value::Null;
        }
        piano_roll_scene::presentation(editor, field(rect), view)
    }
    pub fn sync_transport(&mut self,t:&Value) {
        self.rate=t["sample_rate"].as_f64().filter(|r|*r>0.).unwrap_or(48000.);
        self.playhead=t["position_frame"].as_f64().map(|f|f/self.rate);
        if !self.bars.active(){if let(Some(a),Some(b))=(t["loop_start_frame"].as_f64(),t["loop_end_frame"].as_f64()){self.bars.range=super::timeline_bars::LoopRange{start:a/self.rate,end:b/self.rate,enabled:t["loop_enabled"]==true};}}
    }
    pub fn spectrum_request(&self)->Value {json!({"track":self.spectrum_track,"kind":(["audio","midi","both"][self.spectrum_kind as usize])})}
    pub fn spectrum_window_request(&self, editor: &Editor) -> Value {
        let mut request = self.spectrum_request();
        if let Some(clip) = self.clip(editor) {
            let clock = editor.viewport();
            let spq = 60. / clip["bpm"].as_f64().unwrap_or(120.);
            let origin = clip["start_seconds"].as_f64().unwrap_or(0.);
            let start = (origin + clock.first_quarter * spq).max(0.);
            let end = origin + (clock.first_quarter + clock.quarters_per_width) * spq;
            if end > start {
                request["start_seconds"] = json!(start);
                request["end_seconds"] = json!(end);
            }
        }
        request
    }
    pub fn timeline(&self, editor: &Editor, rect: Rect) -> Value {
        if !self.active{return Value::Null;}
        let body=field(rect);let clock=editor.viewport();let c=self.clip(editor);let bpm=c.and_then(|c|c["bpm"].as_f64()).unwrap_or(120.);let origin=c.and_then(|c|c["start_seconds"].as_f64()).unwrap_or(0.);
        let start=origin+clock.first_quarter*60./bpm;let span=clock.quarters_per_width*60./bpm;
        let mut bars=self.bars.clone();let extent=c.map(|c|super::clip_overview::extent(std::slice::from_ref(c),false)).unwrap_or([origin,origin+span]);
        bars.set_clip_overview_range(extent[0].min(start),extent[1].max(start+span));
        let g=bars.geometry(bar_canvas(rect),body,start,span,self.playhead);let arr=|r:Rect|[r.left,r.top,r.width,r.height];
        json!({"canvas":{"left":rect.left,"top":rect.top,"width":rect.width,"height":rect.height},"bar_body":arr(body),"tracks":[],"clips":[],"scroll_tracks":0,"start_seconds":start,"seconds_per_width":span,"timeline_bars":{"zoom":arr(g.zoom),"overview":arr(g.overview),"overview_window":arr(g.overview_window),"view_start_seconds":start,"view_span_seconds":span,"overview_start_seconds":g.overview_start,"overview_end_seconds":g.overview_end,"loop":arr(g.loop_face),"playhead_handle":g.playhead.map(arr),"loop_start_seconds":self.bars.range.start,"loop_end_seconds":self.bars.range.end,"loop_enabled":self.bars.range.enabled}})
    }
    pub(crate) fn overview_surface(&self,editor:&Editor,rect:Rect)->Value {
        let t=self.timeline(editor,rect);
        super::clip_overview::surface(&t["timeline_bars"],self.clip(editor).map(std::slice::from_ref).unwrap_or(&[]),&[])
    }
    fn spectral(&self, clip:Option<&Value>, clock:super::piano_roll::Viewport)->Value {
        if self.mix_preview["revision"]!=self.snapshot["revision"] {return Value::Null;}
        let key=json!([self.mix_preview["generation"],self.mix_preview["phase"],clip.map(|c|(&c["id"],&c["start_seconds"],&c["bpm"],&c["edo"])),clock.first_quarter,clock.quarters_per_width,clock.lowest_pitch,clock.pitches_per_height]);
        let mut cache=self.spectral_cache.borrow_mut();
        if let Some((old,value))=cache.as_ref(){if *old==key{return value.clone();}}
        let value=super::mix_preview::project(&self.mix_preview,clip,clock);*cache=Some((key,value.clone()));value
    }
    pub fn scene(&self, editor: &Editor, rect: Rect) -> Value {
        if !self.active {
            return Value::Null;
        }
        let c = self.clip(editor);
        let status = editor.status();
        let body = field(rect);
        let clock = editor.viewport();
        let edo = c.map_or(12, |c| c["edo"].as_u64().unwrap_or(12));
        let scale = c.map_or(0, |c| c["scale"].as_u64().unwrap_or(0));
        let root = c.map_or(0, |c| c["root"].as_u64().unwrap_or(0));
        let bpm = c.map_or(120., |c| c["bpm"].as_f64().unwrap_or(120.));
        let n = c.map_or(4, |c| c["meter"]["numerator"].as_u64().unwrap_or(4));
        let d = c.map_or(4, |c| c["meter"]["denominator"].as_u64().unwrap_or(4));
        let names = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        let snap = status["snap_quarters"].as_f64().map_or("FREE".into(), |s| {
            if !editor.is_cc() {
                format!("SNAP {}", midi_snap_label(s))
            } else if s >= 1. {
                format!("SNAP {s}")
            } else {
                format!("SNAP 1/{}", (1. / s).round())
            }
        });
        let mut labels = vec![
            "< TIMELINE".into(),
            "DRAW".into(),
            "PAINT".into(),
            snap,
            format!("{bpm:0.1} BPM"),
            format!("{n}/{d}"),
            format!("{edo} EDO"),
            if edo == 12 {
                tuning::SCALES[scale as usize].into()
            } else {
                "MICROTONE".into()
            },
            format!("ROOT {}", names[root as usize]),
        ];
        labels.extend(["SELECT".into(),"SLICE".into(),String::new(),String::new(),String::new()]);
        if editor.is_cc() {
            for i in 4..14 { labels[i]="—".into(); }
            labels[4]="SECONDS".into(); labels[6]="CC 0–127".into();
            labels[7]="0–100%".into(); labels[8]="PITCH / 127".into();
            if let Some((pitch,value))=editor.selected_cc_value() {
                labels[8]=format!("{pitch} = {:.2}%",value*100.);
            }
        }
        let source=self.spectrum_track.as_ref().and_then(|id|self.snapshot["tracks"].as_array().into_iter().flatten().find(|t|t["id"]==*id)).and_then(|t|t["name"].as_str()).unwrap_or("MIX BUS");
        let muted=self.snapshot["tracks"].as_array().into_iter().flatten().find(|t|t["id"].as_str()==self.track.as_deref()).is_some_and(|t|t["default_sound_muted"]==true);
        labels.extend([source.into(),["AUDIO","MIDI","BOTH"][self.spectrum_kind as usize].into(),if muted{"SILENT".into()}else{"ON".into()},if self.bars.range.enabled{"ON".into()}else{"OFF".into()}]);
        if editor.is_cc() { for i in 14..17 { labels[i]="—".into(); } }
        let title = c
            .and_then(|c| c["id"].as_str())
            .unwrap_or("Select a MIDI clip");
        let title = if editor.is_cc() { format!("CC VALUES - {title}") } else { title.to_owned() };
        labels.push("PLAY".into());
        let grid = status["snap_quarters"].as_f64().unwrap_or(0.25);
        labels.extend([String::new(),midi_snap_label(grid),format!("{}%",editor.quantize_percent)]);
        let headings=if editor.is_cc(){["VIEW","POINT","POINT","GRID","TIME","","VALUE","RANGE","PITCH","","","","","","","","","LOOP","","","",""]}else{["VIEW","TOOL","TOOL","GRID","TEMPO","METER","TUNING","SCALE","KEY","TOOL","TOOL","","","","SPECTRUM SOURCE","SPECTRUM TYPE","DEFAULT SOUND","LOOP","PERFORM","NOTES","QUANTIZE","STRENGTH"]};
        let (labels,headings)=if editor.is_cc(){(vec!["< TIMELINE".to_owned(),"POINT".into(),"DRAW CURVE".into(),labels[3].clone(),labels[17].clone()],vec!["AUTOMATION","EDIT","EDIT","SNAP","LOOP"])}else{(MIDI_ACTIONS.iter().map(|&i| labels[i].clone()).collect::<Vec<_>>(),MIDI_ACTIONS.iter().map(|&i| headings[i]).collect::<Vec<_>>())};
        let mut packet=json!({"cc_editor":editor.is_cc(),"spectral_grid":if !super::SPECTRAL_EDITING || editor.is_cc(){Value::Null}else{self.spectral(c,clock)},"active":true,"canvas":[rect.left,rect.top,rect.width,rect.height],"field":[body.left,body.top,body.width,body.height],"keyboard_width":keyboard_width(rect),"lowest_pitch":clock.lowest_pitch,"pitches_per_height":clock.pitches_per_height,"first_quarter":clock.first_quarter,"quarters_per_width":clock.quarters_per_width,"edo":edo,"scale":scale,"root":root,"preview_key":self.preview.as_ref().map(|p|p.1),"labels":labels,"control_rects":(0..if editor.is_cc(){5}else{CONTROL_COUNT}).map(|i|{let r=control_rect(rect,i);[r.left,r.top,r.width,r.height]}).collect::<Vec<_>>(),"control_headings":headings,"title":title,"notice":self.notice.as_deref().map(str::to_owned).or_else(||if !super::SPECTRAL_EDITING {None}else{match self.mix_preview["phase"].as_str(){Some("rendering"|"preparing")=>Some("Updating mix spectrum…".into()),Some("failed")=>Some(format!("Mix preview: {}",self.mix_preview["error"].as_str().unwrap_or("render unavailable"))),_=>None}}),"mode":status["mode"],"bpm":bpm,"meter":[n,d]});
        if editor.is_cc(){packet["automation_curve"]=super::automation_workspace::curve(editor,body);}
        packet
    }
    pub fn caption(&self) -> String {
        if self.clips().any(|c|c["cc_editor"]==true) {
            "Mirror — Automation | Pitch reference keyboard | Escape / Tab: timeline".into()
        } else { "Mirror — Piano roll | Each clip has its own clock | Escape / Tab: timeline".into() }
    }
    pub fn status(&self) -> Value {
        json!({"active":self.active,"track":self.track,"separate_scene":true,"clips":self.clips().map(|c|c["id"].clone()).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn piano_independent_of_patterns_on_the_same_track(){
        let mut doc=fixture();
        let mut pattern=doc["clips"][0].clone();pattern["id"]=json!("bank");
        doc["clips"].as_array_mut().unwrap().insert(0,pattern);
        doc["drum_rack"]=json!({"instances":{"bank":0}});
        let mut room=Workspace::default();room.sync(&doc,None);
        assert_eq!(room.clips().map(|c|c["id"].as_str().unwrap()).collect::<Vec<_>>(),vec!["solo"]);
        let mut editor=Editor::default();
        assert!(editor.open(&doc,"bank").is_err());
        editor.open(&doc,"solo").unwrap();
    }
    fn fixture() -> Value {
        json!({"revision":1,"tracks":[{"id":"keys","kind":"midi"}],"clips":[{"id":"solo","track":"keys","kind":"midi","start_seconds":7.,"bpm":93.,"length_quarters":8.,"meter":{"numerator":7,"denominator":8},"notes":[{"id":"n","quarter":1.,"length_quarters":1.,"pitch":61,"velocity":0.8}]}]})
    }
    #[test]
    fn midi_snap_scroll_interleaves_triplets_and_labels_quantize() {
        let doc=fixture();
        let mut editor=Editor::default();
        editor.open(&doc,"solo").unwrap();
        let mut room=Workspace::default();
        room.focus_clip(&doc,"solo");
        let rect=outer(Viewport{width:960.,height:600.,canvas_scale:1.});
        let i=MIDI_ACTIONS.iter().position(|&action|action==3).unwrap();
        let b=control_rect(rect,i);
        let p=Some([b.left+b.width/2.,b.top+b.height/2.]);
        for (wheel,quarter,label) in [(1.,1./3.,"1/8T"),(1.,0.5,"1/8"),(1.,2./3.,"1/4T"),(-1.,0.5,"1/8"),(-1.,1./3.,"1/8T"),(-1.,0.25,"1/16"),(-1.,1./6.,"1/16T")] {
            let mut input=Input{pointer:p,wheel:[0.,wheel],..Default::default()};
            room.update(&mut input,rect,&mut editor,0.016).unwrap();
            assert!((editor.status()["snap_quarters"].as_f64().unwrap()-quarter).abs()<1e-9);
            let scene=room.scene(&editor,rect);
            assert_eq!(scene["labels"][i],format!("SNAP {label}"));
            assert_eq!(scene["labels"][MIDI_ACTIONS.iter().position(|&action|action==20).unwrap()],label);
        }
        assert_eq!(midi_snap_step(4.,1),4.);
        assert_eq!(midi_snap_step(1./64.,-1),1./64.);
    }
    #[test]
    fn piano_room_uses_full_window_and_local_clock_instead_of_a_tape_lane() {
        let doc = fixture();
        let mut editor = Editor::default();
        editor.open(&doc, "solo").unwrap();
        let mut room = Workspace::default();
        room.focus_clip(&doc, "solo");
        let view = Viewport {
            width: 960.,
            height: 600.,
            canvas_scale: 1.,
        };
        let rect = outer(view);
        let field = room.edit_rect(&editor, rect);
        assert!(field.height > 200.);
        assert!(field.left > 100.);
        assert!(room.timeline(&editor, rect)["timeline_bars"].is_object());
        let scene = room.scene(&editor, rect);
        assert_eq!(scene["bpm"], 93.);
        assert_eq!(scene["meter"], json!([7, 8]));
        assert!(scene["active"].as_bool().unwrap());
        assert_eq!(
            room.presentation(&editor, rect, view)["notes"][0]["pitch"],
            61
        );
    }
    #[test]
    fn edo_control_retunes_the_same_physical_keys_and_preserves_clip_clock() {
        let mut doc = fixture();
        let mut editor = Editor::default();
        editor.open(&doc, "solo").unwrap();
        let mut room = Workspace::default();
        room.focus_clip(&doc, "solo");
        let rect = Rect {
            left: 0.,
            top: 0.,
            width: 960.,
            height: 600.,
        };
        let mut input = Input {
            pointer: Some({let r=control_rect(rect,8);[r.left+10.,r.top+10.]}),
            left: true,
            ..Default::default()
        };
        room.update(&mut input, rect, &mut editor, 0.016).unwrap();
        let request = room.settings.take().unwrap();
        assert_eq!(request["edo"], 17);
        assert_eq!(request["bpm"], 93.);
        assert_eq!(request["start_seconds"], 7.);
        assert_eq!(request["meter"], json!({"numerator":7,"denominator":8}));
        let n = &request["notes"][0];
        let semitones = n["pitch"].as_f64().unwrap() + n["tuning_cents"].as_f64().unwrap() / 100.;
        assert!((semitones - (60. + 12. / 17.)).abs() < 1e-9);
        doc["revision"] = json!(2);
        doc["clips"][0] = request;
        editor.sync(&doc).unwrap();
        assert_eq!(editor.notes()[0].pitch, 61);
        assert!(!input.left);
    }
    #[test]
    fn keyboard_audition_never_creates_a_bubble() {
        let doc = fixture();
        let mut editor = Editor::default();
        editor.open(&doc, "solo").unwrap();
        let mut room = Workspace::default();
        room.focus_clip(&doc, "solo");
        let rect = Rect {
            left: 0.,
            top: 0.,
            width: 960.,
            height: 600.,
        };
        let body = field(rect);
        let p = editor.viewport().project(0., 60., body);
        let mut input = Input {
            pointer: Some([30., p[1]]),
            left: true,
            ..Default::default()
        };
        room.update(&mut input, rect, &mut editor, 0.016).unwrap();
        assert_eq!(room.preview.as_ref().unwrap().1, 60);
        assert!(!input.left);
        assert!(editor.update(&input, body, 0.1).unwrap().is_none());
        assert_eq!(editor.notes().len(), 1);
    }
}

#[cfg(test)] mod redesign_tests {
 use super::*;
 #[test] fn shared_bars_capture_pan_zoom_and_loop_without_note_input(){
  let doc=json!({"revision":1,"tracks":[{"id":"m","name":"Keys","kind":"midi"}],"clips":[{"id":"c","track":"m","kind":"midi","start_seconds":2.,"bpm":120.,"length_quarters":16.,"meter":{"numerator":4,"denominator":4},"notes":[]}]});
  let mut e=Editor::default();e.open(&doc,"c").unwrap();let mut w=Workspace::default();w.focus_clip(&doc,"c");let r=outer(Viewport{width:1280.,height:800.,canvas_scale:1.});
  assert_eq!(w.spectrum_request(),json!({"track":null,"kind":"audio"}));
  let window=w.spectrum_window_request(&e);let clock=e.viewport();
  assert_eq!(window["start_seconds"],2.+clock.first_quarter*0.5);
  assert_eq!(window["end_seconds"],2.+(clock.first_quarter+clock.quarters_per_width)*0.5);
  let t=w.timeline(&e,r);let z=&t["timeline_bars"]["overview_window"];let x=z[0].as_f64().unwrap()+z[2].as_f64().unwrap()-2.;let y=z[1].as_f64().unwrap()+20.;
  let mut press=Input{left:true,pointer:Some([x,y]),..Default::default()};w.update(&mut press,r,&mut e,0.016).unwrap();assert!(w.pointer_consumed);assert!(!press.left);
  let mut drag=Input{left:true,pointer:Some([x,y+60.]),..Default::default()};let before=e.viewport();w.update(&mut drag,r,&mut e,0.016).unwrap();assert!(w.pointer_consumed);assert_ne!(e.viewport().quarters_per_width,before.quarters_per_width);assert!(!drag.left);
  for width in [640.,960.,1920.] {let rect=outer(Viewport{width,height:800.,canvas_scale:1.});for i in 0..CONTROL_COUNT{let b=control_rect(rect,i);assert!(b.left>=0.&&b.left+b.width<=width);assert!(b.top+b.height<field(rect).top);assert!(b.width/b.height<5.);}}
 }
 #[test] fn hidden_spectrum_leaves_sound_and_loop_clickable(){
  let doc=json!({"revision":1,"tracks":[{"id":"a","name":"Audio","kind":"audio"},{"id":"m","name":"Keys","kind":"midi"}],"clips":[{"id":"c","track":"m","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":4.,"meter":{"numerator":4,"denominator":4},"notes":[]}]});let mut e=Editor::default();e.open(&doc,"c").unwrap();let mut w=Workspace::default();w.focus_clip(&doc,"c");let r=outer(Viewport{width:1280.,height:800.,canvas_scale:1.});
  let scene=w.scene(&e,r);
  assert!(scene["spectral_grid"].is_null());
  assert_eq!(scene["control_headings"][11],"DEFAULT SOUND");
  assert_eq!(scene["control_headings"][12],"LOOP");
  assert_eq!(scene["labels"].as_array().unwrap().len(),15);
  assert_eq!(scene["labels"][3],"SELECT");
  assert_eq!(scene["labels"][4],"SLICE");
  for i in [11,12]{let b=control_rect(r,i);let mut input=Input{pointer:Some([b.left+10.,b.top+10.]),left:true,..Default::default()};w.update(&mut input,r,&mut e,0.016).unwrap();w.update(&mut Input::default(),r,&mut e,0.016).unwrap();}
  assert_eq!(w.spectrum_request(),json!({"track":null,"kind":"audio"}));assert!(!w.bar_actions.is_empty());assert_eq!(w.sound_request.unwrap(),json!({"id":"m","default_sound_muted":true}));
 }
}

fn ink_button(rect:Rect)->Rect{let body=field(rect);Rect{left:(body.left+body.width-146.).max(body.left),top:body.top+5.,width:140_f64.min(body.width),height:24.}}
fn ink_face(faces:&mut Vec<Value>,body:Rect,mouse:[f64;2],mut r:[f64;4],fade:f64){let d=(r[0]-mouse[0]).hypot(r[1]-mouse[1]);let alpha=fade*(1.-d/135.).max(0.).powi(2)*0.45;if alpha<0.005{return;}let right=(r[0]+r[2]).min(body.left+body.width);let bottom=(r[1]+r[3]).min(body.top+body.height);r[0]=r[0].max(body.left);r[1]=r[1].max(body.top);r[2]=right-r[0];r[3]=bottom-r[1];if r[2]>0.&&r[3]>0.{faces.push(json!({"rect":r,"color":[190,235,248],"alpha":alpha,"radius":0.}));}}

#[cfg(test)]mod invisible_ink_tests{use super::*;#[test]fn reveal_is_local_fades_and_clips_without_changing_the_grid_clock(){let body=Rect{left:0.,top:0.,width:100.,height:100.};let mut faces=Vec::new();ink_face(&mut faces,body,[50.,50.],[50.,50.,1.,10.],1.);assert_eq!(faces.len(),1);let full=faces[0]["alpha"].as_f64().unwrap();faces.clear();ink_face(&mut faces,body,[50.,50.],[50.,50.,1.,10.],0.1);assert!(faces[0]["alpha"].as_f64().unwrap()<full);faces.clear();ink_face(&mut faces,body,[50.,50.],[500.,500.,1.,10.],1.);assert!(faces.is_empty());ink_face(&mut faces,body,[99.,50.],[99.,50.,10.,1.],1.);assert_eq!(faces[0]["rect"][2],1.);}}
