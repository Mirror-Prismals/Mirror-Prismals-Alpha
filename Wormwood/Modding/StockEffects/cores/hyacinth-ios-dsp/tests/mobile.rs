use hyacinth_dsp::{
    engines::{Engine, Patch, Rack},
    Params,
};
use hyacinth_ios_dsp::*;
struct Kernel(*mut HyKernel);
impl Kernel {
    fn new(rate: f32) -> Self {
        let k = Self(hy_create(rate));
        unsafe { hy_offline(k.0, true) };
        k
    }
}
impl Drop for Kernel {
    fn drop(&mut self) {
        unsafe { hy_destroy(self.0) }
    }
}
fn drain(k: &Kernel, frames: usize) -> Vec<f32> {
    let mut l = vec![0.; frames];
    let mut r = l.clone();
    unsafe { hy_process(k.0, l.as_mut_ptr(), r.as_mut_ptr(), frames as u32) };
    assert!(l.iter().chain(r.iter()).all(|v| v.is_finite()));
    l
}
#[test]
fn parameter_banks_ranges_and_prepare() {
    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 101, 800.);
        hy_set(k.0, 0, 2.);
        hy_set(k.0, 167, 0.71);
        hy_set(k.0, 0, 0.);
        assert_eq!(hy_get(k.0, 101), 800.);
        hy_set(k.0, 101, 9000.);
        assert_eq!(hy_get(k.0, 101), 1200.);
        hy_set(k.0, 101, f32::NAN);
        assert_eq!(hy_get(k.0, 101), 1200.);
        hy_seed(k.0, 5, 2, 54321, true);
        hy_pattern(k.0, 7, 2, true);
        hy_prepare(k.0, 44100.);
        assert_eq!(hy_seed(k.0, 5, 2, 0, false), 54321);
        assert_eq!(hy_pattern(k.0, 7, 0, false), 2);
        assert_eq!(hy_get(k.0, 167), 0.71);
    }
}
#[test]
fn mobile_matches_original_material_samples() {
    let k = Kernel::new(48000.);
    unsafe { hy_set(k.0, 1, 1.) };
    let mut rack = Rack::new(48000.);
    rack.configure(Engine::Memory, Patch::new(Engine::Memory), true);
    let p = Params {
        running: true,
        drive: 0.46f32 as f64,
        yield_resistance: 0.42f32 as f64,
        coupling: 0.58f32 as f64,
        loss: 0.018f32 as f64,
        level: 0.18f32 as f64,
        ..Default::default()
    };
    rack.material.configure(p);
    let actual = drain(&k, 4096);
    let mut expected = vec![[0.; 2]; 4096];
    rack.render(&mut expected);
    for (i, (a, b)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_eq!(*a, b[0], "sample {i}");
    }
}
#[test]
fn all_engines_render_and_midi() {
    for engine in 0..hyacinth_dsp::engines::ENGINE_COUNT {
        let k = Kernel::new(48000.);
        unsafe {
            hy_set(k.0, 0, engine as f32);
            hy_set(k.0, 1, 1.);
            hy_action(k.0, 0, 0., 0.);
            match engine {
                0 => {
                    hy_action(k.0, 1, 2., 1.);
                }
                1 | 3 | 6 => {
                    hy_action(k.0, 1, 1., 1.);
                }
                2 | 5 | 9 | 10 | 13 => {
                    hy_action(k.0, 7, 60., 0.8);
                }
                7 | 8 => {
                    hy_action(k.0, 1, -1., 1.);
                }
                _ => {}
            }
        };
        let samples = drain(&k, 48000);
        let peak = samples.iter().map(|x| x.abs()).fold(0., f32::max);
        assert!(peak > 1e-6, "engine {engine} silent, peak {peak}");
        unsafe {
            hy_action(k.0, 8, 60., 0.);
            let mut v = vec![0.; 16384];
            let n = hy_view(k.0, v.as_mut_ptr(), v.len() as u32);
            assert!(n > 7);
            assert_eq!(v[5], 0., "engine {engine} faulted");
        }
    }
}
#[test]
fn stereo_and_mono_are_finite_at_supported_rates() {
    for rate in [44100., 48000., 96000.] {
        let k = Kernel::new(rate);
        unsafe { hy_set(k.0, 1, 1.) };
        let mut mono = vec![0.; 10000];
        unsafe {
            hy_process(
                k.0,
                mono.as_mut_ptr(),
                std::ptr::null_mut(),
                mono.len() as u32,
            )
        };
        assert!(mono.iter().all(|x| x.is_finite()));
        assert!(mono.iter().any(|x| x.abs() > 1e-6));
    }
}
#[test]
fn short_notes_keep_their_sample_timing() {
    let mut reference = None;
    for _ in 0..4 {
        let k = Kernel::new(48000.);
        unsafe {
            hy_set(k.0, 0, 5.);
            hy_set(k.0, 1, 1.);
            hy_set(k.0, 263, 0.001);
            hy_set(k.0, 264, 0.001);
        }
        drain(&k, 4096);
        unsafe {
            hy_action(k.0, 7, 60., 1.);
        }
        let mut signal = drain(&k, 64);
        unsafe {
            hy_action(k.0, 8, 60., 0.);
        }
        signal.extend(drain(&k, 4096));
        assert!(
            signal.iter().any(|x| x.abs() > 1e-6),
            "64-sample note was lost"
        );
        if let Some(ref r) = reference {
            assert_eq!(&signal, r, "worker timing changed the note");
        } else {
            reference = Some(signal);
        }
    }
}
#[test]
fn midi_release_reaches_inactive_engine() {
    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 0, 5.);
        hy_set(k.0, 1, 1.);
        hy_set(k.0, 264, 0.01);
        hy_midi(k.0, 0x90, 60, 100);
    }
    let sounding = drain(&k, 8000);
    assert!(sounding.iter().any(|x| x.abs() > 1e-5));
    unsafe {
        hy_set(k.0, 0, 0.);
        hy_midi(k.0, 0x80, 60, 0);
    }
    drain(&k, 8000);
    unsafe {
        hy_set(k.0, 0, 5.);
    }
    drain(&k, 48000);
    // The original echo intentionally rings after release. Check voice state,
    // rather than incorrectly demanding that its delay tail be silent.
    let mut text = [0u8; 1024];
    let n = unsafe { hy_info(k.0, text.as_mut_ptr(), 1024) } as usize;
    let info = String::from_utf8_lossy(&text[..n]);
    assert!(
        info.contains("0 voices"),
        "A switched-away MIDI note remained held: {info}"
    );
}

fn graph_json(kernel: &Kernel, kind: u32) -> Option<serde_json::Value> {
    unsafe {
        let count = hy_graph_get(kernel.0, kind, std::ptr::null_mut(), 0);
        if count == 0 {
            return None;
        }
        let mut bytes = vec![0; count as usize];
        assert_eq!(
            hy_graph_get(kernel.0, kind, bytes.as_mut_ptr(), count),
            count
        );
        Some(serde_json::from_slice(&bytes).unwrap())
    }
}

fn load_graph(kernel: &Kernel, graph: &serde_json::Value) -> bool {
    let bytes = serde_json::to_vec(graph).unwrap();
    unsafe { hy_graph_set(kernel.0, bytes.as_ptr(), bytes.len() as u32) }
}

#[test]
fn modular_host_automation_capture_restore_and_validation() {
    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 0, 10.); // Material Piano
        hy_set(k.0, 420, 0.625);
        hy_set(k.0, 1, 1.);
    }
    let mut patch = graph_json(&k, 1).unwrap();
    assert_eq!(patch["slots"][0]["params"][0], 0.625);
    let mut second = patch["slots"][0].clone();
    second["id"] = 3.into();
    second["pan"] = 1.into();
    patch["slots"].as_array_mut().unwrap().push(second);
    patch["layers"] = 2.into();
    patch["slots"][0]["pan"] = (-1).into();
    patch["faces"] = serde_json::json!([{"index":0,"name":"Felt","value":0.25,
        "targets":[{"slot":3,"param":0,"min":1.0,"max":0.0}]}]);
    assert!(load_graph(&k, &patch));
    unsafe {
        assert_eq!(hy_get(k.0, 420), 0.25);
        hy_set(k.0, 420, 0.75);
        hy_set(k.0, 421, 0.375);
        hy_midi(k.0, 0x90, 64, 105);
    }
    let mut left = vec![0.; 10000];
    let mut right = left.clone();
    unsafe { hy_process(k.0, left.as_mut_ptr(), right.as_mut_ptr(), 10000) };
    for side in [&left, &right] {
        assert!(side.iter().all(|x| x.is_finite()));
        assert!(side.iter().any(|x| x.abs() > 1e-5));
    }
    let saved = graph_json(&k, 0).unwrap();
    assert_eq!(saved["faces"][0]["value"], 0.75);
    assert_eq!(saved["slots"][0]["params"][1], 0.375);
    let mut invalid = saved.clone();
    invalid["slots"][1]["id"] = 0.into();
    assert!(!load_graph(&k, &invalid));
    assert_eq!(graph_json(&k, 0).unwrap(), saved);
    unsafe { hy_set(k.0, 0, 2.) };
    assert!(graph_json(&k, 0).is_none());
    assert!(load_graph(&k, &saved));
    unsafe {
        hy_prepare(k.0, 44100.);
    }
    assert_eq!(graph_json(&k, 0).unwrap(), saved);
}

#[test]
fn capturing_legacy_memory_as_a_single_node_preserves_samples() {
    let native = Kernel::new(48000.);
    let modular = Kernel::new(48000.);
    for kernel in [&native, &modular] {
        unsafe {
            hy_set(kernel.0, 101, 239.);
        }
    }
    let patch = graph_json(&modular, 1).unwrap();
    assert!(load_graph(&modular, &patch));
    for kernel in [&native, &modular] {
        unsafe {
            hy_set(kernel.0, 1, 1.);
        }
    }
    assert_eq!(drain(&native, 2048), drain(&modular, 2048));
}

#[test]
fn single_slot_audition_and_macro_pitch_have_independent_owners() {
    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 0, 14.);
    }
    let mut doc = graph_json(&k, 1).unwrap();
    doc["faces"] = serde_json::json!([{"index":0,"name":"Motion","value":0.42,
       "targets":[{"slot":0,"param":6,"min":0.0,"max":1.0}]}]);
    assert!(load_graph(&k, &doc));
    unsafe {
        let front_knob = hy_get(k.0, 548);
        hy_set(k.0, 1, 1.);
        hy_midi(k.0, 0x90, 69, 100);
        drain(&k, 4096);
        assert_eq!(
            hy_get(k.0, 548),
            front_knob,
            "MIDI overwrote a remapped face control"
        );
    }

    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 0, 10.);
    }
    let mut duo = graph_json(&k, 1).unwrap();
    let mut right = duo["slots"][0].clone();
    right["id"] = 1.into();
    right["pan"] = 1.into();
    duo["slots"][0]["pan"] = (-1).into();
    duo["slots"].as_array_mut().unwrap().push(right);
    assert!(load_graph(&k, &duo));
    let mut left = vec![0.; 4096];
    let mut right = left.clone();
    unsafe {
        hy_set(k.0, 1, 1.);
        assert!(hy_graph_slot_action(k.0, 1, 7, 60., 0.8));
        hy_process(
            k.0,
            left.as_mut_ptr(),
            right.as_mut_ptr(),
            left.len() as u32,
        );
    }
    assert!(left.iter().all(|v| *v == 0.));
    assert!(right.iter().any(|v| v.abs() > 1e-5));
}

#[test]
fn opening_a_patch_preserves_notes_still_in_the_event_queue() {
    let k = Kernel::new(48000.);
    unsafe {
        hy_set(k.0, 0, 10.);
        hy_set(k.0, 1, 1.);
        drain(&k, 4096);
        hy_midi(k.0, 0x90, 60, 100);
    }
    let patch = graph_json(&k, 1).unwrap();
    assert!(load_graph(&k, &patch));
    let samples = drain(&k, 4096);
    assert!(samples.iter().any(|v| v.abs() > 1e-5));
    unsafe {
        hy_midi(k.0, 0x80, 60, 0);
    }
}
