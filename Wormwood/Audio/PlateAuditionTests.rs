//! Opt-in listening evidence through the production document, transport and
//! capture queue. This deliberately does not claim an OS-device recording.
use super::{
    acoustic, input_capture,
    line_array::{Cabinet, Routes},
    plate_room, transport,
};
use crate::{theatre, workstation};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

const RATE: u32 = 48_000;
const SECONDS: usize = 8;
const FRAMES: usize = RATE as usize * SECONDS;
const BLOCK: usize = 1024;

fn call(state: &mut workstation::State, hook: &str, mut input: Value) -> Value {
    input["document_revision"] =
        workstation::dispatch(state, "Snapshot", &Value::Null).unwrap()["revision"].clone();
    workstation::dispatch(state, hook, &input).unwrap()
}

fn excitation() -> Vec<f32> {
    let mut samples = vec![0.; FRAMES];
    let mut seed = 0x3721d8a7u32;
    // A repeatable short percussion/chirp phrase, authored for this diagnostic.
    // It is not labelled as an ambient bird recording or imported music.
    for (start, hz) in [(0.25, 330.), (0.85, 440.), (1.45, 550.), (2.05, 660.)] {
        for index in 0..(RATE as usize / 3) {
            let t = index as f64 / RATE as f64;
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = (seed as f64 / u32::MAX as f64 * 2. - 1.) * (-90. * t).exp();
            let attack = (t * 1500.).min(1.);
            let tone = (std::f64::consts::TAU * (hz * t + 1100. * t * t)).sin() * (-15. * t).exp();
            samples[(start * RATE as f64) as usize + index] +=
                (0.55 * attack * (0.7 * tone + 0.3 * noise)) as f32;
        }
    }
    samples
}

fn document(samples: &[f32]) -> workstation::State {
    let mut state = workstation::State::default();
    call(
        &mut state,
        "PutTrack",
        json!({"id":"drive","name":"Plate excitation","kind":"audio"}),
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"drive","output":"plate"}),
    );
    call(
        &mut state,
        "PutSource",
        json!({"id":"phrase","sample_rate":RATE,"channels":1,"samples":samples}),
    );
    call(
        &mut state,
        "PutClip",
        json!({"id":"phrase","track":"drive","kind":"audio","source":"phrase",
        "start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":SECONDS}),
    );
    state
}

fn arm(state: &mut workstation::State, id: &str) {
    call(state, "PutTrack", json!({"id":id,"name":id,"kind":"audio"}));
    call(
        state,
        "SetTrackMix",
        json!({"id":id,"arm_mode":1,"use_virtual_input":true,"input_monitor_mode":0,"output":"OFF"}),
    );
}

fn plate_routes(venue: &theatre::Venue, listener: acoustic::Listener, mic: bool) -> Routes {
    let mut state = acoustic::State::default();
    let mut result = Routes::default();
    for step in 0..120 {
        result = plate_room::routes(
            &mut state,
            venue,
            listener,
            theatre::basement::PLATE_RADIATORS,
            step as f64 * 0.01,
            mic,
        )
        .unwrap();
        if state.version > 0 && !state.batch_active() {
            break;
        }
    }
    assert!(
        state.version > 0 && !state.batch_active(),
        "plate room ray batch did not finish"
    );
    result
}

fn cabinet_routes(
    venue: &theatre::Venue,
    listener: acoustic::Listener,
    microphone: bool,
) -> Routes {
    use super::{add, cross, dot, length, mul, sub, unit};
    let mut routes = Routes::default();
    for (index, source) in venue.speakers.iter().enumerate() {
        let cabinet = Cabinet {
            id: index as u64,
            bus: source.bus as usize,
            position: add(
                source.position,
                mul(source.forward(), source.size[2] * 0.51 + 0.02),
            ),
            forward: source.forward(),
            up: theatre::orient([0., 1., 0.], source.yaw, source.tilt),
            horizontal: source.horizontal.map(|v| v as f32),
            vertical: source.vertical.map(|v| v as f32),
            band_gain: source.bands.map(|v| v as f32),
            gain: source.gain as f32,
        };
        cabinet.validate().unwrap();
        let delta = sub(listener.position, cabinet.position);
        let distance = length(delta);
        let visible = distance < 180.
            && (distance <= 0.04
                || venue
                    .trace_local(cabinet.position, unit(delta), distance - 0.02)
                    .is_none());
        let mut route = cabinet.route(
            listener.position,
            cross(listener.forward, listener.up),
            visible,
        );
        if microphone {
            let pickup = if distance < 1e-4 {
                1.
            } else {
                0.5 * (1.
                    + dot(
                        unit(sub(cabinet.position, listener.position)),
                        listener.forward,
                    ))
                .clamp(0., 2.)
            };
            route.left = 0.5;
            route.right = 0.5;
            route
                .bands
                .iter_mut()
                .for_each(|gain| *gain *= pickup as f32);
        }
        routes.voices[index] = route;
    }
    routes.count = venue.speakers.len();
    routes
}

struct Rendered {
    microphone: Vec<f32>,
    player: Vec<[f32; 2]>,
    status: Value,
}

fn record(
    state: &mut workstation::State,
    id: &str,
    plate: plate_room::RoutesPair,
    cabinets: Routes,
    ears: Routes,
) -> Rendered {
    arm(state, id);
    let (mut producer, mut output) = transport::prepare(RATE).unwrap();
    let (mut writer, mut reader) = input_capture::prepare(RATE).unwrap();
    producer.set_world(true);
    producer.set_speakers(true);
    producer.set_playing(true);
    producer.set_recording(true);
    assert!(producer.plate_routes(plate).unwrap());
    assert!(producer.microphone_routes(cabinets).unwrap());
    assert!(producer.routes(ears).unwrap());
    let mut microphone = Vec::with_capacity(FRAMES);
    let mut player = Vec::with_capacity(FRAMES);
    for start in (0..FRAMES).step_by(BLOCK) {
        let count = BLOCK.min(FRAMES - start);
        let rendered = call(
            state,
            "RenderRange",
            json!({"sample_rate":RATE,"start_frame":start,"frames":count}),
        );
        let buses: Vec<[f32; 4]> = serde_json::from_value(rendered["matrix_pcm"].clone()).unwrap();
        let send: Vec<f32> = serde_json::from_value(rendered["plate_send"].clone()).unwrap();
        let monitor: Vec<[f32; 2]> =
            serde_json::from_value(rendered["master_stereo"].clone()).unwrap();
        producer
            .enqueue_plate_outputs(&buses, Some(&monitor), Some(&send), true, true)
            .unwrap();
        // Irregular native periods; stamps match Audio/chuck.rs, before frame().
        for period in (0..count).step_by(127) {
            let n = 127.min(count - period);
            output.begin_block();
            for _ in 0..n {
                let (playback_position, playing) = output.capture_position();
                let playback_sequence = output.capture_sequence();
                let heard = output.frame();
                let sample = output.microphone_sample();
                assert!(writer.push(input_capture::Frame {
                    playback_position,
                    playback_sequence,
                    playing,
                    recording: output.capture_recording(),
                    generation: output.capture_generation(),
                    virtual_mic: sample,
                    virtual_mic_available: true,
                    player_audio: heard,
                    ..Default::default()
                }));
                microphone.push(sample);
                player.push(heard);
            }
            output.end_block(n);
        }
        let captured = reader.drain(BLOCK);
        assert_eq!(captured.len(), count);
        let first = captured[0];
        assert_eq!(first.device_frame, start as u64);
        let clock = workstation::capture_timeline::CaptureClock::new(
            &producer.snapshot(),
            first.playback_position,
            count,
            first.playing,
            first.generation,
            first.playback_sequence,
        )
        .unwrap();
        assert!(captured.iter().enumerate().all(|(i, f)| f.device_frame
            == first.device_frame + i as u64
            && f.playback_position == clock.at(i)
            && f.generation == first.generation
            && f.recording));
        let mut request = json!({"sample_rate":RATE,"capture_start_frame":first.device_frame,
            "timeline_start_frame":first.playback_position,"frames":count,"playing":first.playing,"recording":first.recording,
            "live_inputs":{"physical":[],"virtual_mic":captured.iter().map(|f|f.virtual_mic).collect::<Vec<_>>()},
            "player_audio":[captured.iter().map(|f|f.player_audio[0]).collect::<Vec<_>>(),captured.iter().map(|f|f.player_audio[1]).collect::<Vec<_>>()]});
        clock.annotate(&mut request);
        let accepted = call(state, "CaptureInput", request);
        assert_eq!(accepted["record_enabled_tracks"], json!([id]));
    }
    call(
        state,
        "CaptureInput",
        json!({"sample_rate":RATE,"capture_start_frame":FRAMES,"timeline_start_frame":FRAMES,
        "frames":0,"playing":false,"recording":false}),
    );
    call(state, "SetTrackMix", json!({"id":id,"arm_mode":0}));
    assert_eq!(reader.dropped_frames(), 0);
    assert_eq!(reader.available(), 0);
    assert_eq!(producer.snapshot()["underruns"], 0);
    assert_eq!(producer.position(), FRAMES as u64);
    Rendered {
        microphone,
        player,
        status: producer.snapshot(),
    }
}

fn replay(state: &mut workstation::State, track: &str, gain: f64) -> Vec<f32> {
    call(state, "SetTrackMix", json!({"id":"drive","output":"OFF"}));
    call(
        state,
        "SetTrackMix",
        json!({"id":track,"output":"","output_bus_l":"L","output_bus_r":"R","gain":gain}),
    );
    let mut samples = Vec::with_capacity(FRAMES);
    for start in (0..FRAMES).step_by(BLOCK) {
        let rendered = call(
            state,
            "RenderRange",
            json!({"sample_rate":RATE,"start_frame":start,"frames":BLOCK.min(FRAMES-start)}),
        );
        let buses: Vec<[f32; 4]> = serde_json::from_value(rendered["lsffr"].clone()).unwrap();
        samples.extend(buses.into_iter().map(|v| {
            assert_eq!(v[0], v[3]);
            v[0]
        }));
        assert!(
            rendered["plate_send"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.as_f64() == Some(0.))
        );
    }
    samples
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0f32, |a, x| a.max(x.abs()))
}
fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}
fn stats(samples: &[f32]) -> Value {
    json!({"peak":peak(samples),"rms":rms(samples),"frames":samples.len(),"finite":samples.iter().all(|x|x.is_finite())})
}

fn wav(path: &Path, samples: &[f32], channels: u16, gain: f32, floating: bool) {
    let bits = if floating { 32u16 } else { 16 };
    let size = (samples.len() * (bits as usize / 8)) as u32;
    let mut file = std::fs::File::create(path).unwrap();
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + size).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap();
    file.write_all(&(if floating { 3u16 } else { 1 }).to_le_bytes())
        .unwrap();
    file.write_all(&channels.to_le_bytes()).unwrap();
    file.write_all(&RATE.to_le_bytes()).unwrap();
    file.write_all(&(RATE * channels as u32 * (bits as u32 / 8)).to_le_bytes())
        .unwrap();
    file.write_all(&(channels * (bits / 8)).to_le_bytes())
        .unwrap();
    file.write_all(&bits.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&size.to_le_bytes()).unwrap();
    for sample in samples {
        let value = *sample * gain;
        assert!(value.is_finite());
        if floating {
            file.write_all(&value.to_le_bytes()).unwrap();
        } else {
            assert!(value.abs() <= 1.);
            file.write_all(&((value * 32767.).round() as i16).to_le_bytes())
                .unwrap();
        }
    }
}

#[test]
#[ignore = "writes opt-in 48 kHz listening artifacts using the production plate/capture path"]
fn render_plate_microphone_auditions() {
    let directory = std::env::var_os("WORMWOOD_MICROPHONE_AUDITION_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("output/microphone-auditions-20261114")
        });
    std::fs::create_dir_all(&directory).unwrap();
    let venue = theatre::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let front = acoustic::Listener {
        position: theatre::MICROPHONE_CAPSULE,
        forward: [0., 0., -1.],
        up: [0., 1., 0.],
    };
    let back = acoustic::Listener {
        forward: [0., 0., 1.],
        ..front
    };
    let ears = acoustic::Listener {
        position: [22., -4.4, 13.],
        forward: [0., 0., -1.],
        up: [0., 1., 0.],
    };
    let source = excitation();
    let mut state = document(&source);
    let near = record(
        &mut state,
        "plate-take",
        plate_room::RoutesPair {
            listener: plate_routes(&venue, ears, false),
            microphone: plate_routes(&venue, front, true),
        },
        Routes::default(),
        Routes::default(),
    );
    let replayed = replay(&mut state, "plate-take", 1.);
    assert_eq!(
        replayed, near.microphone,
        "committed DAW take differs from queued microphone PCM"
    );
    let mut back_state = document(&source);
    let turned = record(
        &mut back_state,
        "turned-take",
        plate_room::RoutesPair {
            listener: plate_routes(&venue, ears, false),
            microphone: plate_routes(&venue, back, true),
        },
        Routes::default(),
        Routes::default(),
    );
    assert!(peak(&near.microphone) > 1e-5);
    assert!(
        rms(&turned.microphone) < rms(&near.microphone) * 0.4,
        "microphone axis has no material effect"
    );
    // Move VM1 into the audience: the basement is separated from the flown PA
    // by the theatre floor. Reamp the actual committed take through the authored
    // 24-cabinet rig and recapture through the independent directional receiver.
    let audience = acoustic::Listener {
        position: [0., 1.6, 0.],
        forward: [0., 0., 1.],
        up: [0., 1., 0.],
    };
    replay(&mut state, "plate-take", 16.);
    let reamped = record(
        &mut state,
        "reamp-take",
        plate_room::RoutesPair::default(),
        cabinet_routes(&venue, audience, true),
        cabinet_routes(&venue, audience, false),
    );
    assert!(
        peak(&reamped.microphone) > 1e-7,
        "flown PA reamp was silent"
    );
    call(
        &mut state,
        "SetTrackMix",
        json!({"id":"plate-take","output":"OFF"}),
    );
    let reamp_replay = replay(&mut state, "reamp-take", 1.);
    assert_eq!(
        reamp_replay, reamped.microphone,
        "reamped take did not commit sample-exactly"
    );
    let view_gain = 0.8 / peak(&near.microphone).max(peak(&turned.microphone));
    let reamp_gain = 0.8 / peak(&reamped.microphone);
    wav(
        &directory.join("plate-drive-dry.wav"),
        &source,
        1,
        1.,
        false,
    );
    wav(
        &directory.join("plate-vm1-front-raw-f32.wav"),
        &near.microphone,
        1,
        1.,
        true,
    );
    wav(
        &directory.join("plate-vm1-turned-raw-f32.wav"),
        &turned.microphone,
        1,
        1.,
        true,
    );
    wav(
        &directory.join("plate-reamp-vm1-raw-f32.wav"),
        &reamped.microphone,
        1,
        1.,
        true,
    );
    wav(
        &directory.join("plate-vm1-front-listen.wav"),
        &near.microphone,
        1,
        view_gain,
        false,
    );
    wav(
        &directory.join("plate-vm1-turned-listen.wav"),
        &turned.microphone,
        1,
        view_gain,
        false,
    );
    wav(
        &directory.join("plate-reamp-vm1-listen.wav"),
        &reamped.microphone,
        1,
        reamp_gain,
        false,
    );
    let player: Vec<f32> = near.player.iter().flat_map(|v| v.iter().copied()).collect();
    wav(
        &directory.join("plate-room-player-listen.wav"),
        &player,
        2,
        0.8 / peak(&player),
        false,
    );
    let silence = vec![0.; RATE as usize / 2];
    let mut comparisons = Vec::new();
    for (samples, gain) in [
        (&source, 0.8 / peak(&source)),
        (&near.microphone, view_gain),
        (&turned.microphone, view_gain),
        (&reamped.microphone, reamp_gain),
    ] {
        comparisons.extend(samples.iter().map(|v| v * gain));
        comparisons.extend(&silence);
    }
    wav(
        &directory.join("plate-dry-front-turned-reamp-comparison.wav"),
        &comparisons,
        1,
        1.,
        false,
    );
    let manifest = json!({
        "sample_rate":RATE,"seconds_per_take":SECONDS,"source":"Deterministic percussion and chirp diagnostic phrase; four strikes at 0.25, 0.85, 1.45 and 2.05 s; six seconds of physical tail.",
        "path":"Workstation RenderRange matrix/plate_send -> production Transport producer + plate DSP -> production Output air mixers -> stamped InputCapture queue -> CaptureClock -> Workstation CaptureInput -> committed take -> sample-exact replay.",
        "geometry":"Current authored theatre including basement. Metre coordinates are local to the theatre.",
        "plate_microphone":{"position":front.position,"forward":front.forward,"turned_forward":back.forward},
        "reamp_microphone":{"position":audience.position,"forward":audience.forward,"drive_track_gain":16.,"speakers":venue.speakers.len()},
        "plate_front":stats(&near.microphone),"plate_turned":stats(&turned.microphone),"reamp":stats(&reamped.microphone),
        "listening_gains":{"front_and_turned_common":view_gain,"reamp_separate":reamp_gain,"raw_float_files":1.},
        "comparison_order":["dry excitation (peak matched)","plate VM1 front","same position, reversed axis (same gain as front)","committed plate take through flown PA -> audience VM1 (separately peak matched)"],
        "queue_status":{"front":near.status,"turned":turned.status,"reamp":reamped.status},
        "checks":{"sample_exact_plate_take_replay":true,"sample_exact_reamp_take_replay":true,"zero_capture_drops":true,"zero_transport_underruns":true,"directional_attenuation":true},
        "limits":["Offline deterministic production-DSP/capture-path render; no OS device or microphone input was opened.","No native UI interaction or full-game real-time performance claim.","Plate retains the current 4096-mode, two-radiator approximation; room air uses the current ray estimator.","Flown PA recapture deliberately moves VM1 from basement to audience; it is not the basement microphone hearing through the floor.","Listen files change gain only. Front and reversed-axis clips share one gain; reamp is separately peak matched, so its loudness is not an acoustic level comparison."]
    });
    std::fs::write(
        directory.join("plate-manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    println!(
        "Plate listening artifacts: {}\n{}",
        directory.display(),
        serde_json::to_string_pretty(&manifest).unwrap()
    );
}
