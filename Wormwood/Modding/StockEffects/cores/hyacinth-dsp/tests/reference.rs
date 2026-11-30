use hyacinth_dsp::{Params, Renderer};
#[test]
fn matches_supplied_javascript_dsp() {
    let lines: Vec<Vec<f64>> = include_str!("golden.csv")
        .lines()
        .map(|l| l.split(',').map(|x| x.parse().unwrap()).collect())
        .collect();
    for sr in [44100., 48000., 96000.] {
        let expected: Vec<_> = lines.iter().filter(|l| l[0] == sr).collect();
        let mut next = 0;
        let mut r = Renderer::new(sr);
        r.configure(Params {
            running: true,
            ..Params::default()
        });
        let mut sum_l = 0.;
        let mut sum_r = 0.;
        let mut power = 0.;
        for i in 0..8192 {
            if i == 1024 {
                r.configure(Params {
                    coupling: 0.25,
                    drive: 0.8,
                    rate: 450.,
                    recovery: 0.1,
                    yield_resistance: 0.15,
                    ..r.p
                });
            }
            if i == 2048 {
                r.quiet();
            }
            if i == 2300 {
                r.strike(4);
            }
            if i == 3072 {
                r.reset();
            }
            if i == 3100 {
                r.strike(0);
            }
            let y = r.step();
            sum_l += y[0];
            sum_r += y[1];
            power += y[0] * y[0] + y[1] * y[1];
            if next < expected.len() && expected[next][1] == i as f64 {
                let actual: Vec<f64> = [y[0], y[1], sum_l, sum_r, power]
                    .into_iter()
                    .chain(r.material.x)
                    .chain(r.material.v)
                    .chain(r.material.rest)
                    .chain(r.material.hard)
                    .collect();
                for (j, (a, b)) in actual.iter().zip(&expected[next][2..]).enumerate() {
                    assert!(
                        (a - b).abs() < 1e-8 * (1. + b.abs()),
                        "sr={sr} frame={i} field={j} Rust={a} JS={b}"
                    );
                }
                next += 1;
            }
        }
        assert_eq!(next, expected.len());
    }
}
