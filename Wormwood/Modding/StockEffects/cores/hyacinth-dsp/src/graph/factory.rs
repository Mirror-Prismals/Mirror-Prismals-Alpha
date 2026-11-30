use super::*;

fn cable(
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
fn face(index: usize, name: &str, value: f64, targets: &[(usize, usize, f64, f64)]) -> Face {
    Face {
        index,
        name: name.into(),
        value,
        targets: targets
            .iter()
            .map(|&(slot, param, min, max)| Mapping {
                slot,
                param,
                min,
                max,
            })
            .collect(),
    }
}

/// Complete patches. Each uses a different signal path so builders can audition
/// audible differences between a mixer input, internal state tap and excitation.
pub fn factory_graphs() -> Vec<GraphPatch> {
    use RouteKind::*;
    use Signal::*;
    let patch = |name: &str, layers, slots, routes, faces| GraphPatch {
        version: 1,
        name: name.into(),
        layers,
        slots,
        routes,
        faces,
    };
    let mut garden = Slot::new(0, 14);
    garden.pan = -0.24;
    garden.gain = 0.75;
    let mut piano = Slot::new(1, 10);
    piano.pan = 0.34;
    piano.gain = 0.80;
    let duet = patch(
        "Glass Duet",
        1,
        vec![garden.clone(), piano],
        vec![],
        vec![face(
            3,
            "Exchange and string coupling",
            0.24,
            &[(0, 3, 0., 1.), (1, 2, 0.12, 0.85)],
        )],
    );

    let mut fire = Slot::new(2, 11);
    fire.output = false;
    garden.pan = 0.;
    let kiln = patch(
        "Kiln Choir",
        2,
        vec![garden, fire],
        vec![
            cable(2, 0, Mod, Heat, 6, 0.72, false),
            cable(2, 0, Excite, Mix, 2, 0.65, false),
        ],
        vec![face(
            5,
            "Color and volatiles",
            0.38,
            &[(0, 5, 0., 1.), (2, 3, 0.15, 1.)],
        )],
    );

    let mut loom = Slot::new(0, 16);
    loom.gain = 0.70;
    loom.pan = -0.1;
    let mut prism = Slot::new(2, 15);
    prism.gain = 0.75;
    prism.pan = 0.17;
    let mut material = Slot::new(4, 0);
    material.params[1] = 92.;
    material.gain = 0.68;
    let lattice = patch(
        "Memory Lattice",
        3,
        vec![loom, prism, material],
        vec![
            cable(0, 2, Audio, Right, 0, 0.28, false),
            cable(2, 4, Excite, Mix, 1, 0.74, false),
            cable(4, 0, Mod, Displacement, 2, 0.62, true),
        ],
        vec![face(
            4,
            "Reconstruction and recall",
            0.60,
            &[(0, 4, 0.1, 0.9), (2, 4, 0.1, 0.85)],
        )],
    );

    vec![duet, kiln, lattice]
}
