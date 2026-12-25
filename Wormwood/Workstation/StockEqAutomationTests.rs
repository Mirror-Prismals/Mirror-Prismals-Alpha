//! Real native EQ processing through the workstation CC scheduler. The same
//! sample timeline must produce the same PCM regardless of host packet sizes.
use super::super::{
    document::{State, dispatch},
    render_clock::{Clock, Sequence},
};
use serde_json::{Value, json};

fn edit(state: &mut State, hook: &str, mut request: Value) -> Value {
    request["document_revision"] = json!(state.revision);
    dispatch(state, hook, &request).unwrap()
}
fn fixture(rate: u32) -> State {
    let mut state = State::default();
    for (id, kind) in [("audio", "audio"), ("cc", "cc")] {
        edit(
            &mut state,
            "PutTrack",
            json!({"id":id,"name":id,"kind":kind}),
        );
    }
    state.plugins.command(&json!({"op":"add","track":"audio","track_kind":"audio","stock":"LShaping","sample_rate":rate})).unwrap();
    edit(
        &mut state,
        "SetTrackMix",
        json!({"id":"cc","cc_action":"target_lane_pick","cc_lane":{"track":"audio"}}),
    );
    edit(
        &mut state,
        "SetTrackMix",
        json!({"id":"cc","cc_action":"target_device_pick","cc_parameter_slot":1}),
    );
    edit(
        &mut state,
        "SetTrackMix",
        json!({"id":"cc","cc_action":"target_param_pick","cc_parameter_slot":0}),
    );
    // Adjacent and separated clips have boundaries between sample positions,
    // deliberately not aligned to either host packets or the control clock.
    for (id, start, end, a, b) in [
        ("first", 0., 813.25, 0.5, 0.8),
        ("adjacent", 813.25, 1421.5, 0.9, 0.2),
        ("after-gap", 1533.1, 7000., 0.35, 0.95),
    ] {
        let start = start / rate as f64;
        let duration = (end / rate as f64) - start;
        edit(
            &mut state,
            "PutClip",
            json!({"id":id,"track":"cc","kind":"cc","start_seconds":start,"duration_seconds":duration,
            "points":[{"offset_seconds":0.,"value":a},{"offset_seconds":duration,"value":b}]}),
        );
    }
    state
}

fn render(rate: u32, packet: usize, mode: u8) -> Vec<[f32; 2]> {
    let state = fixture(rate);
    let total = 4097;
    let mut result = Vec::with_capacity(total);
    let seek = 1543;
    while result.len() < total {
        let offset = result.len();
        let mut count = packet.min(total - offset);
        if mode == 2 && offset < seek {
            count = count.min(seek - offset);
        }
        let (start, generation, sequence, loop_range) = match mode {
            1 => (
                137 + (offset as u64 % 1764),
                1,
                offset as u64,
                Some((137, 1901)),
            ),
            2 if offset >= seek => (
                2001 + (offset - seek) as u64,
                2,
                (offset - seek) as u64,
                None,
            ),
            _ => (offset as u64, 1, offset as u64, None),
        };
        let mut pcm = (offset..offset + count)
            .map(|sample| {
                let t = sample as f64 / rate as f64;
                [
                    (0.1 * (std::f64::consts::TAU * 997. * t).sin()) as f32,
                    (0.08 * (std::f64::consts::TAU * 311. * t + 0.7).sin()) as f32,
                ]
            })
            .collect::<Vec<_>>();
        let clock = Clock {
            start,
            frames: count,
            sequence: Some(Sequence {
                generation,
                frame: sequence,
            }),
            loop_range,
        };
        super::process_clocked(&state, "audio", &mut pcm, rate, &clock, false, None, true).unwrap();
        result.extend(pcm);
    }
    result
}

#[test]
fn stock_cc_pcm_is_independent_of_host_packets_at_non_grid_clip_boundaries() {
    for rate in [44100, 48000, 96000] {
        let reference = render(rate, 1, 0);
        for packet in [7, 127, 511, 2048] {
            let actual = render(rate, packet, 0);
            let error = actual
                .iter()
                .flatten()
                .zip(reference.iter().flatten())
                .map(|(a, b)| f64::from((a - b).abs()))
                .fold(0., f64::max);
            assert_eq!(
                error, 0.,
                "rate={rate}, packet={packet}, maximum PCM difference={error}"
            );
        }
    }
}

#[test]
fn stock_cc_pcm_keeps_control_time_through_natural_wraps_and_explicit_seeks() {
    for mode in [1, 2] {
        let reference = render(48000, 1, mode);
        for packet in [7, 127, 511, 2048] {
            let actual = render(48000, packet, mode);
            let error = actual
                .iter()
                .flatten()
                .zip(reference.iter().flatten())
                .map(|(a, b)| f64::from((a - b).abs()))
                .fold(0., f64::max);
            assert_eq!(
                error, 0.,
                "mode={mode}, packet={packet}, maximum PCM difference={error}"
            );
        }
    }
}

#[test]
fn stock_cc_gaps_and_disconnect_restore_authored_settings_without_resaving_the_curve() {
    let mut state = fixture(48000);
    let id = state.plugins.status()["inserts"][0]["id"].clone();
    state
        .plugins
        .command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":3.}))
        .unwrap();
    let saved = state
        .plugins
        .command(&json!({"op":"save","id":id}))
        .unwrap();
    let process = |state: &State, at: u64| {
        let mut pcm = vec![[0.1, -0.1]; 17];
        let clock = Clock {
            start: at,
            frames: pcm.len(),
            sequence: Some(Sequence {
                generation: at + 1,
                frame: 0,
            }),
            loop_range: None,
        };
        super::process_clocked(state, "audio", &mut pcm, 48000, &clock, false, None, true).unwrap();
    };
    process(&state, 900);
    let status = state.plugins.command(&json!({"op":"status"})).unwrap();
    assert_ne!(status["inserts"][0]["state"]["gain_db"], 3.);
    assert_eq!(
        state
            .plugins
            .command(&json!({"op":"save","id":id}))
            .unwrap(),
        saved
    );
    process(&state, 1500); // Gap between the second and third control clips.
    let status = state.plugins.command(&json!({"op":"status"})).unwrap();
    assert_eq!(status["inserts"][0]["state"]["gain_db"], 3.);
    process(&state, 900);
    edit(
        &mut state,
        "SetTrackMix",
        json!({"id":"cc","cc_action":"target_lane_pick","cc_lane":null}),
    );
    process(&state, 900);
    let status = state.plugins.command(&json!({"op":"status"})).unwrap();
    assert_eq!(status["inserts"][0]["state"]["gain_db"], 3.);
    assert_eq!(
        state
            .plugins
            .command(&json!({"op":"save","id":id}))
            .unwrap(),
        saved
    );
}


#[test]
fn stock_vu_meter_passes_pcm_and_persists_without_audio_history() {
    use crate::base_system::layer_one::plugin_connection_system::Connection;
    for rate in [44100,48000,96000] {
        let host=Connection::default();
        let added=host.command(&json!({"op":"add","track":"audio","track_kind":"audio","stock":"VuMeter","sample_rate":rate})).unwrap();
        let id=added["inserts"][0]["id"].clone();
        assert_eq!(host.latency_frames("audio","playback",rate).unwrap(),0);
        let samples:Vec<[f32;2]>=(0..512).map(|i|[(i as f32*0.17).sin()*0.18,(i as f32*0.11).cos()*0.08]).collect();
        for block in 0..150 {
            let mut pcm=samples.clone();
            host.process("audio",&mut pcm,rate,block*512,[120.,0.,4.,4.],&[0.;128]).unwrap();
            assert!(pcm.iter().zip(&samples).all(|(a,b)|a[0].to_bits()==b[0].to_bits()&&a[1].to_bits()==b[1].to_bits()));
        }
        let level=host.command(&json!({"op":"status"})).unwrap()["inserts"][0]["level_dbfs"].as_f64().unwrap();
        assert!(level > -30. && level < -15.);
        host.command(&json!({"op":"bypass","id":id,"value":true})).unwrap();
        let saved=host.command(&json!({"op":"save","id":id})).unwrap();
        host.command(&json!({"op":"bypass","id":id,"value":false})).unwrap();
        let restored=host.command(&json!({"op":"restore","id":id,"state":saved["state"]})).unwrap();
        assert_eq!(restored["inserts"][0]["bypassed"],true);
        assert_eq!(restored["inserts"][0]["level_dbfs"],-120.);
        let mut pcm=samples.clone();host.process("audio",&mut pcm,rate,0,[120.,0.,4.,4.],&[0.;128]).unwrap();assert_eq!(pcm,samples);
        let cloned=host.clone_track("audio","audio",rate,env!("CARGO_MANIFEST_DIR")).unwrap();
        assert_eq!(cloned.status()["inserts"][0]["plugin_id"],"VuMeter");
        assert_eq!(cloned.status()["inserts"][0]["bypassed"],true);
        assert_eq!(cloned.latency_frames("audio","playback",rate).unwrap(),0);
        host.command(&json!({"op":"remove","id":id})).unwrap();
        assert!(host.status()["inserts"].as_array().unwrap().is_empty());
    }
}

#[test]
fn parameter_menu_creates_a_bound_curve_and_undo_removes_both() {
    let mut d=State::default();
    edit(&mut d,"PutTrack",json!({"id":"audio","kind":"audio","name":"Lane"}));
    let status=d.plugins.command(&json!({"op":"add","track":"audio","track_kind":"audio","stock":"LShaping","sample_rate":48000})).unwrap();
    let insert=status["inserts"][0]["id"].as_u64().unwrap();
    let mut request=json!({"id":"auto","name":"Gain","kind":"cc","insert_index":1,
        "automation":{"track":"audio","insert":insert,"parameter":0,"clip":"a1","span":[2.,6.]}});
    request["document_revision"]=json!(d.revision);
    let mut invalid=request.clone();
    invalid["automation"]["span"]=json!([2.,1.]);
    assert!(dispatch(&mut d,"PutTrack",&invalid).is_err());
    assert!(!d.tracks.contains_key("auto"));
    edit(&mut d,"PutTrack",request);
    let t=&d.tracks["auto"];
    assert_eq!((t.cc_device_slot,t.cc_parameter_slot),(1,0));
    assert_eq!(d.clips["a1"].start,2.);
    let snap=dispatch(&mut d,"Snapshot",&json!({})).unwrap();
    assert_eq!(snap["clips"][0]["points"][1]["offset_seconds"],4.);
    assert_eq!(snap["clips"][0]["points"][0]["value"],0.5);
    edit(&mut d,"Undo",json!({}));
    assert!(!d.tracks.contains_key("auto") && !d.clips.contains_key("a1"));
}
