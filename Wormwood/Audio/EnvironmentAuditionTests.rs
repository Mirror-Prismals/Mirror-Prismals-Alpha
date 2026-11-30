//! Opt-in listening evidence for a fixed outdoor acoustic scene.
//! Uses the production ChucK worker, terrain-ray adapter, independent VM1
//! callback receiver, native capture queue, and normal DAW take commit/replay.
//! This is a controlled source fixture, not a recorded interactive game session.
use super::{V, acoustic, chuck, dsp::Route, input_capture};
use crate::{
    base_system::layer_two::{ray_traced_audio_system, sound_physics_system, terrain_audio},
    workstation,
};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const RATE: u32 = 48_000;
const PERIOD: usize = 256;

fn call(state: &mut workstation::State, hook: &str, mut input: Value) -> Value {
    input["document_revision"] =
        workstation::dispatch(state, "Snapshot", &Value::Null).unwrap()["revision"].clone();
    workstation::dispatch(state, hook, &input).unwrap()
}

fn prepare_routes(
    geometry: &Value,
    position: V,
    forward: V,
    sources: &Value,
) -> ([Route; 17], Value) {
    let mut rays = ray_traced_audio_system::State::default();
    let listener = json!({"position":position,"forward":forward,"up":[0.,1.,0.]});
    let mut publication = Value::Null;
    for step in 0..120 {
        publication = terrain_audio::advance_parts(
            &mut rays,
            geometry,
            &listener,
            sources,
            step as f64 * 0.01,
        )
        .unwrap();
        if publication["version"].as_u64().unwrap_or(0) > 0 && publication["batch_active"] == false
        {
            break;
        }
    }
    assert!(publication["version"].as_u64().unwrap_or(0) > 0);
    assert_eq!(
        publication["batch_active"], false,
        "outdoor ray batch did not finish"
    );
    let applied = sound_physics_system::dispatch(
        "ApplyMicrophone",
        &json!({"listener":listener,"sources":publication["sources"],"sample_rate":RATE}),
    )
    .unwrap();
    let mut routes = [Route::default(); 17];
    for row in applied["sources"].as_array().unwrap() {
        let scalar = |key: &str| row[key].as_f64().unwrap();
        let response = acoustic::Response {
            id: row["id"].as_u64().unwrap(),
            channel: row["channel"].as_u64().unwrap() as usize,
            source: super::vector(&row["position"]).unwrap(),
            gain: scalar("gain"),
            pre_falloff: scalar("pre_falloff"),
            occluded: row["occluded"].as_bool().unwrap(),
            direction: super::vector(&row["direction"]).unwrap(),
            pan: scalar("pan"),
            hf_alpha: scalar("hf_alpha"),
            echo_delay: scalar("echo_delay"),
            echo_gain: scalar("echo_gain"),
            escape: scalar("escape"),
        };
        routes[response.channel] = Route::from_response(&response, 1.);
    }
    (
        routes,
        json!({"listener":listener,"ray_version":publication["version"],"ray_segments":publication["segments"].as_array().unwrap().len(),"responses":applied["sources"]}),
    )
}

fn commit(
    state: &mut workstation::State,
    frames: &[input_capture::Frame],
    expected: &mut Vec<f32>,
) {
    assert!(!frames.is_empty());
    let first = frames[0];
    assert!(frames.iter().enumerate().all(|(i, f)| f.device_frame
        == first.device_frame + i as u64
        && f.playback_position == first.playback_position + i as u64
        && f.playing
        && f.recording
        && f.virtual_mic_available));
    assert!(
        frames
            .iter()
            .all(|f| f.physical_count == 0 && f.player_audio == [0.; 2]),
        "independent microphone leaked to player output"
    );
    let pcm: Vec<_> = frames.iter().map(|f| f.virtual_mic).collect();
    assert!(pcm.iter().all(|v| v.is_finite()));
    expected.extend_from_slice(&pcm);
    call(
        state,
        "CaptureInput",
        json!({"sample_rate":RATE,"capture_start_frame":first.device_frame,"timeline_start_frame":first.playback_position,"frames":frames.len(),"playing":true,"recording":true,"live_inputs":{"physical":[],"virtual_mic":pcm}}),
    );
}

fn render_take(
    routes: [Route; 17],
    seconds: usize,
    ambience: bool,
    all_birds: bool,
) -> (Vec<f32>, Value) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (mut vm, mut output) = chuck::Session::prepare(root, RATE).unwrap();
    let mut capture = vm.take_input_capture().unwrap();
    let mut transport = vm.take_workstation_transport().unwrap();
    // A silent player route is intentional: VM1 must receive a world source
    // independently even when that source is absent from the player's mix.
    output.set_routes([Route::default(); 17]);
    vm.microphone_routes(routes, true).unwrap();
    transport.set_recording(true);
    transport.set_playing(true);
    let mut state = workstation::State::default();
    call(
        &mut state,
        "PutTrack",
        json!({"id":"field","name":"Outdoor VM1","kind":"audio"}),
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"field","arm_mode":1,"use_virtual_input":true,"input_monitor_mode":0,"output":"OFF"}),
    );
    let mut requests = Vec::new();
    if ambience {
        for (name, channel) in [("wind", 2), ("crickets", 10)] {
            requests.push(
                vm.compile(&format!("Procedures/chuck/ambient/{name}.ck"), channel)
                    .unwrap(),
            );
        }
    }
    let start = Instant::now();
    // Preparing the VM is asynchronous; let initial script compilation finish
    // before reading its bounded producer queue. No OS audio device is opened.
    let mut compiled = 0;
    while compiled < requests.len() && start.elapsed() < Duration::from_secs(8) {
        for event in vm.events() {
            match event {
                chuck::Event::Compiled { .. } => compiled += 1,
                chuck::Event::Failed { error, .. } => panic!("{error}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(compiled, requests.len());
    std::thread::sleep(Duration::from_millis(20));
    let total = seconds * RATE as usize;
    let mut recorded = Vec::with_capacity(total);
    let mut pending = Vec::new();
    let mut next_call = 0usize;
    let mut observed_peaks = [0f64; 17];
    let mut left = [0f32; PERIOD];
    let mut right = [0f32; PERIOD];
    for offset in (0..total).step_by(PERIOD) {
        if offset >= next_call {
            let bird_count = if all_birds { 4 } else { 1 };
            for (slot, name) in super::birds::SCRIPTS.iter().enumerate().take(bird_count) {
                vm.compile(&format!("Procedures/chuck/birds/{name}.ck"), 12 + slot)
                    .unwrap();
            }
            next_call += 2 * RATE as usize;
        }
        let count = PERIOD.min(total - offset);
        transport.enqueue(&vec![[0.; 4]; count]).unwrap();
        left.fill(0.);
        right.fill(0.);
        // The worker intentionally runs independently. A conservative offline
        // cadence gives it time to prepare the next period without device I/O.
        std::thread::sleep(Duration::from_millis(7));
        output.render(&mut left[..count], &mut right[..count]);
        pending.extend(capture.drain(count));
        for (index, peak) in vm.telemetry()["source_peaks"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            observed_peaks[index] = observed_peaks[index].max(peak.as_f64().unwrap());
        }
        for event in vm.events() {
            if let chuck::Event::Failed { error, .. } = event {
                panic!("{error}");
            }
        }
        if pending.len() >= 2048 || offset + count == total {
            commit(&mut state, &pending, &mut recorded);
            pending.clear();
        }
    }
    assert_eq!(capture.dropped_frames(), 0);
    let telemetry = vm.telemetry();
    assert_eq!(telemetry["render_errors"], 0);
    assert_eq!(
        telemetry["underrun_periods"], 0,
        "offline VM source preparation starved"
    );
    assert_eq!(transport.snapshot()["underruns"], 0);
    call(
        &mut state,
        "CaptureInput",
        json!({"sample_rate":RATE,"capture_start_frame":total,"timeline_start_frame":total,"frames":0,"playing":false,"recording":false}),
    );
    let snapshot = workstation::dispatch(&mut state, "Snapshot", &Value::Null).unwrap();
    assert_eq!(snapshot["clips"].as_array().unwrap().len(), 1);
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"field","arm_mode":0,"output":"","output_bus_l":"L","output_bus_r":"R"}),
    );
    let mut replay = Vec::with_capacity(total);
    for offset in (0..total).step_by(4096) {
        let count = 4096.min(total - offset);
        let rendered = call(
            &mut state,
            "RenderRange",
            json!({"sample_rate":RATE,"start_frame":offset,"frames":count}),
        );
        let bus: Vec<[f32; 4]> = serde_json::from_value(rendered["lsffr"].clone()).unwrap();
        for frame in bus {
            assert_eq!(frame[0], frame[3]);
            assert_eq!([frame[1], frame[2]], [0.; 2]);
            replay.push(frame[0]);
        }
    }
    assert_eq!(
        replay, recorded,
        "committed DAW take changed captured source PCM"
    );
    assert!(observed_peaks[12] > 1e-6, "cardinal source did not run");
    if ambience {
        for channel in [2, 10, 13, 14, 15] {
            assert!(
                observed_peaks[channel] > 1e-7,
                "source bus {channel} stayed silent"
            );
        }
    }
    drop(output);
    vm.close().unwrap();
    (
        replay,
        json!({"capture_frames":total,"capture_dropped_frames":capture.dropped_frames(),"vm":telemetry,"observed_source_peaks":observed_peaks,"daw_clip":snapshot["clips"][0],"exact_capture_replay":true,"player_output_silent":true,"physical_audio_device_opened":false}),
    )
}

fn peak(pcm: &[f32]) -> f32 {
    pcm.iter().fold(0f32, |a, v| a.max(v.abs()))
}
fn wave(path: &Path, pcm: &[f32], gain: f32, float: bool) {
    assert!(gain.is_finite() && gain > 0.);
    assert!(
        pcm.iter()
            .all(|sample| sample.is_finite() && (sample * gain).abs() <= 1.),
        "audition WAV would contain non-finite or clipped samples"
    );
    let width = if float { 4u32 } else { 2 };
    let bytes = pcm.len() as u32 * width;
    let mut data = Vec::with_capacity(bytes as usize + 44);
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&(bytes + 36).to_le_bytes());
    data.extend_from_slice(b"WAVEfmt ");
    data.extend_from_slice(&16u32.to_le_bytes());
    data.extend_from_slice(&(if float { 3u16 } else { 1 }).to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&RATE.to_le_bytes());
    data.extend_from_slice(&(RATE * width).to_le_bytes());
    data.extend_from_slice(&(width as u16).to_le_bytes());
    data.extend_from_slice(&((width * 8) as u16).to_le_bytes());
    data.extend_from_slice(b"data");
    data.extend_from_slice(&bytes.to_le_bytes());
    for &sample in pcm {
        if float {
            data.extend_from_slice(&(sample * gain).to_le_bytes());
        } else {
            data.extend_from_slice(&((sample * gain * 32767.).round() as i16).to_le_bytes());
        }
    }
    std::fs::write(path, data).unwrap();
}

#[test]
#[ignore = "writes listening WAVs and paces the native ChucK worker; run explicitly"]
fn render_outdoor_microphone_auditions() {
    let destination = std::env::var_os("WORMWOOD_MICROPHONE_AUDITION_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("output/microphone-auditions-20261114")
        });
    std::fs::create_dir_all(&destination).unwrap();
    let height = crate::terrain::height([0., 1., 0.]);
    let position = [0., crate::terrain::RADIUS + height + 2., 0.];
    let at = |x, y, z| super::add(position, [x, y, z]);
    let sources = json!([
        {"id":1,"channel":12,"position":at(0.,0.,-6.)},
        {"id":2,"channel":13,"position":at(-3.,1.,-8.)},
        {"id":3,"channel":14,"position":at(3.,2.,-7.)},
        {"id":4,"channel":15,"position":at(-4.,3.,-10.)},
        {"id":5,"channel":2,"position":at(0.,2.,0.),"outdoor_wind":true},
        {"id":6,"channel":10,"position":at(0.,-1.,0.)}
    ]);
    let geometry = json!({"revision":1,"origin":[0.,crate::terrain::RADIUS,0.],"terrain":{"edits":[]},"triangles":[],"solids":[],"wood":[]});
    let (front, front_evidence) = prepare_routes(&geometry, position, [0., 0., -1.], &sources);
    let (back, back_evidence) = prepare_routes(&geometry, position, [0., 0., 1.], &sources);
    assert!(front[12].gain > 0.1);
    assert!(
        back[12].gain < front[12].gain * 0.001,
        "rear source not rejected by capsule axis"
    );
    // Check route reproducibility after preparing a separate receiver. This
    // fixture does not drive live game movement or relocate the game capsule.
    let (_player, _) = prepare_routes(&geometry, at(45., 0., 0.), [-1., 0., 0.], &sources);
    let (front_after_player, _) = prepare_routes(&geometry, position, [0., 0., -1.], &sources);
    for i in 0..17 {
        assert_eq!(front[i].gain, front_after_player[i].gain);
        assert_eq!(front[i].pan, 0.);
    }
    let (full, full_capture) = render_take(front, 10, true, true);
    let (axis_front, axis_front_capture) = render_take(front, 2, false, false);
    let (axis_back, axis_back_capture) = render_take(back, 2, false, false);
    assert!(peak(&full) > 1e-5);
    assert!(peak(&axis_front) > 1e-4);
    assert!(peak(&axis_back) < peak(&axis_front) * 0.001);
    let full_gain = 0.82 / peak(&full);
    let axis_gain = 0.82 / peak(&axis_front);
    wave(
        &destination.join("outdoor-full-mix-raw.wav"),
        &full,
        1.,
        true,
    );
    wave(
        &destination.join("outdoor-full-mix-listening.wav"),
        &full,
        full_gain,
        false,
    );
    wave(
        &destination.join("outdoor-cardinal-front-raw.wav"),
        &axis_front,
        1.,
        true,
    );
    wave(
        &destination.join("outdoor-cardinal-back-raw.wav"),
        &axis_back,
        1.,
        true,
    );
    let mut comparison = axis_front.clone();
    comparison.extend(vec![0.; (RATE / 2) as usize]);
    comparison.extend_from_slice(&axis_back);
    wave(
        &destination.join("outdoor-axis-front-then-back.wav"),
        &comparison,
        axis_gain,
        false,
    );
    let evidence = json!({"kind":"controlled_outdoor_fixture","sample_rate":RATE,"sources":sources,"terrain":"production unmodified terrain height field, no living-wood snapshot or interactive scene simulation","front":front_evidence,"back":back_evidence,"capture":full_capture,"axis_front_capture":axis_front_capture,"axis_back_capture":axis_back_capture,"full_mix_peak":peak(&full),"listening_gain":full_gain,"axis_comparison_gain":axis_gain,"axis_front_peak":peak(&axis_front),"axis_back_peak":peak(&axis_back),"capsule_routes_reproducible":true,"limitations":["Native ChucK source worker and production capture/mixer/document code run without an OS audio device.","Fixed positions audition the actual bird and ambient scripts; live BirdSystem lifecycle and interactive microphone movement are separate checks.","The cardinal axis comparison uses two fresh deterministic-cardinal sessions; worker compile latency can move the call slightly.","Listening copies use documented fixed gain; raw float WAVs retain captured level."]});
    std::fs::write(
        destination.join("outdoor-manifest.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
    println!("Outdoor microphone auditions: {}", destination.display());
}
