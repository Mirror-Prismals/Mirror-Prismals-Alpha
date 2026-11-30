// Reference fixtures are interleaved f32 captures of the supplied JS engines
// at 48 kHz, sampled at frames 0,31,62,93,124 of each 128-frame quantum.
use crate::engines::{contact, garden, prism, Action, Engine, Patch};

fn compare(actual: [f64; 2], samples: &mut std::slice::ChunksExact<'_, u8>, frame: usize) {
    for x in actual {
        let expected = f32::from_le_bytes(samples.next().unwrap().try_into().unwrap());
        assert!(
            (x - f64::from(expected)).abs() < 3e-7,
            "frame {frame}: expected {expected}, got {x}"
        );
    }
}
#[test]
fn contact_chords_arc_stealing_and_stop_match_javascript() {
    let mut p = Patch::new(Engine::Contact);
    let mut synth = contact::Instrument::new(48000.);
    let mut reference = include_bytes!("reference/contact.f32le").chunks_exact(4);
    for b in 0..160 {
        match b {
            0 => {
                for n in [48, 52, 55] {
                    synth.action(Action::Note(n, true, 1.), p)
                }
            }
            3 => {
                for (i, v) in [
                    (0, 0.26),
                    (1, 0.25),
                    (3, 0.65),
                    (11, 1.),
                    (4, 0.86),
                    (9, 0.52),
                ] {
                    p.values[i] = v;
                }
                synth.configure(p);
            }
            16 => {
                for n in [60, 62, 64, 67, 69, 71] {
                    synth.action(Action::Note(n, true, 1.), p)
                }
            }
            35 => synth.action(Action::Note(67, false, 0.), p),
            135 => synth.action(Action::Quiet, p),
            _ => {}
        }
        for i in 0..128 {
            let x = synth.sample(p);
            if i % 31 == 0 {
                compare(x, &mut reference, b * 128 + i);
            }
        }
    }
    assert_eq!(reference.len(), 0);
}
#[test]
fn evolving_modes_memory_and_seed_match_javascript() {
    for prism_engine in [false, true] {
        let mut p = Patch::new(if prism_engine {
            Engine::Prism
        } else {
            Engine::Garden
        });
        let mut garden = garden::Instrument::new(48000.);
        let mut prism = prism::Instrument::new(48000.);
        let data = if prism_engine {
            include_bytes!("reference/prism.f32le")
        } else {
            include_bytes!("reference/garden.f32le")
        };
        let mut reference = data.chunks_exact(4);
        let mode = if prism_engine { 19 } else { 13 };
        let drone = if prism_engine { 18 } else { 11 };
        for b in 0..160 {
            match b {
                5 => {
                    p.values[0] = 146.8324;
                    p.values[5] = 0.81;
                    p.values[mode] = 1.;
                    if prism_engine {
                        p.values[3] = 0.83;
                    } else {
                        p.values[1] = 0.78;
                        p.values[3] = 0.67;
                    }
                }
                13 => {
                    p.values[mode] = 2.;
                    if prism_engine {
                        p.values[1] = 0.94;
                        p.values[14] = 0.;
                        p.values[16] = 1.;
                    }
                }
                23 => {
                    p.values[mode] = 3.;
                    p.values[4] = if prism_engine { 0.81 } else { 0.7 };
                }
                37 => {
                    if prism_engine {
                        prism.action(Action::NewSeed, p)
                    } else {
                        garden.action(Action::NewSeed, p)
                    }
                }
                98 => {
                    p.values[drone] = 0.;
                    if prism_engine {
                        p.values[16] = 0.;
                        p.values[14] = 1.;
                    }
                }
                105 => {
                    if prism_engine {
                        prism.action(Action::Trigger(1.), p)
                    } else {
                        garden.action(Action::Trigger(1.), p)
                    }
                }
                _ => {}
            }
            if prism_engine {
                prism.configure(p)
            } else {
                garden.configure(p)
            }
            for i in 0..128 {
                let x = if prism_engine {
                    prism.sample(p)
                } else {
                    garden.sample(p)
                };
                if i % 31 == 0 {
                    compare(x, &mut reference, b * 128 + i);
                }
            }
        }
        assert_eq!(reference.len(), 0);
    }
}
