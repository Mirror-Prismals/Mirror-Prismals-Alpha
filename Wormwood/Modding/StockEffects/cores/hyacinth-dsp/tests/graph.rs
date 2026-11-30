use hyacinth_dsp::{
    engines::{Action, Engine, Patch, Rack, ENGINE_COUNT},
    graph::{
        self, Face, GraphPatch, GraphRenderer, Mapping, Route, RouteKind, Signal, Slot, QUANTUM,
    },
    Params,
};
const SR: f64 = 48000.;
fn graph(slots: Vec<Slot>, routes: Vec<Route>) -> GraphPatch {
    let layers = slots.iter().map(|s| 1 + s.id / 2).max().unwrap_or(1);
    GraphPatch {
        name: "test".into(),
        version: 1,
        layers,
        slots,
        routes,
        faces: vec![],
    }
}
fn route(
    from: usize,
    to: usize,
    kind: RouteKind,
    source: Signal,
    param: usize,
    amount: f64,
    feedback: bool,
) -> Route {
    Route {
        from,
        to,
        kind,
        source,
        param,
        amount,
        feedback,
    }
}
fn renderer(p: &GraphPatch) -> GraphRenderer {
    let mut g = GraphRenderer::new(SR);
    g.configure(p).unwrap();
    g.set_running(true);
    g
}
fn render(g: &mut GraphRenderer, n: usize) -> Vec<[f32; 2]> {
    let mut v = vec![[0.; 2]; n];
    g.render(&mut v);
    v
}
fn native(e: Engine) -> Rack {
    let mut r = Rack::new(SR);
    if e == Engine::Memory {
        r.material.configure(Params {
            running: true,
            ..Params::default()
        });
    }
    r.configure(e, Patch::new(e), true);
    r
}
#[test]
fn every_single_slot_reproduces_its_original_engine() {
    for i in 0..ENGINE_COUNT {
        let e = Engine::from_index(i);
        let p = graph(vec![Slot::new(0, i)], vec![]);
        let mut g = renderer(&p);
        let mut r = native(e);
        for action in [Action::Trigger(1.), Action::Note(57, true, 0.74)] {
            g.broadcast(action);
            r.action(action);
        }
        let live = render(&mut g, 2048);
        let mut original = vec![[0.; 2]; live.len()];
        r.render(&mut original);
        if matches!(e,Engine::Percolation|Engine::Ubiquitin) {
            assert_eq!(p.slots[0].seed,Patch::new(e).seed);
            let error=live.iter().flatten().zip(original.iter().flatten()).map(|(a,b)|(a-b).abs()).fold(0f32,f32::max);
            assert!(error<2e-6,"Unwired native engine changed samples: max error {error}");
        }else{assert!(live == original, "Unwired {} changed samples", e.name());}
        assert!(g.view(0).is_some());
    }
}
#[test]
fn two_instances_pan_route_and_receive_independent_notes() {
    let mut a = Slot::new(0, 10);
    a.pan = -1.;
    a.gain = 0.7;
    let mut b = Slot::new(1, 10);
    b.pan = 1.;
    b.gain = 0.3;
    let mut g = renderer(&graph(vec![a, b], vec![]));
    let (mut left, mut right) = (native(Engine::Piano), native(Engine::Piano));
    let low = Action::Note(34, true, 0.82);
    let high = Action::Note(80, true, 0.62);
    g.action(0, low);
    g.action(1, high);
    left.action(low);
    right.action(high);
    let actual = render(&mut g, 1200);
    let mut l = vec![[0.; 2]; 1200];
    let mut r = l.clone();
    left.render(&mut l);
    right.render(&mut r);
    assert!(actual
        .iter()
        .zip(l.iter().zip(&r))
        .all(|(x, (l, r))| *x == [l[0] * 0.7, r[1] * 0.3]));
}
#[test]
fn mixer_cables_preserve_audio_and_feedback_is_exactly_one_quantum() {
    let mut source = Slot::new(0, 14);
    source.output = false;
    let unused = Slot::new(1, 10); // no note, physically silent
    let r = route(0, 1, RouteKind::Audio, Signal::Right, 0, 0.75, false);
    let now = render(
        &mut renderer(&graph(vec![source.clone(), unused.clone()], vec![r])),
        555,
    );
    let mut delayed = renderer(&graph(
        vec![source, unused],
        vec![Route {
            feedback: true,
            ..r
        }],
    ));
    let late = [
        render(&mut delayed, 3),
        render(&mut delayed, 134),
        render(&mut delayed, 418),
    ]
    .concat();
    let original = render(&mut renderer(&graph(vec![Slot::new(0, 14)], vec![])), 555);
    for i in 0..555 {
        assert_eq!(now[i], [original[i][1] * 0.75; 2]);
        assert_eq!(
            late[i],
            if i < QUANTUM {
                [0.; 2]
            } else {
                now[i - QUANTUM]
            }
        );
    }
}
#[test]
fn graph_output_is_independent_of_host_block_partition() {
    for patch in graph::factory_graphs() {
        let mut a = renderer(&patch);
        let mut b = renderer(&patch);
        a.broadcast(Action::Note(45, true, 0.86));
        b.broadcast(Action::Note(45, true, 0.86));
        let reference = render(&mut a, 1024);
        let mut variable = vec![[0.; 2]; 1024];
        let mut start = 0;
        for n in [1, 127, 8, 64, 250, 303, 271] {
            b.render(&mut variable[start..start + n]);
            start += n;
        }
        assert_eq!(start, variable.len());
        assert!(
            reference == variable,
            "{} changed with buffer partition",
            patch.name
        );
        assert!(reference.iter().any(|x| x[0].abs() > 1e-5));
        assert_eq!(
            GraphPatch::from_json(&patch.to_json().unwrap()).unwrap(),
            patch
        );
    }
}
#[test]
fn validation_rejects_bad_ports_and_instant_cycles_before_editing_a_live_graph() {
    let p = graph(vec![Slot::new(0, 14), Slot::new(1, 10)], vec![]);
    let mut a = renderer(&p);
    let mut b = renderer(&p);
    render(&mut a, 255);
    render(&mut b, 255);
    let fwd = route(0, 1, RouteKind::Audio, Signal::Mix, 0, 0.3, false);
    let back = Route {
        from: 1,
        to: 0,
        ..fwd
    };
    for routes in [
        vec![fwd, back],
        vec![Route { from: 8, ..fwd }],
        vec![Route {
            kind: RouteKind::Excite,
            ..fwd
        }],
        vec![Route {
            source: Signal::Heat,
            kind: RouteKind::Mod,
            ..fwd
        }],
        vec![Route {
            param: 25,
            kind: RouteKind::Mod,
            ..fwd
        }],
    ] {
        let mut invalid = p.clone();
        invalid.routes = routes;
        assert!(a.configure(&invalid).is_err());
    }
    assert_eq!(render(&mut a, 257), render(&mut b, 257));
    let mut legal = p;
    legal.routes = vec![
        fwd,
        Route {
            feedback: true,
            ..back
        },
    ];
    assert!(legal.validate().is_ok());
}
#[test]
fn normalized_front_controls_logarithmic_ranges_and_inverted_fanout() {
    assert!((graph::denormalize(0, 1, 0.5) - (20. * 1200f64).sqrt()).abs() < 1e-12);
    assert!((graph::normalize(0, 1, (20. * 1200f64).sqrt()) - 0.5).abs() < 1e-12);
    let mut p = graph(vec![Slot::new(0, 14), Slot::new(1, 14)], vec![]);
    p.faces = vec![Face {
        index: 5,
        name: "Divergence".into(),
        value: 0.,
        targets: vec![
            Mapping {
                slot: 0,
                param: 1,
                min: 0.,
                max: 1.,
            },
            Mapping {
                slot: 1,
                param: 1,
                min: 1.,
                max: 0.,
            },
        ],
    }];
    let mut custom = renderer(&p);
    custom.set_face(1, 0.91); // explicit owner of 0.spread is knob 5
    custom.set_face(5, 0.25);
    let mut reference = p.clone();
    reference.faces.clear();
    reference.slots[0].params[1] = 0.25;
    reference.slots[1].params[1] = 0.75;
    assert_eq!(
        render(&mut custom, 1024),
        render(&mut renderer(&reference), 1024)
    );
}
#[test]
fn internal_taps_and_resonator_excitation_change_audio_at_the_target() {
    for (engine, tap) in [
        (0, Signal::Displacement),
        (0, Signal::Strain),
        (11, Signal::Heat),
        (14, Signal::State),
        (15, Signal::Attention),
    ] {
        let mut source = Slot::new(0, engine);
        source.output = false;
        let dest = Slot::new(1, 14);
        let direct = graph(vec![source.clone(), dest.clone()], vec![]);
        let coupled = graph(
            vec![source, dest],
            vec![route(0, 1, RouteKind::Mod, tap, 0, 0.55, false)],
        );
        let mut x = renderer(&coupled);
        let mut y = renderer(&direct);
        x.action(0, Action::Trigger(0.));
        y.action(0, Action::Trigger(0.));
        assert!(
            render(&mut x, 2048) != render(&mut y, 2048),
            "inactive {tap:?} route"
        );
    }
    for dest in [0, 14] {
        let mut source = Slot::new(0, 14);
        source.output = false;
        let mut p = graph(vec![source, Slot::new(1, dest)], vec![]);
        let dry = render(&mut renderer(&p), 1024);
        p.routes = vec![route(0, 1, RouteKind::Excite, Signal::Mix, 1, 1., false)];
        let mut g = renderer(&p);
        let wet = render(&mut g, 1024);
        assert!(wet != dry && wet.iter().flatten().all(|x| x.is_finite()));
        assert!(!g.view(1).unwrap().fault);
    }
}
#[test]
fn inserting_and_removing_the_board_preserves_an_existing_voice() {
    let mut r = native(Engine::Piano);
    let mut reference = native(Engine::Piano);
    let on = Action::Note(60, true, 0.72);
    let mut pre = [[0.; 2]; 128];
    r.action(on);
    r.render(&mut pre);
    reference.action(on);
    reference.render(&mut pre);
    let mut g = renderer(&graph(vec![Slot::new(0, 10)], vec![]));
    assert!(g.swap_front_rack(&mut r));
    let mut keep = [[0.; 2]; 128];
    reference.render(&mut keep);
    assert_eq!(&render(&mut g, 128), &keep);
    assert!(g.swap_front_rack(&mut r));
    r.render(&mut pre);
    reference.render(&mut keep);
    assert_eq!(pre, keep);
}

#[test]
fn a_played_pitch_survives_color_modulation_and_graph_edits() {
    let mut p = graph(
        vec![Slot::new(0, 14), Slot::new(1, 11)],
        vec![route(1, 0, RouteKind::Mod, Signal::Heat, 5, 0.37, false)],
    );
    let mut g = renderer(&p);
    g.action(0, Action::Note(69, true, 0.8));
    render(&mut g, 12000);
    p.slots[1].pan = 0.2;
    g.configure(&p).unwrap();
    render(&mut g, 12000);
    assert!((g.view(0).unwrap().b[14] - 440.).abs() < 1e-4);
    // A pitch cable now follows the played note; disconnecting it gives back
    // the same note. An intentional pitch edit takes over from MIDI.
    p.routes[0].param = 0;
    p.routes[0].amount = 0.05;
    g.configure(&p).unwrap();
    render(&mut g, 12000);
    assert!(g.view(0).unwrap().b[14] > 450.);
    p.routes.clear();
    g.configure(&p).unwrap();
    render(&mut g, 20000);
    assert!((g.view(0).unwrap().b[14] - 440.).abs() < 1e-4);
    g.set_face(0, graph::normalize(14, 0, 220.));
    render(&mut g, 24000);
    assert!((g.view(0).unwrap().b[14] - 220.).abs() < 1e-4);
}

#[test]
fn front_transfer_keeps_a_monophonic_note_through_host_parameter_refresh() {
    let mut rack = native(Engine::Garden);
    rack.action(Action::Note(69, true, 0.7));
    let mut buf = [[0.; 2]; 1024];
    rack.render(&mut buf);
    let mut g = renderer(&graph(vec![Slot::new(0, 14)], vec![]));
    assert!(g.swap_front_rack(&mut rack));
    render(&mut g, 10000);
    g.action(0, Action::Note(81, true, 0.7));
    render(&mut g, 10000);
    assert!(g.swap_front_rack(&mut rack));
    rack.configure(Engine::Garden, Patch::new(Engine::Garden), true);
    for _ in 0..20 {
        rack.render(&mut buf);
    }
    assert!((rack.view().b[14] - 880.).abs() < 1e-5);
}

#[test]
fn modulated_kick_renders_the_latest_blueprint_on_strike_and_preserves_its_tail() {
    let mut source = Slot::new(0, 14);
    source.output = false;
    let p = graph(
        vec![source, Slot::new(1, 1)],
        vec![route(0, 1, RouteKind::Mod, Signal::State, 2, 0.4, false)],
    );
    let mut g = renderer(&p);
    render(&mut g, 1);
    let state = g.view(0).unwrap().a[0];
    let mut expected = Patch::new(Engine::Kick);
    expected.values[2] = graph::denormalize(
        1,
        2,
        graph::normalize(1, 2, expected.values[2]) + 0.4 * state,
    );
    let mut native = native(Engine::Kick);
    native.render(&mut [[0.; 2]; 1]);
    native.configure(Engine::Kick, expected, true);
    native.action(Action::Trigger(1.));
    g.action(1, Action::Trigger(1.));
    let samples = render(&mut g, 2048);
    let mut expected = vec![[0.; 2]; samples.len()];
    native.render(&mut expected);
    assert!(samples == expected);
}
