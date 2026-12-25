//! Layer-five-owned bridge. Applies real document edits and caches preview data.
//! Capture and warp ownership is explicit; unsupported actions report a notice
//! and remain in pending for the owning integration rather than pretending success.
use super::{
    bottom_panel::{self, Action, Page, Rect},
    bottom_panel_adapter,
};
use crate::host::Host;
use serde_json::{Value, json};
#[derive(Default)]
pub(crate) struct Runtime {
    pub controls: bottom_panel::State,
    pub packet: Value,
    pub notice: Option<String>,
    pub pending: Vec<Action>,
    pub recalled_clip:Option<String>,
    pub pad_track:Option<String>,
    pad_origin_clip:Option<String>,
    capture_status:Value,
    capture_poll:f64,
    capture_busy:bool,
    pub selected_bus:Option<String>,
    pub bus_menu: Option<String>,
    right_held: bool,
    delete_held:bool,
    delete_consumed:bool,
    undo_held:bool,
    redo_held:bool,
    preview_key: Option<(u64, String, u8, [u64;2], usize, String, u32)>,
    preview: Value,
    meters:super::mixer_meters::State,
}
impl Runtime {
    pub fn follow_pad(&mut self,track:Option<String>,selected_clip:Option<String>){self.pad_track=track;self.pad_origin_clip=selected_clip;}
    fn pad_context(&mut self,context:&mut bottom_panel::Context,snapshot:&Value,selected_clip:Option<&str>){
        if selected_clip!=self.pad_origin_clip.as_deref(){self.pad_track=None;}
        context.rack_channel=self.pad_track.as_ref().and_then(|t|snapshot["drum_rack"]["channels"].as_array().and_then(|pads|pads.iter().position(|p|p["track"]==t.as_str())).or_else(||t.strip_prefix("empty-pad:")?.parse().ok()));
        super::pad_sample_editor::apply(context,snapshot,self.pad_track.as_deref());
    }

    fn accept_capture_status(&mut self,status:Value){
        if let Some(error)=status["error"].as_str().or_else(||status["capture_error"].as_str()){self.notice=Some(error.into());}
        if let Some(notice)=status["notice"].as_str(){self.notice=Some(notice.into());}
        if status["completion"].is_object(){self.recalled_clip=status["completion"]["selected_clip"].as_str().map(str::to_owned);self.notice=status["completion"]["notice"].as_str().map(str::to_owned);}
        if self.capture_status.is_null(){
            if let Some(key)=status["sources"].as_array().into_iter().flatten().filter(|s|s["available"]==true).filter_map(|s|s["key"].as_str()).find(|k|k.starts_with("input:")){
                self.controls.capture_source=key.to_owned();self.capture_poll=1.;
            }
        }
        if status["sources"].is_array(){self.capture_busy=status["busy"]==true;self.capture_status=status.clone();self.controls.capture_status=status;}
        else if status["notice"].is_string(){self.capture_busy=true;self.controls.capture_status["busy"]=json!(true);}
    }

    pub(crate) fn cancel(&mut self, left: bool) {
        self.controls.cancel(left);
    }
    pub(crate) fn update(
        &mut self,
        host: &mut Host,
        raw: &Value,
        panel: Rect,
        selected_clip: Option<&str>,
        plugin_track: Option<&str>,
        dt: f64,
        blocked: bool,
        metering:Option<&Value>,
        selected_track:Option<&str>,
        _timeline_palette:&str,
        liquid_ink_color:u32,
    ) -> Result<(bool, bool), String> {
        self.recalled_clip=None;
        let keyboard_action=if super::retrospective_runtime::ENABLED {
            self.capture_poll+=dt;
            if self.capture_busy || ((self.controls.page==Page::Loopback || self.capture_status.is_null()) && self.capture_poll>=0.15 && !self.controls.consumes_pointer()) {
                self.capture_poll=0.;
                match host.invoke("EnvironmentAudioSystem.Retrospective",json!({"action":"listeners","selected":self.controls.capture_source,"columns":240})) {
                    Ok(status)=>self.accept_capture_status(status),Err(error)=>self.notice=Some(error)
                }
            }
            let undo=raw["undo"]==true;let redo=raw["redo"]==true;
            let keyboard_action=if self.controls.page==Page::Loopback&&!blocked {if undo&&!self.undo_held{Some("undo")}else if redo&&!self.redo_held{Some("redo")}else{None}}else{None};
            self.undo_held=undo;self.redo_held=redo;
            if let Some(action)=keyboard_action{match host.invoke("EnvironmentAudioSystem.Retrospective",json!({"action":action})){Ok(result)=>{self.recalled_clip=result["selected_clip"].as_str().map(str::to_owned);self.notice=None;},Err(error)=>self.notice=Some(error)}}
            keyboard_action
        }else{None};
        let before = self.packet.clone();
        let was_captured = self.controls.consumes_pointer();
        let input = bottom_panel_adapter::input(raw);
        host.invoke("WorkstationDataSystem.PumpWarp",Value::Null)?;
        let mut snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
        let delete=raw["delete"]==true;
        let deleting=!blocked&&self.controls.page==Page::Mixer&&delete&&!self.delete_held&&self.selected_bus.is_some();
        self.delete_held=delete;
        if !delete{self.delete_consumed=false;}
        if deleting{self.delete_consumed=true;}
        if deleting {let id=self.selected_bus.clone().unwrap();self.notice=host.invoke("WorkstationDataSystem.RemoveBus",json!({"document_revision":snapshot["revision"],"id":id})).err();snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;}
        if self.selected_bus.as_ref().is_some_and(|id|!snapshot["buses"].as_array().is_some_and(|a|a.iter().any(|b|b["id"]==*id))){self.selected_bus=None;}
        let mut context = bottom_panel_adapter::context(&snapshot, selected_clip, 0);
        self.pad_context(&mut context,&snapshot,selected_clip);
        context.selected_bus=self.selected_bus.clone();
        context.plugin_track_index = context
            .tracks
            .iter()
            .position(|t| Some(t.id.as_str()) == plugin_track)
            .unwrap_or_else(|| snapshot["buses"].as_array().into_iter().flatten().filter(|b|b["kind"]=="mix").position(|b|b["id"].as_str()==plugin_track).map_or(0,|i|context.tracks.len()+i));
        let mut actions = Vec::new();
        let right = raw["right"] == true;
        self.bus_menu = None;
        if right && !self.right_held && !blocked && !was_captured && input.focused
            && !input.cancelled && !input.left && self.controls.page == Page::Mixer {
            let layout = self.controls.layout(panel, &context);
            if let Some(control) = input.pointer.and_then(|p| layout.hit(p)) {
                use bottom_panel::ControlId;
                match &control.id {
                    ControlId::SelectBus(id) | ControlId::SelectTrack(id) |
                    ControlId::Fader(id) | ControlId::Mute(id)
                        if context.buses.iter().any(|b| b["id"] == *id) => {
                            self.bus_menu = Some(id.clone());
                            actions.push(Action::SelectBus(id.clone()));
                        }
                    _ => {}
                }
            }
        }
        self.right_held = right;
        if blocked {
            self.controls.cancel(input.left);
        } else {
            for event in raw["transport_pointer_events"].as_array().into_iter().flatten().take(16){
                let Some(point)=event["pointer"].as_array().and_then(|p|Some([p.first()?.as_f64()?,p.get(1)?.as_f64()?]))else{continue;};
                let mut edge=input.clone();edge.pointer=Some(point);edge.left=event["left"]==true;
                actions.extend(self.controls.update(&edge,panel,&context));
            }
            actions.extend(self.controls.update(&input, panel, &context));
        }
        let handled = (self.controls.page==Page::Loopback&&input.select_all) || (self.controls.page==Page::ClipEditor&&self.controls.editor_tab==bottom_panel::EditorTab::Warp&&(input.delete||input.select_all)) || self.delete_consumed || deleting || (delete&&self.selected_bus.is_some()&&self.controls.page==Page::Mixer) || keyboard_action.is_some() || was_captured || self.controls.consumes_pointer() || !actions.is_empty();
        self.pending.clear();
        for mut action in actions {
            if let Action::SelectEditorContext(next)=action{
                self.controls.editor_tab=bottom_panel::EditorTab::Waveform;
                self.follow_pad(next.map(|i|snapshot["drum_rack"]["channels"][i]["track"].as_str().map(str::to_owned).unwrap_or_else(||format!("empty-pad:{i}"))),selected_clip.map(str::to_owned));
                context=bottom_panel_adapter::context(&snapshot,selected_clip,context.plugin_track_index);
                self.pad_context(&mut context,&snapshot,selected_clip);self.controls.sync(&context);continue;
            }
            if matches!(action,Action::RackTool(_)){self.pending.push(action);continue;}
            if matches!(action,Action::PageChanged(Page::DrumRack)){super::panel_pages::activate(5);self.pending.push(action);continue;}
            if let Some(pad)=context.pad_sample.clone(){
                if let Action::ClipEdit{revision,hook,input,..}=&action{
                    if *hook=="WorkstationDataSystem.SetClipLoop"{
                        let request=super::pad_sample_editor::range_request(&pad,*revision,input["start_seconds"].as_f64().unwrap_or(0.),input["end_seconds"].as_f64().unwrap_or(pad.duration));
                        self.notice=host.invoke("WorkstationDataSystem.DrumRack",request).err();
                        snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                        super::pad_sample_editor::apply(&mut context,&snapshot,self.pad_track.as_deref());self.controls.sync(&context);self.controls.wave_loop=None;continue;
                    }
                    self.notice=Some("This operation applies to timeline clips, not pad samples".into());continue;
                }
            }

            if let Action::SelectTrack(id)=&action{if context.buses.iter().any(|b|b["id"]==*id&&b["kind"]=="channel"){action=Action::SelectBus(id.clone());}}
            if let Action::SelectTrack(_)=&action {self.selected_bus=None;self.pending.push(action);continue;}
            if let Action::SelectBus(id)=&action {self.selected_bus=Some(id.clone());self.notice=snapshot["buses"].as_array().into_iter().flatten().find(|b|b["id"]==*id).and_then(|b|b["name"].as_str()).map(|name|format!("{name} selected — Delete removes bus"));context.selected_bus=self.selected_bus.clone();self.pending.push(action);continue;}
            if let Action::EditorLoop{start,end}=&action {
                let status=host.invoke("EnvironmentAudioSystem.Status",Value::Null)?;
                if let Some(rate)=status["transport"]["sample_rate"].as_u64().filter(|r|*r>0){self.notice=host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"loop","enabled":true,"loop_start_frame":(start*rate as f64).round()as u64,"loop_end_frame":(end*rate as f64).round()as u64})).err();}else{self.notice=Some("Audio transport is not prepared".into());}continue;
            }
            if let Action::Capture(mut request)=action {
                if request["action"]=="recall_listener"{request["track"]=json!(selected_track);}
                match host.invoke("EnvironmentAudioSystem.Retrospective",request){
                    Ok(status)=>self.accept_capture_status(status),Err(error)=>self.notice=Some(error)
                }
                continue;
            }
            let capture_request=match &action {
                Action::RecallAudio{seconds}=>Some(json!({"action":"recall_audio","seconds":seconds,"track":selected_track})),
                Action::RecallMidi{seconds}=>Some(json!({"action":"recall_midi","seconds":seconds,"track":selected_track,"clip_id":selected_clip})),
                Action::SetCaptureSource(source)=>Some(json!({"action":"source","source":source.name()})),
                Action::ClearCapture=>Some(json!({"action":"clear"})),_=>None};
            if let Some(request)=capture_request {
                match host.invoke("EnvironmentAudioSystem.Retrospective",request){
                    Ok(result)=>{self.recalled_clip=result["selected_clip"].as_str().map(str::to_owned);self.notice=result["notice"].as_str().map(str::to_owned);if matches!(action,Action::ClearCapture){self.controls.loopback.clear();}},Err(error)=>self.notice=Some(error)
                }
                snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                context=bottom_panel_adapter::context(&snapshot,selected_clip,context.plugin_track_index);
                self.pad_context(&mut context,&snapshot,selected_clip);
                self.controls.sync(&context);
            } else if let Some(mut request) = bottom_panel_adapter::request(&action) {
                if request.input.get("document_revision").is_some(){request.input["document_revision"]=snapshot["revision"].clone();}
                self.notice = host.invoke(request.hook, request.input).err();
                snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
                context = bottom_panel_adapter::context(
                    &snapshot,
                    selected_clip,
                    context.plugin_track_index,
                );
                self.pad_context(&mut context,&snapshot,selected_clip);
                self.controls.sync(&context);
            } else {
                self.notice = match &action {
                    Action::SetClipWarp { .. } => {
                        Some("Warp requires the Cardinal map and pitch-preserving renderer.".into())
                    }
                    Action::RecallAudio { .. }
                    | Action::RecallMidi { .. }
                    | Action::SetCaptureSource(_)
                    | Action::ClearCapture
                    | Action::CopyLoopback { .. } => {
                        Some("Retrospective capture owner has not been connected.".into())
                    }
                    Action::NextSoundtrack | Action::NextSpeaker => {
                        Some("Soundtrack service has not been connected.".into())
                    }
                    _ => None,
                };
                self.pending.push(action);
            }
        }
        self.controls.advance_pressure(dt);
        let waveform_palette=["white","laser","cardinal","pcm24-rgb","liquid-ink"][self.controls.editor_style as usize];
        let spectral = self.controls.editor_tab == bottom_panel::EditorTab::Spectral;
        let wave_view=self.controls.wave_view;
        let columns=self.controls.layout(panel,&context).view.w.ceil().clamp(1.,if spectral {1000.}else{2048.}) as usize;
        let key = context
            .selected_audio
            .as_ref()
            .map(|clip| (context.revision, clip.id.clone(), self.controls.editor_tab as u8, wave_view.map(f64::to_bits),columns,waveform_palette.to_owned(),liquid_ink_color));
        if self.controls.page == Page::ClipEditor && (key != self.preview_key || self.preview["waveform_pending"]==true) {
            self.preview = Value::Null;
            if let Some((revision, id, _tab,_,_,palette,_ink)) = &key {
                match host.invoke("WorkstationDataSystem.ClipEditorPreview",json!({"document_revision":revision,"id":id,"pad_track":self.pad_track,"defer_analysis":true,"fft_waveform":palette!="pcm24-rgb","pcm24_rgb":palette=="pcm24-rgb","cardinal_fft":matches!(palette.as_str(),"white"|"laser"|"cardinal"|"liquid-ink"),"columns":columns,"wave_view":if self.controls.editor_tab==bottom_panel::EditorTab::Warp {[0.,1.]}else{wave_view},"bins":100,"spectrogram":spectral,"warp_view":self.controls.editor_tab==bottom_panel::EditorTab::Warp,"transients":self.controls.editor_tab==bottom_panel::EditorTab::Warp})) {
                    Ok(preview)=>self.preview=preview,Err(error)=>self.notice=Some(error),
                }
            }
            self.preview_key = key;
        }
        let observation=metering.filter(|v|v.is_object()).unwrap_or(&snapshot["visualization"]);
        self.meters.apply(&mut context,&snapshot,observation,dt);
        // Reconcile selection after input, including a switch from a bus to a track.
        context.selected_bus = self.selected_bus.clone();
        let layout = self.controls.layout(panel, &context);
        self.packet = bottom_panel_adapter::presentation(&self.controls, &layout);
        self.packet["insert_name"]=snapshot["tracks"].as_array().into_iter().flatten().chain(snapshot["buses"].as_array().into_iter().flatten()).find(|r|r["id"].as_str()==plugin_track).map_or(Value::Null,|r|r["name"].clone());
        self.packet["track_levels"]=json!(context.tracks.iter().map(|t|json!({"track":t.id,"levels":t.meter})).collect::<Vec<_>>());
        self.packet["selected_bus"]=json!(self.selected_bus);
        if self.controls.page == Page::Mixer {
            let track = self.pending.iter().rev().find_map(|a| match a {
                Action::SelectTrack(id) => Some(id.as_str()),
                _ => None,
            }).or(selected_track);
            self.packet["selected_strip"] = json!(self.selected_bus.as_deref().or(track));
        }
        self.packet["fader_drag"] = json!(self.controls.dragging_fader());
        self.packet["pad_target_active"]=json!(self.pad_track.is_some());
        self.packet["preview"] = self.preview.clone();
        if let Some(pad)=&context.pad_sample{self.packet["pad_sample"]=json!({"label":format!("Pad {:02} — {}",pad.channel+1,pad.name),"range":self.controls.wave_loop.unwrap_or(pad.range.map(|v|v/pad.duration)),"duration":pad.duration});}

        self.packet["waveform_palette"]=json!(waveform_palette);
        self.packet["liquid_ink_color"]=json!(liquid_ink_color);
        if let Some(c)=context.selected_audio.as_ref(){self.packet["clip_loop"]=json!(c.loop_range);}
        self.packet["clip_gain"]=json!(self.controls.gain_preview().or_else(||context.selected_audio.as_ref().map(|c|c.gain)).unwrap_or(1.));
        if let Some((id,markers))=self.controls.warp_preview(){if let Some(entry)=self.packet["preview"]["warp"].as_array_mut().and_then(|a|a.iter_mut().find(|e|e["id"]==id)){entry["markers"]=markers.clone();}}

        if let Some((id,bpm))=self.controls.warp_bpm_preview(){if let Some(entry)=self.packet["preview"]["warp"].as_array_mut().and_then(|a|a.iter_mut().find(|e|e["id"]==id)){
            let previous=entry["bpm"].as_f64().unwrap_or(bpm);if let Some(markers)=entry["markers"].as_array_mut(){for m in markers{if let Some(t)=m["destination_seconds"].as_f64(){m["destination_seconds"]=json!(t*previous/bpm);}}}entry["bpm"]=json!(bpm);
        }}
        if super::retrospective_runtime::ENABLED {
            self.packet["capture_history"]=self.capture_status.clone();
            self.packet["loopback"]=json!({"source":self.controls.capture_source,"sample_rate":self.capture_status["sample_rate"],"oldest_frame":self.capture_status["first_frame"],"head_frame":self.capture_status["end_frame"],"waveform":self.capture_status["waveform"].as_array().cloned().unwrap_or_default(),"selection":self.controls.capture_selection});
        }
        self.packet["notice"] = json!(self.notice);
        Ok((handled, before != self.packet))
    }
}
