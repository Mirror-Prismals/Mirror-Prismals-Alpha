//! Display-only ocean coverage. The near grid and physical water queries keep
//! their own resolution and extent; flight only adds a bounded distant apron.
use super::{
    math::*,
    ocean,
    surface_mesh::{self, Mesh, Vertex},
    visibility::View,
};

const NEAR_EDGE: f64 = 15_360.;
const NEAR_SEGMENTS: usize = 512;
const FAR_SEGMENTS: usize = 128;
const FAR_RINGS: usize = 12;

// Retained solely for matched diagnostic captures/timings of the retired rim.
fn fixed_distance_reference() -> bool {
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REFERENCE.get_or_init(|| std::env::var("WORMWOOD_OCEAN_FIXED_REFERENCE").as_deref() == Ok("1"))
}

fn horizon_angle(focus: V, mean: f64) -> f64 {
    let radius = crate::terrain::RADIUS + mean;
    let height = (len(focus) - radius).max(0.);
    // atan2 avoids cancellation at low altitude. A tangent-plane coordinate
    // is R*tan(angle), not a surface arc length. Overscan hides the final rim.
    (height * (2. * radius + height)).sqrt().atan2(radius)
}

fn outer_angle(focus: V, mean: f64) -> f64 {
    (horizon_angle(focus, mean) * 1.08)
        .max((NEAR_EDGE / crate::terrain::RADIUS).atan())
        .min(std::f64::consts::FRAC_PI_2 - 0.00001)
}

pub(super) fn can_reach_ocean(focus: V, mean: f64) -> bool {
    if crate::terrain::nightworld::active(focus) {
        return false;
    }
    if fixed_distance_reference() {
        return crate::terrain::regions::ocean_distance(unit(focus)) >= -16_000.;
    }
    let angle = outer_angle(focus, mean);
    let corner_arc = (angle.tan() * 2f64.sqrt()).atan() * crate::terrain::RADIUS;
    let up = unit(focus);
    let mut distance = crate::terrain::regions::ocean_distance(up);
    // North of the southern chart, the east/north shoreline query does not
    // include the southern sea. Its farthest coastal wiggle is still a safe
    // lower bound on that sea's distance, including far-west flying observers.
    let (_, south) = crate::terrain::regions::southern_coordinates(up);
    if south < crate::terrain::regions::SOUTH_COAST
        && crate::terrain::regions::SOUTH_COAST - south
            <= horizon_angle(focus, mean) * crate::terrain::RADIUS + 500.
    {
        distance = distance.max(south - crate::terrain::regions::SOUTH_COAST - 100.);
    }
    distance >= -corner_arc - 500.
}

fn coordinate(i: usize) -> (f64, f64) {
    let q = (i % 128) as f64 - 64.;
    let t = q.signum() * (q.abs().min(32.) * 1.5 + (q.abs() - 32.).max(0.) * 6.) / 240.;
    match i / 128 {
        0 => (-1., t),
        1 => (t, 1.),
        2 => (1., -t),
        _ => (-t, -1.),
    }
}

// Immutable geographic samples only: waves, mean level, normals and clipping
// remain per-frame. Exact position keys preserve the original floating-point
// inputs; a bounded cache cannot grow with world traversal.
#[derive(Clone,Copy)]
struct Geography { wet:bool,bed:f64,shore:f64,direction:V2,dry_distance:f64 }
thread_local! { static GEOGRAPHY:std::cell::RefCell<std::collections::HashMap<[u64;3],Geography>>=std::cell::RefCell::new(std::collections::HashMap::new()); }
fn geographic_sample(up: V, wet: Option<bool>) -> Geography {
    let wet = wet.unwrap_or_else(|| crate::terrain::regions::ocean(up));
    let (shore, direction) = crate::terrain::regions::sea_shore(up);
    Geography { wet, bed: crate::terrain::height(up), shore, direction,
        dry_distance: crate::terrain::regions::ocean_distance(up) }
}
fn geography(up:V,wet:Option<bool>)->Geography {
 let evaluate=||geographic_sample(up,wet);
 static ENABLED:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
 if !*ENABLED.get_or_init(||std::env::var("WORMWOOD_OCEAN_GEOGRAPHY_CACHE").as_deref()!=Ok("0")){return evaluate();}
 GEOGRAPHY.with(|cache|{let mut cache=cache.borrow_mut();let key=up.map(f64::to_bits);if let Some(value)=cache.get(&key){return *value;}let value=evaluate();if cache.len()>=16384{cache.clear();}cache.insert(key,value);value})
}

#[cfg(test)]
thread_local! { static RING_SAMPLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

struct RingPoint {
    position: V,
    up: V,
    ocean: Option<bool>,
}
impl RingPoint {
    fn outside_ocean(&mut self) -> bool {
        !*self.ocean.get_or_insert_with(|| crate::terrain::regions::ocean(self.up))
    }
}
struct Ring {
    positions: Vec<RingPoint>,
    samples: Vec<Option<(Vertex, f64)>>,
    detailed: bool,
    skip_redundant: bool,
}
impl Ring {
    fn new(frame: Frame, radius: f64, count: usize, detailed: bool, skip_redundant: bool) -> Self {
        let positions = (0..count)
            .map(|i| {
                let (x, z) = coordinate(i * NEAR_SEGMENTS / count);
                let position = frame.world([x * radius, 0., z * radius]);
                RingPoint { position, up: unit(position), ocean: None }
            })
            .collect();
        Self {
            positions,
            samples: vec![None; count],
            detailed,
            skip_redundant,
        }
    }
    fn sample(
        &mut self,
        i: usize,
        chart: Frame,
        anchor: V,
        mean: f64,
    ) -> (Vertex, f64) {
        if let Some(sample) = self.samples[i] {
            return sample;
        }
        #[cfg(test)]
        RING_SAMPLES.with(|n| n.set(n.get()+1));
        let point = &mut self.positions[i];
        let up = point.up;
        let uv = chart.local(point.position);
        let geo = geography(up, point.ocean);
        point.ocean = Some(geo.wet);
        let wet = geo.wet;
        // Distant dry samples need no terrain or wave evaluation. The signed
        // shore distance still locates the boundary when a triangle is clipped.
        let (height, normal, depth, signed) = if self.detailed || wet {
            let bed = geo.bed;
            // These triangles span hundreds of metres. Interpolating individual
            // wave slopes here stretches their Fresnel reflections across the sea.
            let depth = mean - bed;
            (
                mean,
                up,
                depth.max(0.),
                if wet { depth } else { -depth.abs() - 1. },
            )
        } else {
            (
                mean,
                up,
                0.,
                geo.dry_distance.min(-1.),
            )
        };
        let sample = (
            Vertex {
                position: mul(up, crate::terrain::RADIUS + height),
                normal,
                geometric: normal,
                axis: up,
                uv: [uv[0] - anchor[0], uv[2] - anchor[2]],
                flow: [0.; 2],
                depth,
                thickness: depth,
                class: 1,
                flags: 2,
            },
            signed,
        );
        self.samples[i] = Some(sample);
        sample
    }
}

fn triangle(
    mesh: &mut Mesh,
    inner: &mut Ring,
    outer: &mut Ring,
    ids: [(bool, usize); 3],
    chart: Frame,
    anchor: V,
    mean: f64,
    wave: &ocean::State,
    view: Option<&View>,
) {
    if let Some(view) = view {
        let p = ids.map(|(outside, i)| {
            mul(
                if outside {
                    outer.positions[i].up
                } else {
                    inner.positions[i].up
                },
                crate::terrain::RADIUS + mean,
            )
        });
        // A convex triangle plus a wave-height margin is conservative. Cull
        // before expensive terrain/shore/wave sampling, including behind-eye rings.
        let center = mul(add(add(p[0], p[1]), p[2]), 1. / 3.);
        let radius = p.iter().map(|&p| len(sub(p, center))).fold(0., f64::max)
            + wave.settings.amplitude.max(0.) * wave.settings.shore_gain.max(1.)
            + 0.15;
        if !view.sphere(center, radius) {
            return;
        }
    }
    // Both detailed and distant samples assign strictly negative signed
    // depth outside the ocean. clip_wet_triangle would discard this entire
    // triangle. At mixed shores we still need all three original samples,
    // including dry depths for the exact boundary intersections.
    if inner.skip_redundant && ids.iter().all(|&(outside, i)| {
        if outside { outer.positions[i].outside_ocean() }
        else { inner.positions[i].outside_ocean() }
    }) {
        return;
    }
    let source = ids.map(|(outside, i)| {
        if outside {
            outer.sample(i, chart, anchor, mean)
        } else {
            inner.sample(i, chart, anchor, mean)
        }
    });
    surface_mesh::clip_wet_triangle(mesh, source);
}

pub(super) fn append(
    mesh: &mut Mesh,
    frame: Frame,
    focus: V,
    mean: f64,
    wave: &ocean::State,
    view: Option<&View>,
    skip_redundant: bool,
) {
    if !can_reach_ocean(focus, mean) {
        return;
    }
    let chart = surface_mesh::chart();
    let anchor = chart.local(frame.origin);
    let mut inner = Ring::new(frame, 240., NEAR_SEGMENTS, true, skip_redundant);
    // Exact original inner rings preserve the local mesh seam and shoreline detail.
    for radius in [480., 960., 1920., 3840., 7680., NEAR_EDGE] {
        let mut outer = Ring::new(frame, radius, NEAR_SEGMENTS, true, skip_redundant);
        join(
            mesh, &mut inner, &mut outer, chart, anchor, mean, wave, view,
        );
        inner = outer;
    }
    let start = (NEAR_EDGE / crate::terrain::RADIUS).atan();
    let end = outer_angle(focus, mean);
    if end <= start || fixed_distance_reference() {
        return;
    }
    // Uniform angular spacing follows curvature even at high altitude. The
    // fixed count bounds work independently of flight height/render distance.
    for band in 1..=FAR_RINGS {
        let angle = start + (end - start) * band as f64 / FAR_RINGS as f64;
        let mut outer = Ring::new(
            frame,
            crate::terrain::RADIUS * angle.tan(),
            FAR_SEGMENTS,
            false,
            skip_redundant,
        );
        join(
            mesh, &mut inner, &mut outer, chart, anchor, mean, wave, view,
        );
        inner = outer;
    }
}

fn join(
    mesh: &mut Mesh,
    inner: &mut Ring,
    outer: &mut Ring,
    chart: Frame,
    anchor: V,
    mean: f64,
    wave: &ocean::State,
    view: Option<&View>,
) {
    let stride = inner.positions.len() / outer.positions.len();
    for i in 0..outer.positions.len() {
        let j = (i + 1) % outer.positions.len();
        // A fan retains every fine inner edge at the 512-to-128 transition.
        // There are no T-junctions, overlapping layers, or gaps at that seam.
        for k in 0..stride {
            let a = (i * stride + k) % inner.positions.len();
            let b = (a + 1) % inner.positions.len();
            triangle(
                mesh,
                inner,
                outer,
                [(false, a), (false, b), (true, j)],
                chart,
                anchor,
                mean,
                wave,
                view,
            );
        }
        triangle(
            mesh,
            inner,
            outer,
            [(false, i * stride), (true, j), (true, i)],
            chart,
            anchor,
            mean,
            wave,
            view,
        );
    }
}

#[cfg(test)]
#[path = "horizon_tests.rs"]
mod tests;
