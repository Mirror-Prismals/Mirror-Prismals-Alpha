use super::*;
use std::collections::HashSet;

const MEAN: f64 = -3.5;

fn focus(normal: V, altitude: f64) -> V {
    mul(normal, crate::terrain::RADIUS + altitude)
}

fn frame_at(eye: V) -> Frame {
    Frame::radial(mul(unit(eye), crate::terrain::RADIUS), [0., 0., -1.])
}

fn ocean_eye(altitude: f64) -> V {
    // Open water east of both southern islands, far enough from every bank
    // that all three tested horizon footprints are wet.
    focus(
        crate::terrain::regions::southern_normal(3_000_000., 200_000.),
        altitude,
    )
}

fn append_at(eye: V, view: Option<&View>) -> Mesh {
    let mut mesh = Mesh::default();
    append(
        &mut mesh,
        frame_at(eye),
        eye,
        MEAN,
        &ocean::State::default(),
        view,
        true,
    );
    mesh
}

fn triangle_key(mesh: &Mesh, ids: &[u32]) -> [u64; 9] {
    std::array::from_fn(|i| mesh.vertices[ids[i / 3] as usize].position[i % 3].to_bits())
}

#[test]
fn flight_ocean_mesh_extends_past_geometric_horizon_with_a_fixed_budget() {
    let sea_radius = crate::terrain::RADIUS + MEAN;
    for altitude in [100., 500., 2_000.] {
        let eye = ocean_eye(altitude);
        let mesh = append_at(eye, None);
        assert!(!mesh.truncated);
        assert!(!mesh.vertices.is_empty());
        assert!(
            mesh.vertices.len() <= 28_800,
            "open-ocean budget at {altitude} m"
        );
        assert_eq!(mesh.indices.len(), mesh.vertices.len());
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
        assert!(mesh.vertices.iter().all(|v| {
            [v.position, v.normal, v.geometric, v.axis]
                .into_iter()
                .all(finite)
                && v.uv
                    .into_iter()
                    .chain(v.flow)
                    .chain([v.depth, v.thickness])
                    .all(f64::is_finite)
                && v.depth >= 0.
                && v.thickness >= 0.
        }));
        // Independent spherical tangent construction: the horizon satisfies
        // cos(theta) = sea_radius / eye_radius. At least one outer edge must
        // extend behind that tangent, rather than ending on its near side.
        let tangent_angle = (sea_radius / len(eye)).acos();
        let furthest_angle = mesh
            .vertices
            .iter()
            .map(|v| dot(unit(eye), unit(v.position)).clamp(-1., 1.).acos())
            .fold(0., f64::max);
        assert!(
            furthest_angle > tangent_angle * 1.05,
            "visible horizon is under-covered at {altitude} m: {furthest_angle} <= {tangent_angle}"
        );
        assert!(furthest_angle * sea_radius > NEAR_EDGE * 2.);
    }
}

#[test]
fn flight_ocean_culling_keeps_every_potentially_visible_reference_triangle() {
    for altitude in [100., 2_000.] {
        let eye = ocean_eye(altitude);
        let frame = frame_at(eye);
        let forward = unit(add(frame.right, mul(frame.up, -0.04)));
        let right = unit(cross(forward, frame.up));
        let up = unit(cross(right, forward));
        let view = View::parse(&serde_json::json!({
            "position":eye,"forward":forward,"right":right,"up":up,"aspect":1.6
        }))
        .unwrap();
        let reference = append_at(eye, None);
        let culled = append_at(eye, Some(&view));
        assert!(
            culled.vertices.len() < reference.vertices.len(),
            "must actually cull distant ocean"
        );
        assert!(!culled.vertices.is_empty());
        assert!(!culled.truncated);
        let all: HashSet<_> = reference
            .indices
            .chunks_exact(3)
            .map(|ids| triangle_key(&reference, ids))
            .collect();
        let kept: HashSet<_> = culled
            .indices
            .chunks_exact(3)
            .map(|ids| triangle_key(&culled, ids))
            .collect();
        assert!(
            kept.is_subset(&all),
            "culling must not replace or alter retained geometry"
        );
        for ids in reference.indices.chunks_exact(3) {
            let triangle = std::array::from_fn(|i| reference.vertices[ids[i] as usize].position);
            if view.triangle(triangle) {
                assert!(
                    kept.contains(&triangle_key(&reference, ids)),
                    "potentially visible ocean triangle removed at {altitude} m"
                );
            }
        }
    }
}

#[test]
fn inland_ocean_selection_expands_with_altitude_and_includes_southern_shore() {
    let r = crate::terrain::regions::TOWN_X;
    let n = unit([
        -40_000. + r,
        crate::terrain::RADIUS,
        crate::terrain::regions::TOWN_Z,
    ]);
    assert!(!crate::terrain::regions::ocean(n));
    assert!(!can_reach_ocean(focus(n, 1.7), MEAN));
    assert!(can_reach_ocean(focus(n, 2_000.), MEAN));
    // This far-west eye reaches the all-longitude southern coast, even though
    // the local northern chart's nearest sea is much farther away.
    let southern_bank = crate::terrain::regions::southern_normal(-100_000., 0.);
    assert!(!crate::terrain::regions::ocean(southern_bank));
    assert!(can_reach_ocean(focus(southern_bank, 100.), MEAN));
}

#[test]
fn high_inland_ocean_mesh_stays_bounded_and_leaves_the_dry_eye_uncovered() {
    let n = unit([
        -40_000. + crate::terrain::regions::TOWN_X,
        crate::terrain::RADIUS,
        crate::terrain::regions::TOWN_Z,
    ]);
    let eye = focus(n, 2_000.);
    let mesh = append_at(eye, None);
    assert!(!mesh.vertices.is_empty());
    assert!(!mesh.truncated);
    // Each source triangle can split into at most two at its wet boundary.
    assert!(mesh.vertices.len() <= 57_600);
    assert!(mesh.vertices.iter().all(|v| finite(v.position)));
    assert!(
        mesh.vertices
            .iter()
            .all(|v| { v.depth == 0. || crate::terrain::regions::ocean(v.axis) }),
        "positive-depth samples may only be placed in authored seas"
    );
    assert!(
        mesh.vertices
            .iter()
            .all(|v| len(sub(v.position, frame_at(eye).origin)) > 1_000.),
        "distant ocean must not become a water sheet around an inland observer"
    );
}

#[test]
fn high_inland_ocean_does_not_enter_the_whole_surface_static_cache() {
    use crate::water::{bodies, hydrology};
    let normal = unit([
        -40_000. + crate::terrain::regions::TOWN_X,
        crate::terrain::RADIUS,
        crate::terrain::regions::TOWN_Z,
    ]);
    let bodies = || {
        bodies::State::parse(&serde_json::json!({
            "ocean":true,"generated":true,"rivers":[],"sources":[]
        }))
        .unwrap()
    };
    let mut near = hydrology::State::default();
    near.bodies = bodies();
    let wave = ocean::State::default();
    near.free_surface(focus(normal, 1.7), [1., 0., 0.], MEAN, &wave);
    assert!(
        near.surface_cache.is_some(),
        "distant inland ground keeps its existing cache"
    );
    let mut high = hydrology::State::default();
    high.bodies = bodies();
    let (_, mesh) = high.free_surface(focus(normal, 2_000.), [1., 0., 0.], MEAN, &wave);
    assert!(mesh.vertices.iter().any(|v| v.class == 1));
    assert!(
        high.surface_cache.is_none(),
        "visible ocean must not be frozen in the inland cache"
    );
}

#[test]
fn cached_geography_preserves_exact_samples_and_live_wave_inputs() {
 for altitude in [2.,100.,2000.] {let eye=ocean_eye(altitude);for i in 0..16 {let p=unit(add(eye,[i as f64*137.,0.,i as f64*83.]));let expected=geographic_sample(p,None);let a=geography(p,None);let b=geography(p,None);assert_eq!(a.bed.to_bits(),expected.bed.to_bits());assert_eq!(a.shore.to_bits(),expected.shore.to_bits());assert_eq!(a.direction,expected.direction);assert_eq!(a.wet,expected.wet);assert_eq!(b.dry_distance.to_bits(),expected.dry_distance.to_bits());}}
}

#[test]
fn dry_horizon_rejection_preserves_clipped_shores_and_live_waves() {
    let town = focus([0., 1., 0.], 80.);
    let coast = focus(crate::terrain::regions::southern_normal(0., 16_000.), 100.);
    let mut totals = [0, 0];
    let mut clipped = 0;
    for (index, eye) in [town, coast, ocean_eye(500.)].into_iter().enumerate() {
        let frame = frame_at(eye);
        let mut wave = ocean::State::default();
        wave.time = 3.25 * index as f64;
        let run = |skip| {
            let mut mesh = Mesh::default();
            RING_SAMPLES.with(|n| n.set(0));
            append(&mut mesh, frame, eye, MEAN, &wave, None, skip);
            (mesh, RING_SAMPLES.with(|n| n.get()))
        };
        let (reference, before) = run(false);
        let (optimized, after) = run(true);
        surface_mesh::assert_mesh_bits(&reference, &optimized);
        totals[0] += before;
        totals[1] += after;
        clipped += optimized.vertices.iter().filter(|v| v.depth == 0.).count();
        if index == 0 {
            assert!(after < before, "inland triangles must skip dry samples");
        }
    }
    assert!(clipped > 0, "must compare mixed shoreline intersections");
    eprintln!("Ocean ring samples, identical output: {} -> {}", totals[0], totals[1]);
}
