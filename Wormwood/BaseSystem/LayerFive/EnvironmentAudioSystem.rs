//! Continuous environment sound lifetime and independently scheduled audio preparation.
use crate::{
    audio::{
        line_array::{Cabinet, Routes},
        transport::Producer,
        vector,
    },
    host::Host,
};
use serde_json::{Value, json};
use std::collections::VecDeque;
#[path = "EnvironmentAudioWorker.rs"]
mod preparation;
#[path = "EnvironmentAmbience.rs"]
pub(crate) mod ambience;

#[cfg(target_os = "wasi")]
struct PendingBrowserOutput {
    range: crate::workstation::BrowserRange,
    clock: Value,
    frames: usize,
    end: u64,
    result: Option<Value>,
}

#[cfg(target_os = "wasi")]
struct BrowserLookahead {
    generation: u64,
    revision: u64,
    midi_sequence: u64,
    midi_capture_start: u64,
    warmed: bool,
    pending: VecDeque<PendingBrowserOutput>,
}

/// Only document operations cross into the non-real-time preparation worker.
/// Both implementations retain the named WorkstationDataSystem boundary.
trait DocumentAccess {
    fn invoke(&mut self, target: &str, input: Value) -> Result<Value, String>;
    fn document_revision(&mut self) -> Result<u64, String> {
        self.invoke("WorkstationDataSystem.Snapshot", Value::Null)?["revision"].as_u64().ok_or_else(||"workstation revision required".into())
    }
}
impl DocumentAccess for Host {
    fn invoke(&mut self, target: &str, input: Value) -> Result<Value, String> { Host::invoke(self, target, input) }
}
impl DocumentAccess for crate::host::AudioPreparationTransaction<'_> {
    fn invoke(&mut self, target: &str, input: Value) -> Result<Value, String> { self.invoke(target, input) }
    fn document_revision(&mut self) -> Result<u64, String> { self.document_revision() }
}

const VISUALIZATION_PACKETS: usize = 128;
#[derive(Default)]
pub(crate) struct State {
    desktop_capture:crate::audio::desktop_audio::Capture,
    desktop_error:Option<String>,
    desktop_available:bool,
    desktop_revision:Option<u64>,
    desktop_requested:bool,
    // The outer application owner holds this proxy; its inner State never does.
    worker: Option<preparation::Worker>,
    preparation_active: bool,
    preparation_ready: bool,
    preparation_block_frames: usize,
    preparation_ticks: u64,
    preparation_max_us: u64,
    preparation_qos: Option<i32>,
    ambience: ambience::State,
    noise_cancellation: f64,
    event: Option<Value>,
    sound: Option<Value>,
    rate: u64,
    time: f64,
    source_count_max: usize,
    report: Value,
    geometry: Option<std::sync::Arc<Value>>,
    geometry_worker: Option<crate::base_system::layer_two::terrain_geometry_system::Worker>,
    geometry_batch_active: bool,
    next_geometry_capture: f64,
    microphone_geometry: Option<std::sync::Arc<Value>>,
    microphone_geometry_worker: Option<crate::base_system::layer_two::terrain_geometry_system::Worker>,
    microphone_batch_active: bool,
    next_microphone_geometry_capture: f64,
    transport: Option<Producer>,
    browser_preview:crate::workstation::audio_preview::Preview,
    capture: Option<crate::audio::input_capture::Reader>,
    capture_pending: VecDeque<crate::audio::input_capture::Frame>,
    capture_blocks: VecDeque<Value>,
    capture_observer_dropped: u64,
    capture_discarded_frames: u64,
    monitor_skipped_frames: u64,
    physical_input_ports: Vec<String>,
    virtual_mic_available: bool,
    recording: bool,
    retrospective: Option<crate::workstation::retrospective_runtime::Service>,
    retrospective_error: Option<String>,
    midi_pending: VecDeque<Value>,
    cabinets: Vec<Cabinet>,
    render_revision: Option<u64>,
    varispeed_revision:Option<u64>,
    varispeed_enabled:bool,
    #[cfg(target_os = "wasi")]
    browser_lookahead: Option<BrowserLookahead>,
    #[cfg(target_os = "wasi")]
    browser_queue_preview: bool,
    #[cfg(target_os = "wasi")]
    browser_deep_lookahead: bool,
    render_calls_last_pump:usize,
    // Worker-produced metadata only; never retain PCM or rerun an instrument
    // to observe audio that the native callback has already consumed.
    visualizations: VecDeque<(u64, Value)>,
    audio_complete: bool,
    instrument_connected: bool,
    playback_error: Option<String>,
    theatre_audio: Value,
    plate_air: [crate::audio::acoustic::State; 2],
    room_reflections: crate::audio::reflection_routing::Worker,
    microphone_room_reflections: crate::audio::reflection_routing::Worker,
    ambient_reflections: crate::audio::reflection_routing::Worker,
    microphone_ambient_reflections: crate::audio::reflection_routing::Worker,
}

fn enqueue_capture_render(
    transport: &mut Producer, visualizations: &mut VecDeque<(u64, Value)>,
    audio_complete: &mut bool, instrument_connected: &mut bool, revision: Option<u64>,
    rate: u64, rendered: Value, frames: usize, playing: bool,
) -> Result<(), String> {
    let pcm:Vec<[f32;4]>=serde_json::from_value(rendered["matrix_pcm"].clone()).map_err(|_|"capture render needs four-bus PCM")?;
    if pcm.len()!=frames{return Err("capture output frame count mismatch".into());}
    let monitor:Vec<[f32;2]>=serde_json::from_value(rendered["master_stereo"].clone()).map_err(|_|"capture monitor needs stereo PCM")?;
    let plate_send:Vec<f32>=serde_json::from_value(rendered["plate_send"].clone()).map_err(|_|"capture plate send requires mono PCM")?;
    crate::workstation::host_audio::push(&monitor);
    let speeds:Vec<f64>=serde_json::from_value(rendered["varispeed_rates"].clone()).map_err(|_|"varispeed rates required")?;
    transport.enqueue_varispeed_outputs(&pcm,Some(&monitor),Some(&plate_send),Some(&speeds),true,playing)?;
    *audio_complete=rendered["audio_complete"]==true;
    *instrument_connected=rendered["midi_instrument_connected"]==true;
    let status=transport.snapshot();
    let mut observation=rendered["visualization"].clone();
    if observation.is_object(){observation["transport_end_sequence"]=status["queued_sequence"].clone();}
    visualizations.push_back((transport.generation(),observation));
    prune_visualizations(visualizations,&status,revision,rate);
    Ok(())
}

fn reflected_emitters(rows: &Value, active: &[Value], ambience: &[Value])
    -> Result<Vec<crate::audio::reflection_routing::Emitter>, String> {
    rows.as_array().ok_or("reflected source rows required")?.iter()
        .filter(|row|active.iter().any(|source|source["id"]==row["id"]))
        .map(|row| {
            let bus=row["channel"].as_u64().filter(|bus|*bus<17).ok_or("reflection bus required")? as usize;
            let gain=ambience.iter().find(|source|source["id"]==row["id"])
                .map_or(1.,|source|source["ambient_gain"].as_f64().unwrap_or(0.));
            let mut emitter=crate::audio::reflection_routing::Emitter::omni(vector(&row["position"])?,bus,(0.8*gain) as f32);
            emitter.id=row["id"].as_u64().unwrap_or(bus as u64);
            Ok(emitter)
        }).collect()
}

fn current_visualization(
    generation: u64,
    observation: &Value,
    transport: &Value,
    revision: Option<u64>,
    rate: u64,
) -> bool {
    let Some(revision) = revision else { return false; };
    let Some(start) = transport["generation_start_frame"].as_u64() else { return false; };
    let Some(first) = observation["start_frame"].as_u64() else { return false; };
    let Some(end) = observation["end_frame"].as_u64() else { return false; };
    transport["generation"].as_u64() == Some(generation)
        && transport["sample_rate"].as_u64() == Some(rate)
        && observation["revision"].as_u64() == Some(revision)
        && observation["sample_rate"].as_u64() == Some(rate)
        && observation["sequence"].as_u64().is_some_and(|sequence| sequence > 0)
        && (observation["transport_end_sequence"].is_u64() || first >= start) && end > first
}

fn consumed_position(transport: &Value) -> Option<u64> {
    let generation = transport["generation"].as_u64()?;
    (transport["played_generation"].as_u64() == Some(generation))
        .then(|| transport["position_frame"].as_u64()).flatten()
}

fn selected_visualization<'a>(
    packets: &'a VecDeque<(u64, Value)>,
    transport: &Value,
    revision: Option<u64>,
    rate: u64,
) -> Option<&'a Value> {
    if transport["playing"] != true { return None; }
    let consumed = consumed_position(transport)?;
    let consumed_sequence=transport["consumed_sequence"].as_u64();
    packets.iter().filter(|(generation, value)| {
        current_visualization(*generation, value, transport, revision, rate)
            && if let Some(end)=value["transport_end_sequence"].as_u64() {
                consumed_sequence.is_some_and(|sequence|end<=sequence)
            }else{value["end_frame"].as_u64().is_some_and(|end| end<=consumed)}
    }).max_by_key(|(_, value)| (
        value["transport_end_sequence"].as_u64().or_else(||value["end_frame"].as_u64()).unwrap_or(0),
        value["sequence"].as_u64().unwrap_or(0),
    )).map(|(_, value)| value)
}

fn prune_visualizations(
    packets: &mut VecDeque<(u64, Value)>,
    transport: &Value,
    revision: Option<u64>,
    rate: u64,
) {
    packets.retain(|(generation, value)|
        current_visualization(*generation, value, transport, revision, rate));
    let consumed = consumed_position(transport).map(|position|transport["consumed_sequence"].as_u64().unwrap_or(position));
    let latest = consumed.and_then(|position| packets.iter().enumerate()
        .filter(|(_, (_, value))| value["transport_end_sequence"].as_u64().or_else(||value["end_frame"].as_u64()).is_some_and(|end| end <= position))
        .max_by_key(|(_, (_, value))| (
            value["transport_end_sequence"].as_u64().or_else(||value["end_frame"].as_u64()).unwrap_or(0), value["sequence"].as_u64().unwrap_or(0)))
        .map(|(index, _)| index));
    if let (Some(position), Some(latest)) = (consumed, latest) {
        let mut index = 0;
        packets.retain(|(_, value)| {
            let keep = index == latest || value["transport_end_sequence"].as_u64().or_else(||value["end_frame"].as_u64()).is_some_and(|end| end > position);
            index += 1;
            keep
        });
    }
    while packets.len() > VISUALIZATION_PACKETS {
        // Preserve the latest completed packet even if a slow callback allows
        // many tiny future blocks to queue. Evict the oldest future packet.
        let completed = consumed.and_then(|position| packets.iter().position(|(_, value)|
            value["transport_end_sequence"].as_u64().or_else(||value["end_frame"].as_u64()).is_some_and(|end| end <= position)));
        packets.remove(if completed == Some(0) { 1 } else { 0 });
    }
}
fn backend() -> &'static str {
    crate::platform_profile::CURRENT.audio_connection()
}
impl State {
    /// Called after the document lock has been released. The preparation
    /// worker owns the producer during normal device playback.
    pub(crate) fn align_document_zero(&mut self, seconds: f64) -> Result<(), String> {
        if let Some(worker) = &self.worker {
            return worker.state.lock().map_err(|_| "audio preparation state poisoned")?
                .align_document_zero(seconds);
        }
        if let Some(transport) = &mut self.transport {
            let zero = (seconds * self.rate as f64).round() as u64;
            if transport.timeline_zero() != zero {
                transport.align_document_zero(zero)?;
                self.visualizations.clear();
                self.render_revision = None;
            }
        }
        Ok(())
    }
    #[cfg(test)]pub(crate) fn test_prepare_transport(&mut self,rate:u32,event:Value)->crate::audio::transport::Output {
        let(mut producer,output)=crate::audio::transport::prepare(rate).unwrap();producer.set_world(false);
        self.transport=Some(producer);self.rate=u64::from(rate);self.event=Some(event);output
    }
    #[cfg(test)]pub(crate) fn test_attach_capture(&mut self)->crate::audio::input_capture::Writer {
        let(writer,reader)=crate::audio::input_capture::prepare(self.rate as u32).unwrap();
        self.capture=Some(reader);writer
    }
    #[cfg(test)]pub(crate) fn test_enqueue_buses(&mut self,frames:&[[f32;4]]) {
        self.transport.as_mut().unwrap().enqueue_wrapped(frames).unwrap();
    }
    pub fn playback_status(&self) -> Value {
        if let Some(worker) = &self.worker {
            return worker.state.lock().map_or_else(|_|json!({"error":"audio preparation state poisoned"}), |state|state.playback_status());
        }
        let mut value = self
            .transport
            .as_ref()
            .map_or(Value::Null, Producer::snapshot);
        if value.is_object() {
            let visualization = selected_visualization(
                &self.visualizations, &value, self.render_revision, self.rate,
            ).cloned().unwrap_or(Value::Null);
            value["render_calls_last_pump"]=json!(self.render_calls_last_pump);
            value["preparation_worker"]=json!(self.preparation_active);
            value["preparation_ready"]=json!(self.preparation_ready);
            value["preparation_ticks"]=json!(self.preparation_ticks);
            value["preparation_max_us"]=json!(self.preparation_max_us);
            value["preparation_scheduling"]=crate::audio::worker_scheduling::status(self.preparation_qos.unwrap_or(crate::audio::worker_scheduling::NOT_REQUESTED));
            value["processing_quantum_frames"]=json!(self.render_quantum());
            #[cfg(target_os = "wasi")]
            if self.browser_lookahead.is_some() {
                value["browser_lookahead_frames"] = json!(self.browser_lookahead_frames());
            }
            value["audio_complete"] = json!(self.audio_complete);
            value["recording"] = json!(self.recording);
            value["varispeed_enabled"]=json!(self.varispeed_enabled);
            value["varispeed_recording_bypassed"]=json!(self.varispeed_enabled&&self.recording);
            value["varispeed_live_monitor_suspended"]=json!(self.varispeed_enabled&&!self.recording&&value["playing"]==true);
            value["capture_dropped_frames"] = json!(self.capture.as_ref().map_or(0, |r| r.dropped_frames()));
            value["capture_recovery_discarded_frames"]=json!(self.capture_discarded_frames);
            value["monitor_skipped_frames"]=json!(self.monitor_skipped_frames);
            value["midi_instrument_connected"] = json!(self.instrument_connected);
            value["error"] = json!(self.playback_error);
            value["visualization"] = visualization;
        }
        value
    }
    pub fn theatre_audio(&self) -> Value {
        if let Some(worker) = &self.worker { return worker.state.lock().map_or(Value::Null, |state|state.theatre_audio.clone()); }
        self.theatre_audio.clone()
    }
    fn render_quantum(&self) -> usize { if self.preparation_block_frames == 0 { 4096 } else { self.preparation_block_frames } }
    fn pump_output(&mut self,host:&mut Host)->Result<(),String>{
        if self.preparation_active{return Ok(());}
        #[cfg(target_os = "wasi")]
        {
            let enabled = self.browser_queue_preview && self.capture.is_some()
                && !self.recording
                && self.transport.as_ref().is_some_and(Producer::playing)
                && crate::base_system::layer_one::jack_connection_system::preparation_frames() == 1024
                && host.workstation.with(|document| Ok(document.browser_timeline_eligible()))?;
            if enabled {
                if let Err(error) = self.pump_browser_timeline(host) {
                    self.browser_lookahead = None;
                    if let Some(transport) = self.transport.as_mut() { transport.set_playing(false); }
                    self.playback_error = Some(error);
                }
                return Ok(());
            }
            self.browser_lookahead = None;
        }
        #[cfg(target_arch="wasm32")]
        {
            // Interleave producer work and bounded browser output. Native
            // callbacks run independently; WASI explicitly advances both.
            // Never consume 8192 timestamped frames before preparing only two
            // small blocks, which eventually exhausts the capture queue.
            let mut budget=8192;
            for pass in 0..64 {
                // Leave the render worker available to the interface between
                // remote batches instead of chasing the device's moving queue
                // target for an entire 8192-frame window.
                if pass>=2 && self.render_quantum()==1024
                    && !crate::base_system::layer_one::jack_connection_system::needs_catch_up(){break;}
                let _=self.pump(host,false);
                if budget==0{break;}
                let written=crate::base_system::layer_one::jack_connection_system::service(host,self.render_quantum().min(budget))?;
                if written==0 {break;}
                budget-=written;
            }
            let _=self.pump(host,false);
        }
        #[cfg(not(target_arch="wasm32"))]
        {let _=self.pump(host,false);}
        Ok(())
    }
    #[cfg(target_os = "wasi")]
    fn browser_lookahead_frames(&self) -> usize {
        if self.browser_deep_lookahead {
            crate::workstation::BROWSER_DEEP_LOOKAHEAD_FRAMES
        } else {
            crate::workstation::BROWSER_LOOKAHEAD_FRAMES
        }
    }
    #[cfg(target_os = "wasi")]
    fn pump_browser_timeline(&mut self, host: &mut Host) -> Result<(), String> {
        let horizon = self.browser_lookahead_frames();
        const BLOCK: usize = 1024;
        const PREFILL: usize = 4096;

        self.preparation_block_frames = BLOCK;
        // Accept real capture and retrospective input on its own device clock.
        // Future timeline renders must not borrow a synthetic capture block.
        self.pump_capture(host, false)?;
        let transport = self.transport.as_mut().ok_or("Browser transport required")?;
        let owner = host.workstation.clone();
        let revision = owner.with(|document| Ok(document.document_revision()))?;
        let generation = transport.generation();
        let clock = transport.render_clock();
        let queued = transport.committed_frames();
        if self.browser_lookahead.as_ref().is_none_or(|lookahead| lookahead.generation != generation) {
            let sequence = clock["playback_clock"]["sequence"].as_u64()
                .ok_or("Browser playback sequence required")?;
            // Leave the first lookahead window free to prefill without waiting
            // for capture. Start MIDI on a whole range, including PCM already
            // committed ahead of the capture/device cursor. Both clocks then
            // advance monotonically even when the song position wraps.
            let remaining = horizon.saturating_sub(queued);
            let midi_sequence = sequence.checked_add((remaining.div_ceil(BLOCK) * BLOCK) as u64)
                .ok_or("Browser playback sequence exhausted")?;
            let midi_capture_start = self.capture.as_ref().ok_or("Browser capture reader required")?
                .next_device_frame();
            self.browser_lookahead = Some(BrowserLookahead {
                generation, revision, midi_sequence, midi_capture_start, warmed: false,
                pending: VecDeque::new(),
            });
        }
        let lookahead = self.browser_lookahead.as_mut().unwrap();
        if lookahead.revision != revision
            || lookahead.pending.front().is_some_and(|head| head.clock != clock)
        {
            lookahead.pending.clear();
            lookahead.revision = revision;
        }
        self.render_revision = Some(revision);

        let mut occupied = queued + lookahead.pending.len() * BLOCK;
        let mut next_clock = clock;
        let mut position = transport.next_frame();
        if let Some(last) = lookahead.pending.back() {
            next_clock = last.clock.clone();
            let sequence = next_clock["playback_clock"]["sequence"].as_u64().unwrap();
            next_clock["playback_clock"]["sequence"] = json!(sequence.checked_add(last.frames as u64)
                .ok_or("Browser playback sequence exhausted")?);
            position = last.end;
        }
        // Stage at most four new ranges on a graphics tick. Keep total
        // reservations bounded even if the browser has stopped consuming.
        for _ in 0..4 {
            if occupied + BLOCK > horizon { break; }
            let parsed = crate::workstation::render_clock::Clock::parse(&next_clock, position, BLOCK)?;
            let end = parsed.end();
            let sequence = parsed.sequence.ok_or("Browser playback sequence required")?.frame;
            let capture_start = sequence.checked_sub(lookahead.midi_sequence)
                .map(|offset| lookahead.midi_capture_start.checked_add(offset)
                    .ok_or("Browser MIDI capture clock exhausted"))
                .transpose()?;
            let mut request = json!({
                "document_revision":revision, "sample_rate":self.rate,
                "start_frame":position, "frames":BLOCK, "instrument":"cardinal_sine",
                "metronome_live":true,"publish_visualization":true,
            });
            request.as_object_mut().unwrap().extend(next_clock.as_object().unwrap().clone());
            let Some(range) = owner.with(|document| {
                crate::workstation::BrowserRange::new(document, request, capture_start)
            })? else { break; };
            lookahead.pending.push_back(PendingBrowserOutput {
                range, clock: next_clock.clone(), frames: BLOCK, end, result: None,
            });
            next_clock["playback_clock"]["sequence"] = json!(sequence + BLOCK as u64);
            position = end;
            occupied += BLOCK;
        }

        owner.with(|document| {
            let mut blocked_tracks = std::collections::BTreeSet::new();
            for pending in &mut lookahead.pending {
                if pending.result.is_none() {
                    pending.result = pending.range.poll(document, &mut blocked_tracks)?;
                }
            }
            Ok(())
        })?;

        while lookahead.pending.front().is_some_and(|head| {
            head.result.is_some() && head.frames <= transport.capacity_frames()
        }) {
            let mut head = lookahead.pending.pop_front().unwrap();
            if head.clock != transport.render_clock() {
                return Err("Queued audio no longer matches the playback cursor".into());
            }
            let mut rendered = head.result.take().unwrap();
            owner.with(|document| document.publish_rendered(&mut rendered))?;
            enqueue_capture_render(
                transport, &mut self.visualizations, &mut self.audio_complete,
                &mut self.instrument_connected, self.render_revision, self.rate,
                rendered, head.frames, true,
            )?;
        }

        let committed = transport.committed_frames();
        if !lookahead.warmed && committed >= PREFILL { lookahead.warmed = true; }
        if lookahead.warmed {
            let mut remaining = committed.min(8192);
            while remaining > 0 {
                let written = crate::base_system::layer_one::jack_connection_system::service(host, remaining)?;
                if written == 0 { break; }
                remaining -= written;
            }
        }
        self.pump_capture(host, false)?;
        Ok(())
    }
    pub(crate) fn stop_preparation_worker(&mut self) { if let Some(worker) = self.worker.as_mut() { worker.stop(); } }
    fn start_preparation_worker(&mut self, context: crate::host::AudioPreparationContext) -> Result<(), String> {
        if self.worker.is_some() { return Err("audio preparation worker already running".into()); }
        let state = std::mem::take(self);
        match preparation::Worker::start(state, context) {
            Ok(worker) => { self.worker = Some(worker); Ok(()) },
            Err((state, error)) => { *self = state; Err(error) }
        }
    }
    /// Start and acknowledge preparation before activating the native callback.
    /// The handshake runs after all state/document guards have been released.
    /// Failed activation recovers the joined inner State for normal Host cleanup.
    fn prepare_before_native_start(&mut self, context: crate::host::AudioPreparationContext,
        activate: impl FnOnce(&State)->Result<(),String>) -> Result<(),String> {
        self.start_preparation_worker(context)?;
        if let Err(error) = activate(self) {
            if let Some(mut worker) = self.worker.take() { *self = worker.take_state(); }
            return Err(error);
        }
        Ok(())
    }
    fn pump(&mut self, host: &mut impl DocumentAccess, force: bool) -> Result<(), String> {
        let result = self.pump_inner(host, force);
        if let Err(error) = &result {
            if let Some(transport) = self.transport.as_mut() {
                transport.set_playing(false);
                transport.set_recording(false);
            }
            self.recording=false;
            self.playback_error = Some(error.clone());
        }
        result
    }
    fn pump_inner(&mut self, host: &mut impl DocumentAccess, force: bool) -> Result<(), String> {
        // Browser-only producer batching follows the explicit desktop-insert
        // toggle. It never changes the device callback or routes network work
        // into that callback, and returns to 128 when the bridge is disabled.
        #[cfg(target_arch="wasm32")]
        {
            let quantum=crate::base_system::layer_one::jack_connection_system::preparation_frames();
            if self.preparation_block_frames!=quantum {
                self.preparation_block_frames=quantum;
                if let Some(transport)=self.transport.as_mut(){transport.set_preparation_quantum(quantum);}
            }
        }
        self.render_calls_last_pump=0;
        if let Some(transport)=self.transport.as_mut(){self.browser_preview.pump(transport);}
        let revision=host.document_revision()?;
        if self.varispeed_revision!=Some(revision){
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            if let Some(zero) = snapshot["timeline_zero_seconds"].as_f64() {
                self.align_document_zero(zero)?;
            }
            self.varispeed_enabled=crate::workstation::varispeed::ENABLED && snapshot["tracks"].as_array().is_some_and(|tracks|tracks.iter().any(|t|
                t["cc_target_lane"]["kind"]=="varispeed"&&snapshot["clips"].as_array().is_some_and(|clips|clips.iter().any(|c|
                    c["track"]==t["id"]&&(c["kind"]=="cc3d"||c["points"].as_array().is_some_and(|points|points.iter().any(|p|p["value"].as_f64().is_some_and(|v|v!=0.5))))))));
            self.varispeed_revision=Some(revision);
        }
        let speed_playback=self.varispeed_enabled&&!self.recording&&self.transport.as_ref().is_some_and(|t|t.playing());
        if self.capture.is_some() {
            if !speed_playback{return self.pump_capture(host,true);}
            // Capture stays on the device clock. Song playback must prepare
            // independently: 4x needs four source frames per captured frame.
            self.pump_capture(host,false)?;
        }
        let quantum = self.render_quantum();
        let revision=host.document_revision()?;
        if self.desktop_revision!=Some(revision){
            let document=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            self.desktop_requested=document["tracks"].as_array().is_some_and(|tracks|tracks.iter().any(|t|t["desktop_audio"]==true));
            self.desktop_revision=Some(revision);
        }
        let desktop_enabled=self.desktop_requested;
        let Some(transport) = self.transport.as_mut() else {
            return Ok(());
        };
        if !force && !transport.playing() {
            return Ok(());
        }
        if speed_playback{transport.set_monitoring(false);}
        let revision = host.document_revision()?;
        if self.render_revision.is_some_and(|old| old != revision) {
            transport.seek(transport.position())?;
        }
        self.render_revision = Some(revision);
        // Each preparation pass is bounded to two native-sized blocks. The
        // callback consumes only prepared four-bus PCM and cabinet DSP.
        let mut budget=2 * quantum;
        // At most two full document renders, including one-sample loops.
        // RenderRange maps each output frame onto the loop inside that block.
        for _render_call in 0..2 {
            if budget==0{break;}
            let frames = transport.batch_needed().min(budget).min(quantum);
            if frames == 0 {
                break;
            }
            let mut request=json!({"document_revision":revision,"sample_rate":self.rate,"start_frame":transport.next_frame(),"frames":frames,"instrument":"cardinal_sine","metronome_live":true,"publish_visualization":true});
            request.as_object_mut().unwrap().extend(transport.render_clock().as_object().unwrap().clone());
            self.render_calls_last_pump+=1;
            let rendered=host.invoke("WorkstationDataSystem.RenderRange",request)?;
            self.audio_complete = rendered["audio_complete"] == true;
            self.instrument_connected = rendered["midi_instrument_connected"] == true;
            let rows = rendered["matrix_pcm"]
                .as_array()
                .filter(|r| r.len() == frames)
                .ok_or("four-bus render frame count mismatch")?;
            let mut pcm = Vec::with_capacity(frames);
            for row in rows {
                let frame: [f32; 4] = serde_json::from_value(row.clone())
                    .map_err(|_| "four-bus render frame required")?;
                pcm.push(frame);
            }
            let monitor:Vec<[f32;2]>=serde_json::from_value(rendered["master_stereo"].clone()).map_err(|_|"monitor render requires stereo PCM")?;
            let plate_send:Vec<f32>=serde_json::from_value(rendered["plate_send"].clone()).map_err(|_|"plate send render requires mono PCM")?;
            crate::workstation::host_audio::push(&monitor);
            let speeds:Vec<f64>=serde_json::from_value(rendered["varispeed_rates"].clone()).map_err(|_|"varispeed rates required")?;
            transport.enqueue_varispeed_outputs(&pcm,Some(&monitor),Some(&plate_send),Some(&speeds),true,true)?;
            budget-=frames;
            let status = transport.snapshot();
            let generation = status["generation"].as_u64().ok_or("transport generation required")?;
            let mut observation=rendered["visualization"].clone();
            if observation.is_object() {observation["transport_end_sequence"]=status["queued_sequence"].clone();}
            self.visualizations.push_back((generation, observation));
            prune_visualizations(&mut self.visualizations, &status, self.render_revision, self.rate);
        }
        prune_visualizations(&mut self.visualizations, &transport.snapshot(), self.render_revision, self.rate);
        Ok(())
    }
    /// The callback is the sole input producer. The preparation worker drains bounded
    /// blocks, records their consumed timeline, then renders the next output.
    /// No document, JSON, allocation, plugin host, or file write enters JACK.
    fn pump_capture(&mut self, host:&mut impl DocumentAccess, render:bool)->Result<(),String> {
        let quantum = self.render_quantum();
        let revision=host.document_revision()?;
        if self.desktop_revision!=Some(revision){
            let document=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            self.desktop_requested=document["tracks"].as_array().is_some_and(|tracks|tracks.iter().any(|t|t["desktop_audio"]==true));
            self.desktop_revision=Some(revision);
        }
        let desktop_enabled=self.desktop_requested;
        let Some(transport)=self.transport.as_mut() else{return Ok(());};
        let reader=self.capture.as_mut().ok_or("native capture reader missing")?;
        if reader.sample_rate() as u64!=self.rate{return Err("capture rate differs from output rate".into());}
        self.capture_pending.extend(reader.drain(8192usize.saturating_sub(self.capture_pending.len())));
        let speed_capture=self.varispeed_enabled&&!self.recording&&transport.playing();
        transport.set_monitoring(!speed_capture);
        if !speed_capture{transport.catch_up();}
        for _ in 0..2 {
            let Some(first)=self.capture_pending.front().copied() else{break;};
            // A control transition explicitly resets the capture clock. Samples
            // from its preceding callback generation cannot enter the new take.
            if first.generation!=transport.generation() {
                while self.capture_pending.front().is_some_and(|f|f.generation!=transport.generation()){self.capture_pending.pop_front();self.capture_discarded_frames+=1;}
                continue;
            }
            if first.counting_in {
                // Retain device time for the hardware and MIDI event clock.
                // Pre-roll itself cannot be captured or enter an armed lane.
                let skip=self.capture_pending.iter().take_while(|f|f.counting_in&&f.generation==first.generation).count();
                let end=self.capture_pending[skip-1].device_frame+1;
                self.midi_pending.retain(|event|event["capture_frame"].as_u64().is_none_or(|at|at>=end));
                if desktop_enabled {let _=self.desktop_capture.read(true,self.rate as u32,skip);}
                self.capture_pending.drain(..skip);
                // Prime the same bounded lookahead as ordinary playback.
                // Otherwise the callback could reach the downbeat before
                // the first post-count input packet has made a round trip,
                // skipping the first samples of the song and the first tick.
                let frames=transport.batch_needed().min(quantum);
                if render && frames>0 {
                    let mut request=json!({"document_revision":revision,"sample_rate":self.rate,
                        "start_frame":transport.next_frame(),"frames":frames,"instrument":"cardinal_sine",
                        "metronome_live":true,"publish_visualization":true,"live_inputs":{"physical":[]}});
                    request.as_object_mut().unwrap().extend(transport.render_clock().as_object().unwrap().clone());
                    self.render_calls_last_pump+=1;
                    let rendered=host.invoke("WorkstationDataSystem.RenderRange",request)?;
                    self.render_revision=Some(revision);
                    enqueue_capture_render(transport,&mut self.visualizations,&mut self.audio_complete,
                        &mut self.instrument_connected,self.render_revision,self.rate,rendered,frames,true)?;
                }
                continue;
            }
            // Native monitoring produces one output sample per device input.
            // After a stall, playing every old block fills the whole PCM ring
            // and that delay can never drain at 1:1. Budget the unread input
            // and the output already committed to this generation together.
            // Use monotonic device time even while paused or looping. Browser
            // service and shutdown drains have their own clock and ownership.
            let mut limit = if render { quantum.min(transport.capacity_frames()) } else { quantum };
            let mut late = false;
            if render && self.preparation_active {
                let now = reader.next_device_frame();
                let budget = transport.batch_needed();
                let earliest = now.saturating_sub(budget as u64);
                if first.device_frame < earliest {
                    // Still accept every contiguous capture, including MIDI,
                    // automation and disk takes. Only skip expired monitor
                    // output. Bound catch-up by CaptureInput's block limit.
                    late = true;
                    limit = (earliest - first.device_frame).min(4096) as usize;
                } else {
                    limit = limit.min(budget);
                }
            }
            if limit == 0 { break; }
            let capture_clock=crate::workstation::capture_timeline::CaptureClock::new(&transport.snapshot(),first.playback_position,limit,first.playing,first.generation,first.playback_sequence)?;
            let count=self.capture_pending.iter().take(limit).enumerate().take_while(|(i,f)|
                f.generation==first.generation && f.playing==first.playing && f.recording==first.recording &&
                f.physical_count==first.physical_count && f.virtual_mic_available==first.virtual_mic_available &&
                f.device_frame==first.device_frame+*i as u64 &&
                (speed_capture||f.playback_position==capture_clock.at(*i))
            ).count();
            if count==0 {break;}
            let frames:Vec<_>=self.capture_pending.iter().take(count).copied().collect();
            let physical:Vec<Vec<f32>>=(0..first.physical_count as usize).map(|ch|frames.iter().map(|f|f.physical[ch]).collect()).collect();
            self.virtual_mic_available=first.virtual_mic_available;
            let virtual_mic=first.virtual_mic_available.then(||frames.iter().map(|f|f.virtual_mic).collect::<Vec<_>>());
            let desktop=match self.desktop_capture.read(desktop_enabled,self.rate as u32,count){Ok(pcm)=>{self.desktop_error=None;pcm},Err(error)=>{self.desktop_error=Some(error);None}};
            self.desktop_available=desktop.is_some();
            let live=json!({"physical":physical,"virtual_mic":virtual_mic,"desktop_audio":desktop});
            let capture_end=first.device_frame+count as u64;
            let midi:Vec<Value>=self.midi_pending.iter().take_while(|e|e["capture_frame"].as_u64().unwrap_or(0)<capture_end)
                .map(|event|{let mut event=event.clone();if event["capture_frame"].as_u64().unwrap_or(0)<first.device_frame{event["capture_frame"]=json!(first.device_frame);}event}).collect();
            let revision=host.document_revision()?;
            let mut capture=json!({"document_revision":revision,"sample_rate":self.rate,
                "capture_start_frame":first.device_frame,"timeline_start_frame":first.playback_position,"frames":count,
                "playing":first.playing,"recording":first.recording,"live_inputs":live,
                "player_audio":[frames.iter().map(|f|f.player_audio[0]).collect::<Vec<_>>(),frames.iter().map(|f|f.player_audio[1]).collect::<Vec<_>>()],
                "matrix_audio":(0..4).map(|channel|frames.iter().map(|f|f.matrix[channel]).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "midi_events":midi});
            if speed_capture{
                // Nonlinear audition is retained only in real/device time;
                // never present it as a one-song-frame-per-device-frame take.
                capture["playing"]=json!(false);capture["recording"]=json!(false);
            }else{capture_clock.annotate(&mut capture);}
            let accepted=host.invoke("WorkstationDataSystem.CaptureInput",capture.clone())?;
            self.midi_pending.drain(..midi.len());
            self.capture_pending.drain(..count);
            capture["capture_status"]=accepted.clone();
            // The bottom history sees the same accepted native block once,
            // even while the DAW/UI is closed. It is not another recorder.
            if let Some(history)=self.retrospective.as_mut(){self.retrospective_error=history.observe(&capture).err();}
            if self.capture_blocks.len()==8 {self.capture_blocks.pop_front();self.capture_observer_dropped+=1;}
            self.capture_blocks.push_back(capture);
            if late {
                self.monitor_skipped_frames = self.monitor_skipped_frames.saturating_add(count as u64);
                // The device can advance the song during a playback underrun.
                // The next fresh render must start at the recovered cursor.
                transport.catch_up();
                continue;
            }
            if !render {continue;}
            let revision=accepted["revision"].as_u64().ok_or("capture revision required")?;
            self.render_revision=Some(revision);
            let mut request=json!({"document_revision":revision,"sample_rate":self.rate,
                "start_frame":transport.next_frame(),"frames":count,"instrument":"cardinal_sine","metronome_live":true,"publish_visualization":true,
                "monitor_only":!first.playing,"capture_start_frame":first.device_frame,"live_inputs":live});
            let mut render_clock=transport.render_clock();
            if !first.playing{render_clock.as_object_mut().unwrap().remove("loop_range");}
            request.as_object_mut().unwrap().extend(render_clock.as_object().unwrap().clone());
            self.render_calls_last_pump+=1;
            let rendered=host.invoke("WorkstationDataSystem.RenderRange",request)?;
            enqueue_capture_render(
                transport, &mut self.visualizations, &mut self.audio_complete,
                &mut self.instrument_connected, self.render_revision, self.rate,
                rendered, count, first.playing,
            )?;
        }
        Ok(())
    }
    fn capture_transition(&mut self,host:&mut Host,playing:bool,recording:bool,position:u64)->Result<(),String>{
        self.capture_transition_with_tail(host,playing,recording,position,true)
    }
    fn capture_transition_with_tail(&mut self,host:&mut Host,playing:bool,recording:bool,position:u64,preserve_plate_tail:bool)->Result<(),String>{
        if self.capture.is_none(){return Ok(());}
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
        let clock=self.capture.as_ref().map_or(0,|r|r.next_device_frame());
        let mut request=json!({"document_revision":snapshot["revision"],"sample_rate":self.rate,
            "capture_start_frame":clock,"timeline_start_frame":position,"frames":0,"playing":playing,"recording":recording,"live_inputs":null});
        let status=self.transport.as_ref().ok_or("capture transport missing")?.snapshot();
        if playing&&status["loop_enabled"]==true&&status["loop_end_frame"].as_u64().is_some_and(|end|position<end){request["loop_start_frame"]=status["loop_start_frame"].clone();request["loop_end_frame"]=status["loop_end_frame"].clone();}
        host.invoke("WorkstationDataSystem.CaptureInput",request)?;
        if !playing{self.midi_pending.retain(|e|e["source"]=="preview");if let Some(history)=self.retrospective.as_mut(){history.buffer.release_keyboard(clock);}}
        self.recording=recording;
        let transport=self.transport.as_mut().ok_or("transport missing during capture transition")?;
        transport.set_recording(recording);
        transport.set_playing(playing);
        let count=if playing{
            host.workstation.with(|d|Ok(d.start_clicks(position,self.rate as u32,recording)))?
        }else{None};
        if let Some(plan)=count { transport.seek_with_count_in(position,plan)?; }
        else if preserve_plate_tail {transport.seek_preserving_plate_tail(position)?;}else{transport.seek(position)?;}
        self.render_revision=None;
        Ok(())
    }
    fn control_capture(&mut self,host:&mut Host,action:&str,start:Option<u64>)->Result<Value,String>{
        if self.recording && matches!(action,"play"|"record"){return Ok(self.playback_status());}
        #[cfg(target_os = "wasi")]
        { self.browser_lookahead = None; }
        // Stop must remain usable after an overflow or rejected capture
        // block so pending audio can be committed without a retry loop.
        if matches!(action,"pause"|"stop") && self.playback_error.is_some() {
            self.capture_discarded_frames+=self.capture_pending.len() as u64;
            self.capture_pending.clear();
            if let Some(reader)=self.capture.as_mut(){self.capture_discarded_frames+=reader.drain(32768).len() as u64;}
        } else {for _ in 0..4 {self.pump_capture(host,false)?;}}
        let transport=self.transport.as_ref().ok_or("workstation transport missing")?;
        let position=start.unwrap_or(transport.position());
        let (playing,recording,position)=match action {
            "record"=>(true,true,position),"play"=>(true,false,position),
            "pause"=>(false,false,position),"stop"=>(false,false,transport.timeline_zero()),
            // A recording seek closes the current take before moving.
            "seek"=>(transport.playing()&&!self.recording,false,position),_=>unreachable!()};
        if self.recording && !recording {self.capture_transition(host,false,false,transport.position())?;}
        self.capture_transition_with_tail(host,playing,recording,position,action!="seek")?;
        self.playback_error=None;
        Ok(self.playback_status())
    }
    fn finish_capture_close(&mut self, host:&mut Host)->Result<(),String> {
        #[cfg(target_os = "wasi")]
        { self.browser_lookahead = None; }
        if self.capture.is_none(){return Ok(());}
        let mut first=None;
        // The native producer has been detached. Bound shutdown by queued input,
        // not six render quanta: small device periods can leave a full ring.
        let queued=|state:&Self|state.capture_pending.len()+state.capture.as_ref().map_or(0,|r|r.available());
        let drain_limit=queued(self).saturating_add(1);
        for _ in 0..drain_limit {
            let before=queued(self);
            if let Err(error)=self.pump_capture(host,false){first=Some(error);break;}
            let after=queued(self);
            if after==0 {break;}
            if after>=before {first=Some("capture shutdown made no input progress".into());break;}
        }
        // Commit already accepted audio even if a later block was rejected.
        // Rejected input and the document remain owned for an explicit retry.
        let position=self.transport.as_ref().map_or(0,Producer::position);
        if let Err(error)=self.capture_transition(host,false,false,position){
            first=Some(first.map_or(error.clone(),|old|format!("{old}; {error}")));
        }
        if let Some(error)=first{return Err(error);}
        if !self.capture_pending.is_empty()||self.capture.as_ref().is_some_and(|r|r.available()>0){
            return Err("capture shutdown still has uncommitted input".into());
        }
        self.capture=None;self.transport=None;self.recording=false;
        Ok(())
    }
    fn update_rig(
        &mut self,
        host: &Host,
        position: [f64; 3],
        forward: [f64; 3],
        up: [f64; 3],
    ) -> Result<(), String> {
        let Some(transport) = self.transport.as_mut() else {
            return Ok(());
        };
        let mut routes = Routes::default();
        let mut segments = Vec::new();
        let right = crate::audio::cross(forward, up);
        // Speaker mute gates the callback, not the prepared spatial routes, so
        // re-enabling while the computer owns input can use the current pose.
        if transport.world() {
            // The worker and synchronous adapter publish the same typed
            // observations. A late result from another rig must never drive
            // a new cabinet with a matching array index.
            let rig = &host.ray_audio.engine.rig;
            for (cabinet, response) in self.cabinets.iter().zip(rig) {
                if !response.matches(cabinet) { continue; }
                routes.voices[routes.count] = cabinet.route(position, right, response.pre_falloff);
                routes.count += 1;
                let kind = if response.obstruction.is_some() { "blocked" } else { "visible" };
                segments.push(json!({"from":position,"to":response.obstruction.unwrap_or(cabinet.position),
                    "source":cabinet.id,"kind":kind}));
            }
        }
        // Full publication queues retain the previous complete routing snapshot.
        let _ = transport.routes(routes)?;
        let mut mic_routes=Routes::default();
        if let Some(listener)=host.theatre.microphone_listener() {
            let position=vector(&listener["position"])?;
            let forward=vector(&listener["forward"])?;
            if let Some(state)=host.ray_audio.microphone_terrain.as_ref() {
                for (cabinet,response) in self.cabinets.iter().zip(&state.engine.rig) {
                    if !response.matches(cabinet) { continue; }
                    mic_routes.voices[mic_routes.count] =
                        cabinet.microphone(position,forward,response.pre_falloff);
                    mic_routes.count += 1;
                }
            }
        }
        let _=transport.microphone_routes(mic_routes)?;
        let mut plate_routes=crate::audio::plate_room::RoutesPair::default();
        if transport.world() && host.theatre.venue.is_some() {
            let radiators=crate::theatre::basement::PLATE_RADIATORS.map(|p|host.theatre.world(p));
            if let Some(geometry)=host.ray_audio.terrain_geometry.as_ref() {
                plate_routes.listener=if host.ray_audio.terrain_worker.is_some(){host.ray_audio.terrain_plate.clone()}else{crate::audio::plate_room::routes(&mut self.plate_air[0],geometry.as_ref(),
                    crate::audio::acoustic::Listener{position,forward,up},radiators,self.time,false)?};
            }
            if let Some(listener)=host.theatre.microphone_listener() {
                if let Some(state)=host.ray_audio.microphone_terrain.as_ref() {if let Some(geometry)=state.terrain_geometry.as_ref() {
                    plate_routes.microphone=if state.terrain_worker.is_some(){
                        state.terrain_plate.clone()
                    }else{crate::audio::plate_room::routes(&mut self.plate_air[1],geometry.as_ref(),
                        crate::audio::acoustic::Listener{position:vector(&listener["position"])?,forward:vector(&listener["forward"])?,up:vector(&listener["up"])?},radiators,self.time,true)?};
                }}
            }
        }
        let _=transport.plate_routes(plate_routes)?;
        // The dry routes above remain untouched. Material-aware paths are
        // prepared separately and added by independent callback mixers.
        let mut reflected=crate::audio::transport::ReflectionRoutes {right:crate::audio::unit(right),
            ..Default::default()};
        if transport.world() {
            let mut emitters=self.cabinets.iter().map(crate::audio::reflection_routing::Emitter::cabinet)
                .collect::<Vec<_>>();
            if host.theatre.venue.is_some() {
                for (i,position) in crate::theatre::basement::PLATE_RADIATORS.map(|p|host.theatre.world(p)).into_iter().enumerate() {
                    // Same half-weighted radiation convention as PlateRoom.
                    emitters.push(crate::audio::reflection_routing::Emitter::omni(position,4+i,0.125));
                }
            }
            if let Some(geometry)=host.ray_audio.terrain_geometry.as_ref() {
                if let Some(snapshot)=self.room_reflections.update(geometry.clone(),
                    crate::audio::acoustic::Listener{position,forward,up},emitters.clone(),false,self.time)? {
                    reflected.listener.copy_from_slice(&snapshot.routes[..6]);
                }
            }
            if let Some(listener)=host.theatre.microphone_listener() {
                if let Some(geometry)=host.ray_audio.microphone_terrain.as_ref().and_then(|s|s.terrain_geometry.as_ref()) {
                    if let Some(snapshot)=self.microphone_room_reflections.update(geometry.clone(),
                        crate::audio::acoustic::Listener {position:vector(&listener["position"])?,
                            forward:vector(&listener["forward"])?,up:vector(&listener["up"])?},
                        emitters,true,self.time)? {
                        reflected.microphone.copy_from_slice(&snapshot.routes[..6]);
                    }
                }
            }
        }
        let _=transport.reflection_routes(reflected)?;
        let peaks = transport.peaks();
        self.theatre_audio = json!({"plate":{"destination":"plate","radiators":crate::theatre::basement::PLATE_RADIATORS.map(|p|host.theatre.world(p)),"microphone":host.theatre.microphone_listener(),"model":"kirchhoff_love_modal","mode_budget":crate::audio::plate::MODE_BUDGET},"enabled":transport.world()&&transport.speakers(),"playing":transport.playing(),"cabinets":self.cabinets.iter().map(|c|json!({"id":c.id,"bus":c.bus,"position":c.position,"forward":c.forward,"up":c.up,"horizontal":c.horizontal,"vertical":c.vertical,"omni":c.bus==1,"peak":peaks[c.bus],"gain":c.gain*c.band_gain[if c.bus==1{0}else{1}]})).collect::<Vec<_>>(),"segments":segments});
        Ok(())
    }
    fn close(&mut self, host: &mut Host, failure: Option<&str>) -> Result<(), String> {
        self.visualizations.clear();
        if self.event.is_none() && self.sound.is_none() && self.capture.is_none() {
            return Ok(());
        }
        if let Some(event) = &self.event {
            host.invoke("AudicleSystem.Resume", event.clone())?;
        }
        if let Some(transport) = self.transport.as_mut() {
            transport.set_playing(false);
            transport.set_recording(false);
        }
        let mut first = self.ambience.close(host).err();
        if let Err(e)=host.invoke("BirdSystem.Close", Value::Null) { first.get_or_insert(e); }
        if let Some(sound) = self.sound.clone() {
            let id = sound["entity"].as_u64().ok_or("sound Entity required")?;
            let native_owned = if crate::platform_profile::CURRENT.mobile_audio() {
                host.ios_audio.prepared_entity() == Some(id)
            } else {
                host.audio.prepared_entity() == Some(id)
            };
            let native = if native_owned {
                host.invoke(&format!("{}.Info", backend()), sound.clone())
            } else {
                Ok(Value::Null)
            };
            let vm = if host.chuck.prepared_entity() == Some(id) {
                host.invoke("ChuckConnectionSystem.Telemetry", Value::Null)
            } else {
                Ok(Value::Null)
            };
            self.report = json!({"native":native.unwrap_or_else(|error|json!({"error":error})),"vm":vm.unwrap_or_else(|error|json!({"error":error})),"transport":self.playback_status(),"source_count_max":self.source_count_max,"simulated_seconds":self.time});
            // Preserve all ownership on failure; never drop a VM while the
            // native callback might still be using its transferred output.
            if native_owned {
                if let Err(error) = host.invoke(&format!("{}.Release", backend()), sound.clone()) {
                    return Err(first.map_or(error.clone(), |old| format!("{old}; {error}")));
                }
            }
            if let Err(error)=self.finish_capture_close(host) {
                self.report["capture_close_error"]=json!(error);
                first.get_or_insert(error);
            }
            if host.chuck.prepared_entity() == Some(id) {
                host.invoke(
                    "ChuckConnectionSystem.Release",
                    json!({"output_detached":true}),
                )?;
            }
            // Failed bird lifecycle cleanup retains its event for a retry;
            // a closed VM is treated as already cancelled by BirdSystem.
            host.invoke("EntitySystem.Remove", sound)?;
            self.sound = None;
            // Native ownership is released even if committing captured audio
            // failed. Keep its reader/transport/document until retry succeeds.
            if self.capture.is_none(){self.transport=None;self.capture_pending.clear();}
            self.recording=false;
            self.virtual_mic_available=false;
            self.cabinets.clear();
            self.theatre_audio = Value::Null;
            self.plate_air=Default::default();
            self.room_reflections=Default::default();
            self.microphone_room_reflections=Default::default();
            self.ambient_reflections=Default::default();
            self.microphone_ambient_reflections=Default::default();
        } else if let Err(error)=self.finish_capture_close(host) {
            first.get_or_insert(error);
        }
        self.desktop_capture=Default::default();
        self.desktop_available=false;
        self.desktop_error=None;
        self.desktop_revision=None;
        self.geometry_worker=None;
        self.microphone_geometry_worker=None;
        self.microphone_geometry=None;
        self.microphone_batch_active=false;
        self.next_microphone_geometry_capture=0.;
        if let Err(error) = host.invoke("RayTracedAudioSystem.Invalidate", Value::Null) {
            first.get_or_insert(error);
        }
        if let Some(error) = first {
            return Err(error);
        }
        if let Some(event) = &self.event {
            if let Some(reason) = failure {
                host.invoke(
                    "AudicleSystem.Fail",
                    json!({"audicle":event["audicle"],"reason":reason}),
                )?;
            } else {
                host.invoke("AudicleSystem.Finish", event.clone())?;
            }
            self.event = None;
        }
        self.geometry = None;
        self.geometry_batch_active = false;
        self.next_geometry_capture = 0.;
        Ok(())
    }
}
pub(crate) fn dispatch(host: &mut Host, hook: &str, input: &Value) -> Result<Value, String> {
    host.flush_audio_preparation_events()?;
    let parent = host.active_audicle;
    let mut owner = std::mem::take(&mut host.environment_audio);
    if hook == "Close" { owner.stop_preparation_worker(); }
    let shared = owner.worker.as_ref().map(|worker| worker.state.clone());
    let mut guard = match shared.as_ref() {
        Some(state) => Some(state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)),
        None => None,
    };
    let state = guard.as_deref_mut().unwrap_or(&mut owner);
    let was_active = state.event.is_some() || state.sound.is_some();
    let mut deferred_view = None;
    let mut deferred_native_start = None;
    let result: Result<Value, String> = (|| match hook {
        "Status" => Ok(
            json!({"active":state.event.is_some(),"ambient":state.ambience.snapshot(),"sample_rate":state.rate,"transport":state.playback_status(),"theatre_audio":state.theatre_audio(),"physical_input_ports":state.physical_input_ports,"desktop_audio_available":state.desktop_available,"desktop_audio_error":state.desktop_error,"virtual_mic_available":state.capture.is_some()&&state.virtual_mic_available,"virtual_microphone":host.theatre.microphone_listener(),"browser_preview":state.transport.as_ref().map(|t|state.browser_preview.status(t))}),
        ),
        "PreviewAudio" => {
            let transport=state.transport.as_mut().ok_or("Audio preview requires an active audio device")?;
            if let Some(seconds)=input["fade_out_seconds"].as_f64(){state.browser_preview.fade_out(transport,seconds);}else if input["stop"]==true{state.browser_preview.stop(transport);}else{let path=input["path"].as_str().ok_or("Preview file path required")?;if input["restart"]==true{state.browser_preview.restart(path,state.rate as u32,transport)?;}else{state.browser_preview.toggle(path,state.rate as u32,transport)?;}}
            Ok(state.browser_preview.status(transport))
        },
        "Retrospective" => {
            let playback=state.playback_status();
            let history=state.retrospective.as_mut().ok_or("Capture history is unavailable")?;
            history.inputs=state.physical_input_ports.clone();
            history.buffer.native_dropped_frames=state.capture.as_ref().map_or(0,|r|r.dropped_frames());
            let playhead=playback["position_frame"].as_u64().unwrap_or(0);
            let mut result=history.command(host,input,state.rate as u32,playhead,state.recording)?;
            if input["action"]=="listeners"{result["capture_error"]=json!(state.retrospective_error);result["native_dropped_frames"]=json!(state.capture.as_ref().map_or(0,|r|r.dropped_frames()));}
            Ok(result)
        },
        "DrainCapture" => Ok(json!({"blocks":state.capture_blocks.drain(..).collect::<Vec<_>>(),
            "dropped_blocks":state.capture_observer_dropped,"native_dropped_frames":state.capture.as_ref().map_or(0,|r|r.dropped_frames())})),
        "MidiInput" => {
            let reader=state.capture.as_ref().ok_or("MIDI input requires the native sample clock")?;
            let id=input["track"].as_str().ok_or("MIDI input track required")?;
            let mut event=if let Some((cc,value))=crate::workstation::midi_capture::controller(&input)? {
                json!({"track":id,"source":"keyboard","controller":cc,"value":value})
            } else {
            let pitch=input["pitch"].as_u64().filter(|p|*p<=127).ok_or("MIDI input pitch must be 0..127")?;
            let velocity=input["velocity"].as_f64().filter(|v|v.is_finite()&&(0. ..=1.).contains(v)).ok_or("MIDI input velocity must be 0..1")?;
            let source=input["source"].as_str().unwrap_or("keyboard");
            if !matches!(source,"keyboard"|"preview"){return Err("MIDI input source must be keyboard or preview".into());}
            let tuning_cents=crate::workstation::piano_tuning::cents(&input["tuning_cents"],pitch as u8)?;
            json!({"track":id,"pitch":pitch,"tuning_cents":tuning_cents,"velocity":velocity,"source":source})
            };
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
            if !snapshot["tracks"].as_array().is_some_and(|tracks|tracks.iter().any(|t|t["id"]==id&&t["kind"]=="midi")){return Err("MIDI input target must be an existing MIDI track".into());}
            if state.midi_pending.len()>=8192{return Err("MIDI input queue capacity reached".into());}
            let frame=reader.next_device_frame();
            event["capture_frame"]=json!(frame);
            if crate::platform_profile::CURRENT.browser_host() && event["velocity"]==0. && event["source"]=="keyboard" {
                if let Some(ms)=input["browser_gate_ms"].as_f64().filter(|ms|(0.0..=250.0).contains(ms)) {
                    event["browser_gate_ms"]=json!(ms);
                }
            }
            state.midi_pending.push_back(event);
            Ok(json!({"capture_frame":frame,"queued":true}))
        },
        "Begin" => {
            if state.event.is_some() || state.sound.is_some() {
                return Err("environment audio already prepared".into());
            }
            let world = match input["mode"].as_str() {
                None | Some("world") => true,
                Some("stereo") => false,
                _ => return Err("audio mode must be world or stereo".into()),
            };
            state.retrospective=Default::default();
            state.retrospective_error=None;
            state.time = 0.;
            state.rate = 0;
            state.source_count_max = 0;
            state.report = Value::Null;
            state.geometry = None;
            state.geometry_batch_active = false;
            state.next_geometry_capture = 0.;
            let event = host.invoke("AudicleSystem.Create", Value::Null)?;
            state.event = Some(event.clone());
            let sound = host.invoke(
                "EntitySystem.Create",
                json!({"kind":"sound","source":"embedded_chuck"}),
            )?;
            state.sound = Some(sound.clone());
            let data = host.invoke("EntitySystem.Get", sound.clone())?;
            host.invoke(&format!("{}.Prepare", backend()), data)?;
            let info = host.invoke(&format!("{}.Info", backend()), sound.clone())?;
            let rate = info["sample_rate_hz"]
                .as_f64()
                .filter(|n| n.is_finite() && (8000.0..=192000.0).contains(n))
                .ok_or("native audio sample rate required")?;
            if (rate - rate.round()).abs() > 0.01 {
                return Err("nonintegral native audio rate".into());
            }
            state.rate = rate.round() as u64;
            // Independent histories allocate blocks only for opted-in listeners.
            // The old 30-second MIC/PLAYER buffer is a dormant compatibility API.
            if crate::workstation::retrospective_runtime::ENABLED {
                state.retrospective.get_or_insert_with(Default::default).prepare(state.rate as u32);
            }
            #[cfg(target_os = "wasi")]
            { state.browser_queue_preview = std::env::var("WORMWOOD_BROWSER_PLUGIN_QUEUE").as_deref() == Ok("1");
                state.browser_deep_lookahead = std::env::var("WORMWOOD_BROWSER_DEEP_LOOKAHEAD").as_deref() == Ok("1"); }
            state.preparation_block_frames = info["preparation_frames"].as_u64().or_else(||info["buffer_frames"].as_u64()).or_else(||info["nominal_buffer_frames"].as_u64()).unwrap_or(256).clamp(64,1024) as usize;
            if crate::platform_profile::CURRENT.desktop_plugins() && host.system_enabled("PluginConnectionSystem") && host.system_enabled("AudioWorkstationSystem") {
                host.invoke("AudioWorkstationSystem.PreparePlugins", Value::Null)?;
            }
            if crate::platform_profile::CURRENT.desktop_plugins() && host.system_enabled("PluginConnectionSystem") {
                host.invoke("PluginConnectionSystem.Command", json!({"op":"prepare_rate","sample_rate":state.rate}))?;
            }
            state.physical_input_ports=serde_json::from_value(info["physical_input_ports"].clone()).unwrap_or_default();
            host.invoke(
                "ChuckConnectionSystem.Prepare",
                json!({"entity":sound["entity"],"sample_rate":state.rate}),
            )?;
            let mut transport = host.chuck.take_workstation_transport()?;
            transport.set_preparation_quantum(state.preparation_block_frames);
            state.capture=Some(host.chuck.take_input_capture()?);
            state.virtual_mic_available=false;
            state.capture_pending.clear();state.capture_blocks.clear();state.midi_pending.clear();state.capture_observer_dropped=0;state.capture_discarded_frames=0;
            state.monitor_skipped_frames=0;
            state.recording=false;
            transport.set_monitoring(true);
            transport.set_world(world);
            if host.system_enabled("WorkstationDataSystem"){
                let document=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
                let zero=document["timeline_zero_seconds"].as_f64().unwrap_or(0.);
                transport.initialize_origin((zero*state.rate as f64).round()as u64)?;
            }
            state.cabinets = host.theatre.cabinets();
            if state.cabinets.len() > crate::audio::line_array::MAX_CABINETS {
                return Err("theatre cabinet budget exceeded".into());
            }
            for cabinet in &state.cabinets {
                cabinet.validate()?;
            }
            state.transport = Some(transport);
            state.render_revision = None;
            state.audio_complete = true;
            state.instrument_connected = false;
            state.playback_error = None;
            state.theatre_audio = Value::Null;
            host.invoke(&format!("{}.Attach", backend()), sound.clone())?;
            host.invoke("AudicleSystem.Ready", event.clone())?;
            host.invoke("AudicleSystem.Go", event)?;
            // Start only after the preparation worker has acknowledged readiness.
            // Otherwise input capture accumulates before there is a PCM producer.
            deferred_native_start = Some(sound);
            Ok(
                json!({"sample_rate":state.rate,"native_output_attached":true,"transport":state.playback_status()}),
            )
        }
        "Transport" => {
            let event = state
                .event
                .clone()
                .ok_or("environment audio not prepared")?;
            host.invoke("AudicleSystem.Resume", event)?;
            let action = input["action"]
                .as_str()
                .ok_or("transport action required")?;
            let mode = match input["mode"].as_str() {
                None => None,
                Some("world") => Some(true),
                Some("stereo") => Some(false),
                _ => return Err("audio mode must be world or stereo".into()),
            };
            let start = if let Some(v) = input.get("start_frame") {
                Some(
                    v.as_u64()
                        .filter(|n| *n <= 86400 * state.rate)
                        .ok_or("transport start outside one day")?,
                )
            } else {
                None
            };
            let gain = if let Some(v) = input.get("master_gain") {
                Some(
                    v.as_f64()
                        .filter(|v| v.is_finite() && (0.0..=16.).contains(v))
                        .ok_or("master gain must be within 0..16")? as f32,
                )
            } else {
                None
            };
            let speakers = if action == "speakers" {
                Some(
                    input["enabled"]
                        .as_bool()
                        .ok_or("speaker enabled flag required")?,
                )
            } else {
                None
            };
            if !matches!(
                action,
                "record" | "play" | "pause" | "stop" | "seek" | "mode" | "speakers" | "loop" | "rebase"
            ) {
                return Err("unknown transport action".into());
            }
            if action == "seek" && start.is_none() {
                return Err("seek start_frame required".into());
            }
            let loop_range=if action=="loop" || action=="rebase" {
                let enabled=input["enabled"].as_bool().ok_or("loop enabled flag required")?;
                let a=input["loop_start_frame"].as_u64().ok_or("loop_start_frame required")?;
                let b=input["loop_end_frame"].as_u64().ok_or("loop_end_frame required")?;
                if a>=b || b>state.rate*86400 {return Err("loop must have a positive range within one day".into());}
                Some((enabled,a,b))
            }else{None};
            if action=="rebase" && (mode.is_some()||gain.is_some()||speakers.is_some()){
                return Err("a timeline rebase cannot also change audio mode, gain or speakers".into());
            }
            if action=="record" && state.capture.is_none(){return Err("recording requires the native input capture owner".into());}
            let transport = state
                .transport
                .as_mut()
                .ok_or("workstation transport missing")?;
            if let Some(mode) = mode {
                transport.set_world(mode);
            }
            if let Some(gain) = gain {
                transport.set_gain(gain)?;
            }
            if let Some(enabled) = speakers {
                transport.set_speakers(enabled);
            }
            // Native capture is the normal device path. Apply the validated
            // monitor controls before its transport transition returns early.
            if state.capture.is_some() && matches!(action,"play"|"pause"|"stop"|"seek"|"record") {
                return state.control_capture(host,action,start);
            }
            match action {
                "rebase" => {
                    let shift=input["shift_frames"].as_u64().ok_or("rebase shift_frames required")?;
                    let(enabled,a,b)=loop_range.unwrap();
                    let plan=transport.prepare_rebase(shift,start,(a,b),enabled)?;
                    host.invoke("WorkstationDataSystem.RebaseTimeline",json!({
                        "document_revision":input["document_revision"],"shift_seconds":shift as f64/state.rate as f64}))?;
                    transport.commit_rebase(plan);
                    state.visualizations.clear();state.render_revision=None;
                    // Normal Pump refills next tick. A render failure must not
                    // turn a committed atomic rebase into an ambiguous result.
                }
                "loop" => {
                    let(enabled,start,end)=loop_range.unwrap();
                    transport.set_loop(enabled,start,end)?;
                    state.pump(host,false)?;
                }
                "play" => {
                    let origin=start.unwrap_or_else(||transport.position());
                    host.workstation.with(|d|Ok(d.start_clicks(origin,state.rate as u32,false)))?;
                    state.playback_error = None;
                    if let Some(start) = start {
                        transport.seek(start)?;
                    }
                    state.pump(host, true)?;
                    state.transport.as_mut().unwrap().set_playing(true);
                }
                "pause" => transport.set_playing(false),
                "stop" => {
                    transport.set_playing(false);
                    transport.seek(transport.timeline_zero())?;
                    state.render_revision = None;
                }
                "seek" => {
                    transport.seek(start.unwrap())?;
                    state.pump(host, false)?;
                }
                _ => {}
            }
            Ok(state.playback_status())
        }
        "Pump" => {
            let event = state
                .event
                .clone()
                .ok_or("environment audio not prepared")?;
            host.invoke("AudicleSystem.Resume", event)?;
            if host.invoke(
                &format!("{}.RouteChanged", backend()),
                state.sound.clone().ok_or("sound missing")?,
            )? == true
            {
                return Err("native audio route changed".into());
            }
            state.pump_output(host)?;
            let status=state.playback_status();
            #[cfg(target_arch="wasm32")]
            crate::base_system::layer_one::jack_connection_system::report_status(&host.audio,&status);
            Ok(status)
        }
        "RefreshMix" => {
            let event=state.event.clone().ok_or("environment audio not prepared")?;
            host.invoke("AudicleSystem.Resume",event)?;
            host.invoke("ChuckConnectionSystem.RefreshMix",input.clone())
        },
        "Frame" => {
            let event = state
                .event
                .clone()
                .ok_or("environment audio not prepared")?;
            host.invoke("AudicleSystem.Resume", event)?;
            let dt = input["dt"]
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=0.1).contains(n))
                .ok_or("bounded audio frame time required")?;
            state.time += dt;
            // Fade direct ambient beds and birds; speaker and microphone routing stay independent.
            state.noise_cancellation = if host.audio_workstation.noise_canceling_active() {
                (state.noise_cancellation + dt / 0.35).min(1.)
            } else { 0. };
            let position = vector(&input["position"])?;
            let forward = vector(&input["forward"])?;
            let up = vector(&input["up"])?;
            let sound = state
                .sound
                .clone()
                .ok_or("environment sound Entity missing")?;
            if host.invoke(&format!("{}.RouteChanged", backend()), sound)? == true {
                return Err("native audio route changed".into());
            }
            let birds = host.invoke(
                "BirdSystem.Step",
                json!({"position":position,"up":up,"dt":dt,"time":state.time}),
            )?;
            host.invoke("AudicleSystem.Resume", state.event.clone().unwrap())?;
            let ambient = state.ambience.step(host, position, up, state.time)?;
            let mut sources = birds["sources"].as_array().ok_or("bird sources required")?.clone();
            sources.extend(ambient.iter().cloned());
            host.audio_visualizer.sources=json!(sources);
            state.source_count_max = state.source_count_max.max(sources.len());
            let async_geometry=crate::platform_profile::CURRENT.scene_workers() && !cfg!(test)
                && std::env::var("WORMWOOD_GAME_ACOUSTICS_SYNC").as_deref()!=Ok("1");
            if async_geometry && state.geometry_worker.is_none(){
                state.geometry_worker=Some(crate::base_system::layer_two::terrain_geometry_system::Worker::start()?);
            }
            // A batch keeps its immutable geometry until publication, including
            // while a newer accepted snapshot is constructed in the background.
            if !state.geometry_batch_active {
                if let Some(worker)=state.geometry_worker.as_mut(){
                    if let Some(geometry)=worker.poll()?{state.geometry=Some(std::sync::Arc::new(geometry));}
                }
            }
            if state.geometry.is_none() {
                state.geometry=Some(std::sync::Arc::new(host.invoke("TerrainGeometrySystem.Capture",json!({"position":position,"time":state.time}))?));
                state.next_geometry_capture=state.time+0.4;
            } else if !state.geometry_batch_active && state.time>=state.next_geometry_capture {
                if let Some(worker)=state.geometry_worker.as_mut(){
                    if !worker.busy {
                        worker.submit(host.acoustic_capture_inputs(&json!({"position":position,"time":state.time}))?)?;
                        state.next_geometry_capture=state.time+0.4;
                    }
                } else {
                    state.geometry=Some(std::sync::Arc::new(host.invoke("TerrainGeometrySystem.Capture",json!({"position":position,"time":state.time}))?));
                    state.next_geometry_capture=state.time+0.4;
                }
            }
            let geometry = state
                .geometry
                .as_ref()
                .ok_or("environment geometry missing")?;
            let listener = json!({"position":position,"forward":forward,"up":up});
            let rays=host.advance_terrain_audio(geometry,&listener,&Value::Array(sources.clone()),state.time,&state.cabinets)?;
            let mic_listener=host.theatre.microphone_listener();
            if let Some(mic)=mic_listener.as_ref() {
                // Listener-relative invisible wind/insect sources are duplicated
                // at the capsule, never inserted into the player's source list.
                let mic_ambient=state.ambience.microphone_sources(host,vector(&mic["position"])?,vector(&mic["up"])?,state.time)?;
                let mut mic_sources=birds["sources"].as_array().ok_or("bird sources required")?.clone();
                mic_sources.extend(mic_ambient.iter().cloned());
                // The receiver keeps geometry around its own capsule even when
                // the player walks beyond the theatre's capture radius.
                if async_geometry && state.microphone_geometry_worker.is_none() {
                    state.microphone_geometry_worker=Some(crate::base_system::layer_two::terrain_geometry_system::Worker::start()?);
                }
                if !state.microphone_batch_active {
                    if let Some(worker)=state.microphone_geometry_worker.as_mut() {
                        if let Some(g)=worker.poll()? {state.microphone_geometry=Some(std::sync::Arc::new(g));}
                    }
                }
                if state.microphone_geometry.is_none() {
                    state.microphone_geometry=Some(std::sync::Arc::new(host.invoke("TerrainGeometrySystem.Capture",json!({"position":mic["position"],"time":state.time}))?));
                    state.next_microphone_geometry_capture=state.time+0.4;
                } else if !state.microphone_batch_active && state.time>=state.next_microphone_geometry_capture {
                    if let Some(worker)=state.microphone_geometry_worker.as_mut() {
                        if !worker.busy {worker.submit(host.acoustic_capture_inputs(&json!({"position":mic["position"],"time":state.time}))?)?;state.next_microphone_geometry_capture=state.time+0.4;}
                    } else {
                        state.microphone_geometry=Some(std::sync::Arc::new(host.invoke("TerrainGeometrySystem.Capture",json!({"position":mic["position"],"time":state.time}))?));
                        state.next_microphone_geometry_capture=state.time+0.4;
                    }
                }
                let mic_rays=host.advance_terrain_microphone(state.microphone_geometry.as_ref().unwrap(),mic,&Value::Array(mic_sources.clone()),state.time,&state.cabinets)?;
                state.microphone_batch_active=mic_rays["batch_active"].as_bool().ok_or("microphone batch state required")?;
                let mut mic_routes=host.invoke("SoundPhysicsSystem.ApplyMicrophone",json!({"listener":mic,"sources":mic_rays["sources"],"sample_rate":state.rate}))?;
                if let Some(rows)=mic_routes["sources"].as_array_mut() {
                    rows.retain(|r|mic_sources.iter().any(|s|s["id"]==r["id"]));
                    for row in rows {
                        if let Some(source)=mic_ambient.iter().find(|s|s["id"]==row["id"]) {
                            row["gain"]=json!(row["gain"].as_f64().unwrap_or(0.)*source["ambient_gain"].as_f64().unwrap_or(0.));
                        }
                    }
                }
                host.invoke("ChuckConnectionSystem.SetMicrophoneRoutes",mic_routes)?;
                if let Some(geometry)=host.ray_audio.microphone_terrain.as_ref().and_then(|s|s.terrain_geometry.as_ref()).cloned() {
                    let emitters=reflected_emitters(&mic_rays["sources"],&mic_sources,&mic_ambient)?;
                    if let Some(snapshot)=state.microphone_ambient_reflections.update(geometry,
                        crate::audio::acoustic::Listener {position:vector(&mic["position"])?,
                            forward:vector(&mic["forward"])?,up:vector(&mic["up"])?},
                        emitters,true,state.time)? {
                        host.chuck.set_reflection_routes(snapshot,true)?;
                    }
                }
            } else {
                host.invoke("ChuckConnectionSystem.SetMicrophoneRoutes",json!({"sources":[],"available":false}))?;
                host.chuck.set_reflection_routes(crate::audio::reflection_routing::Snapshot::default(),true)?;
            }
            let batch_active = rays["batch_active"]
                .as_bool()
                .ok_or("ray batch state required")?;
            if state.geometry_batch_active && !batch_active {
                state.next_geometry_capture = state.time + 0.4;
            }
            state.geometry_batch_active = batch_active;
            state.update_rig(host, position, forward, up)?;
            state.pump_output(host)?;
            let mut routes = host.invoke(
                "SoundPhysicsSystem.Apply",
                json!({"listener":listener,"sources":rays["sources"],"sample_rate":state.rate}),
            )?;
            // Filter stale ray publications immediately when a water source leaves.
            if let Some(rows)=routes["sources"].as_array_mut() {
                rows.retain(|r| sources.iter().any(|s|s["id"]==r["id"]));
                for row in rows {
                    if state.ambience.submerged() && row["channel"] != 11 {
                        row["hf_alpha"]=json!(1. - (-2. * std::f64::consts::PI * 600. / state.rate as f64).exp());
                    }
                    if let Some(source)=ambient.iter().find(|s|s["id"]==row["id"]) {
                        row["gain"]=json!(row["gain"].as_f64().unwrap_or(0.) * source["ambient_gain"].as_f64().unwrap_or(0.) * (1. - state.noise_cancellation));
                    } else if birds["sources"].as_array().unwrap().iter().any(|source|source["id"]==row["id"]) {
                        row["gain"]=json!(row["gain"].as_f64().unwrap_or(0.) * (1. - state.noise_cancellation));
                    }
                }
            }
            host.invoke("ChuckConnectionSystem.SetRoutes", routes)?;
            if let Some(geometry)=host.ray_audio.terrain_geometry.as_ref().cloned() {
                let emitters=reflected_emitters(&rays["sources"],&sources,&ambient)?;
                if let Some(mut snapshot)=state.ambient_reflections.update(geometry,
                    crate::audio::acoustic::Listener{position,forward,up},emitters,false,state.time)? {
                    snapshot.right=crate::audio::unit(crate::audio::cross(forward,up));
                    // Scale the published copy, keeping the worker's cached routes unmodified.
                    for source in birds["sources"].as_array().unwrap() {
                        if let Some(bus)=source["channel"].as_u64().and_then(|bus|usize::try_from(bus).ok()) {
                            if let Some(route)=snapshot.routes.get_mut(bus) {
                                route.gain *= (1. - state.noise_cancellation) as f32;
                            }
                        }
                    }
                    host.chuck.set_reflection_routes(snapshot,false)?;
                }
            }
            if input["view"].is_object() {
                let mut view = input["view"].clone();
                view["time"] = json!(state.time);
                view["theatre_audio"] = state.theatre_audio();
                let mut instances = view["instances"].as_array().cloned().unwrap_or_default();
                instances.extend(
                    birds["instances"]
                        .as_array()
                        .ok_or("bird instances required")?
                        .iter()
                        .cloned(),
                );
                view["instances"] = json!(instances);
                deferred_view = Some(view);
            }
            Ok(
                json!({"instances":birds["instances"],"time":state.time,"audio_version":rays["version"],"transport":state.playback_status(),"theatre_audio":state.theatre_audio()}),
            )
        }
        "Close" => {
            state.close(host, None)?;
            Ok(state.report.clone())
        }
        _ => Err("unknown environment audio hook".into()),
    })();
    // Native graphics submission can block for shader preparation. Release
    // audio ownership before invoking it so the preparation worker continues.
    drop(guard);
    let result = result.and_then(|value| {
        if let Some(view) = deferred_view { host.invoke("AppearanceSystem.View", view)?; }
        Ok(value)
    });
    let mut guard = shared.as_ref().map(|state|state.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    let state = guard.as_deref_mut().unwrap_or(&mut owner);
    let result = match result {
        Err(error)
            if hook != "Close"
                && hook != "Status"
                && !matches!(hook,"Transport"|"MidiInput"|"DrainCapture"|"Retrospective")
                && !(hook == "Begin" && was_active) =>
        {
            match state.close(host, Some(&error)) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(format!("{error}; environment audio cleanup: {cleanup}")),
            }
        }
        result => result,
    };
    let closed = state.event.is_none() && state.sound.is_none() && state.capture.is_none();
    drop(guard);
    drop(shared);
    if closed {
        if let Some(mut worker) = owner.worker.take() { owner = worker.take_state(); }
    }
    let result = if hook == "Begin" && result.is_ok() {
        #[cfg(not(target_arch="wasm32"))]
        let started = host.audio_preparation_context().and_then(|context| {
            let sound = deferred_native_start.ok_or("native audio activation was not prepared")?;
            owner.prepare_before_native_start(context, |_|host.invoke(&format!("{}.Start", backend()), sound).map(|_|()))
        });
        #[cfg(target_arch="wasm32")]
        let started = (||{owner.pump(host,true)?;host.invoke(&format!("{}.Start",backend()),deferred_native_start.ok_or("browser audio activation missing")?).map(|_|())})();
        match started {
            Ok(()) => result.map(|mut value| { value["transport"]=owner.playback_status(); value }),
            Err(error) => {
                let cleanup = owner.close(host, Some(&error));
                Err(cleanup.err().map_or(error.clone(), |cleanup|format!("{error}; {cleanup}")))
            }
        }
    } else { result };
    host.environment_audio = owner;
    host.active_audicle = parent.filter(|id| host.audicles.live(*id));
    result
}

#[cfg(test)]
mod physical_plate_control_tests {
    use super::*;
    #[test]
    fn plate_record_toggle_preserves_ringing_and_paused_seek_resets_it() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-plate-control-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        let mut state=State::default();let mut output=state.test_prepare_transport(8000,Value::Null);
        let _writer=state.test_attach_capture();
        let producer=state.transport.as_mut().unwrap();producer.set_world(true);producer.set_monitoring(true);
        let mut routes=crate::audio::plate_room::RoutesPair::default();routes.microphone.count=1;
        let voice=&mut routes.microphone.voices[0];voice.bus=0;voice.left=0.5;voice.right=0.5;voice.bands=[1.;3];
        producer.plate_routes(routes).unwrap();
        state.capture_transition(&mut host,true,false,0).unwrap();
        let mut drive=[0.;512];drive[0]=1.;
        state.transport.as_mut().unwrap().enqueue_plate_outputs(&[[0.;4];512],None,Some(&drive),true,true).unwrap();
        output.begin_block();for _ in 0..512 {output.frame();}
        state.capture_transition(&mut host,true,true,512).unwrap();
        state.transport.as_mut().unwrap().enqueue_plate_outputs(&[[0.;4];512],None,Some(&[0.;512]),true,true).unwrap();
        output.begin_block();let mut peak=0f32;
        for _ in 0..512 {output.frame();peak=peak.max(output.microphone_sample().abs());}
        assert!(peak>1e-7,"recording starts without resetting the vibrating plate");
        state.control_capture(&mut host,"pause",None).unwrap();
        state.control_capture(&mut host,"seek",Some(0)).unwrap();
        state.transport.as_mut().unwrap().enqueue_plate_outputs(&[[0.;4];512],None,Some(&[0.;512]),true,false).unwrap();
        output.begin_block();for _ in 0..512 {output.frame();assert_eq!(output.microphone_sample(),0.);}
        drop(output);drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }
}

#[cfg(test)]
mod source_observation_tests {
    use super::*;

    #[test]
    fn preparation_worker_is_ready_before_native_activation() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-preparation-ready-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        let mut state=State::default();let _output=state.test_prepare_transport(48000,json!({"audicle":99}));
        let _capture=state.test_attach_capture();
        let mut activated=false;
        state.prepare_before_native_start(host.audio_preparation_context().unwrap(),|state| {
            let status=state.playback_status();
            assert_eq!(status["preparation_worker"],true);
            assert_eq!(status["preparation_ready"],true);
            assert_eq!(status["queued_frames"],0);
            activated=true;Ok(())
        }).unwrap();
        assert!(activated);state.stop_preparation_worker();
        assert_eq!(state.playback_status()["preparation_ready"],false);
        drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn native_activation_failure_joins_worker_and_preserves_accepted_capture() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-preparation-activation-failure-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        let mut state=State::default();let event=json!({"audicle":99});let _output=state.test_prepare_transport(48000,event.clone());
        let mut capture=state.test_attach_capture();
        let result=state.prepare_before_native_start(host.audio_preparation_context().unwrap(),|state| {
            assert_eq!(state.playback_status()["preparation_ready"],true);
            // A native driver can deliver a callback before reporting failure.
            assert!(capture.push(crate::audio::input_capture::Frame{generation:1,..Default::default()}));
            Err("synthetic native activation failure".into())
        });
        assert_eq!(result.unwrap_err(),"synthetic native activation failure");
        assert!(state.worker.is_none());assert!(!state.preparation_active);assert!(!state.preparation_ready);
        assert_eq!(state.event,Some(event));assert!(state.transport.is_some());assert!(state.capture.is_some());
        let retained=state.capture.as_ref().unwrap().available()+state.capture_pending.len()+state.playback_status()["queued_frames"].as_u64().unwrap() as usize;
        assert_eq!(retained,1,"the callback frame remains owned for ordinary cleanup");
        drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn preparation_worker_keeps_pcm_running_while_control_thread_is_blocked() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-independent-audio-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        let mut edit=|hook:&str,mut request:Value| {
            request["document_revision"]=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["revision"].clone();
            host.invoke(hook,request).unwrap();
        };
        edit("WorkstationDataSystem.PutTrack",json!({"id":"signal","name":"Signal","kind":"audio"}));
        edit("WorkstationDataSystem.SetTrackMix",json!({"id":"signal","output_bus_l":"L","output_bus_r":"R"}));
        edit("WorkstationDataSystem.PutSource",json!({"id":"constant","sample_rate":48000,"channels":1,"samples":vec![0.25f32;48000]}));
        edit("WorkstationDataSystem.PutClip",json!({"id":"clip","track":"signal","kind":"audio","source":"constant","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":1.}));
        let mut state=State::default();
        let mut output=state.test_prepare_transport(48000,Value::Null);
        state.preparation_block_frames=128;
        state.transport.as_mut().unwrap().set_preparation_quantum(128);
        state.transport.as_mut().unwrap().set_playing(true);
        state.start_preparation_worker(host.audio_preparation_context().unwrap()).unwrap();
        // Start from a fully prepared queue, then consume much more than its
        // capacity while the main/graphics thread makes no Host/Pump calls.
        for _ in 0..200 {
            if state.playback_status()["queued_frames"].as_u64().unwrap_or(0)>=256 {break;}
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let consumer=std::thread::spawn(move || {
            let mut heard=0usize;
            for _ in 0..100 {
                output.begin_block();
                for _ in 0..128 {
                    let frame=output.frame();
                    if (frame[0]-0.25).abs()<1e-6 && (frame[1]-0.25).abs()<1e-6 {heard+=1;}
                }
                output.end_block(128);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            heard
        });
        // Joining the fake hardware intentionally blocks the control thread.
        // A graphics-thread producer would exhaust even the old 100ms queue.
        let heard=consumer.join().unwrap();
        state.stop_preparation_worker();
        assert_eq!(heard,12800,"every consumed frame must retain the source sample");
        let status=state.playback_status();
        assert_eq!(status["underruns"],0);
        assert!(status["preparation_ticks"].as_u64().unwrap()>10);
        assert!(status["error"].is_null(),"{status}");
        host.flush_audio_preparation_events().unwrap();
        drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn preparation_worker_monitors_native_capture_while_control_thread_is_blocked() {
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-independent-capture-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"input","name":"Input","kind":"audio"})).unwrap();
        host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"input","input_monitor_mode":2,"stereo_input_pair_12":true,"output_bus_l":"L","output_bus_r":"R"})).unwrap();
        let mut state=State::default();let mut output=state.test_prepare_transport(48000,Value::Null);
        state.preparation_block_frames=128;state.transport.as_mut().unwrap().set_preparation_quantum(128);
        let(mut writer,reader)=input_capture::prepare(48000).unwrap();state.capture=Some(reader);
        let sample=|i:usize|{let x=(i+1) as f32/32768.;[x,-x]};
        for i in 0..256 {let mut frame=Frame{generation:1,physical_count:2,..Frame::default()};frame.physical[..2].copy_from_slice(&sample(i));assert!(writer.push(frame));}
        state.start_preparation_worker(host.audio_preparation_context().unwrap()).unwrap();
        for _ in 0..200 {if state.playback_status()["queued_frames"].as_u64().unwrap_or(0)>=256{break;}std::thread::sleep(std::time::Duration::from_millis(1));}
        let device=std::thread::spawn(move||{
            for block in 0..100 {
                output.begin_block();
                for i in 0..128 {assert_eq!(output.frame(),sample(block*128+i));}
                output.end_block(128);
                for i in 0..128 {let mut frame=Frame{generation:output.capture_generation(),physical_count:2,playback_sequence:output.capture_sequence(),..Frame::default()};frame.physical[..2].copy_from_slice(&sample(256+block*128+i));assert!(writer.push(frame));}
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        // The real capture branch must keep processing without application Pump.
        device.join().unwrap();state.stop_preparation_worker();
        let status=state.playback_status();assert_eq!(status["underruns"],0);assert_eq!(status["capture_dropped_frames"],0);assert_eq!(status["position_frame"],0);assert!(status["error"].is_null(),"{status}");
        drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn native_capture_worker_monitors_stopped_and_commits_armed_pcm_at_consumed_clock() {
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let output=std::env::temp_dir().join(format!("wormwood-track-io-capture-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&output).unwrap();
        let mut edit=|hook:&str,mut input:Value| {
            input["document_revision"]=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["revision"].clone();
            host.invoke(hook,input).unwrap();
        };
        edit("WorkstationDataSystem.PutTrack",json!({"id":"mic","name":"Mic","kind":"audio"}));
        edit("WorkstationDataSystem.SetTrackMix",json!({"id":"mic","input_monitor_mode":2,"arm_mode":1,"output_bus_l":"L","output_bus_r":"R"}));
        let mut state=State::default();let mut device=state.test_prepare_transport(8000,Value::Null);
        let(mut input,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);
        for sample in [0.25,-0.25] {let mut f=Frame{generation:1,physical_count:1,..Frame::default()};f.physical[0]=sample;assert!(input.push(f));}
        state.pump_capture(&mut host,true).unwrap();device.begin_block();
        assert_eq!(device.frame(),[0.25,0.25]);assert_eq!(device.frame(),[-0.25,-0.25]);device.end_block(2);
        assert_eq!(device.capture_position(),(0,false));
        state.capture_transition(&mut host,true,true,0).unwrap();
        let generation=state.transport.as_ref().unwrap().generation();
        for (at,sample) in [0.5,-0.5].into_iter().enumerate(){let mut f=Frame{generation,playback_position:at as u64,playing:true,recording:true,physical_count:1,..Frame::default()};f.physical[0]=sample;assert!(input.push(f));}
        state.pump_capture(&mut host,true).unwrap();device.begin_block();
        assert_eq!(device.frame(),[0.5,0.5]);assert_eq!(device.frame(),[-0.5,-0.5]);device.end_block(2);
        assert_eq!(device.capture_position(),(2,true));
        let status=host.invoke("WorkstationDataSystem.CaptureStatus",Value::Null).unwrap();
        assert_eq!(status["record_enabled_tracks"],json!(["mic"]));assert_eq!(status["pending_frames"],2);
        state.capture_transition(&mut host,false,false,2).unwrap();
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();
        assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);assert_eq!(snapshot["clips"][0]["start_seconds"],0.);
        let replay=host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":8000,"start_frame":0,"frames":2})).unwrap();
        assert_eq!(replay["lsffr"],json!([[0.5,0.,0.,0.5],[-0.5,0.,0.,-0.5]]));
        assert_eq!(state.capture_blocks.len(),2);
        drop(host);let _=std::fs::remove_dir_all(output);
    }

    #[test]
    fn full_song_preview_drop_play_and_preview_again() {
        if std::env::var_os("WORMWOOD_TEST_IMPORTED_SONGS").is_none(){return;}
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-full-song-transport-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        let path=root.join("USER/USER_SAMPLES/Last_Christmas_Single_Version.wav");
        let mut state=State::default();let mut output=state.test_prepare_transport(48000,Value::Null);
        fn audition(state:&mut State,host:&mut Host,output:&mut crate::audio::transport::Output,path:&std::path::Path){
            state.browser_preview.toggle(path.to_str().unwrap(),48000,state.transport.as_mut().unwrap()).unwrap();
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
            while state.browser_preview.status(state.transport.as_ref().unwrap())["loading"]==true {
                assert!(std::time::Instant::now()<deadline);state.pump(host,false).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(state.browser_preview.status(state.transport.as_ref().unwrap())["error"].is_null());
            let mut heard=false;
            for _ in 0..188 {state.pump(host,false).unwrap();output.begin_block();for _ in 0..256 {heard|=output.frame().iter().any(|v|v.abs()>0.00001);}output.end_block(256);}
            assert!(heard,"browser preview must produce audible PCM");
            state.browser_preview.stop(state.transport.as_mut().unwrap());
        }
        audition(&mut state,&mut host,&mut output,&path);
        host.invoke("WorkstationDataSystem.ImportAudio",json!({"document_revision":0,"path":path,"start_seconds":0.,"sample_rate":48000})).unwrap();
        let(mut input,reader)=input_capture::prepare(48000).unwrap();state.capture=Some(reader);
        let playing=state.control_capture(&mut host,"play",Some(48000)).unwrap();assert_eq!(playing["playing"],true);
        let generation=state.transport.as_ref().unwrap().generation();
        for at in 0..256 {assert!(input.push(Frame{generation,device_frame:at,playback_position:48000+at,playing:true,..Frame::default()}));}
        state.pump(&mut host,false).unwrap();output.begin_block();
        assert!((0..256).map(|_|output.frame()).any(|f|f.iter().any(|v|v.abs()>0.00001)),"imported timeline must produce audible PCM");
        assert!(state.playback_error.is_none());
        state.control_capture(&mut host,"pause",None).unwrap();
        audition(&mut state,&mut host,&mut output,&path);
        drop(state);drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn metronome_count_in_holds_the_cursor_and_excludes_preroll_from_recording(){
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-count-in-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"mic","name":"Mic","kind":"audio"})).unwrap();
        host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"mic","arm_mode":1,"input_monitor_mode":2,"output_bus_l":"L","output_bus_r":"R"})).unwrap();
        // Set up the stock insert directly. PluginConnectionSystem.Command
        // is scheduled by the insert UI, not by this audio-worker fixture.
        host.workstation.with(|doc|{
            let added=doc.plugins.command(&json!({"op":"add","track":"mic","track_kind":"audio","stock":"Metronome"}))?;
            doc.plugins.command(&json!({"op":"stock_parameter","id":added["inserts"][0]["id"],"parameter":"count","value":1}))
        }).unwrap();
        let mut state=State::default();let mut output=state.test_prepare_transport(8000,Value::Null);
        let(mut writer,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);
        state.control_capture(&mut host,"record",Some(8000)).unwrap();
        output.begin_block();
        let mut peak=0f32;
        let mut downbeat=0f32;
        for i in 0..4016 {
            if i==256 {
                output.end_block(256);
                state.pump_capture(&mut host,true).unwrap();
                assert!(state.capture_blocks.is_empty());
                output.begin_block();
            }
            let (position,playing)=output.capture_position();
            assert_eq!(output.counting_in(),i<4000);
            assert_eq!(position,8000+(i as u64).saturating_sub(4000));
            let mut f=Frame{generation:output.capture_generation(),playback_position:position,
                playback_sequence:output.capture_sequence(),playing,recording:output.capture_recording(),
                counting_in:output.counting_in(),physical_count:1,..Frame::default()};
            f.physical[0]=if i<4000{0.1}else{0.7};
            assert!(writer.push(f));
            let audio=output.frame();
            if i<4000{peak=peak.max(audio[0].abs());}
            else{downbeat=downbeat.max(audio[0].abs());}
        }
        output.end_block(4016-256);
        assert!(peak>0.01);
        assert!(downbeat>0.01);
        state.pump_capture(&mut host,false).unwrap();
        state.capture_transition(&mut host,false,false,8016).unwrap();
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();
        assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);
        let replay=host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":8000,"start_frame":7999,"frames":18})).unwrap();
        for i in 0..18 {
            let expected=if i==0||i==17{0.}else{0.7};
            assert!((replay["lsffr"][i][0].as_f64().unwrap()-expected).abs()<1e-6);
        }
        drop(host);let _=std::fs::remove_dir_all(directory);
    }

    #[test]
    fn one_sample_loop_capture_is_one_worker_block_and_one_decoded_source() {
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let directory=std::env::temp_dir().join(format!("wormwood-loop-capture-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&directory).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"mic","name":"Mic","kind":"audio"})).unwrap();
        host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"mic","arm_mode":1,"input_monitor_mode":2,"output_bus_l":"L","output_bus_r":"R"})).unwrap();
        let mut state=State::default();let mut output=state.test_prepare_transport(8000,Value::Null);
        let(mut writer,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);
        state.transport.as_mut().unwrap().set_loop(true,7,8).unwrap();
        state.capture_transition(&mut host,true,true,7).unwrap();let generation=state.transport.as_ref().unwrap().generation();
        for i in 0..4096 {let mut f=Frame{generation,playback_position:7,playback_sequence:i,playing:true,recording:true,physical_count:1,..Frame::default()};f.physical[0]=if i==4095{0.8}else{0.25};assert!(writer.push(f));}
        state.pump_capture(&mut host,true).unwrap();assert_eq!(state.render_calls_last_pump,1);assert_eq!(state.capture_blocks.len(),1);assert_eq!(state.capture_blocks[0]["frames"],4096);assert_eq!(state.capture_blocks[0]["loop_start_frame"],7);
        output.begin_block();for _ in 0..4096{output.frame();}output.end_block(4096);
        assert_eq!(output.capture_position(),(7,true));assert_eq!(output.capture_sequence(),4096);
        state.capture_transition(&mut host,false,false,7).unwrap();let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();
        assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);assert_eq!(snapshot["sources"].as_array().unwrap().len(),1);
        let replay=host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":8000,"start_frame":7,"frames":1})).unwrap();
        assert!((replay["lsffr"][0][0].as_f64().unwrap()-0.8).abs()<1e-6);
        drop(host);let _=std::fs::remove_dir_all(directory);
    }
    #[test]
    fn stop_and_visible_pause_recover_rejected_capture_and_commit_accepted_audio() {
        use crate::audio::input_capture::{self,Frame};
        for action in ["pause","stop"] {
            let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let out=std::env::temp_dir().join(format!("wormwood-capture-recovery-{}-{action}",crate::platform_runtime::process_id()));
            let mut host=Host::load_paths(root,&out).unwrap();
            host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"mic","name":"Mic","kind":"audio"})).unwrap();
            host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"mic","arm_mode":1})).unwrap();
            host.invoke("WorkstationDataSystem.RebaseTimeline",json!({"document_revision":2,"shift_seconds":1.})).unwrap();
            let mut state=State::default();let _device=state.test_prepare_transport(8000,Value::Null);
            let plan=state.transport.as_ref().unwrap().prepare_rebase(8000,Some(8000),(8000,16000),false).unwrap();
            state.transport.as_mut().unwrap().commit_rebase(plan);
            let(mut writer,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);
            state.capture_transition(&mut host,true,true,8000).unwrap();
            let generation=state.transport.as_ref().unwrap().generation();
            let mut frame=Frame{generation,playing:true,recording:true,physical_count:1,playback_position:8000,..Frame::default()};frame.physical[0]=0.5;writer.push(frame);
            state.pump_capture(&mut host,false).unwrap();
            // A malformed later frame remains pending after a worker failure.
            state.capture_pending.push_back(Frame{generation,playing:true,recording:true,physical_count:1,playback_position:9000,device_frame:1,..Frame::default()});
            state.playback_error=Some("capture rejected".into());state.recording=false;
            let status=state.control_capture(&mut host,action,None).unwrap();
            assert_eq!(status["playing"],false);assert_eq!(status["recording"],false);assert_eq!(status["capture_recovery_discarded_frames"],1);
            if action=="stop"{assert_eq!(status["position_frame"],8000);}
            let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);
            assert_eq!(host.invoke("WorkstationDataSystem.CaptureStatus",Value::Null).unwrap()["pending_frames"],0);
            drop(host);let _=std::fs::remove_dir_all(out);
        }
    }
    #[test]
    fn detached_capture_shutdown_drains_full_queue_and_commits_once() {
        use crate::audio::input_capture::{self,Frame};
        for virtual_input in [false,true] {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));let out=std::env::temp_dir().join(format!("wormwood-capture-shutdown-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&out).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"mic","name":"Mic","kind":"audio"})).unwrap();host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"mic","arm_mode":1,"use_virtual_input":virtual_input,"output_bus_l":"L","output_bus_r":"R"})).unwrap();
        let mut state=State::default();let _output=state.test_prepare_transport(8000,Value::Null);state.preparation_block_frames=128;let(mut writer,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);state.capture_transition(&mut host,true,true,0).unwrap();let generation=state.transport.as_ref().unwrap().generation();
        for i in 0..32767 {let mut frame=Frame{generation,playing:true,recording:true,physical_count:1,virtual_mic_available:virtual_input,virtual_mic:0.5,playback_position:i,playback_sequence:i,..Frame::default()};frame.physical[0]=0.25;assert!(writer.push(frame));}
        drop(writer);state.finish_capture_close(&mut host).unwrap();assert!(state.capture.is_none());assert!(state.transport.is_none());
        let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);assert_eq!(snapshot["clips"][0]["duration_seconds"],32767./8000.);
        state.finish_capture_close(&mut host).unwrap();assert_eq!(host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["revision"],snapshot["revision"]);
        let replay=host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":8000,"start_frame":0,"frames":2})).unwrap();
        let expected=if virtual_input{0.5}else{0.25};
        assert_eq!(replay["lsffr"],json!([[expected,0.,0.,expected],[expected,0.,0.,expected]]));
        drop(host);let _=std::fs::remove_dir_all(out);
        }
    }
    #[test]
    fn late_monitor_skips_only_old_audio_and_preserves_the_whole_take() {
        use crate::audio::input_capture::Frame;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = std::env::temp_dir().join(format!("wormwood-late-monitor-{}",crate::platform_runtime::process_id()));
        let mut host = Host::load_paths(root,&out).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"mic","name":"Mic","kind":"audio"})).unwrap();
        host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"mic","input_monitor_mode":2,"arm_mode":1,"output_bus_l":"L","output_bus_r":"R"})).unwrap();
        let mut state = State::default();
        let mut output = state.test_prepare_transport(48000,Value::Null);
        let mut writer = state.test_attach_capture();
        state.preparation_block_frames = 128;
        state.preparation_active = true;
        state.transport.as_mut().unwrap().set_preparation_quantum(128);
        state.capture_transition(&mut host,true,true,0).unwrap();
        let generation = state.transport.as_ref().unwrap().generation();
        // The first 128 frames are already queued when the worker falls behind.
        // Preserve them, skip stale monitoring and recover at the latest 128.
        const TOTAL: usize = 9857;
        let sample = |i: usize| (i+1) as f32 / 16384.;
        for i in 0..TOTAL {
            let mut frame = Frame {generation, playing:true, recording:true, physical_count:1,
                playback_position:i as u64, playback_sequence:i as u64, ..Frame::default()};
            frame.physical[0] = sample(i);
            assert!(writer.push(frame));
            if i==127 {state.pump_capture(&mut host,true).unwrap();}
        }
        for _ in 0..5 {state.pump_capture(&mut host,true).unwrap();}
        assert_eq!(state.playback_status()["queued_frames"],256);
        assert_eq!(state.monitor_skipped_frames,(TOTAL-256) as u64);
        assert_eq!(state.capture_discarded_frames,0);
        assert_eq!(state.capture.as_ref().unwrap().dropped_frames(),0);
        output.begin_block();
        for i in (0..128).chain(TOTAL-128..TOTAL) {
            assert_eq!(output.frame(), [sample(i);2]);
        }
        output.end_block(256);
        let status = host.invoke("WorkstationDataSystem.CaptureStatus",Value::Null).unwrap();
        assert_eq!(status["pending_frames"],TOTAL);
        state.capture_transition(&mut host,false,false,TOTAL as u64).unwrap();
        let snapshot = host.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();
        assert_eq!(snapshot["clips"].as_array().unwrap().len(),1);
        for start in (0..TOTAL).step_by(1024) {
            let count = (TOTAL-start).min(1024);
            let replay = host.invoke("WorkstationDataSystem.RenderRange",json!({"document_revision":snapshot["revision"],"sample_rate":48000,"start_frame":start,"frames":count})).unwrap();
            for i in 0..count {assert_eq!(replay["lsffr"][i][0].as_f64().unwrap() as f32,sample(start+i));}
        }
        drop(state); drop(host);
        let _ = std::fs::remove_dir_all(out);
    }

    // Exercise the real keyboard maps, native capture clock, document instrument,
    // output queue and mixer. Delay is counted in samples, independent of CI speed.
    #[test]
    fn keyboard_monitor_recovers_after_a_producer_stall() {
        use crate::audio::input_capture::Frame;
        use crate::workstation::midi_keyboard::{Keys, Sender};
        const BLOCK: usize = 256;
        let mut worst = 0;
        for mode in ["qwerty", "piano", "chords"] {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let out = std::env::temp_dir().join(format!("wormwood-key-delay-{}-{mode}", crate::platform_runtime::process_id()));
            let mut host = Host::load_paths(root, &out).unwrap();
            host.invoke("WorkstationDataSystem.PutTrack", json!({"document_revision":0,"id":"keys","name":"Keys","kind":"midi"})).unwrap();
            host.invoke("WorkstationDataSystem.SetTrackMix", json!({"document_revision":1,"id":"keys","output_bus_l":"L","output_bus_r":"R"})).unwrap();
            let mut state = State::default();
            let mut output = state.test_prepare_transport(48000, Value::Null);
            state.preparation_block_frames = BLOCK;
            state.preparation_active = true;
            state.transport.as_mut().unwrap().set_preparation_quantum(BLOCK);
            let mut writer = state.test_attach_capture();
            let frame = Frame {generation:1, ..Frame::default()};
            // A stall must not turn spare ring storage into permanent monitoring delay.
            for _ in 0..16383 { assert!(writer.push(frame)); }
            for _ in 0..40 { state.pump_capture(&mut host, true).unwrap(); }
            let queued = state.playback_status()["queued_frames"].as_u64().unwrap();
            host.environment_audio = state;
            let mut sender = Sender::default();
            let mut keys = Keys::default();
            keys.focused = true;
            match mode {
                "qwerty" => {sender.choose_full(); keys.full[12] = true;}
                "piano" => {sender.choose_mode(false); keys.down[4] = true;}
                _ => {sender.choose_mode(true); keys.chords[3] = true;}
            }
            sender.update(&keys, Some("keys"), false, 0., None);
            let events = sender.events();
            assert_eq!(events.len(), if mode == "chords" {3} else {1});
            for e in &events {
                let ack = host.invoke("EnvironmentAudioSystem.MidiInput", e.request()).unwrap();
                assert_eq!(ack["capture_frame"], 16383);
                sender.acknowledge(e);
            }
            let mut state = std::mem::take(&mut host.environment_audio);
            let mut onset = None;
            for block in 0..72 {
                output.begin_block();
                for i in 0..BLOCK {
                    if output.frame()[0].abs() > 0.000001 {
                        onset.get_or_insert(block * BLOCK + i);
                    }
                    assert!(writer.push(frame));
                }
                output.end_block(BLOCK);
                state.pump_capture(&mut host, true).unwrap();
                if onset.is_some() {break;}
            }
            let onset = onset.expect("keyboard must sound");
            eprintln!("{mode}: {queued} queued frames, first nonzero sample at {onset}");
            worst = worst.max(onset);
            assert_eq!(state.capture.as_ref().unwrap().dropped_frames(), 0);
            drop(state); drop(host);
            let _ = std::fs::remove_dir_all(out);
        }
        assert!(worst <= 2 * BLOCK + 1, "late keyboard onset at {worst} samples");
    }

    #[test]
    fn midi_input_adapter_uses_native_clock_and_does_not_close_on_invalid_event() {
        use crate::audio::input_capture::{self,Frame};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let output=std::env::temp_dir().join(format!("wormwood-track-io-midi-{}",crate::platform_runtime::process_id()));
        let mut host=Host::load_paths(root,&output).unwrap();
        host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":0,"id":"keys","name":"Keys","kind":"midi"})).unwrap();
        host.invoke("WorkstationDataSystem.SetTrackMix",json!({"document_revision":1,"id":"keys","output_bus_l":"L","output_bus_r":"R"})).unwrap();
        let mut state=State::default();let mut device=state.test_prepare_transport(8000,Value::Null);
        let(mut input,reader)=input_capture::prepare(8000).unwrap();state.capture=Some(reader);host.environment_audio=state;
        assert!(host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":"keys","pitch":999,"velocity":1.})).is_err());
        assert!(host.environment_audio.capture.is_some());
        let queued=host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":"keys","pitch":69,"velocity":1.})).unwrap();
        assert_eq!(queued["capture_frame"],0);
        let mut state=std::mem::take(&mut host.environment_audio);
        for _ in 0..512{assert!(input.push(Frame{generation:1,..Frame::default()}));}
        state.pump_capture(&mut host,true).unwrap();device.begin_block();
        let sounded=(0..512).fold(false,|heard,_|{let value=device.frame()[0];heard||value.abs()>0.01});
        assert!(sounded);device.end_block(512);
        assert_eq!(state.capture_blocks[0]["midi_events"][0]["capture_frame"],0);
        assert!(state.midi_pending.is_empty());
        host.environment_audio=state;
        assert_eq!(host.invoke("EnvironmentAudioSystem.MidiInput",json!({"track":"keys","pitch":69,"velocity":0.})).unwrap()["capture_frame"],512);
        drop(host);let _=std::fs::remove_dir_all(output);
    }

    fn packet(generation: u64, revision: u64, start: u64, end: u64, sequence: u64) -> (u64, Value) {
        (generation, json!({"revision":revision,"sample_rate":48000,
            "start_frame":start,"end_frame":end,"sequence":sequence,"tracks":[]}))
    }

    fn transport(generation: u64, start: u64, position: u64) -> Value {
        json!({"playing":true,"generation":generation,"played_generation":generation,
            "generation_start_frame":start,"position_frame":position,"sample_rate":48000})
    }

    #[test]
    fn source_observation_waits_for_complete_block_and_selects_latest_consumed() {
        let packets = VecDeque::from([
            packet(1,7,0,1024,1), packet(1,7,1024,2048,2), packet(1,7,2048,4096,3),
        ]);
        assert!(selected_visualization(&packets,&transport(1,0,1023),Some(7),48000).is_none());
        let first = selected_visualization(&packets,&transport(1,0,1024),Some(7),48000).unwrap();
        assert_eq!(first["sequence"],1);
        let second = selected_visualization(&packets,&transport(1,0,3000),Some(7),48000).unwrap();
        assert_eq!(second["sequence"],2);
        let last = selected_visualization(&packets,&transport(1,0,4096),Some(7),48000).unwrap();
        assert_eq!(last["sequence"],3);
    }

    #[test]
    fn source_observation_rejects_old_generation_pre_seek_history_revision_and_rate() {
        let packets = VecDeque::from([
            packet(1,7,0,1024,1), packet(2,7,3072,4096,2), packet(2,7,4096,5120,3),
        ]);
        let mut status = transport(2,4096,5120);
        status["played_generation"] = json!(1);
        assert!(selected_visualization(&packets,&status,Some(7),48000).is_none());
        status["played_generation"] = json!(2);
        status["position_frame"] = json!(4096);
        assert!(selected_visualization(&packets,&status,Some(7),48000).is_none());
        status["position_frame"] = json!(5120);
        assert_eq!(selected_visualization(&packets,&status,Some(7),48000).unwrap()["sequence"],3);
        assert!(selected_visualization(&packets,&status,Some(8),48000).is_none());
        assert!(selected_visualization(&packets,&status,None,48000).is_none());
        assert!(selected_visualization(&packets,&status,Some(7),44100).is_none());
        status["sample_rate"] = json!(44100);
        assert!(selected_visualization(&packets,&status,Some(7),44100).is_none());
    }

    #[test]
    fn source_observation_pause_suppresses_display_without_discarding_queued_future() {
        let mut packets = VecDeque::from([
            packet(1,7,0,1024,1), packet(1,7,1024,2048,2), packet(1,7,2048,4096,3),
        ]);
        let mut status = transport(1,0,2048);
        status["playing"] = json!(false);
        assert!(selected_visualization(&packets,&status,Some(7),48000).is_none());
        prune_visualizations(&mut packets,&status,Some(7),48000);
        assert_eq!(packets.len(),2);
        assert_eq!(packets[0].1["sequence"],2);
        assert_eq!(packets[1].1["sequence"],3);
        status["playing"] = json!(true);
        assert_eq!(selected_visualization(&packets,&status,Some(7),48000).unwrap()["sequence"],2);
    }

    #[test]
    fn source_observation_cache_prunes_old_metadata_and_bounds_future_packets() {
        let mut packets = VecDeque::from([
            packet(1,7,0,1,1), packet(2,6,0,1,2), packet(2,7,0,1,3), packet(2,7,1,2,4),
        ]);
        for frame in 2..202 { packets.push_back(packet(2,7,frame,frame+1,frame+3)); }
        let status = transport(2,0,2);
        prune_visualizations(&mut packets,&status,Some(7),48000);
        assert_eq!(packets.len(),VISUALIZATION_PACKETS);
        assert_eq!(packets[0].1["sequence"],4);
        assert!(packets.iter().all(|(generation,value)| *generation==2 && value["revision"]==7));
        assert_eq!(selected_visualization(&packets,&status,Some(7),48000).unwrap()["sequence"],4);
        assert!(packets.iter().all(|(_,value)| value.get("samples").is_none()));
        prune_visualizations(&mut packets,&transport(3,500,500),Some(7),48000);
        assert!(packets.is_empty());
    }
    #[test]
    fn loop_observations_use_consumed_sequence_across_wrapped_clock() {
        let mut first=packet(1,7,3,5,1);first.1["transport_end_sequence"]=json!(2);
        let mut second=packet(1,7,2,5,2);second.1["transport_end_sequence"]=json!(5);
        let mut future=packet(1,7,2,5,3);future.1["transport_end_sequence"]=json!(8);
        let mut packets=VecDeque::from([first,second,future]);
        let mut status=transport(1,3,2);status["consumed_sequence"]=json!(5);
        assert_eq!(selected_visualization(&packets,&status,Some(7),48000).unwrap()["sequence"],2);
        prune_visualizations(&mut packets,&status,Some(7),48000);
        assert_eq!(packets.len(),2);assert_eq!(packets[0].1["sequence"],2);
    }

}
