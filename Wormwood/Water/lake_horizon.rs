//! Bounded display-only continuation of generated lakes beyond the local grid.
//! Basin identity and spill level come from drainage; no occupancy is created.
use super::{
    math::*,
    surface_mesh::{self, Mesh, Vertex},
    visibility,
};

const SEGMENTS: usize = 512;
// A single wet sample on a doubling ring used to project a wedge of
// water kilometres into dry land. Limit the distance between shore probes.
fn radii() -> impl Iterator<Item = f64> {
    (1..=15).map(|i| 240. + 112. * i as f64)
        .chain((1..=25).map(|i| 1920. + 240. * i as f64))
        .chain((1..=17).map(|i| 7920. + 498. * i as f64))
}
// Matches Drainage::covered: the 8192 m half-extent excludes its final 64 m
// analysis cell. Keep a small margin for normalized shoreline intersections.
const ANALYSIS_LIMIT: f64 = 8192. - 64. - 0.1;

fn in_analysis(up: V) -> bool {
    up[0].abs() * crate::terrain::RADIUS < ANALYSIS_LIMIT
        && up[2].abs() * crate::terrain::RADIUS < ANALYSIS_LIMIT
}

fn local_reference() -> bool {
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REFERENCE.get_or_init(|| std::env::var("WORMWOOD_LAKE_LOCAL_REFERENCE").as_deref() == Ok("1"))
}

#[derive(Clone, Copy)]
struct Lake {
    id: u64,
    level: f64,
}
#[derive(Clone, Copy)]
struct Sample {
    up: V,
    lake: Option<Lake>,
    bed: Option<f64>,
}
struct Ring {
    points: Vec<V2>,
    samples: Vec<Option<Sample>>,
}
impl Ring {
    fn new(radius: f64) -> Self {
        // The exact nonuniform square parameterization of the +/-240 m grid.
        let points = (0..SEGMENTS)
            .map(|i| {
                let q = (i % 128) as f64 - 64.;
                let t = q.signum() * (q.abs().min(32.) * 1.5 + (q.abs() - 32.).max(0.) * 6.) / 240.;
                let (x, z) = match i / 128 {
                    0 => (-1., t),
                    1 => (t, 1.),
                    2 => (1., -t),
                    _ => (-t, -1.),
                };
                [x * radius, z * radius]
            })
            .collect();
        Self {
            points,
            samples: vec![None; SEGMENTS],
        }
    }
    fn sample(&mut self, i: usize, frame: Frame) -> Sample {
        if let Some(sample) = self.samples[i] {
            return sample;
        }
        let p = self.points[i];
        let up = unit(frame.world([p[0], 0., p[1]]));
        let lake = if in_analysis(up) && !crate::terrain::regions::ocean(up) {
            crate::terrain::drainage::water_candidate(up)
                .filter(|w| w.kind == crate::terrain::drainage::Kind::Lake)
                .map(|w| Lake {
                    id: w.id,
                    level: w.level,
                })
        } else {
            None
        };
        let sample = Sample {
            up,
            lake,
            bed: None,
        };
        self.samples[i] = Some(sample);
        sample
    }
    fn vertex(
        &mut self,
        i: usize,
        frame: Frame,
        chart: Frame,
        anchor: V,
        lake: Lake,
    ) -> (Vertex, f64) {
        self.sample(i, frame);
        let sample = self.samples[i].as_mut().unwrap();
        // Delay terrain work until a potentially wet triangle survives culling.
        let up = sample.up;
        let bed = *sample.bed.get_or_insert_with(|| crate::terrain::height(up));
        let depth = lake.level - bed;
        let signed = if sample.lake.is_some_and(|w| w.id == lake.id) {
            depth
        } else {
            -depth.abs().max(0.01)
        };
        let position = mul(sample.up, crate::terrain::RADIUS + lake.level);
        let uv = chart.local(position);
        (
            Vertex {
                position,
                normal: sample.up,
                geometric: sample.up,
                axis: sample.up,
                uv: [uv[0] - anchor[0], uv[2] - anchor[2]],
                flow: [0.; 2],
                depth: depth.max(0.),
                thickness: depth.max(0.),
                class: 2,
                flags: 2,
            },
            signed,
        )
    }
}

fn triangle(
    mesh: &mut Mesh,
    inner: &mut Ring,
    outer: &mut Ring,
    ids: [(bool, usize); 3],
    frame: Frame,
    chart: Frame,
    anchor: V,
    heights: [f64; 2],
    view: Option<&visibility::View>,
) {
    if let Some(view) = view {
        let points = ids.map(|(out, i)| {
            if out {
                outer.points[i]
            } else {
                inner.points[i]
            }
        });
        let x = [
            points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
            points
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max),
        ];
        let z = [
            points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
            points
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max),
        ];
        let (center, radius) = visibility::cell_sphere(frame, x, z, heights);
        if !view.sphere(center, radius + 0.15) {
            return;
        }
    }
    let samples = ids.map(|(out, i)| {
        if out {
            outer.sample(i, frame)
        } else {
            inner.sample(i, frame)
        }
    });
    // No extrapolation past the authored analysis footprint. Border-crossing
    // coarse faces stay open rather than placing lake water in an unknown area.
    if samples.iter().any(|p| !in_analysis(p.up)) {
        return;
    }
    let Some(lake) = samples.iter().find_map(|p| p.lake) else {
        return;
    };
    // Do not turn separate spill basins into a sloping connecting sheet. A
    // mixed-ID coarse triangle stays open instead of inventing a connection.
    if samples
        .iter()
        .filter_map(|p| p.lake)
        .any(|w| w.id != lake.id)
    {
        return;
    }
    let source = ids.map(|(out, i)| {
        if out {
            outer.vertex(i, frame, chart, anchor, lake)
        } else {
            inner.vertex(i, frame, chart, anchor, lake)
        }
    });
    surface_mesh::clip_wet_triangle(mesh, source);
}

pub(super) fn append(mesh: &mut Mesh, frame: Frame, focus: V, view: Option<&visibility::View>) {
    if local_reference()
        || len(focus) < crate::terrain::RADIUS - 18.
        || unit(focus)[1] <= 0.95
        || crate::terrain::nightworld::active(focus)
    {
        return;
    }
    // Drainage is authored only in the north-pole +/-8192 m analysis chart.
    // A generous bound includes every point reachable by the last square ring.
    if frame.origin[0].abs() > 32_000. || frame.origin[2].abs() > 32_000. {
        return;
    }
    let chart = surface_mesh::chart();
    let anchor = chart.local(frame.origin);
    let heights = crate::terrain::drainage::water_height_bounds();
    let mut inner = Ring::new(240.);
    // Keep every local edge at the seam, then spend the remaining
    // geometry budget on radial resolution instead of long thin spokes.
    let mut stride = 1;
    for radius in radii() {
        let mut outer = Ring::new(radius);
        let next = if radius <= 1920. { 4 } else { 8 };
        for i in (0..SEGMENTS).step_by(next) {
            let j = (i + next) % SEGMENTS;
            for k in (i..i + next).step_by(stride) {
                triangle(mesh, &mut inner, &mut outer,
                    [(false, k), (false, (k + stride) % SEGMENTS), (true, j)],
                    frame, chart, anchor, heights, view);
            }
            triangle(mesh, &mut inner, &mut outer,
                [(false, i), (true, j), (true, i)],
                frame, chart, anchor, heights, view);
        }
        stride = next;
        inner = outer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn town() -> (Frame, V) {
        let frame = Frame::radial([0., crate::terrain::RADIUS, 0.], [0., 0., -1.]);
        (frame, [0., crate::terrain::RADIUS + 20., 0.])
    }
    fn covers(mesh: &Mesh, frame: Frame, p: V2) -> bool {
        mesh.indices.chunks_exact(3).any(|ids| {
            let q: [V; 3] =
                std::array::from_fn(|i| frame.local(mesh.vertices[ids[i] as usize].position));
            let cross = |a: V, b: V| (b[0] - a[0]) * (p[1] - a[2]) - (b[2] - a[2]) * (p[0] - a[0]);
            let signs = [cross(q[0], q[1]), cross(q[1], q[2]), cross(q[2], q[0])];
            signs.iter().all(|s| *s >= -0.01) || signs.iter().all(|s| *s <= 0.01)
        })
    }
    #[test]
    fn generated_town_lake_continues_beyond_local_water_grid() {
        let (frame, eye) = town();
        let mut mesh = Mesh::default();
        append(&mut mesh, frame, eye, None);
        assert!(!mesh.truncated && !mesh.vertices.is_empty());
        // Find actual wet points along each radius, rather than assuming every
        // point in a spill basin is below its water level.
        // The author moved the town shoreline away from the theatre; probe
        // the retained western lake beyond the newly dry approach.
        for radius in [1000., 1500., 2000.] {
            let wet: Vec<_> = (0..64)
                .filter_map(|i| {
                    let angle = i as f64 * std::f64::consts::TAU / 64.;
                    let p = [radius * angle.cos(), radius * angle.sin()];
                    let up = unit(frame.world([p[0], 0., p[1]]));
                    let w = crate::terrain::drainage::water_candidate(up)?;
                    (w.kind == crate::terrain::drainage::Kind::Lake
                        && w.level - crate::terrain::height(up) > 0.5)
                        .then_some(p)
                })
                .collect();
            assert!(
                !wet.is_empty(),
                "town lake needs an actual wet probe at {radius} m"
            );
            assert!(
                wet.iter().any(|&p| covers(&mesh, frame, p)),
                "coarse lake coverage missing at {radius} m"
            );
        }
    }
    #[test]
    fn generated_lake_apron_is_finite_bounded_and_outside_local_grid() {
        let (frame, eye) = town();
        let mut mesh = Mesh::default();
        append(&mut mesh, frame, eye, None);
        // Keep the town mesh within the original vertex budget.
        assert!(!mesh.truncated && mesh.vertices.len() <= 36_864);
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
        for vertex in &mesh.vertices {
            assert!(finite(vertex.position) && finite(vertex.normal) && finite(vertex.axis));
            assert!(vertex.uv.iter().all(|v| v.is_finite()));
            assert!(vertex.depth >= 0. && vertex.depth.is_finite());
            assert_eq!(vertex.class, 2);
            assert!(vertex.axis[0].abs() * crate::terrain::RADIUS < 8192. - 64.);
            assert!(vertex.axis[2].abs() * crate::terrain::RADIUS < 8192. - 64.);
            if vertex.depth > 0. {
                assert!(!crate::terrain::regions::ocean(vertex.axis));
            }
            let p = frame.local(vertex.position);
            assert!(p[0].abs().max(p[2].abs()) >= 239.9);
        }
        for ids in mesh.indices.chunks_exact(3) {
            // Shore intersections lie on the straight triangle edge, slightly
            // inside the reference sphere. Compare the original wet samples.
            let levels: Vec<_> = ids
                .iter()
                .filter_map(|&i| {
                    let v = mesh.vertices[i as usize];
                    (v.depth > 0.).then(|| len(v.position) - crate::terrain::RADIUS)
                })
                .collect();
            assert!(
                levels.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
                "one coarse triangle must not connect separate spill levels"
            );
        }
    }
    #[test]
    fn distant_eastern_ocean_does_not_gain_a_generated_lake_sheet() {
        let up = unit([80_000., crate::terrain::RADIUS, 0.]);
        let frame = Frame::radial(mul(up, crate::terrain::RADIUS), [0., 0., -1.]);
        let mut mesh = Mesh::default();
        append(
            &mut mesh,
            frame,
            mul(up, crate::terrain::RADIUS + 50.),
            None,
        );
        assert!(mesh.vertices.is_empty());
    }
    #[test]
    fn northern_sea_samples_and_deep_caves_do_not_gain_lake_water() {
        let up = unit([
            crate::terrain::regions::TOWN_X,
            crate::terrain::RADIUS,
            crate::terrain::regions::TOWN_Z - 8000.,
        ]);
        assert!(crate::terrain::regions::ocean(up));
        let frame = Frame::radial(mul(up, crate::terrain::RADIUS), [0., 0., -1.]);
        let mut ring = Ring::new(0.);
        assert!(ring.sample(0, frame).lake.is_none());
        let (frame, _) = town();
        let mut mesh = Mesh::default();
        append(
            &mut mesh,
            frame,
            [0., crate::terrain::RADIUS - 19., 0.],
            None,
        );
        assert!(mesh.vertices.is_empty());
    }
}
