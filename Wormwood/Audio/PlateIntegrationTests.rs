//! Production document -> physical plate -> air path -> VM1 -> recorded take.
//! Uses the real queue consumer, without opening an audio device.
use super::{acoustic, line_array::Routes, plate_room, transport};
use crate::{theatre, workstation};
use serde_json::{Value, json};

const RATE: u32 = 8000;
const FRAMES: usize = 4096;

fn call(state: &mut workstation::State, hook: &str, mut input: Value) -> Value {
    let snapshot = workstation::dispatch(state, "Snapshot", &Value::Null).unwrap();
    input["document_revision"] = snapshot["revision"].clone();
    workstation::dispatch(state, hook, &input).unwrap()
}

fn impulse_document() -> workstation::State {
    let mut state = workstation::State::default();
    call(
        &mut state,
        "PutTrack",
        json!({"id":"dry","name":"Plate drive","kind":"audio"}),
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"dry","output":"plate"}),
    );
    let mut samples = vec![0f32; FRAMES];
    samples[0] = 1.;
    call(
        &mut state,
        "PutSource",
        json!({"id":"impulse","sample_rate":RATE,"channels":1,"samples":samples}),
    );
    call(
        &mut state,
        "PutClip",
        json!({"id":"drive","track":"dry","kind":"audio","source":"impulse",
        "start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":FRAMES as f64/RATE as f64}),
    );
    state
}

fn render(state: &mut workstation::State) -> (Vec<[f32; 4]>, Vec<f32>) {
    let result = call(
        state,
        "RenderRange",
        json!({"sample_rate":RATE,"start_frame":0,"frames":FRAMES}),
    );
    (
        serde_json::from_value(result["lsffr"].clone()).unwrap(),
        serde_json::from_value(result["plate_send"].clone()).unwrap(),
    )
}

fn microphone_routes() -> Routes {
    let venue = theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let microphone = acoustic::Listener {
        position: theatre::MICROPHONE_CAPSULE,
        forward: [0., 0., -1.],
        up: [0., 1., 0.],
    };
    plate_room::routes(
        &mut acoustic::State::default(),
        &venue,
        microphone,
        theatre::basement::PLATE_RADIATORS,
        0.,
        true,
    )
    .unwrap()
}

fn through_output(
    buses: &[[f32; 4]],
    send: &[f32],
    routes: plate_room::RoutesPair,
) -> (Vec<f32>, Vec<[f32; 2]>) {
    let (mut producer, mut output) = transport::prepare(RATE).unwrap();
    producer.set_world(true);
    producer.set_speakers(true);
    producer.plate_routes(routes).unwrap();
    producer.set_playing(true);
    producer
        .enqueue_plate_outputs(buses, None, Some(send), true, true)
        .unwrap();
    let mut microphone = Vec::with_capacity(FRAMES);
    let mut player = Vec::with_capacity(FRAMES);
    // Irregular device periods exercise queue continuity and the native mixer.
    for block in buses.chunks(127) {
        output.begin_block();
        for _ in block {
            player.push(output.frame());
            microphone.push(output.microphone_sample());
        }
        output.end_block(block.len());
    }
    assert_eq!(producer.position(), FRAMES as u64);
    assert_eq!(producer.snapshot()["queued_frames"], 0);
    assert_eq!(producer.snapshot()["underruns"], 0);
    (microphone, player)
}

#[test]
fn physical_plate_reaches_basement_vm1_and_records_replayable_pcm() {
    let mut state = impulse_document();
    let (buses, send) = render(&mut state);
    assert!(
        buses.iter().flatten().all(|v| *v == 0.),
        "dedicated plate send leaked into PA stems"
    );
    assert!(send[0] != 0. && send[1..].iter().all(|v| *v == 0.));
    let routes = microphone_routes();
    assert!(routes.voices[..2].iter().all(|v| v.bands[0] > 0.));
    let earliest = routes.voices[..2]
        .iter()
        .map(|v| (v.delay * RATE as f32).floor() as usize)
        .min()
        .unwrap();
    let (microphone, player) = through_output(
        &buses,
        &send,
        plate_room::RoutesPair {
            listener: Routes::default(),
            microphone: routes,
        },
    );
    assert!(
        microphone[..earliest].iter().all(|v| *v == 0.),
        "microphone bypassed speed-of-sound delay"
    );
    assert!(
        microphone[earliest..].iter().any(|v| v.abs() > 1e-8),
        "physical plate never reached VM1"
    );
    assert!(microphone.iter().all(|v| v.is_finite()));
    assert!(
        player.iter().flatten().all(|v| *v == 0.),
        "VM1 leaked into independent player output"
    );

    call(
        &mut state,
        "PutTrack",
        json!({"id":"take","name":"Basement VM1","kind":"audio"}),
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"take","arm_mode":1,"use_virtual_input":true,
        "input_monitor_mode":0,"output":"OFF"}),
    );
    let accepted = call(
        &mut state,
        "CaptureInput",
        json!({"sample_rate":RATE,"capture_start_frame":0,
        "timeline_start_frame":0,"frames":FRAMES,"playing":true,"recording":true,
        "live_inputs":{"physical":[],"virtual_mic":microphone}}),
    );
    assert_eq!(accepted["record_enabled_tracks"], json!(["take"]));
    call(
        &mut state,
        "CaptureInput",
        json!({"sample_rate":RATE,"capture_start_frame":FRAMES,
        "timeline_start_frame":FRAMES,"frames":0,"playing":false,"recording":false}),
    );
    let snapshot = workstation::dispatch(&mut state, "Snapshot", &Value::Null).unwrap();
    assert!(
        snapshot["clips"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["track"] == "take")
    );
    // Playback only the recorded take through the normal transparent L/R route.
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"dry","output":"OFF"}),
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"take","output":"","output_bus_l":"L","output_bus_r":"R","arm_mode":0}),
    );
    let (replayed, plate) = render(&mut state);
    assert!(
        plate.iter().all(|s| *s == 0.),
        "recorded take was automatically fed back into the plate"
    );
    for (frame, captured) in replayed.iter().zip(&microphone) {
        assert_eq!(*frame, [*captured, 0., 0., *captured]);
    }
}

#[test]
fn physical_plate_player_route_does_not_become_a_microphone_without_an_air_path() {
    let mut state = impulse_document();
    let (buses, send) = render(&mut state);
    let (microphone, player) = through_output(
        &buses,
        &send,
        plate_room::RoutesPair {
            listener: microphone_routes(),
            microphone: Routes::default(),
        },
    );
    assert!(player.iter().flatten().any(|s| s.abs() > 1e-8));
    assert!(
        microphone.iter().all(|s| *s == 0.),
        "player plate return bypassed the independent VM1 path"
    );
}
