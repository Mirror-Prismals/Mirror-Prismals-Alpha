//! Production-budget traversal diagnostics for the ground-cover packet.
//! Pixel coverage and native appearance remain separate validation.
use super::*;

fn diagnostic_packet(eye: V) -> Geometry {
    Geometry {
        origin: eye,
        revision: 0,
        vertices: Vec::new(),
        indices: Vec::new(),
        metadata: json!({}),
    }
}

fn sampled_meadow_eye() -> V {
    use crate::terrain::regions::{self, Region};
    for z in [-512., 0., 512., 1024., -1024.] {
        for x in [-512., 0., 512., -1024., -1536.] {
            let radial = unit([x, crate::terrain::RADIUS, z]);
            let sample = crate::terrain::sample(radial);
            if regions::region(radial) == Region::Plains
                && crate::terrain::woodland::density(radial) < 0.10
                && sample.soil_depth >= 0.12
                && crate::terrain::drainage::water(radial).is_none()
            {
                let (root, up) = ground_anchor(radial);
                return add(root, mul(up, 1.7));
            }
        }
    }
    panic!("expected a supported open meadow in the deterministic local samples");
}

#[test]
fn cached_cover_follows_wind_contact_view_budget_and_edits() {
    let eye = sampled_meadow_eye();
    let mut input = json!({"position":eye, "yaw":0., "pitch":-0.3, "aspect":1.5, "time":0.});
    let mut state = State::default();
    let mut cached = GroundCover::default();
    let mut reference = GroundCover::default();
    let mut previous = Vec::new();
    for step in 0..9 {
        let budget = if step >= 4 { 2048 } else { 4096 };
        let range = if step >= 5 { 13. } else { 20. };
        match step {
            1 => input["time"] = json!(1.),
            2 => input["ground_contact_position"] = json!(eye),
            3 => input["yaw"] = json!(0.21),
            6 => input["ground_cover_exclusions"] = json!([{"position":eye,"radius":90.}]),
            7 => input["ground_cover_exclusions"] = Value::Null,
            8 => state.clearings.push((eye, 90.)),
            _ => {}
        }
        let view = View::from_input(&input).unwrap();
        let draw = |cover: &mut GroundCover| {
            let mut out = diagnostic_packet(eye);
            cover.append(&state, &input, &view, range, budget, &mut out);
            out
        };
        reference.selection = None;
        let a = draw(&mut cached);
        let b = draw(&mut reference);
        assert_eq!(a.vertices, b.vertices);
        assert_eq!(a.indices, b.indices);
        assert_eq!(a.metadata, b.metadata);
        assert_eq!(a.indices.is_empty(), matches!(step, 6 | 8));
        if step == 1 { assert!(a.vertices != previous, "wind must move the retained grass"); }
        previous = a.vertices;
    }
}

#[test]
fn ground_cover_camera_motion_reports_radial_budget_coverage() {
    const BIN_METRES: f64 = 4.;
    const BINS: usize = 20;
    let budget = crate::vegetation::packet::LIVE_TRIANGLES * 3 / 8;
    for (site, first_eye) in [
        ("forest", crate::vegetation::forest_test_position()),
        ("meadow", sampled_meadow_eye()),
    ] {
        let first_up = unit(first_eye);
        let (_, north) = basis(first_up);
        let direction = mul(north, -1.);
        let mut cover = GroundCover::default();
        let state = State::default();
        let mut observed_crowns = HashMap::<u64, Crown>::new();
        let mut previous_card_roots = std::collections::HashSet::new();
        for travel in [0., 4., 8., 16., 24.] {
            let radial = unit(add(first_eye, mul(direction, travel)));
            let (ground, up) = ground_anchor(radial);
            let eye = add(ground, mul(up, 1.7));
            let forward = unit(sub(direction, mul(up, dot(direction, up))));
            let right = unit(cross(forward, up));
            let input = json!({
                "position": eye,
                "forward": forward,
                "right": right,
                "up": up,
                "aspect": 1.5,
                "time": 0.,
                "calendar": {"day_of_year": 180}
            });
            let view = View::from_input(&input).unwrap();
            let mut packet = diagnostic_packet(eye);
            let started = std::time::Instant::now();
            cover.append(&state, &input, &view, RANGE, budget, &mut packet);
            let build_elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
            let mut warm = diagnostic_packet(eye);
            let started = std::time::Instant::now();
            cover.append(&state, &input, &view, RANGE, budget, &mut warm);
            let warm_elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
            assert_eq!(
                packet.vertices, warm.vertices,
                "unchanged warm views must retain the exact grass packet"
            );
            assert_eq!(packet.indices, warm.indices);
            assert!(packet.indices.len() / 3 <= budget);
            assert!(packet.vertices.iter().flatten().all(|v| v.is_finite()));
            assert!(
                packet
                    .indices
                    .iter()
                    .all(|&i| (i as usize) < packet.vertices.len())
            );

            // Material8 = physical near blades, 9 = tuft cards, 10 = litter.
            let mut triangles = [[0usize; 3]; BINS];
            let mut farthest_grass = 0f64;
            for triangle in packet.indices.chunks_exact(3) {
                let points: [V; 3] = std::array::from_fn(|i| {
                    let v = packet.vertices[triangle[i] as usize];
                    [v[0] as f64, v[1] as f64, v[2] as f64]
                });
                let centroid = mul(add(add(points[0], points[1]), points[2]), 1. / 3.);
                let distance = length(centroid);
                let bin = ((distance / BIN_METRES) as usize).min(BINS - 1);
                let material = packet.vertices[triangle[0] as usize][11] as usize;
                if (8..=10).contains(&material) {
                    triangles[bin][material - 8] += 1;
                }
                if material == 8 || material == 9 {
                    farthest_grass = farthest_grass.max(distance);
                }
            }

            // Each physical crown owns 15 six-vertex blades. Each distant
            // crown owns exactly one four-vertex card at every distance.
            // Report cards separately so a representation switch cannot hide
            // behind an unchanged aggregate triangle count.
            let near_vertices = packet.vertices.iter().filter(|v| v[11] == 8.).count();
            let card_vertices = packet.vertices.iter().filter(|v| v[11] == 9.).count();
            let mut card_roots = std::collections::HashSet::new();
            let mut index = 0;
            while index < packet.vertices.len() {
                if packet.vertices[index][11] == 9. {
                    let a = packet.vertices[index];
                    let b = packet.vertices[index + 1];
                    let root = std::array::from_fn::<_, 3, _>(|axis| {
                        ((eye[axis] + (a[axis] as f64 + b[axis] as f64) * 0.5) * 1000.).round()
                            as i64
                    });
                    card_roots.insert(root);
                    index += 4;
                } else {
                    index += 1;
                }
            }
            let metadata = &packet.metadata["ground_cover"];
            assert_eq!(
                metadata["budget_omitted_crowns"].as_u64(),
                Some(0),
                "{site} at {travel}m should retain spatial coverage within the production budget"
            );
            assert_eq!(near_vertices % 90, 0);
            assert_eq!(card_vertices % 4, 0);
            assert!(
                near_vertices > 0 && card_vertices > 0,
                "{site} at {travel}m must exercise both representations"
            );
            assert_eq!(
                metadata["near_crowns"].as_u64(),
                Some((near_vertices / 90) as u64)
            );
            assert_eq!(
                metadata["silhouette_crowns"].as_u64(),
                Some((card_vertices / 4) as u64),
                "one card per crown must hold through the former dense middle band"
            );
            assert_eq!(card_roots.len(), card_vertices / 4);
            let outer_cards = card_roots
                .iter()
                .filter(|root| {
                    let position = root.map(|v| v as f64 / 1000.);
                    length(sub(position, eye)) > 64.
                })
                .count();
            assert!(
                outer_cards > 0,
                "the billboard fringe must extend the previous 64m reach"
            );
            assert!(
                farthest_grass > 68. && farthest_grass < RANGE + 0.5,
                "the longer fringe should reach beyond 68m without exceeding its limit: {farthest_grass}"
            );
            if travel > 0. {
                assert!(
                    card_roots.intersection(&previous_card_roots).count() > 100,
                    "travel should retain a substantial set of already-visible world roots"
                );
            }
            previous_card_roots = card_roots.clone();

            let mut reused_crowns = 0;
            for c in cover.tiles.values().flatten() {
                if let Some(previous) = observed_crowns.get(&c.seed) {
                    reused_crowns += 1;
                    assert_eq!(c.root, previous.root, "camera motion moved a grass root");
                    assert_eq!(c.up, previous.up);
                    assert_eq!(c.height, previous.height);
                    assert_eq!(c.width, previous.width);
                    assert_eq!(c.color, previous.color);
                    assert_eq!(c.tuft_color, previous.tuft_color);
                    assert_eq!(c.fringe_rank, previous.fringe_rank);
                } else {
                    observed_crowns.insert(c.seed, c.clone());
                }
            }
            if travel > 0. {
                assert!(
                    reused_crowns > 100,
                    "cached crowns must persist while approaching them"
                );
            }
            println!(
                "{}",
                json!({
                    "site": site,
                    "first_eye": first_eye,
                    "eye": eye,
                    "travel_m": travel,
                    "build_elapsed_ms": build_elapsed_ms,
                    "warm_elapsed_ms": warm_elapsed_ms,
                    "initially_cold": travel == 0.,
                    "budget": budget,
                    "metadata": packet.metadata["ground_cover"],
                    "radial_bin_width_m": BIN_METRES,
                    "triangles_by_bin_near_card_litter": triangles,
                    "near_crowns_from_vertices": near_vertices / 90,
                    "cards_from_vertices": card_vertices / 4,
                    "unique_card_roots_mm": card_roots.len(),
                    "reused_world_crowns": reused_crowns,
                    "outer_billboards": outer_cards,
                    "farthest_grass_triangle_m": farthest_grass
                })
            );
        }
    }
}

fn comparison_crown(seed: u64) -> Crown {
    let mut crown = Crown {
        root: [0., crate::terrain::RADIUS, 0.],
        up: [0., 1., 0.],
        seed,
        height: 0.4,
        width: 0.32,
        color: [0.17, 0.34, 0.065],
        tuft_color: [0.; 3],
        fringe_rank: 0.,
        woodland: 0.35,
        arch: 1.,
    };
    crown.tuft_color = mean_blade_color(&crown);
    crown.fringe_rank = fringe_rank(crown.root, crown.seed);
    crown
}

#[test]
fn approaching_crown_preserves_single_card_geometry_and_near_palette() {
    let c = comparison_crown(42);
    let near_eye = add(c.root, [0., 0., 4.]);
    let mut near = diagnostic_packet(near_eye);
    emit(&c, near_eye, 2., [0.; 3], 0, RANGE, &mut near);
    assert_eq!(near.indices.len() / 3, 45);
    assert_eq!(near.vertices.len(), 90);
    assert!(near.vertices.iter().all(|v| v[11] == 8.));
    let mut actual_mean = [0f64; 3];
    for blade in near.vertices.chunks_exact(6) {
        for k in 0..3 {
            actual_mean[k] += blade[0][8 + k] as f64 / 15.;
        }
    }

    let mut first_world_geometry: Option<Vec<V>> = None;
    for distance in [23., 16., 9.] {
        let eye = add(c.root, [0., 0., distance]);
        let mut packet = diagnostic_packet(eye);
        emit(&c, eye, 2., [0.; 3], 1, RANGE, &mut packet);
        assert_eq!(
            packet.indices.len() / 3,
            2,
            "approach must not add a second card and double the apparent density"
        );
        assert_eq!(packet.vertices.len(), 4);
        let world: Vec<V> = packet
            .vertices
            .iter()
            .map(|v| {
                assert_eq!(v[11], 9.);
                for k in 0..3 {
                    assert!(
                        (v[8 + k] as f64 - actual_mean[k]).abs() < 1e-6,
                        "the distant palette must match the mean of the real near blades"
                    );
                }
                add(eye, [v[0] as f64, v[1] as f64, v[2] as f64])
            })
            .collect();
        if let Some(first) = &first_world_geometry {
            for (a, b) in world.iter().zip(first) {
                assert!(
                    length(sub(*a, *b)) < 1e-5,
                    "unfaded card geometry must remain fixed in the world during approach"
                );
            }
        } else {
            first_world_geometry = Some(world);
        }
    }
}

#[test]
fn distant_crowns_thin_in_nested_world_anchored_patches() {
    // Evaluate the same world-rooted population at successively farther distances.
    // Counts must decrease through missing crowns, not a shorter replacement mesh.
    let crowns: Vec<_> = (0..4096)
        .map(|seed| {
            let mut crown = comparison_crown(seed);
            crown.root[0] = (seed % 64) as f64 * 1.25;
            crown.root[2] = (seed / 64) as f64 * 1.25;
            crown.fringe_rank = fringe_rank(crown.root, crown.seed);
            crown
        })
        .collect();
    let mut previous: std::collections::HashSet<_> = (0..crowns.len()).collect();
    let mut counts = Vec::new();
    for distance in [24., 32., 40., 48., 56., 64., 68., 72., 76., 80.] {
        let selected: std::collections::HashSet<_> = crowns
            .iter()
            .enumerate()
            .filter(|(_, crown)| visible_at_distance(crown, distance, RANGE))
            .map(|(index, _)| index)
            .collect();
        assert!(
            selected.is_subset(&previous),
            "a farther distance must never add a crown"
        );
        if distance <= 32. {
            assert_eq!(
                selected.len(),
                crowns.len(),
                "the accepted inner coverage stays full"
            );
        }
        counts.push(selected.len());
        previous = selected;
    }
    assert_eq!(counts.last(), Some(&0));
    assert!(counts[4] > counts[6] && counts[6] > counts[7]);
    assert!(
        counts[7] > 0,
        "the longer fringe must retain some full-height crowns at 72m"
    );
    assert!(counts.windows(2).filter(|v| v[1] < v[0]).count() >= 6);
    for c in &crowns {
        assert!(c.fringe_rank.is_finite() && (0.0..=1.0).contains(&c.fringe_rank));
        assert_eq!(fringe_rank(c.root, c.seed), c.fringe_rank);
        assert!(!visible_at_distance(c, RANGE, RANGE));
        assert!(!visible_at_distance(c, RANGE + 1., RANGE));
    }
}

#[test]
fn longer_taper_retains_the_previous_64m_population() {
    let mut added_outer_crowns = 0;
    for seed in 0..4096 {
        let mut c = comparison_crown(seed);
        c.root[0] = (seed % 64) as f64 * 1.25;
        c.root[2] = (seed / 64) as f64 * 1.25;
        c.fringe_rank = fringe_rank(c.root, c.seed);
        for distance in [
            0., 16., 24., 32., 36., 40., 48., 56., 60., 64., 68., 72., 76., 80.,
        ] {
            let previous = distance < 64. && c.fringe_rank < 1. - smooth(32., 64., distance);
            let extended = visible_at_distance(&c, distance, RANGE);
            assert!(
                !previous || extended,
                "a slower taper must not remove a previously visible crown: seed {seed}, distance {distance}"
            );
            if distance <= 32. {
                assert_eq!(
                    extended, previous,
                    "the inner full-density region must stay unchanged"
                );
            }
            if distance > 64. && extended {
                added_outer_crowns += 1;
            }
        }
    }
    assert!(
        added_outer_crowns > 0,
        "the longer taper must add real outer crowns"
    );
}

#[test]
fn fringe_rank_varies_in_coherent_world_patches() {
    // Keep the per-crown jitter seed fixed to isolate spatial correlation.
    // A small world step should change the rank much less than crossing patches.
    let mut nearby_difference = 0.;
    let mut distant_difference = 0.;
    for iz in 0..16 {
        for ix in 0..16 {
            let root = [ix as f64 * 2.25, crate::terrain::RADIUS, iz as f64 * 2.25];
            let rank = fringe_rank(root, 42);
            nearby_difference += (rank - fringe_rank(add(root, [0.2, 0., 0.2]), 42)).abs();
            distant_difference += (rank - fringe_rank(add(root, [9., 0., -9.]), 42)).abs();
        }
    }
    assert!(
        nearby_difference * 3. < distant_difference,
        "density selection needs coherent patches, not independent per-position noise: {nearby_difference}/{distant_difference}"
    );
}

#[test]
fn surviving_fringe_cards_keep_full_height_width_and_wind_contact_shape() {
    fn world_vertices(packet: &Geometry, eye: V) -> Vec<V> {
        packet
            .vertices
            .iter()
            .map(|v| add(eye, [v[0] as f64, v[1] as f64, v[2] as f64]))
            .collect()
    }
    let mut retained_far_cards = 0;
    for seed in 0..256 {
        let mut c = comparison_crown(seed);
        // Sample different fixed patches as well as different crowns. Varying
        // only the jitter cannot escape one locally sparse patch.
        c.root[0] = (seed % 16) as f64 * 3.;
        c.root[2] = (seed / 16) as f64 * 3.;
        c.fringe_rank = fringe_rank(c.root, c.seed);
        let contact = [0.3, 0., -0.2];
        let inner_eye = add(c.root, [0., 0., 24.]);
        let mut inner = diagnostic_packet(inner_eye);
        emit(&c, inner_eye, 2., contact, 1, RANGE, &mut inner);
        assert_eq!(inner.vertices.len(), 4);
        let reference = world_vertices(&inner, inner_eye);
        for distance in [36., 48., 60., 68., 72.] {
            if !visible_at_distance(&c, distance, RANGE) {
                continue;
            }
            let eye = add(c.root, [0., 0., distance]);
            let mut packet = diagnostic_packet(eye);
            emit(&c, eye, 2., contact, 1, RANGE, &mut packet);
            assert_eq!(
                packet.vertices.len(),
                4,
                "a retained fringe crown uses one full card"
            );
            let current = world_vertices(&packet, eye);
            for (a, b) in reference.iter().zip(&current) {
                assert!(
                    length(sub(*a, *b)) < 1e-5,
                    "retained cards must not shrink in height, width or leaning displacement as distance increases"
                );
            }
            if distance > 64. {
                retained_far_cards += 1;
            }
        }
    }
    assert!(
        retained_far_cards > 0,
        "exercise actual surviving cards outside the former range"
    );
}

#[test]
fn density_thinning_does_not_remove_litter_in_short_range_views() {
    let eye = crate::vegetation::forest_test_position();
    let up = unit(eye);
    let (_, north) = basis(up);
    let forward = mul(north, -1.);
    let input = json!({"position":eye,"forward":forward,
        "right":unit(cross(forward,up)),"up":up,"aspect":1.5,"time":0.});
    let view = View::from_input(&input).unwrap();
    let mut cover = GroundCover::default();
    let state = State::default();
    let mut litter = Vec::new();
    for range in [24., RANGE] {
        let mut packet = diagnostic_packet(eye);
        cover.append(&state, &input, &view, range, 1_000_000, &mut packet);
        let mut vertices: Vec<_> = packet
            .vertices
            .iter()
            .filter(|v| v[11] == 10.)
            .map(|v| v.map(f32::to_bits))
            .collect();
        vertices.sort_unstable();
        assert!(!vertices.is_empty());
        litter.push(vertices);
    }
    assert_eq!(
        litter[0], litter[1],
        "the grass fringe must not thin the separate litter layer"
    );
}

#[test]
fn wider_downward_view_preserves_near_grass_with_a_bounded_outer_fringe() {
    let eye = sampled_meadow_eye();
    let up = unit(eye);
    let (_, north) = basis(up);
    let angle: f64 = 0.5;
    let forward = unit(add(mul(north, -angle.cos()), mul(up, -angle.sin())));
    let right = unit(cross(forward, up));
    let screen_up = unit(cross(right, forward));
    let input = json!({
        "position": eye,
        "forward": forward,
        "right": right,
        "up": screen_up,
        "aspect": 2.4,
        "time": 0.
    });
    let view = View::from_input(&input).unwrap();
    let state = State::default();
    let budget = crate::vegetation::packet::LIVE_TRIANGLES * 3 / 8;
    let mut cover = GroundCover::default();
    let mut inner = diagnostic_packet(eye);
    cover.append(&state, &input, &view, 64., budget, &mut inner);
    let mut extended = diagnostic_packet(eye);
    let started = std::time::Instant::now();
    cover.append(&state, &input, &view, RANGE, budget, &mut extended);
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
    assert!(extended.indices.len() / 3 <= budget);
    assert_eq!(
        extended.metadata["ground_cover"]["budget_omitted_crowns"], 0,
        "a wide view must reach the longer tail without budget truncation"
    );
    assert!(extended.vertices.iter().flatten().all(|v| v.is_finite()));
    assert!(
        extended
            .indices
            .iter()
            .all(|&i| (i as usize) < extended.vertices.len())
    );
    let near = |packet: &Geometry| -> Vec<_> {
        packet
            .vertices
            .iter()
            .filter(|v| v[11] == 8.)
            .copied()
            .collect()
    };
    assert!(!near(&inner).is_empty());
    assert_eq!(
        near(&inner),
        near(&extended),
        "extending the range must not consume or change the close physical grass"
    );
    let mut outer_cards = 0;
    let mut farthest_card = 0f64;
    let mut index = 0;
    while index < extended.vertices.len() {
        if extended.vertices[index][11] == 9. {
            let a = extended.vertices[index];
            let b = extended.vertices[index + 1];
            let relative = std::array::from_fn(|axis| (a[axis] as f64 + b[axis] as f64) * 0.5);
            let distance = length(relative);
            if distance > 64. {
                outer_cards += 1;
            }
            farthest_card = farthest_card.max(distance);
            index += 4;
        } else {
            index += 1;
        }
    }
    assert!(
        outer_cards > 0,
        "the wider downward view must show real billboard geometry beyond 64m"
    );
    assert!(
        farthest_card > 68.,
        "the wide-view fringe must extend past the old limit: {farthest_card}"
    );
    println!(
        "{}",
        json!({
            "site":"wide-downward-meadow",
            "aspect":2.4,
            "downward_angle_radians":angle,
            "budget":budget,
            "build_elapsed_ms":elapsed_ms,
            "metadata":extended.metadata["ground_cover"],
            "outer_billboards":outer_cards,
            "farthest_card_m":farthest_card
        })
    );
}
