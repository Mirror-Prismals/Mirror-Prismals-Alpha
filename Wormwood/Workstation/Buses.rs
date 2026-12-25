//! Output components are document-owned and never occupy timeline lanes.
//! A matrix has one destination. Direct feeds reach the physical array and
//! its headphone fold. A mix receives only matrices explicitly patched to it.
use super::{document::State, render_clock::Clock};
use serde_json::{Value, json};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Bus {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub input: usize,
    pub destination: usize,
    pub output: String,
    pub gain: f32,
    pub mute: bool,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Buses {
    pub rows: Vec<Bus>,
}
const STEMS: [&str; 4] = ["L", "S", "FF", "R"];
pub(crate) fn next_name(rows: &Value, kind: &str) -> String {
    let prefix = match kind { "matrix" => "M", "mix" => "MX", "channel" => "CH", _ => "BUS" };
    (1..).map(|i| format!("{prefix}{i}")).find(|candidate| {
        !rows.as_array().into_iter().flatten().any(|b|
            b["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(candidate)))
    }).unwrap()
}

#[test]
fn bus_names_fill_gaps_without_relabeling_neighbors() {
    let rows=json!([{"name":"M1"},{"name":"M3"},{"name":"mx1"},{"name":"CH1"}]);
    assert_eq!(next_name(&rows,"matrix"),"M2");
    assert_eq!(next_name(&rows,"mix"),"MX2");
    assert_eq!(next_name(&rows,"channel"),"CH2");
}

pub(crate) fn physical_outputs() -> Value {
    json!([{"id":"flown_array","name":"Flown Array","channels":["L","S","FF","R"]}])
}
impl Default for Buses {
    fn default() -> Self {
        let rows: Vec<_> = STEMS
            .iter()
            .enumerate()
            .map(|(i, s)| Bus {
                id: format!("matrix-{s}"),
                name: format!("M{}",i+1),
                kind: "matrix".into(),
                input: i,
                destination: i,
                output: "flown_array".into(),
                gain: 1.,
                mute: false,
            })
            .collect();
        Self { rows }
    }
}
impl Buses {
    pub fn contains(&self, id: &str) -> bool {
        self.rows.iter().any(|b| b.id == id)
    }
    /// Never infer connections from bus order or the presence of a mix.
    /// The matrix output is the sole owner of the connection, including on disk.
    fn feeds<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Bus> {
        self.rows.iter().filter(move |m| m.kind == "matrix" && m.output == id)
    }
    pub(super) fn connected_mix(&self, b: &Bus) -> bool {
        b.kind == "mix" && b.output == "monitor" && self.feeds(&b.id).next().is_some()
    }
    fn matrix_destination(&self, output: &str) -> bool {
        matches!(output, "flown_array" | "OFF")
            || self.rows.iter().any(|b| b.kind == "mix" && b.id == output)
    }
    pub(super) fn valid_outputs(&self) -> bool {
        let mut seen = std::collections::BTreeSet::new();
        self.rows.len() <= 32 && self.rows.iter().all(|b| {
            seen.insert(&b.id) && match b.kind.as_str() {
                "matrix" => self.matrix_destination(&b.output),
                "mix" => !matches!(b.id.as_str(), "flown_array" | "OFF" | "monitor")
                    && matches!(b.output.as_str(), "monitor" | "OFF"),
                "channel" => true,
                _ => false,
            }
        })
    }
    pub fn snapshot(&self) -> Value {
        Value::Array(self.rows.iter().map(|b| {
            let input = match b.kind.as_str() {
                "mix" => "MATRIX",
                "channel" => "STEREO",
                _ => STEMS[b.input],
            };
            let mut row = json!({"id":b.id,"name":b.name,"kind":b.kind,"input":input,
                "output":b.output,"output_channel":STEMS[b.destination],"gain":b.gain,
                "mute":b.mute,"accepts_fx":b.kind!="matrix","timeline":false});
            if b.kind == "mix" {
                row["matrix_inputs"] = json!(self.feeds(&b.id).map(|m| &m.id).collect::<Vec<_>>());
            }
            row
        }).collect())
    }
}
fn text(v: &Value, key: &str) -> Result<String, String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} requires printable text"))
}
fn stem(v: &Value) -> Result<usize, String> {
    STEMS
        .iter()
        .position(|s| v == *s)
        .ok_or("matrix input/channel must be L, S, FF or R".into())
}
pub(super) fn dispatch(s: &mut State, hook: &str, v: &Value) -> Result<Value, String> {
    s.require_revision(v)?;
    if s.freeze.busy() {
        return Err("Finish or cancel track freeze first".into());
    }
    let id = text(v, "id")?;
    if id==super::channels::PLATE_OUTPUT{return Err("identity is reserved for the physical plate output".into());}
    if hook == "RemoveBus" {
        let i = s
            .buses
            .rows
            .iter()
            .position(|b| b.id == id)
            .ok_or("unknown bus")?;
        // Keep dormant insert ownership for content Undo. Never process a deleted bus
        // or silently give its chain to a new component reusing the same identity.
        if s.buses.rows.remove(i).kind == "mix" {
            // Removing a listening bus restores the previous direct channels
            // in the same undo entry. An explicit OFF remains disconnected.
            for m in &mut s.buses.rows {
                if m.kind == "matrix" && m.output == id {
                    m.output = "flown_array".into();
                }
            }
        }
        return Ok(s.changed());
    }
    let old = s.buses.rows.iter().position(|b| b.id == id);
    let mut b = if hook == "PutBus" {
        if old.is_some() || s.tracks.contains_key(&id) || s.plugins.has_track(&id, false) {
            return Err("component identity already exists or owns retained inserts".into());
        }
        if s.buses.rows.len() >= 32 {
            return Err("bus capacity reached".into());
        }
        let kind = text(v, "kind")?;
        if kind == "mix" && matches!(id.as_str(), "flown_array" | "OFF" | "monitor") {
            return Err("Mix bus identity is reserved for an output".into());
        }
        if !matches!(kind.as_str(), "matrix" | "mix" | "channel") {
            return Err("bus kind must be matrix, mix or channel".into());
        }
        Bus {
            id: id.clone(),
            name: text(v, "name")?,
            output: if kind == "channel" { "OFF" } else if kind == "matrix" {
                "flown_array"
            } else {
                "monitor"
            }
            .into(),
            kind,
            input: 2,
            destination: 2,
            gain: 1.,
            mute: false,
        }
    } else {
        s.buses.rows[old.ok_or("unknown bus")?].clone()
    };
    if hook=="PutBus" && b.kind=="channel" && v.get("output").is_none(){b.output=super::channels::default_output(s);}
    for key in v.as_object().ok_or("bus patch must be an object")?.keys() {
        if !matches!(
            key.as_str(),
            "document_revision"
                | "id"
                | "kind"
                | "name"
                | "input"
                | "output"
                | "output_channel"
                | "gain"
                | "mute"
                | "undo_label"
                | "merge_key"
        ) {
            return Err(format!("unsupported bus field {key}"));
        }
    }
    if let Some(kind) = v.get("kind") {
        if kind.as_str() != Some(b.kind.as_str()) {
            return Err("bus kind cannot change".into());
        }
    }
    if v.get("name").is_some() {
        b.name = text(v, "name")?;
    }
    if let Some(n) = v.get("gain") {
        b.gain = n
            .as_f64()
            .filter(|n| n.is_finite() && (0. ..=16.).contains(n))
            .ok_or("bus gain must be within 0..16")? as f32;
    }
    if let Some(n) = v.get("mute") {
        b.mute = n.as_bool().ok_or("bus mute must be boolean")?;
    }
    if let Some(n) = v.get("input") {
        if b.kind == "matrix" {
            b.input = stem(n)?;
        } else if n != if b.kind=="channel"{"STEREO"}else{"MATRIX"} {
            return Err("Route matrices by setting their output to a mix bus".into());
        }
    }
    if let Some(n) = v.get("output_channel") {
        if b.kind != "matrix" {
            return Err("only matrix buses select a hardware channel".into());
        }
        b.destination = stem(n)?;
    }
    if v.get("output").is_some() {
        let out = text(v, "output")?;
        if b.kind=="channel" {super::channels::validate_output(s,&id,&out,true)?;}
        else if b.kind == "matrix" {
            if !s.buses.matrix_destination(&out) {
                return Err("Choose a direct output, mix bus or OFF".into());
            }
        } else if !matches!(out.as_str(), "monitor" | "OFF") {
            return Err("Mix buses can only feed the monitor or OFF".into());
        }
        b.output = out;
    }
    if let Some(i) = old {
        s.buses.rows[i] = b;
    } else {
        s.buses.rows.push(b);
    }
    Ok(s.changed())
}
/// Playback, stereo export and preview must trim the same latency. An
/// unpatched bus cannot delay the song. Keep muted routes in the plan so
/// toggling mute never moves another output in time.
pub(super) fn monitor_latencies(s: &State, rate: u32) -> Result<std::collections::BTreeMap<&str, usize>, String> {
    s.buses.rows.iter().filter(|b| s.buses.connected_mix(b))
        .map(|b| Ok((b.id.as_str(), s.plugins.latency_frames(&b.id, "playback", rate)?)))
        .collect()
}

/// Preparation worker only. The two returned buffers have distinct consumers:
/// physical cabinets get the direct mono feeds, headphones get the direct
/// fold plus the selected stereo returns. Stem export is upstream of both.
pub(super) fn render(
    s: &State,
    stems: &[[f32; 4]],
    direct: &std::collections::BTreeMap<String,Vec<f32>>,
    rate: u32,
    clock: &Clock,
    monitor_gain: f32,
    process_fx: bool,
    graph_latency: usize,
) -> Result<(Vec<[f32; 4]>, Vec<[f32; 2]>, Value), String> {
    let mut hardware = vec![[0.; 4]; stems.len()];
    let latencies = if process_fx { monitor_latencies(s, rate)? } else { Default::default() };
    let latency = latencies.values().copied().max().unwrap_or(0);
    let mut peaks = vec![[0f32; 2]; s.buses.rows.len()];
    // Route matrices before processing any returns so bus order is irrelevant.
    let mut inputs = std::collections::BTreeMap::new();
    for (index, b) in s.buses.rows.iter().enumerate().filter(|(_, b)| b.kind == "matrix") {
        let feed = direct.get(&b.id);
        let mut mix = latencies.contains_key(b.output.as_str()).then(|| {
            inputs.entry(b.output.as_str()).or_insert_with(|| vec![[0f32; 2]; stems.len()])
        });
        let mut peak = 0f32;
        for (i, frame) in stems.iter().enumerate() {
            let mono = if b.mute { 0. } else {
                (frame[b.input] + feed.map_or(0., |f| f[i])) * b.gain
            };
            peak = peak.max(mono.abs());
            if b.output == "flown_array" {
                hardware[i][b.destination] += mono;
            } else if let Some(pcm) = mix.as_mut() {
                // Match the stereo position of the direct channel being
                // replaced, even when the user has repatched its stem input.
                let mut channels = [0.; 4];
                channels[b.destination] = mono;
                let [l, r] = super::routing::listen(channels);
                pcm[i][0] += l;
                pcm[i][1] += r;
            }
        }
        peaks[index] = [peak; 2];
    }
    // Compensate only the listening fold. A headphone insert must never
    // delay the physical cabinets, virtual mic, or the exported stems.
    let mut monitor: Vec<_> = hardware.iter().copied().map(super::routing::listen).collect();
    s.delay_compensation.borrow_mut().apply("direct-monitor", latency, &mut monitor, clock, rate)?;
    for (index, b) in s.buses.rows.iter().enumerate().filter(|(_, b)| b.kind == "mix") {
        let Some(mut pcm) = inputs.remove(b.id.as_str()) else { continue };
        if b.mute { pcm.fill([0.; 2]); }
        if s.plugins.has_track(&b.id, false) {
            super::plugin_render::process_latency_clocked(
                s, &b.id, &mut pcm, rate, clock, b.mute, None, true, graph_latency,
            )?;
        }
        s.delay_compensation.borrow_mut().apply(
            &format!("mix-output:{}", b.id), latency - latencies[b.id.as_str()],
            &mut pcm, clock, rate,
        )?;
        if b.mute { continue; }
        for (dest, frame) in monitor.iter_mut().zip(pcm) {
            for ch in 0..2 {
                let sample = frame[ch] * b.gain;
                peaks[index][ch] = peaks[index][ch].max(sample.abs());
                dest[ch] += sample;
            }
        }
    }
    for frame in &mut monitor { *frame = frame.map(|v| v * monitor_gain); }
    let meters = s.buses.rows.iter().zip(peaks).filter(|(b, _)| b.kind != "channel")
        .map(|(b, peak)| json!({"id":b.id,"peaks":peak})).collect();
    Ok((hardware, monitor, Value::Array(meters)))
}

/// Fixtures that exercise listening FX must wire a bus just as the UI does.
#[cfg(test)]
pub(super) fn patch_test_mix(s: &mut State, id: &str, matrices: &[&str]) {
    super::document::dispatch(s, "PutBus",
        &json!({"document_revision":s.revision,"id":id,"name":id,"kind":"mix"})).unwrap();
    for matrix in matrices {
        super::document::dispatch(s, "SetBus",
            &json!({"document_revision":s.revision,"id":matrix,"output":id})).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::super::document::dispatch as call;
    use super::*;
    fn edit(s: &mut State, h: &str, mut v: Value) -> Value {
        v["document_revision"] = json!(s.revision);
        call(s, h, &v).unwrap()
    }
    fn pcm(s: &mut State) -> Value {
        edit(
            s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":0,"frames":4,"publish_visualization":true}),
        )
    }
    fn fixture() -> State {
        let mut s = State::default();
        edit(
            &mut s,
            "PutTrack",
            json!({"id":"a","name":"Audio","kind":"audio"}),
        );
        edit(
            &mut s,
            "SetTrackMix",
            json!({"id":"a","output_bus_l":"L","output_bus_r":"R"}),
        );
        edit(
            &mut s,
            "PutSource",
            json!({"id":"src","sample_rate":8000,"channels":2,"samples":[1.,2.,0.,0.,0.,0.,0.,0.]}),
        );
        edit(
            &mut s,
            "PutClip",
            json!({"id":"clip","track":"a","kind":"audio","source":"src","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.0005}),
        );
        s
    }
    #[test]
    fn default_components_do_not_create_timeline_lanes() {
        let mut s = State::default();
        let v = call(&mut s, "Snapshot", &Value::Null).unwrap();
        assert_eq!(v["tracks"], json!([]));
        assert_eq!(v["clips"], json!([]));
        assert_eq!(v["buses"].as_array().unwrap().len(), 4);
        assert_eq!(v["buses"][0]["input"], "L");
        assert_eq!(v["buses"][3]["input"], "R");
        assert_eq!(v["physical_outputs"][0]["id"], "flown_array");
    }
    #[test]
    fn direct_is_audible_without_mixes_and_idle_buses_are_inert() {
        let mut s = fixture();
        let before = pcm(&mut s);
        assert_eq!(before["master_stereo"][0], json!([1., 2.]));
        assert_eq!(before["matrix_pcm"][0], json!([1., 0., 0., 2.]));
        patch_test_mix(&mut s, "unused", &[]);
        s.plugins.test_install_delay("unused", 55);
        let after = pcm(&mut s);
        for key in ["lsffr","matrix_pcm","master_stereo"] {
            assert_eq!(after[key], before[key]);
        }
        assert_eq!(after["visualization"]["buses"][4]["peaks"],json!([0.,0.]));
    }
    #[test]
    fn mix_takes_only_its_assigned_matrix_after_gain_and_mute() {
        let mut s = fixture();
        patch_test_mix(&mut s, "listen", &["matrix-L"]);
        edit(&mut s, "SetBus", json!({"id":"matrix-L","gain":0.5}));
        edit(&mut s, "SetBus", json!({"id":"listen","gain":0.5}));
        let out = pcm(&mut s);
        assert_eq!(out["master_stereo"][0],json!([0.25,2.]));
        assert_eq!(out["matrix_pcm"][0],json!([0.,0.,0.,2.]));
        assert_eq!(out["lsffr"][0],json!([1.,0.,0.,2.]));
        assert_eq!(out["visualization"]["buses"][0]["peaks"],json!([0.5,0.5]));
        assert_eq!(out["visualization"]["buses"][4]["peaks"],json!([0.25,0.]));
        edit(&mut s, "SetBus", json!({"id":"matrix-L","mute":true}));
        assert_eq!(pcm(&mut s)["master_stereo"][0],json!([0.,2.]));
        edit(&mut s, "Undo", json!({}));
        edit(&mut s, "SetBus", json!({"id":"listen","output":"OFF"}));
        assert_eq!(pcm(&mut s)["master_stereo"][0],json!([0.,2.]));
        edit(&mut s, "Undo", json!({}));
        edit(&mut s, "RemoveBus", json!({"id":"listen"}));
        let direct = pcm(&mut s);
        assert_eq!(direct["matrix_pcm"][0],json!([0.5,0.,0.,2.]));
        assert_eq!(direct["master_stereo"][0],json!([0.5,2.]));
        edit(&mut s,"Undo",json!({}));
        assert_eq!(pcm(&mut s)["master_stereo"],out["master_stereo"]);
        assert_eq!(s.buses.snapshot()[4]["matrix_inputs"],json!(["matrix-L"]));
        edit(&mut s,"Redo",json!({}));
        assert_eq!(pcm(&mut s)["matrix_pcm"],direct["matrix_pcm"]);
    }
    #[test]
    fn repatching_between_mixes_is_exclusive_even_if_the_mix_precedes_the_matrix() {
        let mut s = fixture();
        patch_test_mix(&mut s,"one",&["matrix-L"]);
        patch_test_mix(&mut s,"two",&["matrix-R"]);
        edit(&mut s,"SetBus",json!({"id":"one","gain":0.5}));
        edit(&mut s,"SetBus",json!({"id":"two","gain":0.25}));
        assert_eq!(pcm(&mut s)["master_stereo"][0],json!([0.5,0.5]));
        edit(&mut s,"SetBus",json!({"id":"matrix-L","output":"two"}));
        assert_eq!(pcm(&mut s)["master_stereo"][0],json!([0.25,0.5]));
        edit(&mut s,"PutBus",json!({"id":"aux","kind":"matrix","name":"Aux","output_channel":"S","input":"L","output":"one"}));
        assert_eq!(pcm(&mut s)["master_stereo"][0],json!([0.5,0.75]));
    }
    #[test]
    fn listening_insert_aligns_the_direct_fold_without_delaying_physical_outputs() {
        let mut s = fixture();
        patch_test_mix(&mut s, "mix-1", &["matrix-L"]);
        s.plugins.test_install_delay("mix-1", 3);
        let out = pcm(&mut s);
        assert_eq!(out["master_stereo"], json!([[0.,0.],[0.,0.],[0.,0.],[1.,2.]]));
        assert_eq!(out["matrix_pcm"][0],json!([0.,0.,0.,2.]));
        assert_eq!(out["lsffr"][0], json!([1.,0.,0.,2.]));
        edit(&mut s, "SetBus", json!({"id":"mix-1","mute":true}));
        assert_eq!(pcm(&mut s)["master_stereo"], json!([[0.,0.],[0.,0.],[0.,0.],[0.,2.]]));
    }
    #[test]
    fn independent_mixes_align_through_unequal_render_blocks() {
        let mut s = fixture();
        patch_test_mix(&mut s, "left", &["matrix-L"]);
        patch_test_mix(&mut s, "right", &["matrix-R"]);
        s.plugins.test_install_delay("left", 5);
        s.plugins.test_install_delay("right", 2);
        let first = edit(&mut s, "RenderRange", json!({"sample_rate":8000,"start_frame":0,"frames":2,"playback_clock":{"generation":1,"sequence":0}}));
        let next = edit(&mut s, "RenderRange", json!({"sample_rate":8000,"start_frame":2,"frames":6,"playback_clock":{"generation":1,"sequence":2}}));
        assert_eq!(first["master_stereo"], json!([[0.,0.],[0.,0.]]));
        assert_eq!(next["master_stereo"], json!([[0.,0.],[0.,0.],[0.,0.],[1.,2.],[0.,0.],[0.,0.]]));
        assert_eq!(next["matrix_pcm"], json!(vec![[0.;4];6]));
    }
    #[test]
    fn disconnected_mix_does_not_delay_connected_outputs() {
        let mut s = fixture();
        edit(&mut s, "PutBus", json!({"id":"parallel","name":"Disconnected","kind":"mix","output":"OFF"}));
        s.plugins.test_install_delay("parallel", 5);
        let out = pcm(&mut s);
        assert_eq!(out["master_stereo"][0], json!([1.,2.]));
        assert_eq!(out["matrix_pcm"][0], json!([1.,0.,0.,2.]));
    }
    #[test]
    fn matrix_repatch_and_delete_update_the_direct_fold_and_undo_restores() {
        let mut s = fixture();
        let before = pcm(&mut s);
        edit(&mut s, "SetBus", json!({"id":"matrix-L","input":"R"}));
        let patched = pcm(&mut s);
        assert_eq!(patched["matrix_pcm"][0], json!([2., 0., 0., 2.]));
        assert_eq!(patched["lsffr"], before["lsffr"]);
        assert_eq!(patched["master_stereo"][0], json!([2., 2.]));
        edit(&mut s, "RemoveBus", json!({"id":"matrix-R"}));
        assert_eq!(pcm(&mut s)["matrix_pcm"][0], json!([2., 0., 0., 0.]));
        edit(&mut s, "Undo", json!({}));
        assert_eq!(pcm(&mut s)["matrix_pcm"], patched["matrix_pcm"]);
    }
    #[test]
    fn output_patch_and_disconnect_preserve_stems_and_support_undo() {
        let mut s=fixture();
        let before=pcm(&mut s);
        edit(&mut s,"SetBus",json!({"id":"matrix-L","output":"flown_array","output_channel":"FF"}));
        let connected=pcm(&mut s);
        assert_eq!(connected["matrix_pcm"][0],json!([0.,0.,1.,2.]));
        assert_eq!(connected["lsffr"],before["lsffr"]);
        assert_eq!(connected["master_stereo"][0],json!([0.5,2.5]));
        edit(&mut s,"SetBus",json!({"id":"matrix-L","output":"OFF"}));
        assert_eq!(pcm(&mut s)["matrix_pcm"][0],json!([0.,0.,0.,2.]));
        edit(&mut s,"Undo",json!({}));
        assert_eq!(pcm(&mut s)["matrix_pcm"],connected["matrix_pcm"]);
    }
    #[test]
    fn rejected_routes_and_stale_requests_do_not_mutate() {
        let mut s = fixture();
        patch_test_mix(&mut s, "mix-1", &[]);
        let original = s.buses.snapshot();
        for patch in [
            json!({"id":"matrix-L","input":"NO","gain":2.}),
            json!({"id":"matrix-L","output":"imaginary"}),
            json!({"id":"mix-1","input":"L"}),
            json!({"id":"mix-1","output":"matrix-L"}),
            json!({"id":"matrix-R","output":"matrix-L"}),
            json!({"id":"mix-1","output":"mix-1"}),
            json!({"id":"matrix-L","gain":-1.}),
            json!({"id":"matrix-L","mute":5}),
        ] {
            let mut v = patch;
            v["document_revision"] = json!(s.revision);
            assert!(call(&mut s, "SetBus", &v).is_err());
            assert_eq!(s.buses.snapshot(), original);
        }
        assert!(
            call(
                &mut s,
                "RemoveBus",
                &json!({"document_revision":0,"id":"matrix-L"})
            )
            .is_err()
        );
    }
    #[test]
    fn mix_effect_tail_does_not_enter_stems_or_array_and_survives_natural_wrap() {
        let mut s = fixture();
        patch_test_mix(&mut s, "mix-1", &["matrix-L","matrix-R"]);
        s.plugins.test_install_tail("mix-1", false);
        let out = edit(
            &mut s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":0,"frames":4,"playback_clock":{"generation":1,"sequence":0}}),
        );
        assert_eq!(
            out["master_stereo"],
            json!([[1., 2.], [0.5, 1.], [0.25, 0.5], [0.125, 0.25]])
        );
        assert_eq!(out["lsffr"][1], json!([0., 0., 0., 0.]));
        assert_eq!(out["matrix_pcm"], json!(vec![[0.;4];4]));
        let out = edit(
            &mut s,
            "RenderRange",
            json!({"sample_rate":8000,"start_frame":0,"frames":2,"playback_clock":{"generation":1,"sequence":4},"loop_range":{"start_frame":0,"end_frame":1}}),
        );
        assert_eq!(
            out["master_stereo"],
            json!([[1.0625, 2.125], [1.53125, 3.0625]])
        );
        assert_eq!(s.plugins.test_tail_counters().0, 1);
    }
    #[test]
    fn stem_export_ignores_live_mix_plugins_and_bus_deletion() {
        let mut s = fixture();
        let before = pcm(&mut s)["lsffr"].clone();
        patch_test_mix(&mut s, "mix-1", &["matrix-L","matrix-R"]);
        s.plugins.test_install_tail("mix-1", false);
        edit(&mut s, "RemoveBus", json!({"id":"matrix-L"}));
        let frozen = s.freeze_for_export();
        let out = super::super::playback::render(
            &frozen,
            &json!({"sample_rate":8000,"start_frame":0,"frames":4,"stem_export":true}),
        )
        .unwrap();
        assert_eq!(out["lsffr"], before);
        assert_eq!(frozen.buses.snapshot(), s.buses.snapshot());
        assert_eq!(s.plugins.test_tail_counters(), (0, 0));
    }
}
