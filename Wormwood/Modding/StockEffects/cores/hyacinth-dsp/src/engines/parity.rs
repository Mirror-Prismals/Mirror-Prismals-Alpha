use super::*;
#[test]
fn three_field_models_match_supplied_javascript_equations() {
    let data = include_str!("../../tests/reference/fields.csv");
    for kind in 0..3 {
        let sr = if kind == 0 { 24000. } else { 12000. };
        let p = Patch::new(Engine::from_index(kind + 6));
        let mut field = field::Field::new(kind, sr);
        let mut tick = 0;
        for line in data.lines() {
            let row: Vec<f64> = line.split(',').map(|x| x.parse().unwrap()).collect();
            if row[0] as usize != kind {
                continue;
            }
            while tick < row[1] as usize {
                field.sample(p);
                tick += 1;
            }
            let view = field.view();
            for (i, (&actual, &expected)) in view.a.iter().chain(&view.b).zip(&row[2..]).enumerate()
            {
                assert!(
                    (actual - expected).abs() < 2e-8,
                    "kind {kind} tick {tick} index {i}: {actual} != {expected}"
                );
            }
        }
    }
}
#[test]
fn numpy_randomstate_sequence() {
    let mut rng = Mt::new(19);
    let want = [0.09753360174945158, 0.7612497166748563, 0.24693797316632704];
    for v in want {
        assert!((rng.next() - v).abs() < 1e-15);
    }
}
#[test]
fn all_engines_render_finite_and_have_signal() {
    for i in 1..9 {
        let mut rack = Rack::new(48000.);
        let e = Engine::from_index(i);
        let p = Patch::new(e);
        rack.configure(e, p, true);
        rack.action(Action::Reset);
        if matches!(e, Engine::Kick | Engine::Snow) {
            rack.action(Action::Trigger(1.));
        }
        let mut block = [[0.; 2]; 256];
        let mut energy = 0.;
        for _ in 0..400 {
            rack.render(&mut block);
            for x in block {
                assert!(x[0].is_finite() && x[1].is_finite(), "{}", e.name());
                energy += x[0] as f64 * x[0] as f64 + x[1] as f64 * x[1] as f64;
            }
        }
        assert!(energy > 1e-10, "{} silent", e.name());
        assert!(!rack.view().fault, "{} fault", e.name());
    }
}
#[test]
fn engine_selection_does_not_advance_inactive_models() {
    let mut a = Rack::new(48000.);
    let p = Patch::new(Engine::Soliton);
    a.configure(Engine::Soliton, p, true);
    let mut block = [[0.; 2]; 128];
    a.render(&mut block);
    let before = a.view().a;
    a.configure(Engine::Tube, Patch::new(Engine::Tube), true);
    for _ in 0..30 {
        a.render(&mut block);
    }
    a.configure(Engine::Soliton, p, true);
    assert_eq!(before, a.view().a);
}
#[test]
fn snowflake_seed_and_projection_repeat() {
    let p = Patch::new(Engine::Snow);
    let a = snow::geometry(p.seed);
    let b = snow::geometry(p.seed);
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    let a = snow::projection(&a, 17., 0);
    let b = snow::projection(&b, 17., 0);
    assert_eq!(a, b);
    assert!(a.iter().sum::<f64>().abs() < 1e-9);
}
#[test]
fn kick_old_voice_uses_its_original_render() {
    let p = Patch::new(Engine::Kick);
    let mut a = kick::Kick::new(48000.);
    a.action(Action::Trigger(1.), p);
    let mut b = kick::Kick::new(48000.);
    b.action(Action::Trigger(1.), p);
    let mut q = p;
    q.values[0] = 4.;
    q.values[4] = 1.4;
    b.configure(q);
    for _ in 0..4096 {
        assert_eq!(a.sample(p), b.sample(p));
    }
}
#[test]
fn airtrace_matches_original_numpy_detector_and_all_three_voices() {
    let mut a = air::Air::seeded(44100., 19);
    let mut p = Patch::new(Engine::Airtrace);
    let data = include_str!("../../tests/reference/air.csv");
    let mut rows = data.lines();
    let mut row = rows.next().map(|l| {
        l.split(',')
            .map(|v| v.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    });
    for block in 0..24 {
        if block == 8 {
            a.action(Action::Trigger(1.));
        }
        if block == 12 {
            p.values[7] = 1.;
        }
        if block == 18 {
            p.values[7] = 2.;
        }
        let audio: Vec<_> = (0..512).map(|_| a.sample(p)).collect();
        if row
            .as_ref()
            .map(|r| r[0] as usize == block)
            .unwrap_or(false)
        {
            let r = row.take().unwrap();
            for i in 0..96 {
                assert!((a.trace[i] - r[i + 1]).abs() < 1e-11, "trace {block}/{i}");
            }
            for ch in 0..2 {
                for (k, &i) in [0, 17, 255, 511].iter().enumerate() {
                    assert!(
                        (audio[i][ch] - r[97 + ch * 4 + k]).abs() < 1e-7,
                        "audio {block}/{ch}/{i}: {} != {}",
                        audio[i][ch],
                        r[97 + ch * 4 + k]
                    );
                }
            }
            row = rows
                .next()
                .map(|l| l.split(',').map(|v| v.parse::<f64>().unwrap()).collect());
        }
    }
}
#[test]
fn chain_matches_original_rotations_networks_and_measurement() {
    let text = include_str!("../../tests/reference/chain.csv");
    for d in 2..=4 {
        for topology in 0..3 {
            let mut m = chain::Model::new(0xc1a17e26, d, topology);
            let mut steps = 0;
            for line in text.lines() {
                let row: Vec<f64> = line.split(',').map(|x| x.parse().unwrap()).collect();
                if row[0] as usize != d || row[1] as usize != topology {
                    continue;
                }
                let n = row[2] as usize;
                while steps < n {
                    m.step(0.026, 0.8, 0.75);
                    steps += 1;
                    if steps == 256 {
                        m.measure(2, 0.3);
                    }
                }
                for (i, (&actual, &expected)) in m.re.iter().chain(&m.im).zip(&row[3..]).enumerate()
                {
                    assert!(
                        (actual - expected).abs() < 2e-11,
                        "d{d} topology{topology} step{n} [{i}]: {actual} vs {expected}"
                    );
                }
            }
        }
    }
}
#[test]
fn egress_matches_original_numpy_contacts_arch_and_contour() {
    let mut c = egress::Crowd::new();
    let p = Patch::new(Engine::Egress);
    let mut step = 0;
    for line in include_str!("../../tests/reference/egress.csv").lines() {
        let row: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
        while step < row[0] as usize {
            c.step(1. / 60., p);
            step += 1;
            if step % 2 == 0 {
                c.measure(1.);
            }
        }
        let values = c.p.iter().flat_map(|v| v.iter()).chain(c.wave.iter());
        for (i, (&a, &b)) in values.zip(&row[1..]).enumerate() {
            assert!((a - b).abs() < 1e-7, "Egress {step} [{i}]: {a} != {b}");
        }
    }
}
#[test]
fn snowflake_geometry_matches_original_javascript_for_full_128_bit_ids() {
    for line in include_str!("../../tests/reference/snow.csv").lines() {
        let mut columns = line.split(',');
        let id = columns.next().unwrap();
        let seed = std::array::from_fn(|i| u32::from_str_radix(&id[i * 8..i * 8 + 8], 16).unwrap());
        let expected: Vec<f64> = columns.map(|x| x.parse().unwrap()).collect();
        let segments = snow::geometry(seed);
        let actual: Vec<f64> = segments
            .iter()
            .flat_map(|s| [s.x, s.y, s.u, s.v, s.w])
            .collect();
        assert_eq!(actual.len(), expected.len());
        for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
            assert!((a - b).abs() < 2e-14, "seed {id} geometry[{i}] {a} != {b}");
        }
    }
}
#[test]
fn kick_waveforms_match_original_oversampled_render_all_bodies() {
    for line in include_str!("../../tests/reference/kick.csv").lines() {
        let row: Vec<f64> = line.split(',').map(|x| x.parse().unwrap()).collect();
        let mut p = Patch::new(Engine::Kick);
        p.values[0] = row[0];
        p.values[1] = row[0];
        let wave = kick::render(p);
        assert_eq!(wave.len(), row[1] as usize);
        for (i, (&actual, &expected)) in wave.iter().step_by(173).zip(&row[2..]).enumerate() {
            assert!(
                (actual as f64 - expected).abs() < 2e-7,
                "body {} sample {}: {actual} != {expected}",
                row[0],
                i * 173
            );
        }
    }
}
