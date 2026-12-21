//! Bounded control/worker-side rendering, never invoked from an audio callback.
//! Cardinal's unwarped clip addressing, MIDI event clock and four-bus mixer.
//! MIDI schedules remain available; the explicit cardinal_sine adapter renders
//! the authored Cardinal ChucK-lane timbre without loading an external plugin.
use super::{
    automation,
    document::{Content, State, Track},
    source_analysis::Observation,
};
use serde_json::{Value, json};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Source {
    pub sample_rate: u32,
    pub channels: usize,
    pub samples: super::pcm::Samples,
}
fn rate(input: &Value) -> Result<u32, String> {
    input["sample_rate"]
        .as_u64()
        .filter(|v| (8000..=192000).contains(v))
        .map(|v| v as u32)
        .ok_or_else(|| "sample_rate must be an integer within 8000..192000".into())
}
impl Source {
    pub fn parse(input: &Value) -> Result<Self, String> {
        let sample_rate = rate(input)?;
        let channels = input["channels"]
            .as_u64()
            .filter(|v| *v == 1 || *v == 2)
            .ok_or("source channels must be 1 or 2")? as usize;
        let values = input["samples"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 393216 && v.len() % channels == 0)
            .ok_or("source needs complete interleaved frames, at most 393216 values")?;
        let samples = values
            .iter()
            .map(|v| {
                v.as_f64()
                    .filter(|v| v.is_finite() && v.abs() <= 64.)
                    .map(|v| v as f32)
                    .ok_or_else(|| "source samples must be finite within +/-64".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            sample_rate,
            channels,
            samples: samples.into(),
        })
    }
    pub fn snapshot(&self, id: &str) -> Value {
        json!({"id":id,"sample_rate":self.sample_rate,"channels":self.channels,
            "frames":self.samples.len()/self.channels})
    }
    pub(super) fn stereo(&self, frame: usize) -> [f32; 2] {
        let left = self.samples[frame * self.channels];
        [
            left,
            if self.channels == 1 {
                left
            } else {
                self.samples[frame * self.channels + 1]
            },
        ]
    }
}

fn frame(time: f64, rate: u32) -> u64 {
    (time * rate as f64).round() as u64
}
fn audible(track: &Track, any_solo: bool) -> bool {
    !track.mute && (!any_solo || track.solo)
}

// Cardinal DawFaderSystem::faderValueToGain: normalized control, not PCM gain.
fn fader_gain(value: f64) -> f32 {
    if value <= 0.02 {
        0.
    } else {
        10f64.powf((-60. + (value - 0.02) / 0.98 * 65.) / 20.) as f32
    }
}

// Preserve normal overlap priority unless the user paired these two edges.
// A moved, duplicated or trimmed region must still line up at both edges.
fn paired(a:&AudioRegion<'_>, b:&AudioRegion<'_>, rate:u32)->bool {
    let (left,right)=if a.start<b.start {(a,b)}else{(b,a)};
    let n=left.end.saturating_sub(right.start);
    left.style.cross_out.is_some() && left.style.cross_out==right.style.cross_in
        && n>0 && left.start<right.start && left.end<right.end
        && frame(left.fade_out,rate).abs_diff(n)<=1 && frame(right.fade_in,rate).abs_diff(n)<=1
}
struct AudioRegion<'a> {
    phase:usize,
    loop_range:Option<[usize;2]>,
    length:u64,gain:f32,style:super::clip_editing::Style,fade_in:f64,fade_out:f64,
    track: usize,
    source: &'a Source,
    start: u64,
    end: u64,
    offset: usize,
}
struct ControlRegion {
    generator: Option<super::automation_3d::Generator>,
    sample_rate: f64,
    modulation: bool,
    target: usize,
    owner: usize,
    start: u64,
    end: u64,
    points: Vec<automation::Point>,
}
impl ControlRegion {
    fn value(&self,at:u64)->f64 {
        let offset=(at-self.start)as f64;
        self.generator.as_ref().map_or_else(||automation::evaluate_mode(&self.points,offset,self.modulation),|g|g.evaluate(offset/self.sample_rate).wrapped)
    }
}
struct MidiVoice {
    track: usize,
    on: u64,
    off: u64,
    frequency: f64,
    bend_phase: [f64;20],
    velocity: f64,
}
impl MidiVoice {
    fn sample(&self, at: u64, rate: u32) -> f32 {
        if at < self.on || self.frequency >= rate as f64 * 0.49 {
            return 0.;
        }
        let t = (at - self.on) as f64 / rate as f64;
        let held = (self.off - self.on) as f64 / rate as f64;
        // ChuckLaneSystem.cpp defaultChuckCode: SinOsc, gain .16,
        // ADSR (5ms, 40ms, .35, 120ms). MIDI supplies pitch and gate length.
        let attack_decay = |seconds: f64| {
            if seconds < 0.005 {
                seconds / 0.005
            } else if seconds < 0.045 {
                1. - 0.65 * (seconds - 0.005) / 0.04
            } else {
                0.35
            }
        };
        let envelope = if t < held {
            attack_decay(t)
        } else {
            attack_decay(held) * (1. - (t - held) / 0.12).clamp(0., 1.)
        };
        (0.16 * self.velocity * envelope * (std::f64::consts::TAU * self.frequency * held * super::note_bend::phase(&self.bend_phase,t/held)).sin())
            as f32
    }
}

/// All output channels use the requested audio sample clock. The master gain
/// affects only the listening fold and stereo mix export.
struct PreparedRange {
    graph: super::channels::PreparedChannels,
    graph_gains: Vec<Vec<f32>>,
    clock: super::render_clock::Clock,
    controls: Vec<ControlRegion>,
    events: Vec<Value>,
    active_notes: Vec<Value>,
    midi_notes: usize,
    needs_instrument: bool,
    rate: u32,
    master_gain: f32,
    observe: bool,
    monitor_only: bool,
    builtin: bool,
    any_solo: bool,
}

pub(super) fn render(state: &State, input: &Value) -> Result<Value, String> {
    render_with_lanes(state, input, None)
}

/// The offline writer takes all lanes from one graph pass. Running the
/// graph separately for each lane would change sidechain and routing state.
pub(super) fn render_with_lanes(
    state: &State,
    input: &Value,
    lanes: Option<&mut Vec<Vec<[f32;2]>>>,
) -> Result<Value, String> {
    let (mut range, live_midi) = prepare(state, input, None)?;
    let tracks: Vec<_> = state.track_order.iter().map(|id| &state.tracks[id]).collect();
    while let Some(node) = range.graph.next()? {
        range.graph.stage_sidechains(state,node)?;
        if let Some(track) = tracks.get(node) {
            let input_latency=range.graph.input_latency(node);
            let pcm = range.graph.pcm_mut(node);
            if !state.freeze.frozen(&track.id) && state.plugins.has_track(&track.id, false) {
                super::plugin_render::process_latency_clocked(
                    state, &track.id, pcm, range.rate, &range.clock,
                    !audible(track, range.any_solo), live_midi, !range.monitor_only,input_latency,
                )?;
            }
            if !audible(track, range.any_solo) {
                pcm.fill([0.; 2]);
            }
        } else {
            range.graph.process_channel(node, state, range.rate, &range.clock, range.monitor_only)?;
        }
        range.graph.finish(state,node, &range.graph_gains)?;
    }
    finish(state, input, range, lanes)
}

type LiveMidi<'a> = (u64, &'a [super::midi_capture::Voice]);

fn prepare<'a>(state: &'a State, input: &Value, projected_midi: Option<LiveMidi<'a>>)
    -> Result<(PreparedRange, Option<LiveMidi<'a>>), String>
{
    let rate = rate(input)?;
    let flag = |name: &str| -> Result<bool, String> {
        input
            .get(name)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| format!("{name} must be boolean"))
            })
            .transpose()
            .map(|value| value.unwrap_or(false))
    };
    let analyze = flag("analyze_visualization")?;
    let publish = flag("publish_visualization")?;
    let observe = analyze || publish;
    let monitor_only = flag("monitor_only")?;
    let builtin = match input.get("instrument") {
        None | Some(Value::Null) => false,
        Some(Value::String(name)) if name == "cardinal_sine" => true,
        _ => return Err("unsupported instrument; available builtin is cardinal_sine".into()),
    };
    let start = input["start_frame"]
        .as_u64()
        .ok_or("start_frame required")?;
    let frames = input["frames"]
        .as_u64()
        .filter(|v| (1..=4096).contains(v))
        .ok_or("frames must be within 1..4096")? as usize;
    let live_inputs = super::track_input_block::Block::parse(&input["live_inputs"],frames)?;
    let live_midi = match projected_midi {
        Some(projected) => Some(projected),
        None => input.get("capture_start_frame").map(|v| {
            let at=v.as_u64().ok_or("capture_start_frame must be an integer")?;
            state.recording.midi.voices(at,frames,rate).map(|voices|(at,voices))
        }).transpose()?,
    };
    start.checked_add(frames as u64).ok_or("render range overflows the sample clock")?;
    let render_clock=super::render_clock::Clock::parse(input,start,frames)?;
    let (source_start,source_end)=render_clock.bounds();
    let master_gain = match input.get("master_gain") {
        None => 1.,
        Some(v) => v
            .as_f64()
            .filter(|v| v.is_finite() && (0.0..=16.).contains(v))
            .ok_or("master_gain must be finite within 0..16")? as f32,
    };
    let tracks: Vec<_> = state
        .track_order
        .iter()
        .map(|id| &state.tracks[id])
        .collect();
    let rack=super::drum_rack::Render::prepare(state,&tracks,rate,monitor_only,input["capture_start_frame"].as_u64().or(Some(start)),&render_clock)?;
    let any_solo = tracks.iter().any(|t| !matches!(t.kind.as_str(),"cc"|"cc3d"|"meter") && t.solo);
    let mut audio = Vec::new();
    let mut controls = Vec::new();
    // (frame, off-before-on, track order, clip order, note order, payload)
    let mut events = Vec::new();
    let mut active_notes = Vec::new();
    let mut midi_notes = 0usize;
    let mut needs_instrument = false;
    let mut midi_voices = Vec::new();
    let playback_clips=state.audio_playlists.playback_clips(state);
    for (track_index, track) in tracks.iter().enumerate() {
        for (clip_index, clip) in playback_clips.iter().enumerate() {
            if monitor_only || clip.style.muted || clip.track != track.id {
                continue;
            }
            let first = frame(clip.start, rate);
            // Region extent belongs to its own source clock. Fractional moves
            // must not add a source frame through absolute endpoint rounding.
            let last = first + frame(clip.duration(), rate).max(1);
            match &clip.content {
                Content::Audio { source, offset, .. }
                    if audible(track, any_solo) && !(live_inputs.is_some() && track.io.monitors_input()) && last > source_start && first < source_end =>
                {
                    let Some((source,offset)) = super::warp_treatment::render_source(state, &clip.id, source,*offset)? else {continue};
                    if source.sample_rate != rate && !state.musical_time.allow_rate_conversion {
                        return Err(
                            "source sample rate must match render rate; resample before PutSource"
                                .into(),
                        );
                    }
                    let offset = frame(offset, rate) as usize;
                    // Cardinal's unwarped path copies only available source
                    // frames; clip duration and the silent tail remain intact.
                    let available=((source.samples.len()/source.channels)as f64/source.sample_rate as f64*rate as f64).round()as u64;
                    let available=available.saturating_sub(offset as u64);
                    let loop_range=clip.loop_range.map(|[a,b]|[frame(a,rate)as usize,frame(b,rate)as usize]).filter(|r|r[1]>r[0]&&r[1]<=available as usize);
                    let last=if loop_range.is_some(){last}else{last.min(first.saturating_add(available))};
                    if last<=source_start {continue;}
                    audio.push(AudioRegion { phase:frame(clip.window.as_ref().map_or(0.,|w|w.offset),rate)as usize,loop_range,
                        length:frame(clip.duration(),rate).max(1),gain:clip.gain as f32,style:clip.style,fade_in:clip.fade_in,fade_out:clip.fade_out,
                        track: track_index,
                        source,
                        start: first,
                        end: last,
                        offset,
                    });
                }
                Content::Midi { bpm, notes, .. } if audible(track, any_solo)&&!super::rhythm_performance::suppressed(&track.id) => {
                    needs_instrument |= !track.default_sound_muted && state.drum_rack.channel(&track.id).is_none() && !state.plugins.has_track(&track.id,true) && notes.iter().any(|note| !note.muted && note.velocity > 0.);
                    for (note_index,(on_seconds,off_seconds,note)) in clip.midi_events(source_start as f64/rate as f64-0.12,source_end as f64/rate as f64)?.into_iter().enumerate(){
                        let on=frame(on_seconds,rate);let off=frame(off_seconds,rate).max(on+1);
                        if builtin && !track.default_sound_muted && state.drum_rack.channel(&track.id).is_none() && !state.plugins.has_track(&track.id,true) && on < source_end && off.saturating_add(frame(0.12, rate)) > source_start {
                            if midi_voices.len() >= 128 {
                                return Err(
                                    "builtin instrument exceeds 128 voices in render range".into(),
                                );
                            }
                            midi_voices.push(MidiVoice {
                                track: track_index,
                                on,
                                off,
                                frequency: super::piano_tuning::frequency(note.pitch,note.tuning_cents),
                                bend_phase: super::note_bend::phase_coefficients(note.bend),
                                velocity: note.velocity,
                            });
                        }
                        if on < source_end && off > source_start {
                            midi_notes += 1;
                        }
                        let note_data = json!({"track":track.id,"clip":clip.id,"note":note.id,
                            "pitch":note.pitch,"tuning_cents":note.tuning_cents,"velocity":note.velocity});
                        if on < start && off > start {
                            let mut held = note_data.clone();
                            held["off_frame"] = json!(off);
                            active_notes.push(held);
                        }
                        for (at, order, kind) in [(on, 1, "note_on"), (off, 0, "note_off")] {
                            for offset in render_clock.offsets(at){
                                let offset=offset as u64;
                                let mut event=note_data.clone();event["frame"]=json!(at);
                                event["offset_frame"]=json!(offset);event["kind"]=json!(kind);
                                // Bounded event reporting. DSP desired-note state
                                // uses its own span plan, never this metadata list.
                                if events.len()>=65536{return Err("loop MIDI metadata exceeds 65536 events per block".into());}
                                events.push((offset,order,track_index,clip_index,note_index,event));
                            }
                        }
                    }
                }
                Content::Cc3d {generator,..} if last>source_start && first<source_end => {
                    if let Some(target)=&track.gain_target {
                        let target=tracks.iter().position(|t|&t.id==target).ok_or("missing 3D CC target track")?;
                        controls.push(ControlRegion{generator:Some(generator.clone()),sample_rate:rate as f64,modulation:false,target,owner:track_index,start:first,end:last,points:Vec::new()});
                    }
                }
                Content::Cc { points, .. } if last > source_start && first < source_end => {
                    if let Some(target) = &track.gain_target {
                        let target = tracks
                            .iter()
                            .position(|t| &t.id == target)
                            .ok_or("missing CC target track")?;
                        // Quantize only at the selected audio rate, never to musical time.
                        let mut points: Vec<_> = points
                            .iter()
                            .map(|p| automation::Point {
                                offset_seconds: if track.cc_mod {p.offset_seconds * rate as f64}else{frame(p.offset_seconds, rate) as f64},
                                value: p.value,
                            })
                            .collect();
                        points.sort_by(|a, b| {
                            a.offset_seconds
                                .total_cmp(&b.offset_seconds)
                                .then(a.value.total_cmp(&b.value))
                        });
                        controls.push(ControlRegion {
                            generator:None,sample_rate:rate as f64,
                            modulation: track.cc_mod,
                            target,
                            owner: track_index,
                            start: first,
                            end: last,
                            points,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    let mut live_voices=Vec::new();
    if let Some((capture_start,voices))=live_midi {
        let capture_end = capture_start.checked_add(frames as u64).ok_or("live MIDI capture clock overflow")?;
        for voice in voices {
            if !voice.sounds_in(capture_start, capture_end, rate) { continue; }
            let Some((index,track))=tracks.iter().enumerate().find(|(_,t)|t.id==voice.track) else {continue;};
            if !audible(track,any_solo) || (!voice.preview&&!track.io.monitors_input()){continue;}
            let off=voice.off.unwrap_or(u64::MAX);
            needs_instrument |= !track.default_sound_muted && state.drum_rack.channel(&track.id).is_none() && !state.plugins.has_track(&track.id,true) && voice.on<capture_start+frames as u64 && off>capture_start;
            if builtin&&!track.default_sound_muted&&state.drum_rack.channel(&track.id).is_none()&&!state.plugins.has_track(&track.id,true){
                if live_voices.len()+midi_voices.len()>=128{return Err("builtin instrument exceeds 128 live/clip voices".into());}
                live_voices.push(MidiVoice{bend_phase:super::note_bend::phase_coefficients(0.),track:index,on:voice.on,off,frequency:super::piano_tuning::frequency(voice.pitch,voice.tuning_cents),velocity:voice.velocity});
            }
        }
    }
    events.sort_by(|a, b| (a.0, a.1, a.2, a.3, a.4).cmp(&(b.0, b.1, b.2, b.3, b.4)));
// Process hosted chains in blocks, retaining their tails across consecutive
// producer ranges. Muted/solo-excluded tracks receive silence and note-offs.
let mut raw_pcm=Vec::with_capacity(tracks.len());
for (j,track) in tracks.iter().enumerate() {
    let mut pcm=vec![[0.;2];frames];
    for (i,sample) in pcm.iter_mut().enumerate(){let at=render_clock.at(i);
        let mut previous:Option<&AudioRegion<'_>>=None;
        for region in audio.iter().filter(|r|r.track==j){if at>=region.start&&at<region.end{
            let index=region.offset+region.loop_range.map_or((at-region.start)as usize,|[a,b]|a+((at-region.start)as usize+region.phase)%(b-a));
            let value=if region.source.sample_rate==rate {region.source.stereo(index)}else{
                let ratio=region.source.sample_rate as f64/rate as f64;
                let loops=region.loop_range.map(|[a,b]|[((region.offset+a)as f64*ratio).round()as usize,((region.offset+b)as f64*ratio).round()as usize]).filter(|r|r[1]>r[0]);
                super::sample_rate::sample(region.source,index as f64*ratio,rate,loops)
            };
            let gain=region.gain*super::clip_fades::envelope(at-region.start,region.length,region.fade_in,region.fade_out,rate,region.style);
            if previous.is_some_and(|p|paired(p,region,rate)) {
                sample[0]+=value[0]*gain;
                sample[1]+=value[1]*gain;
            } else {
                *sample=value.map(|s|s*gain);
            }
            previous=Some(region);
        }}
        let drum=if audible(track,any_solo){rack.sample(j,at,i)}else{[0.;2]};sample[0]+=drum[0];sample[1]+=drum[1];
        for voice in midi_voices.iter().filter(|v|v.track==j){let v=voice.sample(at,rate);sample[0]+=v;sample[1]+=v;}
        if let Some((capture_start,_))=live_midi {for voice in live_voices.iter().filter(|v|v.track==j){let v=voice.sample(capture_start+i as u64,rate);sample[0]+=v;sample[1]+=v;}}
        if track.kind=="audio"&&track.io.monitors_input()&&audible(track,any_solo){if let Some(inputs)=&live_inputs{*sample=inputs.sample(track.io,i);}}
    }
    // Keep the click out of offline bounces, stems and frozen clips.
    if input["metronome_live"]==true && !monitor_only && audible(track,any_solo) {
        state.plugins.clicks.borrow().mix(&track.id,&mut pcm,rate,|i|render_clock.at(i));
    }
    raw_pcm.push(pcm);
}
let mut graph_gains=vec![vec![0.;frames];tracks.len()];
for i in 0..frames{let at=render_clock.at(i);for(j,t)in tracks.iter().enumerate(){graph_gains[j][i]=t.gain;}let mut applied=[false;64];for c in &controls{if !applied[c.owner]&&at>=c.start&&at<c.end{graph_gains[c.target][i]=fader_gain(c.value(at));applied[c.owner]=true;}}}
let graph = super::channels::PreparedChannels::prepare(
    state, &tracks, raw_pcm, rate, &render_clock, monitor_only, live_inputs.is_some(),
)?;
// Fader automation acts on the same source samples as the delayed audio.
for (i,gains) in graph_gains.iter_mut().enumerate(){
    let mut stereo:Vec<_>=gains.iter().map(|v|[*v;2]).collect();
    state.delay_compensation.borrow_mut().apply(&format!("gain:{}",tracks[i].id),graph.output_latency(i),&mut stereo,&render_clock,rate)?;
    for (gain,sample) in gains.iter_mut().zip(stereo){*gain=sample[0];}
}
Ok((PreparedRange {
    graph, graph_gains, clock: render_clock, controls, active_notes,
    events: events.into_iter().map(|event| event.5).collect(),
    midi_notes, needs_instrument, rate, master_gain, observe, monitor_only, builtin, any_solo,
}, live_midi))
}

fn finish(state: &State, input: &Value, range: PreparedRange, lanes:Option<&mut Vec<Vec<[f32;2]>>>) -> Result<Value, String> {
    let PreparedRange {
        graph, clock: render_clock, controls, active_notes, events, midi_notes,
        needs_instrument, rate, master_gain, observe, builtin, any_solo, ..
    } = range;
    let frames = render_clock.frames;
    let start = render_clock.start;
    let end = start.checked_add(frames as u64).ok_or("render range overflows the sample clock")?;
    let tracks: Vec<_> = state.track_order.iter().map(|id| &state.tracks[id]).collect();
    let graph_latency=graph.total_latency();
    let summer_active=input["stem_export"]!=true && state.timeline_summer.borrow_mut().enabled();
    let summer_delays=if summer_active || lanes.is_some(){(0..tracks.len()).map(|i|graph_latency.saturating_sub(graph.output_latency(i))).collect::<Vec<_>>()}else{vec![]};
    let (plugin_pcm, mut graph_stems, direct_matrix, channel_meters) = graph.complete()?;
    if let Some(outputs) = lanes {
        // Same post-insert, post-fader feeds and latency alignment used by
        // the timeline summer, before matrix processing or stereo folding.
        outputs.clear();
        for (i, t) in tracks.iter().enumerate().filter(|(_, t)| matches!(t.kind.as_str(), "audio" | "midi")) {
            let mut pcm: Vec<_> = plugin_pcm[i].iter().zip(&range.graph_gains[i])
                .map(|(f, gain)| if audible(t, any_solo) { f.map(|x| x * gain) } else { [0.;2] })
                .collect();
            state.delay_compensation.borrow_mut().apply(
                &format!("export-lane:{}", t.id), summer_delays[i], &mut pcm, &render_clock, rate,
            )?;
            outputs.push(pcm);
        }
        return Ok(json!({"audio_complete": !needs_instrument || builtin}));
    }
    let groovebox=super::drum_rack::standalone_pcm(state,rate,range.monitor_only,input["capture_start_frame"].as_u64().or(Some(start)),&render_clock)?;
    for (frame,sample) in graph_stems.iter_mut().zip(&groovebox){frame[0]+=sample[0];frame[3]+=sample[1];}
    let mut buses = vec![[0f32; 4]; frames];
    let mut preview_pcm=input["preview_track"].as_str().map(|_|vec![[0f32;2];frames]);
    let mut freeze_pcm= input["freeze_track"].as_str().map(|_|vec![[0f32;2];frames]);
    let mut track_gains = vec![vec![0f32; frames]; tracks.len()];
    let mut observations: Vec<_> = if observe {
        tracks
            .iter()
            .map(|track| {
                (track.kind == "audio" || ((builtin || state.drum_rack.channel(&track.id).is_some() || state.plugins.has_track(&track.id,true)) && track.kind == "midi"))
                    .then(|| Observation::new(frames))
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut meter_peaks=[0f32;64];
    let mut master_meter_peaks=[0f32;4];
    let mut track_automated = [false; 64];
    let mut gains = [0f32; 64];
    for (i, output) in buses.iter_mut().enumerate() {
        let at = render_clock.at(i);
        for (j, track) in tracks.iter().enumerate() {
            gains[j] = track.gain;
        }
        // First active clip per CC track, last active CC track per target.
        let mut applied = [false; 64];
        let mut automated = [false; 64];
        for c in &controls {
            if !applied[c.owner] && at >= c.start && at < c.end {
                gains[c.target] =
                    fader_gain(c.value(at));
                applied[c.owner] = true;
                automated[c.target] = true;
            }
        }
        let mut track_pcm = [[0f32; 2]; 64];
        for (j, track) in tracks.iter().enumerate() {
            track_pcm[j]=plugin_pcm[j][i];
            track_gains[j][i] = gains[j];
            track_automated[j] |= automated[j];
            if track.kind == "audio" || ((builtin || state.drum_rack.channel(&track.id).is_some() || state.plugins.has_track(&track.id,true)) && track.kind == "midi") {
                if observe {
                    observations[j]
                        .as_mut()
                        .unwrap()
                        .push(track_pcm[j], gains[j], automated[j]);
                }
                if input["freeze_track"]==track.id {if let Some(pcm)=freeze_pcm.as_mut(){pcm[i]=track_pcm[j];}}
                let post_gain=track_pcm[j].map(|v|v*gains[j]);
                if input["preview_track"]==track.id {if let Some(pcm)=preview_pcm.as_mut(){pcm[i]=post_gain;}}
                if observe{let mut routed=[0.;4];track.route.add(post_gain,&mut routed);meter_peaks[j]=meter_peaks[j].max(routed.iter().map(|v|v.abs()).fold(0.,f32::max));}
                // Final output is accumulated by the stereo routing graph.
            }
        }
        *output=graph_stems[i];
        for b in state.buses.rows.iter().filter(|b|b.kind=="matrix"){if let Some(feed)=direct_matrix.get(&b.id){output[b.input]+=feed[i];}}
        if observe {for b in 0..4{master_meter_peaks[b]=master_meter_peaks[b].max(output[b].abs());}}
    }
    // master_stereo is the historic API name for the headphone tap. No
    // mandatory mix or master track sits upstream of the physical outputs.
    let (matrix_pcm,mut master,mut bus_meters)=super::buses::render(state,&graph_stems,&direct_matrix,rate,&render_clock,master_gain,input["stem_export"]!=true,graph_latency)?;
    if let (Some(all),Some(channels))=(bus_meters.as_array_mut(),channel_meters.as_array()){all.extend(channels.iter().cloned());}
    if summer_active {
        let mut feeds=Vec::new();
        for (i,t) in tracks.iter().enumerate().filter(|(_,t)|matches!(t.kind.as_str(),"audio"|"midi")){
            let mut pcm:Vec<_>=plugin_pcm[i].iter().zip(&range.graph_gains[i]).map(|(f,g)|if audible(t,any_solo){f.map(|x|x*g)}else{[0.;2]}).collect();
            state.delay_compensation.borrow_mut().apply(&format!("summer-tap:{}",t.id),summer_delays[i],&mut pcm,&render_clock,rate)?;
            feeds.push((t,pcm));
        }
        let taps: Vec<_> = feeds.iter().map(|(track, pcm)| {
            let mut ports = [track.route.left, track.route.right].map(|bus| bus.map_or(-1, |b| b.index() as i32));
            if !track.output.is_empty() {
                ports = [-1; 2];
                let mut output = track.output.as_str();
                for _ in 0..state.buses.rows.len() {
                    let Some(bus) = state.buses.rows.iter().find(|bus| bus.id == output) else { break };
                    if bus.kind == "matrix" {
                        ports = [bus.input as i32; 2];
                        break;
                    }
                    if bus.kind != "channel" { break; }
                    output = &bus.output;
                }
            }
            (track.id.as_str(), pcm.as_slice(), ports[0], ports[1])
        }).collect();
        let (generation,at)=render_clock.sequence.map_or((0,start),|s|(s.generation,s.frame));
        state.timeline_summer.borrow_mut().render(&taps,&buses,&mut master,rate,generation,at)?;
        for sample in &mut master{for ch in sample{*ch*=master_gain;}}
    }
    let mut monitor_meter_peaks=[0f32;2];
    if observe{for f in &master{for ch in 0..2{monitor_meter_peaks[ch]=monitor_meter_peaks[ch].max(f[ch].abs());}}}
    let visualization = if observe {
        json!({"revision":state.revision,"sample_rate":rate,
        "start_frame":start,"end_frame":end,"timeline_end_frame":render_clock.end(),"sequence":0,"master_meter_peaks":master_meter_peaks,"monitor_meter_peaks":monitor_meter_peaks,
        "buses":bus_meters,"tracks":tracks.iter().enumerate().filter(|(_,t)|!matches!(t.kind.as_str(),"cc"|"cc3d"|"meter")).map(|(i,t)| {
            let mut observation = observations[i].as_ref().map(|o|o.snapshot(rate)).unwrap_or_else(||
                json!({"rms_pre_gain":null,"rms_post_gain":null,"rms_l":null,"rms_r":null,
                    "stereo_balance":null,"stereo_width":null,"spectral_centroid_hz":null,
                    "effective_gain":null,"automated":track_automated[i]}));
            observation["track"]=json!(t.id);observation["meter_peak"]=json!(meter_peaks[i]);
            observation["name"]=json!(t.name);
            observation["kind"]=json!(t.kind);
            observation["available"]=json!(t.kind=="audio" || ((builtin || state.plugins.has_track(&t.id,true)) && t.kind=="midi"));
            observation["audible"]=json!(audible(t,any_solo));
            observation["manual_gain"]=json!(t.gain);
            observation
        }).collect::<Vec<_>>()})
    } else {
        Value::Null
    };
    // Display analysis needs a single stereo tap, not JSON copies of every
    // matrix, track gain, note event and stem in the render block.
    if input["spectrum_only"] == true {
        return Ok(if input["preview_track"].is_string() {
            json!({"preview_pcm":preview_pcm})
        } else {
            json!({"master_stereo":master})
        });
    }
    Ok(
        json!({"revision":state.revision,"sample_rate":rate,"start_frame":start,"end_frame":end,"timeline_end_frame":render_clock.end(),
        "bus_order":["L","S","FF","R"],"export_tap":"pre_stereo_master",
        "varispeed_rates":super::varispeed::rates(state,&render_clock,rate),
        "matrix_pcm":matrix_pcm,"plate_send":direct_matrix[super::channels::PLATE_OUTPUT],"preview_pcm":preview_pcm,"freeze_pcm":freeze_pcm,"lsffr":buses,"master_stereo":master,"master_gain":master_gain,
        "midi_events":events,
        "active_notes_at_start":active_notes,"midi_notes_in_range":midi_notes,
        "visualization":visualization,
        "track_mix":tracks.iter().enumerate().filter(|(_,t)|!matches!(t.kind.as_str(),"cc"|"cc3d"|"meter")).map(|(i,t)|json!({
            "track":t.id,"audible":audible(t,any_solo),"routing":t.route.snapshot(),"gain":track_gains[i]
        })).collect::<Vec<_>>(),
        "audio_complete":!needs_instrument||builtin,
        "instrument":if builtin{Some("cardinal_sine")}else{None},
        "midi_instrument_connected":builtin||state.drum_rack.channels.iter().any(|c|c.source.is_some())||tracks.iter().any(|t|state.plugins.has_track(&t.id,true)),"external_plugin_host_connected":!crate::platform_profile::CURRENT.browser_host()&&state.plugins.any(),"audio_device_connected":false}),
    )
}

#[cfg(target_os = "wasi")]
mod deferred {
    use super::*;
    use crate::base_system::layer_one::plugin_connection_system::browser_plugin::{packet, PendingBlock};
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    pub(crate) struct BrowserRange {
        input: Value,
        range: Option<PreparedRange>,
        live_midi: Option<(u64, Vec<super::super::midi_capture::Voice>)>,
        revision: u64,
        waiting_tracks: BTreeSet<String>,
        nodes: BTreeMap<usize, Option<Node>>,
        completed: BTreeSet<usize>,
    }

    struct Node {
        index: usize,
        requests: VecDeque<(usize, usize, Value)>,
        pending: VecDeque<(usize, usize, PendingBlock)>,
    }

    impl BrowserRange {
        pub(crate) fn new(state: &State, input: Value, capture_start: Option<u64>) -> Result<Option<Self>, String> {
            let revision = state.revision;
            if input["document_revision"].as_u64() != Some(revision) {
                return Err("Render revision changed before preparation".into());
            }
            if input.get("capture_start_frame").is_some() || input["monitor_only"] == true {
                return Err("Lookahead requires ordinary timeline playback".into());
            }
            let live_midi = if let Some(start) = capture_start {
                let frames = input["frames"].as_u64().filter(|v| (1..=4096).contains(v))
                    .ok_or("frames must be within 1..4096")? as usize;
                let Some(voices) = state.recording.midi.browser_voices(start, frames, rate(&input)?) else {
                    return Ok(None);
                };
                Some((start, voices))
            } else {
                None
            };
            let projected = live_midi.as_ref().map(|(start, voices)| (*start, voices.as_slice()));
            let (range, _) = prepare(state, &input, projected)?;
            let waiting_tracks = state.track_order.iter()
                .filter(|id| !state.freeze.frozen(id) && state.plugins.has_track(id, false))
                .cloned().collect();
            Ok(Some(Self { input, range: Some(range), live_midi, revision, waiting_tracks, nodes: BTreeMap::new(), completed: BTreeSet::new() }))
        }

        /// Earlier ranges block this range's track until all of their spans
        /// for that track enter the FIFO. Results may arrive on later ticks.
        pub(crate) fn poll(
            &mut self, state: &State, blocked: &mut BTreeSet<String>,
        ) -> Result<Option<Value>, String> {
            if state.revision != self.revision {
                return Err("Render revision changed while processing desktop plug-ins".into());
            }
            let range = self.range.as_mut().ok_or("Render range already consumed")?;
            let live_midi = self.live_midi.as_ref().map(|(start, voices)| (*start, voices.as_slice()));
            loop {
                let ready: Vec<_> = range.graph.ready().collect();
                for index in ready {
                    if self.completed.contains(&index) {
                        continue;
                    }
                    if let Some(track) = state.track_order.get(index).map(|id| &state.tracks[id]) {
                        let pcm = range.graph.pcm_mut(index);
                        let muted = !audible(track, range.any_solo);
                        if !state.freeze.frozen(&track.id) && state.plugins.has_track(&track.id, false) {
                            if blocked.contains(&track.id) {
                                continue;
                            }
                            let node = self.nodes.entry(index).or_default();
                            let result = Self::step_node(
                                node, index, state, track, pcm, range.rate, &range.clock, muted, live_midi,
                            );
                            if node.as_ref().is_some_and(|node| node.requests.is_empty()) {
                                self.waiting_tracks.remove(&track.id);
                            }
                            match result {
                                Ok(false) => continue,
                                Ok(true) => state.plugins.set_browser_render_error(&track.id, None),
                                Err(error) => {
                                    pcm.fill([0.; 2]);
                                    state.plugins.set_browser_render_error(&track.id, Some(error));
                                }
                            }
                            self.waiting_tracks.remove(&track.id);
                            self.nodes.remove(&index);
                        }
                        if muted {
                            pcm.fill([0.; 2]);
                        }
                    } else {
                        let id = range.graph.channel_id(index);
                        if state.plugins.has_track(id, false) {
                            state.plugins.set_browser_render_error(id, Some("Queued browser playback does not support bus inserts".into()));
                            range.graph.pcm_mut(index).fill([0.; 2]);
                        } else {
                            range.graph.process_channel(index, state, range.rate, &range.clock, range.monitor_only)?;
                        }
                    }
                    self.completed.insert(index);
                }
                let mut committed = false;
                while let Some(index) = range.graph.next()? {
                    if !self.completed.remove(&index) { break; }
                    range.graph.finish(state,index, &range.graph_gains)?;
                    committed = true;
                }
                if range.graph.next()?.is_none() { break; }
                if !committed {
                    blocked.extend(self.waiting_tracks.iter().cloned());
                    return Ok(None);
                }
            }
            Ok(Some(finish(state, &self.input, self.range.take().unwrap(), None)?))
        }

        fn step_node(
            current: &mut Option<Node>, index: usize, state: &State, track: &Track,
            pcm: &mut [[f32; 2]], rate: u32, clock: &super::super::render_clock::Clock,
            muted: bool, live_midi: Option<LiveMidi<'_>>,
        ) -> Result<bool, String> {
            if current.is_none() {
                let mut requests = VecDeque::new();
                super::super::plugin_render::process_clocked_with(
                    state, &track.id, pcm, rate, clock, muted, live_midi, true,
                    |offset, samples, at, musical, held, sequence, tuned, bend| {
                        if !tuned.is_empty() || bend != 0. {
                            return Err("Remote tuning and pitch bend are not supported yet".into());
                        }
                        if requests.len() >= 64 {
                            return Err("Too many plug-in spans for the queued render".into());
                        }
                        let request = packet(&track.id, samples, rate, at, musical, held, sequence)?;
                        requests.push_back((offset, samples.len(), request));
                        Ok(())
                    },
                )?;
                *current = Some(Node { index, requests, pending: VecDeque::new() });
            }
            let node = current.as_mut().unwrap();
            debug_assert_eq!(node.index, index);
            while let Some((offset, frames, ticket)) = node.pending.front_mut() {
                if !ticket.poll(&mut pcm[*offset..*offset + *frames])? {
                    break;
                }
                node.pending.pop_front();
            }
            while let Some((offset, frames, request)) = node.requests.front() {
                let Some(ticket) = PendingBlock::try_submit(request)? else { break; };
                node.pending.push_back((*offset, *frames, ticket));
                node.requests.pop_front();
            }
            Ok(node.pending.is_empty() && node.requests.is_empty())
        }
    }
}

#[cfg(target_os = "wasi")]
pub(crate) use deferred::BrowserRange;

#[cfg(test)]
mod instrument_tests {
    use super::*;
    fn project() -> State {
        let mut state = State::default();
        for (hook, mut input) in [
            (
                "PutTrack",
                json!({"id":"notes","name":"Notes","kind":"midi"}),
            ),
            (
                "SetTrackMix",
                json!({"id":"notes","output_bus_l":"L","output_bus_r":"R"}),
            ),
            (
                "PutClip",
                json!({"id":"roll","track":"notes","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":1.,"notes":[{"id":"a","quarter":0.,"length_quarters":0.2,"pitch":69,"velocity":1.}]}),
            ),
        ] {
            input["document_revision"] = json!(state.revision);
            super::super::document::dispatch(&mut state, hook, &input).unwrap();
        }
        state
    }
    #[test]
    fn authored_builtin_sounds_notes_and_preserves_sample_clock_across_blocks() {
        let s = project();
        let request = |start, frames| json!({"sample_rate":8000,"start_frame":start,"frames":frames,"instrument":"cardinal_sine"});
        let whole = render(&s, &request(0, 2048)).unwrap();
        assert_eq!(whole["midi_instrument_connected"], true);
        assert_eq!(whole["audio_complete"], true);
        let samples = whole["lsffr"].as_array().unwrap();
        assert!(samples.iter().any(|v| v[0].as_f64().unwrap().abs() > 0.01));
        assert!(
            samples
                .iter()
                .all(|v| v[1] == 0. && v[2] == 0. && v[0] == v[3])
        );
        assert!(samples[1800..].iter().all(|v| v[0] == 0.));
        let left = render(&s, &request(0, 817)).unwrap();
        let right = render(&s, &request(817, 1231)).unwrap();
        let joined: Vec<_> = left["lsffr"]
            .as_array()
            .unwrap()
            .iter()
            .chain(right["lsffr"].as_array().unwrap())
            .cloned()
            .collect();
        assert_eq!(whole["lsffr"], json!(joined));
        let crossing = samples[300..700]
            .windows(2)
            .filter(|p| p[0][0].as_f64().unwrap() <= 0. && p[1][0].as_f64().unwrap() > 0.)
            .count();
        assert!((21..=23).contains(&crossing));
    }
    #[test]
    fn event_only_render_stays_explicit_and_unknown_plugins_are_rejected() {
        let s = project();
        let mut request = json!({"sample_rate":8000,"start_frame":0,"frames":128});
        let plain = render(&s, &request).unwrap();
        assert_eq!(plain["midi_instrument_connected"], false);
        assert!(
            plain["lsffr"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v == &json!([0., 0., 0., 0.]))
        );
        request["instrument"] = json!("missing_vst");
        assert!(render(&s, &request).is_err());
    }
}

#[cfg(test)]mod natural_loop_tests{
 use super::*;
 fn fixture(instrument:bool)->State{let mut s=State::default();let edit=|s:&mut State,h:&str,mut v:Value|{v["document_revision"]=json!(s.revision);super::super::document::dispatch(s,h,&v).unwrap();};
  edit(&mut s,"PutTrack",json!({"id":"t","name":"Track","kind":if instrument{"midi"}else{"audio"}}));
  if instrument{edit(&mut s,"PutClip",json!({"id":"c","track":"t","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":4.,"notes":[{"id":"n","quarter":0.,"length_quarters":1.,"pitch":60,"velocity":1.}]}));}
  else{edit(&mut s,"PutSource",json!({"id":"s","sample_rate":8000,"channels":1,"samples":[1.,0.]}));edit(&mut s,"PutClip",json!({"id":"c","track":"t","kind":"audio","source":"s","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":2./8000.}));}
  s.plugins.test_install_tail("t",instrument);s
 }
 fn request(generation:u64,sequence:u64,frames:usize,length:u64)->Value{json!({"sample_rate":8000,"start_frame":0,"frames":frames,"playback_clock":{"generation":generation,"sequence":sequence},"loop_range":{"start_frame":0,"end_frame":length}})}
 #[test]fn hosted_effect_tail_survives_wraps_and_blocks_but_seek_resets(){let s=fixture(false);
  let a=render(&s,&request(1,0,4,2)).unwrap();let b=render(&s,&request(1,4,4,2)).unwrap();
  for (i,expected)in [1.,0.5,1.25,0.625].iter().enumerate(){assert_eq!(a["master_stereo"][i][0],*expected);}
  assert_eq!(b["master_stereo"][0][0],1.3125);assert_eq!(s.plugins.test_tail_counters().0,1);
  let c=render(&s,&request(2,8,4,2)).unwrap();assert_eq!(c["master_stereo"][0][0],1.);assert_eq!(s.plugins.test_tail_counters().0,2);
 }
 #[test]fn one_sample_loop_is_one_document_render_and_stateful_audio_is_not_repeated_pcm(){let s=fixture(false);let v=render(&s,&request(1,0,4096,1)).unwrap();assert_eq!(v["lsffr"].as_array().unwrap().len(),4096);assert_eq!(v["timeline_end_frame"],0);assert_eq!(v["master_stereo"][0][0],1.);assert_eq!(v["master_stereo"][1][0],1.5);assert_eq!(v["master_stereo"][4095][0],2.);assert_eq!(s.plugins.test_tail_counters(),(1,4096));}
 #[test]fn hosted_instrument_state_and_held_note_survive_natural_wrap(){let s=fixture(true);let v=render(&s,&request(1,0,4,1)).unwrap();for(i,want)in[1.,1.5,1.75,1.875].into_iter().enumerate(){assert_eq!(v["master_stereo"][i][0],want);}assert_eq!(s.plugins.test_tail_counters().0,1);}
}
