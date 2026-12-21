//! Control-side stereo routing graph. Channel buses own effects, never clips.
use super::{
    document::{Clip, Content, State, Track},
    render_clock::Clock,
    routing::Route,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
/// The same graph shape used by playback, without advancing any DSP. Offline
/// renderers use this to trim the common latency from their file time origin.
pub(super) fn latency_for_state(s:&State,rate:u32)->Result<usize,String>{
    Ok(state_latency_plan(s,rate)?.1.total)
}
pub(super) fn latency_for_track(s:&State,track:&str,rate:u32)->Result<usize,String>{
    let (ids,plan)=state_latency_plan(s,rate)?;
    ids.iter().position(|id|*id==track).map(|node|plan.output[node]).ok_or("Preview track is missing".into())
}
fn state_latency_plan(s:&State,rate:u32)->Result<(Vec<&str>,super::delay_compensation::Plan),String>{
    let ids:Vec<_>=s.track_order.iter().map(String::as_str).chain(s.buses.rows.iter().filter(|b|b.kind=="channel").map(|b|b.id.as_str())).collect();
    let outputs:Vec<_>=s.track_order.iter().map(|id|s.tracks[id].output.as_str()).chain(s.buses.rows.iter().filter(|b|b.kind=="channel").map(|b|b.output.as_str())).collect();
    let edges:Vec<_>=outputs.iter().map(|out|ids.iter().position(|id|id==out)).collect();
    let mut active=audible_paths(s,&ids,&outputs,&edges);
    let dependencies=super::sidechain_routing::edges(&ids,&super::sidechain_routing::routes(&s.plugins.status()));
    super::sidechain_routing::activate(&mut active,&edges,&dependencies);
    let latency=ids.iter().enumerate().map(|(i,id)|if !active[i]||s.freeze.frozen(id){Ok(0)}else{s.plugins.latency_frames(id,"playback",rate)}).collect::<Result<Vec<_>,String>>()?;
    let mut plan=super::delay_compensation::Plan::with_dependencies(&edges,&latency,rate as usize*10,&dependencies)?;
    for (i,active) in active.iter().enumerate(){if !active{plan.edge[i]=0;}}
    Ok((ids,plan))
}
/// A disconnected branch must not add latency to audible outputs. Muting is
/// deliberately different: connected muted branches retain stable alignment.
fn audible_paths(s:&State,ids:&[&str],outputs:&[&str],edges:&[Option<usize>])->Vec<bool>{
    (0..ids.len()).map(|origin|{
        let mut at=origin;
        for _ in 0..ids.len(){
            if let Some(next)=edges[at]{at=next;continue;}
            return if outputs[at].is_empty(){
                s.tracks.get(ids[at]).is_some_and(|t|!matches!(t.kind.as_str(),"cc"|"cc3d"|"meter")&&(t.route.left.is_some()||t.route.right.is_some()))
            }else{
                outputs[at]==PLATE_OUTPUT||s.buses.rows.iter().any(|b|b.kind=="matrix"&&b.id==outputs[at])
            };
        }
        false // Plan still rejects a cycle, independently of audibility.
    }).collect()
}
/// Physical exciter destination, separate from the four loudspeaker stems.
pub(super) const PLATE_OUTPUT: &str = "plate";
pub(super) fn default_output(s: &State) -> String {
    s.buses
        .rows
        .iter()
        .find(|b| b.kind == "matrix" && b.input == 2)
        .or_else(|| s.buses.rows.iter().find(|b| b.kind == "matrix"))
        .map_or("OFF".into(), |b| b.id.clone())
}
pub(super) fn validate_clip(s: &State, c: &Clip) -> Result<(), String> {
    if c.track.is_empty() {
        if !matches!(c.content, Content::Audio { .. }) {
            return Err("Only audio clips can be trackless".into());
        }
        validate_output(s, "", &c.output, false)
    } else if s.tracks.get(&c.track).is_none_or(|t| match &c.content {
        Content::Meter { .. } => t.kind != "meter",
        Content::Audio { .. } => t.kind != "audio",
        Content::Midi { .. } => t.kind != "midi",
        Content::Cc { .. } => t.kind != "cc",
        Content::Cc3d { .. } => t.kind != "cc3d",
    }) {
        Err("clip kind must match its track".into())
    } else {
        Ok(())
    }
}
pub(super) fn validate_output(
    s: &State,
    owner: &str,
    out: &str,
    allow_track: bool,
) -> Result<(), String> {
    if out == "OFF" || out.is_empty() || out == PLATE_OUTPUT {
        return Ok(());
    }
    let valid = s
        .buses
        .rows
        .iter()
        .any(|b| b.id == out && matches!(b.kind.as_str(), "matrix" | "channel"))
        || (allow_track && s.tracks.get(out).is_some_and(|t| !matches!(t.kind.as_str(),"cc"|"cc3d"|"meter")));
    if !valid {
        return Err("Choose an available matrix, channel bus or audio/MIDI track".into());
    }
    let mut seen = BTreeSet::new();
    seen.insert(owner);
    let mut at = out;
    loop {
        if !seen.insert(at) {
            return Err("Audio routing would create feedback".into());
        }
        if let Some(t) = s.tracks.get(at) {
            at = &t.output;
        } else if let Some(b) = s
            .buses
            .rows
            .iter()
            .find(|b| b.id == at && b.kind == "channel")
        {
            at = &b.output;
        } else {
            break;
        }
        if at.is_empty() || at == "OFF" {
            break;
        }
    }
    super::sidechain_routing::validate(s,&s.plugins.status(),Some((owner,out)))
}
/// Drive graph readiness separately from sample processing. A node keeps its
/// downstream edge blocked until its processed samples have been routed.
struct RoutingProgress {
    downstream: Vec<Option<usize>>,
    incoming: Vec<usize>,
    completed: Vec<bool>,
    dependents: Vec<Vec<usize>>,
}

impl RoutingProgress {
    fn new(downstream: Vec<Option<usize>>) -> Self {
        let mut incoming = vec![0; downstream.len()];
        for &next in downstream.iter().flatten() {
            incoming[next] += 1;
        }
        let completed = vec![false; downstream.len()];
        Self { dependents:vec![Vec::new();downstream.len()], downstream, incoming, completed }
    }

    fn add_dependencies(&mut self,edges:&[(usize,usize)]){for &(src,dst) in edges{self.dependents[src].push(dst);self.incoming[dst]+=1;}}

    fn ready(&self) -> impl Iterator<Item = usize> + '_ {
        self.incoming
            .iter()
            .enumerate()
            .filter(|&(node, &count)| count == 0 && !self.completed[node])
            .map(|(node, _)| node)
    }

    fn finish(&mut self, node: usize) {
        debug_assert!(!self.completed[node] && self.incoming[node] == 0);
        self.completed[node] = true;
        for &next in &self.dependents[node]{self.incoming[next]-=1;}
        if let Some(next) = self.downstream[node] {
            self.incoming[next] -= 1;
        }
    }
}

pub(super) type ChannelOutput = (
    Vec<Vec<[f32; 2]>>,
    Vec<[f32; 4]>,
    BTreeMap<String, Vec<f32>>,
    Value,
);

struct ChannelMix {
    id: String,
    gain: f32,
    mute: bool,
}

/// An owned render range between source preparation and the final mix.
/// Upstream samples become visible to a dependent node only at commit.
pub(super) struct PreparedChannels {
    frames: usize,
    rate: u32,
    clock: Clock,
    ids: Vec<String>,
    latency: super::delay_compensation::Plan,
    pcm: Vec<Vec<[f32; 2]>>,
    tracks: Vec<Route>,
    channels: Vec<ChannelMix>,
    outputs: Vec<String>,
    progress: RoutingProgress,
    remaining: usize,
    microphone_feedback: Vec<bool>,
    stems: Vec<[f32; 4]>,
    direct: BTreeMap<String, Vec<f32>>,
    meters: Vec<Value>,
    sidechains: Vec<(u64,Option<usize>,usize,usize)>,
}

impl PreparedChannels {
    pub(super) fn prepare(
        s: &State,
        tracks: &[&Track],
        mut pcm: Vec<Vec<[f32; 2]>>,
        rate: u32,
        clock: &Clock,
        monitor_only: bool,
        live_inputs: bool,
    ) -> Result<Self, String> {
        let frames = clock.frames;
        if pcm.len() != tracks.len() || pcm.iter().any(|row| row.len() != frames) {
            return Err("Channel input shape does not match the render range".into());
        }
        let channels: Vec<_> = s.buses.rows.iter().filter(|b| b.kind == "channel").collect();
        let mut ids: BTreeMap<String, usize> = tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| !matches!(track.kind.as_str(),"cc"|"cc3d"|"meter"))
            .map(|(i, track)| (track.id.clone(), i))
            .collect();
        for (i, channel) in channels.iter().enumerate() {
            ids.insert(channel.id.clone(), tracks.len() + i);
            pcm.push(vec![[0.; 2]; frames]);
        }
        let outputs: Vec<_> = tracks
            .iter()
            .map(|track| track.output.clone())
            .chain(channels.iter().map(|channel| channel.output.clone()))
            .collect();
        let mut progress = RoutingProgress::new(outputs.iter().map(|out| ids.get(out).copied()).collect());
        let node_ids:Vec<String>=tracks.iter().map(|t|t.id.clone()).chain(channels.iter().map(|b|b.id.clone())).collect();
        let sidechain_routes=super::sidechain_routing::routes(&s.plugins.status());
        let dependencies=super::sidechain_routing::edges(&node_ids.iter().map(String::as_str).collect::<Vec<_>>(),&sidechain_routes);
        let mut active=audible_paths(s,&node_ids.iter().map(String::as_str).collect::<Vec<_>>(),&outputs.iter().map(String::as_str).collect::<Vec<_>>(),&progress.downstream);
        super::sidechain_routing::activate(&mut active,&progress.downstream,&dependencies);
        let latencies=node_ids.iter().enumerate().map(|(i,id)|if !active[i]||s.freeze.frozen(id){Ok(0)}else{s.plugins.latency_frames(id,"playback",rate)}).collect::<Result<Vec<_>,String>>()?;
        let sidechain_routes=super::sidechain_routing::routes(&s.plugins.status());
        let sidechains=sidechain_routes.iter().filter_map(|r|Some((r.insert,node_ids.iter().position(|id|*id==r.source),node_ids.iter().position(|id|*id==r.target)?,r.before))).collect();
        let mut latency=super::delay_compensation::Plan::with_dependencies(&progress.downstream,&latencies,rate as usize*10,&dependencies)?;
        for (i,active) in active.iter().enumerate(){if !active{latency.edge[i]=0;}}
        progress.add_dependencies(&dependencies);
        let signature=format!("{rate}:{node_ids:?}:{outputs:?}:{latencies:?}:{sidechain_routes:?}");
        if *s.delay_signature.borrow()!=signature {
            s.delay_compensation.borrow_mut().clear();*s.delay_signature.borrow_mut()=signature;
        }
        for (i,samples) in pcm.iter_mut().enumerate(){
            s.delay_compensation.borrow_mut().apply(&format!("source:{}",node_ids[i]),latency.input[i],samples,clock,rate)?;
        }
        let mut trackless:BTreeMap<String,Vec<[f32;2]>>=BTreeMap::new();
        // Keep microphone provenance when sources feed shared buses. A mixed
        // branch cannot safely be separated again after nonlinear effects.
        let mut microphone_feedback = vec![false; pcm.len()];
        for (i, track) in tracks.iter().enumerate() {
            microphone_feedback[i] =
                live_inputs && track.io.use_virtual_input && track.io.monitors_input();
        }
        let mut direct: BTreeMap<String, Vec<f32>> = s.buses.rows.iter()
            .filter(|b| b.kind == "matrix")
            .map(|b| (b.id.clone(), vec![0.; frames]))
            .collect();
        direct.insert(PLATE_OUTPUT.into(), vec![0.; frames]);
        if !monitor_only {
            for id in &s.clip_order {
                let c = &s.clips[id];
                if !c.track.is_empty() {
                    continue;
                }
                // Feed silence after a loose clip ends so its compensated tail
                // drains in subsequent blocks rather than disappearing.
                trackless.entry(c.output.clone()).or_insert_with(||vec![[0.;2];frames]);
                let Content::Audio { source, offset, .. } = &c.content else {
                    continue;
                };
                let (range_start, range_end) = clock.bounds();
                let first = (c.start * rate as f64).round() as u64;
                let last = first.saturating_add((c.duration() * rate as f64).round().max(1.) as u64);
                if last <= range_start || first >= range_end {
                    continue;
                }
                let Some((source, offset)) =
                    super::warp_treatment::render_source(s, &c.id, source, *offset)?
                else {
                    continue;
                };
                if source.sample_rate != rate && !s.musical_time.allow_rate_conversion {
                    return Err("source sample rate must match render rate".into());
                }
                let begin = (c.start * rate as f64).round() as u64;
                let length = (c.duration() * rate as f64).round().max(1.) as u64;
                let offset = (offset * rate as f64).round() as usize;
                let ratio=source.sample_rate as f64/rate as f64;
                let available=(((source.samples.len()/source.channels) as f64/ratio).round() as u64).saturating_sub(offset as u64);
                let phase=(c.window.as_ref().map_or(0.,|w|w.offset)*rate as f64).round() as usize;
                let loop_range=c.loop_range.map(|[a,b]|[(a*rate as f64).round()as usize,(b*rate as f64).round()as usize]).filter(|r|r[1]>r[0]&&r[1]<=available as usize);
                for i in 0..frames {
                    let at = clock.at(i);
                    if at >= begin && at - begin < length && (loop_range.is_some()||at - begin < available) {
                        let index=offset+loop_range.map_or((at-begin) as usize,|[a,b]|a+((at-begin) as usize+phase)%(b-a));
                        let raw=if source.sample_rate==rate {source.stereo(index)} else {
                            let bounds=loop_range.map(|[a,b]|[((offset+a) as f64*ratio).round() as usize,((offset+b) as f64*ratio).round() as usize]).filter(|r|r[1]>r[0]);
                            super::sample_rate::sample(source,index as f64*ratio,rate,bounds)
                        };
                        let sample=raw.map(|v| {
                            v * if c.style.muted {0.} else {c.gain as f32}
                                * super::clip_fades::envelope(
                                    at - begin,
                                    length,
                                    c.fade_in,
                                    c.fade_out,
                                    rate,
                                c.style)
                        });
                        let row=trackless.entry(c.output.clone()).or_insert_with(||vec![[0.;2];frames]);
                        row[i][0]+=sample[0];row[i][1]+=sample[1];
                    }
                }
            }
        }

        for (output,mut samples) in trackless {
            let next=ids.get(&output).copied();
            let delay=next.map_or(latency.total,|i|latency.input[i]);
            s.delay_compensation.borrow_mut().apply(&format!("trackless:{output}"),delay,&mut samples,clock,rate)?;
            for (i,sample) in samples.into_iter().enumerate(){route(&output,next,sample,i,true,&mut pcm,&mut direct);}
        }
        Ok(Self {
            rate,clock:clock.clone(),ids:node_ids,latency,
            frames,
            remaining: pcm.len(),
            pcm,
            tracks: tracks.iter().map(|track| track.route).collect(),
            channels: channels.iter().map(|channel| ChannelMix {
                id: channel.id.clone(), gain: channel.gain, mute: channel.mute,
            }).collect(),
            outputs,
            progress,
            microphone_feedback,
            stems: vec![[0.; 4]; frames],
            direct,
            meters: Vec::new(),sidechains,
        })
    }

    /// Ready nodes have received all upstream samples. Callers may process
    /// independent nodes concurrently, then commit in the order set by next().
    pub(super) fn ready(&self) -> impl Iterator<Item = usize> + '_ {
        self.progress.ready()
    }

    pub(super) fn next(&self) -> Result<Option<usize>, String> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.ready()
            .next()
            .map(Some)
            .ok_or_else(|| "Audio routing contains feedback".into())
    }

    pub(super) fn input_latency(&self,node:usize)->usize{self.latency.input[node]}
    pub(super) fn output_latency(&self,node:usize)->usize{self.latency.output[node]}
    pub(super) fn total_latency(&self)->usize{self.latency.total}

    pub(super) fn stage_sidechains(&self,s:&State,node:usize)->Result<(),String>{
        for &(insert,source,target,before) in &self.sidechains{if target!=node{continue;}
            let mut pcm=source.map_or_else(||vec![[0.;2];self.frames],|source|self.pcm[source].clone());
            if let Some(source)=source{
                let delay=self.latency.input[node].checked_add(before).and_then(|v|v.checked_sub(self.latency.output[source])).ok_or("Invalid sidechain compensation")?;
                s.delay_compensation.borrow_mut().apply(&format!("sidechain:{insert}"),delay,&mut pcm,&self.clock,self.rate)?;
            }
            s.plugins.stage_sidechain(insert,&pcm)?;
        }Ok(())
    }

    pub(super) fn pcm_mut(&mut self, node: usize) -> &mut [[f32; 2]] {
        &mut self.pcm[node]
    }

    #[cfg(target_os = "wasi")]
    pub(super) fn channel_id(&self, node: usize) -> &str {
        &self.channels[node - self.tracks.len()].id
    }

    pub(super) fn process_channel(
        &mut self,
        node: usize,
        s: &State,
        rate: u32,
        clock: &Clock,
        monitor_only: bool,
    ) -> Result<(), String> {
        let channel = &self.channels[node - self.tracks.len()];
        let pcm = &mut self.pcm[node];
        if s.plugins.has_track(&channel.id, false) {
            super::plugin_render::process_latency_clocked(
                s, &channel.id, pcm, rate, clock, channel.mute, None, !monitor_only,self.latency.input[node],
            )?;
        }
        if channel.mute {
            pcm.fill([0.; 2]);
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, s:&State, node: usize, gains: &[Vec<f32>]) -> Result<(), String> {
        if self.next()? != Some(node) {
            return Err("Channel results must commit in routing order".into());
        }
        let track = self.tracks.get(node);
        let gains = if track.is_some() {
            Some(gains.get(node).filter(|row| row.len() == self.frames)
                .ok_or("Track gain shape does not match the render range")?)
        } else {
            None
        };
        let channel = node.checked_sub(self.tracks.len()).map(|i| &self.channels[i]);
        let bus_gain = channel.map_or(1., |channel| channel.gain);
        let output = &self.outputs[node];
        let downstream = self.progress.downstream[node];
        let feedback = self.microphone_feedback[node];
        let mut peaks = [0f32; 2];
        let mut routed=self.pcm[node].clone();
        for (i,sample) in routed.iter_mut().enumerate(){let gain=gains.map_or(bus_gain,|row|row[i]);*sample=sample.map(|v|v*gain);}
        s.delay_compensation.borrow_mut().apply(&format!("edge:{}",self.ids[node]),self.latency.edge[node],&mut routed,&self.clock,self.rate)?;
        for (i,sample) in routed.into_iter().enumerate() {
            for ch in 0..2 {
                peaks[ch] = peaks[ch].max(sample[ch].abs());
            }
            if let Some(track) = track.filter(|_| output.is_empty()) {
                track.add(sample, &mut self.stems[i]);
            } else {
                route(output, downstream, sample, i, !feedback, &mut self.pcm, &mut self.direct);
            }
        }
        if let Some(channel) = channel {
            self.meters.push(json!({"id":channel.id,"peaks":peaks}));
        }
        if let Some(next) = downstream {
            self.microphone_feedback[next] |= feedback;
        }
        self.progress.finish(node);
        self.remaining -= 1;
        Ok(())
    }

    pub(super) fn complete(mut self) -> Result<ChannelOutput, String> {
        if self.remaining != 0 {
            return Err("Channel render still has unfinished routing nodes".into());
        }
        self.pcm.truncate(self.tracks.len());
        Ok((self.pcm, self.stems, self.direct, json!(self.meters)))
    }
}

fn route(
    output: &str,
    downstream: Option<usize>,
    sample: [f32; 2],
    frame: usize,
    allow_plate: bool,
    pcm: &mut [Vec<[f32; 2]>],
    direct: &mut BTreeMap<String, Vec<f32>>,
) {
    if output == PLATE_OUTPUT {
        if allow_plate {
            direct.get_mut(PLATE_OUTPUT).unwrap()[frame] += 0.5 * (sample[0] + sample[1]);
        }
    } else if let Some(next) = downstream {
        for channel in 0..2 {
            pcm[next][frame][channel] += sample[channel];
        }
    } else if let Some(feed) = direct.get_mut(output) {
        feed[frame] += sample[0] + sample[1];
    }
}

#[cfg(test)]
mod tests {
    use super::super::document::dispatch;
    use super::*;
    fn edit(s: &mut State, hook: &str, mut v: Value) -> Value {
        v["document_revision"] = json!(s.revision);
        dispatch(s, hook, &v).unwrap()
    }
    fn source(s: &mut State) {
        edit(
            s,
            "PutSource",
            json!({"id":"src","sample_rate":8000,"channels":2,"samples":[1.,2.,0.,0.,0.,0.,0.,0.]}),
        );
    }
    fn clip(s: &mut State, id: &str, track: &str, output: &str) {
        edit(
            s,
            "PutClip",
            json!({"id":id,"track":track,"output":output,"kind":"audio","source":"src","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":4./8000.}),
        );
    }
    fn track(s: &mut State, id: &str) {
        edit(s, "PutTrack", json!({"id":id,"kind":"audio","name":id}));
    }
    fn channel(s: &mut State, id: &str, out: &str) {
        edit(
            s,
            "PutBus",
            json!({"id":id,"kind":"channel","name":id,"output":out}),
        );
    }
    fn render(s: &mut State) -> Value {
        edit(
            s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":0,"frames":4,"publish_visualization":true}),
        )
    }
    #[test]
    #[ignore = "Requires a built Real Summer mod and an isolated test process"]
    fn timeline_summer_replaces_monitor_with_selected_track() {
        let root = std::env::var_os("MIRROR_SUMMER_TEST_PACKAGES").expect("package directory");
        let mut mods = crate::modding::Manager::discover(&[root.into()], &["real-summer".into()]).unwrap();
        mods.activate().unwrap();
        let mut s = State::default();
        for id in ["selected", "other"] {
            track(&mut s, id);
            let pcm = if id == "selected" { [0.125, 0.25] } else { [0.5, 0.5] };
            edit(&mut s, "PutSource", json!({"id":id, "sample_rate":48000, "channels":2,
                "samples":pcm.repeat(4800)}));
            edit(&mut s, "PutClip", json!({"id":id,"track":id,"kind":"audio","source":id,
                "start_seconds":0.0,"source_offset_seconds":0.0,"duration_seconds":0.1}));
        }
        let routing = json!({"enabled":true,"serial":false,"tracks":{"selected":0},"matrix":[null,null,null,null]});
        s.timeline_summer = crate::timeline_summer::Summer::from_state(json!([routing,[{"bypass":1.0},{}]])).into();
        let out = edit(&mut s, "RenderRange", json!({"sample_rate":48000, "start_frame":0, "frames":4096}));
        assert_eq!(out["master_stereo"][4095], json!([0.125, 0.25]));
    }
    #[test]
    fn prepared_mix_releases_downstream_after_commit_and_preserves_mix_order() {
        let mut state = State::default();
        for id in ["source", "return", "independent"] {
            track(&mut state, id);
        }
        edit(&mut state, "SetTrackMix", json!({"id":"source","output":"return"}));
        let tracks: Vec<_> = state.track_order.iter().map(|id| &state.tracks[id]).collect();
        let clock = Clock::parse(&Value::Null, 0, 1).unwrap();
        let initial = vec![vec![[1., 2.]], vec![[0., 0.]], vec![[0., 0.]]];
        let gains = vec![vec![0.5], vec![1.], vec![1.]];
        let mut prepared =
            PreparedChannels::prepare(&state, &tracks, initial, 8000, &clock, false, false)
                .unwrap();

        assert_eq!(prepared.ready().collect::<Vec<_>>(), [0, 2]);
        prepared.pcm_mut(2)[0] = [1., 1.];
        assert!(prepared.finish(&state, 2, &gains).is_err());
        assert_eq!(prepared.next().unwrap(), Some(0));
        prepared.pcm_mut(0)[0] = [4., 6.];
        prepared.finish(&state, 0, &gains).unwrap();

        assert_eq!(prepared.ready().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(prepared.pcm_mut(1), &[[2., 3.]]);
        prepared.finish(&state, 1, &gains).unwrap();
        prepared.finish(&state, 2, &gains).unwrap();
        assert_eq!(prepared.next().unwrap(), None);
        let (pcm, stems, _, _) = prepared.complete().unwrap();
        assert_eq!(pcm, [[[4., 6.]], [[2., 3.]], [[1., 1.]]]);
        assert_eq!(stems, [[0., 0., 7., 0.]]);
    }

    #[test]
    fn trackless_clips_sum_without_creating_tracks_and_keep_edits_undoable() {
        let mut s = State::default();
        source(&mut s);
        clip(&mut s, "one", "", "matrix-FF");
        clip(&mut s, "two", "", "matrix-FF");
        assert!(s.tracks.is_empty());
        assert_eq!(render(&mut s)["lsffr"][0], json!([0., 0., 6., 0.]));
        edit(
            &mut s,
            "SetClipRouting",
            json!({"id":"two","output":"matrix-L"}),
        );
        assert_eq!(render(&mut s)["lsffr"][0], json!([3., 0., 3., 0.]));
        edit(&mut s, "Undo", json!({}));
        assert_eq!(render(&mut s)["lsffr"][0], json!([0., 0., 6., 0.]));
        edit(
            &mut s,
            "MoveClip",
            json!({"id":"one","start_seconds":1.,"lane":3}),
        );
        assert_eq!(s.clips["one"].lane, 3.);
        assert_eq!(s.clips["one"].output, "matrix-FF");
    }
    #[test]
    fn fractional_free_position_undo_redo_preserves_audio_and_routing() {
        let mut s=State::default();source(&mut s);clip(&mut s,"one","","matrix-FF");
        let before=render(&mut s)["lsffr"].clone();
        edit(&mut s,"MoveClip",json!({"id":"one","start_seconds":0.,"lane":2.375}));
        assert_eq!(s.clips["one"].lane,2.375);assert!(s.tracks.is_empty());assert_eq!(render(&mut s)["lsffr"],before);
        edit(&mut s,"Undo",json!({}));assert_eq!(s.clips["one"].lane,0.);
        edit(&mut s,"Redo",json!({}));assert_eq!(s.clips["one"].snapshot()["lane"],2.375);assert_eq!(s.clips["one"].output,"matrix-FF");
        let revision=s.revision;let result=super::super::document::dispatch(&mut s,"MoveClip",&json!({"document_revision":revision,"id":"one","start_seconds":0.,"lane":-1.}));assert!(result.is_err());assert_eq!(s.clips["one"].lane,2.375);
    }
    #[test]
    fn channels_chain_stereo_through_tracks_before_output() {
        let mut s = State::default();
        source(&mut s);
        track(&mut s, "source");
        track(&mut s, "return");
        channel(&mut s, "second", "return");
        channel(&mut s, "first", "second");
        edit(&mut s, "SetBus", json!({"id":"first","gain":2.}));
        edit(&mut s, "SetBus", json!({"id":"second","gain":0.5}));
        edit(
            &mut s,
            "SetTrackMix",
            json!({"id":"source","output":"first"}),
        );
        edit(
            &mut s,
            "SetTrackMix",
            json!({"id":"return","output_bus_l":"L","output_bus_r":"R"}),
        );
        clip(&mut s, "one", "source", "OFF");
        clip(&mut s, "two", "", "first");
        assert_eq!(render(&mut s)["lsffr"][0], json!([2., 0., 0., 4.]));
        assert_eq!(s.track_order, vec!["source", "return"]);
        let before = s.revision;
        assert!(
            dispatch(
                &mut s,
                "SetBus",
                &json!({"document_revision":before,"id":"second","output":"source"})
            )
            .is_err()
        );
        assert_eq!(s.revision, before);
    }
    #[test]
    fn channel_fx_and_mute_apply_to_trackless_clips() {
        let mut s = State::default();
        source(&mut s);
        channel(&mut s, "fx", "matrix-FF");
        clip(&mut s, "one", "", "fx");
        s.plugins.test_install_tail("fx", false);
        let out = render(&mut s);
        assert_eq!(
            out["lsffr"],
            json!([
                [0., 0., 3., 0.],
                [0., 0., 1.5, 0.],
                [0., 0., 0.75, 0.],
                [0., 0., 0.375, 0.]
            ])
        );
        edit(&mut s, "SetBus", json!({"id":"fx","mute":true}));
        assert_eq!(render(&mut s)["lsffr"], json!(vec![[0.; 4]; 4]));
    }
    #[test]
    fn assigned_clip_routing_rejected_and_detach_preserves_source() {
        let mut s = State::default();
        source(&mut s);
        track(&mut s, "a");
        clip(&mut s, "one", "a", "OFF");
        let revision = s.revision;
        assert!(
            dispatch(
                &mut s,
                "SetClipRouting",
                &json!({"document_revision":revision,"id":"one","output":"matrix-L"})
            )
            .is_err()
        );
        edit(
            &mut s,
            "MoveClip",
            json!({"id":"one","track":"","start_seconds":0.,"output":"matrix-R","lane":2}),
        );
        assert_eq!(render(&mut s)["lsffr"][0], json!([0., 0., 0., 3.]));
        edit(
            &mut s,
            "MoveClip",
            json!({"id":"one","track":"a","start_seconds":0.}),
        );
        assert_eq!(render(&mut s)["lsffr"][0], json!([0., 0., 3., 0.]));
    }
    #[test]
    fn deleted_destination_goes_silent_until_undo_and_stale_routes_do_not_commit() {
        let mut s = State::default();
        source(&mut s);
        channel(&mut s, "fx", "matrix-L");
        clip(&mut s, "one", "", "fx");
        edit(&mut s, "RemoveBus", json!({"id":"fx"}));
        assert_eq!(render(&mut s)["lsffr"], json!(vec![[0.; 4]; 4]));
        edit(&mut s, "Undo", json!({}));
        assert_eq!(render(&mut s)["lsffr"][0], json!([3., 0., 0., 0.]));
        assert!(
            dispatch(
                &mut s,
                "SetClipRouting",
                &json!({"document_revision":0,"id":"one","output":"OFF"})
            )
            .is_err()
        );
    }
    #[test]
    fn direct_matrix_identity_does_not_fan_out_to_another_matrix_input() {
        let mut s = State::default();
        source(&mut s);
        edit(
            &mut s,
            "PutBus",
            json!({"id":"duplicate","name":"Duplicate input","kind":"matrix","input":"L","output_channel":"R"}),
        );
        clip(&mut s, "one", "", "matrix-L");
        let out = render(&mut s);
        assert_eq!(out["matrix_pcm"][0], json!([3., 0., 0., 0.]));
        assert_eq!(out["master_stereo"][0], json!([3., 0.]));
    }
    #[test]
    fn splitting_trackless_audio_keeps_lane_destination_and_gain() {
        let mut s = State::default();
        source(&mut s);
        clip(&mut s, "one", "", "matrix-L");
        edit(
            &mut s,
            "MoveClip",
            json!({"id":"one","start_seconds":0.,"lane":3}),
        );
        edit(&mut s, "SetClipGain", json!({"id":"one","gain":0.5}));
        let result = edit(
            &mut s,
            "SplitClip",
            json!({"id":"one","time_seconds":2./8000.}),
        );
        let right = &s.clips[result["right_clip"].as_str().unwrap()];
        assert!(right.track.is_empty());
        assert_eq!(right.lane, 3.);
        assert_eq!(right.output, "matrix-L");
        assert_eq!(right.gain, 0.5);
        assert_eq!(render(&mut s)["lsffr"][0], json!([1.5, 0., 0., 0.]));
    }

    #[test]
    fn short_sources_leave_silent_tail_in_trackless_clips() {
        let mut s = State::default();
        source(&mut s);
        edit(
            &mut s,
            "PutClip",
            json!({"id":"long","kind":"audio","output":"matrix-L","source":"src","start_seconds":0.,"source_offset_seconds":2./8000.,"duration_seconds":8./8000.}),
        );
        assert_eq!(render(&mut s)["lsffr"], json!(vec![[0.; 4]; 4]));
    }

    #[test]
    fn plate_destination_is_mono_post_fader_and_separate_from_array_and_monitor() {
        let mut s=State::default();source(&mut s);track(&mut s,"dry");
        clip(&mut s,"take","dry","");
        edit(&mut s,"SetTrackMix",json!({"id":"dry","output":PLATE_OUTPUT,"gain":0.25}));
        let out=render(&mut s);
        assert_eq!(out["plate_send"],json!([0.375,0.,0.,0.]));
        assert_eq!(out["matrix_pcm"],json!(vec![[0.;4];4]));
        assert_eq!(out["master_stereo"],json!(vec![[0.;2];4]));
        edit(&mut s,"SetTrackMix",json!({"id":"dry","mute":true}));
        assert_eq!(render(&mut s)["plate_send"],json!([0.,0.,0.,0.]));
        edit(&mut s,"Undo",json!({}));
        assert_eq!(render(&mut s)["plate_send"],out["plate_send"]);
    }

    #[test]
    fn plate_blocks_live_vm1_through_shared_channels_but_replays_recorded_audio() {
        let mut s=State::default();source(&mut s);
        for id in ["mic","clean"] {track(&mut s,id);clip(&mut s,&format!("clip-{id}"),id,"");}
        channel(&mut s,"return",PLATE_OUTPUT);
        edit(&mut s,"SetTrackMix",json!({"id":"mic","output":"return","use_virtual_input":true,"input_monitor_mode":2}));
        edit(&mut s,"SetTrackMix",json!({"id":"clean","output":PLATE_OUTPUT}));
        let mut request=json!({"sample_rate":8000,"start_frame":0,"frames":4,
            "live_inputs":{"physical":[],"virtual_mic":[8.,8.,8.,8.]}});
        let live=edit(&mut s,"RenderRange",request.clone());
        assert_eq!(live["plate_send"],json!([1.5,0.,0.,0.]),"only the clean source excites the plate");
        request.as_object_mut().unwrap().remove("live_inputs");
        let recorded=edit(&mut s,"RenderRange",request);
        assert_eq!(recorded["plate_send"],json!([3.,0.,0.,0.]),"stored microphone takes remain ordinary playable audio");
    }

    #[test]
    fn plate_trackless_routing_and_reserved_identity_are_validated() {
        let mut s=State::default();source(&mut s);clip(&mut s,"loose","",PLATE_OUTPUT);
        assert_eq!(render(&mut s)["plate_send"],json!([1.5,0.,0.,0.]));
        for (hook,request) in [("PutTrack",json!({"id":PLATE_OUTPUT,"name":"Bad","kind":"audio"})),
            ("PutBus",json!({"id":PLATE_OUTPUT,"name":"Bad","kind":"channel"}))] {
            let revision=s.revision;let mut request=request;request["document_revision"]=json!(revision);
            assert!(dispatch(&mut s,hook,&request).is_err());assert_eq!(s.revision,revision);
        }
    }
}

#[cfg(test)] mod compensation_tests {
    use super::*;
    fn edit(s:&mut State,hook:&str,mut q:Value){q["document_revision"]=json!(s.revision);super::super::document::dispatch(s,hook,&q).unwrap();}
    fn fixture(group:bool)->State{
        let mut s=State::default();
        edit(&mut s,"PutSource",json!({"id":"impulse","sample_rate":8000,"channels":1,"samples":[1.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.,0.]}));
        for id in ["wet","dry"] {
            edit(&mut s,"PutTrack",json!({"id":id,"kind":"audio","name":id}));
            edit(&mut s,"PutClip",json!({"id":format!("clip-{id}"),"track":id,"kind":"audio","source":"impulse","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.002}));
        }
        if group {
            edit(&mut s,"PutBus",json!({"id":"group","name":"Group","kind":"channel","output":"matrix-FF"}));
            for id in ["wet","dry"]{edit(&mut s,"SetTrackMix",json!({"id":id,"output":"group"}));}
            s.plugins.test_install_delay("group",3);
        }
        s.plugins.test_install_delay("wet",5);s
    }
    fn block(s:&State,start:u64,count:usize)->Vec<[f32;4]>{
        let out=super::super::playback::render(s,&json!({"sample_rate":8000,"start_frame":start,"frames":count,"playback_clock":{"generation":1,"sequence":start}})).unwrap();
        serde_json::from_value(out["lsffr"].clone()).unwrap()
    }
    #[test] fn compensation_aligns_parallel_impulses_across_variable_blocks(){
        let s=fixture(false);let mut out=block(&s,0,3);out.extend(block(&s,3,13));
        assert_eq!(out.iter().position(|f|f[2]!=0.),Some(5));assert_eq!(out[5][2],4.);
        assert!(out.iter().enumerate().all(|(i,f)|i==5||f.iter().all(|x|*x==0.)));
    }
    #[test] fn compensation_aligns_at_group_input_and_accumulates_group_latency(){
        let s=fixture(true);let out=block(&s,0,16);
        assert_eq!(out.iter().position(|f|f[2]!=0.),Some(8));assert_eq!(out[8][2],4.);
    }
    #[test] fn compensation_keeps_trackless_sources_in_time_with_delayed_tracks(){
        let mut s=fixture(false);
        edit(&mut s,"PutClip",json!({"id":"loose","track":"","output":"matrix-FF","kind":"audio","source":"impulse","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":1./8000.}));
        let mut out=block(&s,0,1);out.extend(block(&s,1,15));assert_eq!(out[5][2],6.);assert_eq!(out[0][2],0.);
    }
    #[test] fn disconnected_or_unresolved_branches_do_not_delay_audible_tracks(){
        for destination in ["OFF","removed-destination"] {
            let mut s=fixture(false);
            s.tracks.get_mut("wet").unwrap().output=destination.into();
            assert_eq!(latency_for_state(&s,8000).unwrap(),0);
            let out=block(&s,0,16);
            assert_eq!(out[0][2],2.,"only the connected dry track sounds immediately");
            assert!(out[1..].iter().all(|f|f.iter().all(|x|*x==0.)));
        }
        let mut s=fixture(true);
        s.buses.rows.iter_mut().find(|b|b.id=="group").unwrap().output="OFF".into();
        assert_eq!(latency_for_state(&s,8000).unwrap(),0);
        assert!(block(&s,0,16).iter().all(|f|f.iter().all(|x|*x==0.)));
    }
    #[test] fn compensation_delays_fader_automation_with_its_audio(){
        let mut s=fixture(false);
        edit(&mut s,"PutTrack",json!({"id":"cc","kind":"cc","name":"Gain"}));
        edit(&mut s,"SetCcTarget",json!({"id":"cc","target":{"track":"wet","parameter":"gain"}}));
        edit(&mut s,"PutClip",json!({"id":"mute","track":"cc","kind":"cc","start_seconds":0.,"duration_seconds":1./8000.,"points":[{"offset_seconds":0.,"value":0.}]}));
        let out=block(&s,0,16);assert_eq!(out[5][2],2.,"only dry impulse remains: mute travels with the wet impulse");
    }
}
