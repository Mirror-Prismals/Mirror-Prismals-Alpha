//! Immutable continuous terrain occupancy for bounded off-callback queries.
//! Material thickness is measured through the accepted height field; triangle
//! bounds are never promoted into invented solid volumes.
use crate::audio::{
    geometry::{Geometry, Hit, Snapshot},
    *,
};
use serde_json::Value;

pub(crate) struct Surface {
    revision: u64,
    edits: Vec<Value>,
    surfaces: Snapshot,
    volumes: volumes::Volumes,
    underground: Option<super::underground::Field>,
    venue: Option<Snapshot>,
    source_venue: Option<Snapshot>,
}
/// Local material and reflection queries retain their exact 5 cm grid.
/// For links beyond the 512 m local window, gradually spread the samples
/// across the full distance, concentrating them near the two endpoints.
/// This bounds the cost of distant terrain even outside the stock plains.
/// The authored building and volume intersections remain analytic.
fn ground_grid(distance: f64) -> (usize, impl Fn(usize) -> f64) {
    const WINDOW: f64 = 512.;
    const DISTANT_STEPS: f64 = 384.;
    let far = ((distance - WINDOW) / WINDOW).clamp(0., 1.);
    let steps = if distance <= WINDOW {
        (distance / 0.05).ceil().max(1.) as usize
    } else {
        let inverse_steps = (1.-far) / (WINDOW / 0.05) + far / DISTANT_STEPS;
        inverse_steps.recip().ceil() as usize
    };
    (steps, move |i| {
        if far == 0. { return distance * i as f64 / steps as f64; }
        let t = i as f64 / steps as f64;
        distance * (t + far * t * (1.-t) * (2.*t-1.))
    })
}

impl Surface {
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let edits = value["terrain"]["edits"]
            .as_array()
            .ok_or("accepted terrain edits required")?;
        if !super::tool_cut::valid_edits(&value["terrain"]["edits"]) {
            return Err("invalid accepted terrain edits".into());
        }
        // Volumetric additions are accepted material cells, never broadphase boxes.
        if value["solids"]
            .as_array()
            .is_none_or(|rows| !rows.is_empty())
        {
            return Err("terrain adapter does not accept broadphase solid bounds".into());
        }
        Ok(Self {
            revision: value["revision"]
                .as_u64()
                .ok_or("geometry revision required")?,
            edits: edits.clone(),
            surfaces: Snapshot::parse(value)?,
            volumes: volumes::Volumes::parse(value)?,
            underground: super::underground::Field::parse(&value["underground"])?,
            source_venue: if value["venue"]["source_venue"].is_null() { None }
                else { Some(Snapshot::parse(&value["venue"]["source_venue"])?) },
            venue: if value["venue"].is_null(){None}else{Some(Snapshot::parse(&value["venue"])?)},
        })
    }
    /// Reject only the implicit ground. Every venue prism, triangle and
    /// authored material volume still participates in the same query.
    /// Cuts and caves only remove earth. A mod can supply arbitrary heights.
    fn above_ground(&self, start: V, end: V) -> bool {
        let low = start[1].min(end[1]) - super::RADIUS;
        if low <= 0. || super::nightworld::enabled() { return false; }
        let x = start[0].abs().max(end[0].abs());
        let z = start[2].abs().max(end[2].abs());
        super::regions::central_ceiling(x, z).is_some_and(|ceiling| {
            low > ceiling + super::drainage::maximum_uplift() + 0.05
        })
    }

    fn signed_distance(&self, point: V) -> f64 {
        let radius = length(point);
        if radius < 1. {
            return -super::RADIUS;
        }
        let normal = mul(point, 1. / radius);
        let height = super::tool_cut::height(normal, super::height(normal), &self.edits, true);
        // Caves and excavation only remove land. This point is already in
        // open air; the acoustic crossing search needs only its sign here.
        let clearance = radius - super::RADIUS - height;
        if clearance > 0.05 { return clearance; }
        self.underground
            .as_ref()
            .map_or(radius - super::RADIUS - height, |field| {
                field.distance(point, height)
            })
    }
    fn crossing(&self, start: V, direction: V, mut a: f64, mut b: f64, inside: bool) -> f64 {
        for _ in 0..24 {
            let midpoint = (a + b) * 0.5;
            if (self.signed_distance(add(start, mul(direction, midpoint))) <= 0.) == inside {
                a = midpoint;
            } else {
                b = midpoint;
            }
        }
        (a + b) * 0.5
    }
    /// Return measured solid intervals along the finite segment. Crossing
    /// search uses 5 cm samples and 24 bisections; sub-sample tangencies remain
    /// a documented resolution limit, not a claim of exact analytic roots.
    pub(crate) fn intervals(&self, start: V, end: V) -> Result<Vec<[f64; 2]>, String> {
        let delta = sub(end, start);
        let distance = length(delta);
        if !distance.is_finite()
            || distance > 512.
            || [start, end].iter().flatten().any(|n| !n.is_finite())
        {
            return Err("material query requires a finite segment of at most 512 metres".into());
        }
        if distance < 1e-9 {
            return Ok(Vec::new());
        }
        let direction = mul(delta, 1. / distance);
        let mut intervals = Vec::new();
        if !self.above_ground(start, end) {
            self.ground_intervals(start, direction, distance, &mut intervals);
        }
        intervals.extend(self.volumes.intervals(start, direction, distance));
        if let Some(venue)=&self.venue {intervals.extend(venue.solid_intervals(start,end));}
        Ok(volumes::union(intervals))
    }
    fn ground_intervals(&self, start: V, direction: V, distance: f64, intervals: &mut Vec<[f64; 2]>) {
        let (steps, sample) = ground_grid(distance);
        let mut inside = self.signed_distance(start) <= 0.;
        let mut begin = 0.;
        let mut previous = 0.;
        // Skip only whole blocks proven to be in air, preserving sample
        // positions and crossing brackets everywhere else. This matters
        // for bounce points near the ground looking back at a distant PA.
        let bounded = distance > 12. && !super::nightworld::enabled();
        let mut i = 1;
        while i <= steps {
            if bounded && !inside && (i-1) % 64 == 0 {
                let last = (i+63).min(steps);
                let along = sample(last);
                let a = add(start,mul(direction,previous));
                let b = add(start,mul(direction,along));
                if super::regions::plains_ceiling(a,b).is_some_and(|h| {
                    a[1].min(b[1])-super::RADIUS > h + super::drainage::maximum_uplift() + 0.05
                }) {
                    previous = along;
                    i = last+1;
                    continue;
                }
            }
            let along = sample(i);
            let next = self.signed_distance(add(start, mul(direction, along))) <= 0.;
            if inside != next {
                let boundary = self.crossing(start, direction, previous, along, inside);
                if inside {
                    intervals.push([begin, boundary]);
                } else {
                    begin = boundary;
                }
                inside = next;
            }
            previous = along;
            i += 1;
        }
        if inside {
            intervals.push([begin, distance]);
        }
    }
    fn scene_barriers(&self, start: V, d: V, distance: f64) -> geometry::Barriers {
        let mut barriers = geometry::Barriers::default();
        for venue in self.venue.iter().chain(&self.source_venue) {
            venue.barriers(start,d,distance,&mut barriers);
        }
        self.surfaces.barriers(start,d,distance,&mut barriers);
        self.volumes.barriers(start,d,distance,&mut barriers);
        barriers
    }
    fn terrain_trace(&self, start: V, direction: V, distance: f64) -> Option<Hit> {
        self.terrain_trace_bounded(start, direction, distance, distance)
    }
    fn terrain_trace_bounded(&self, start: V, direction: V, distance: f64, nearest: f64) -> Option<Hit> {
        if !distance.is_finite() || !(0.0..=512.).contains(&distance) {
            return None;
        }
        let direction = unit(direction);
        if length(direction) < 0.5 || self.above_ground(start, add(start, mul(direction, distance))) {
            return None;
        }
        let steps = (distance / 0.05).ceil().max(1.) as usize;
        let mut inside = self.signed_distance(start) <= 0.;
        let mut previous = 0.;
        for i in 1..=steps {
            // Use the ORIGINAL sample grid and bisection bracket. Shortening
            // distance would shift samples and could miss narrow crossings.
            // Evaluate one point beyond the nearer hit to close that bracket.
            if previous > nearest { break; }
            let along = distance * i as f64 / steps as f64;
            let next = self.signed_distance(add(start, mul(direction, along))) <= 0.;
            if inside != next {
                let distance = self.crossing(start, direction, previous, along, inside);
                let position = add(start, mul(direction, distance));
                let gradient = std::array::from_fn(|axis| {
                    let mut a = position;
                    let mut b = position;
                    a[axis] += 0.01;
                    b[axis] -= 0.01;
                    self.signed_distance(a) - self.signed_distance(b)
                });
                return Some(Hit {
                    position,
                    normal: unit(gradient),
                    distance,
                });
            }
            inside = next;
            previous = along;
        }
        None
    }
}
impl Geometry for Surface {
    fn openings(&self) -> &[V] {
        self.source_venue.as_ref().or(self.venue.as_ref()).map_or(&[], |s| s.openings())
    }

    fn clear_connection(&self, start: V, end: V) -> bool {
        let delta = sub(end,start);
        let distance = length(delta);
        if distance < 1e-6 { return true; }
        let d = unit(delta);
        if !self.scene_barriers(start,d,distance).is_empty() { return false; }
        if self.above_ground(start,end) { return true; }
        let mut ground = Vec::new();
        self.ground_intervals(start,d,distance,&mut ground);
        ground.is_empty()
    }

    fn connection(&self, start: V, end: V) -> geometry::Connection {
        let delta = sub(end,start);
        let distance = length(delta);
        if distance < 1e-6 { return geometry::Connection::CLEAR; }
        let d = unit(delta);
        let mut barriers = self.scene_barriers(start,d,distance);
        if !self.above_ground(start,end) {
            let mut ground = Vec::new();
            self.ground_intervals(start,d,distance,&mut ground);
            for [a,b] in ground { barriers.solid(a,b,reflections::Material::Hard); }
        }
        barriers.connection(start,d)
    }

    fn reflection_patches(&self) -> Vec<crate::audio::reflections::Patch> {
        // Only represented finite surfaces have image sources. Implicit ground,
        // cave walls and moving material retain occlusion, but do not acquire
        // invented flat reflecting planes or guessed surface identities here.
        let mut patches=self.surfaces.reflection_patches();
        if let Some(venue)=&self.venue {patches.extend(venue.reflection_patches());}
        patches
    }

    fn revision(&self) -> u64 {
        self.revision
    }
    fn clear_ray(&self, start: V, direction: V, distance: f64) -> bool {
        // Check the theatre first. A blocked echo or edge leg needs no
        // further 5 cm ground samples to identify a nearer obstruction.
        let d = unit(direction);
        self.venue.as_ref().is_none_or(|v| v.clear_ray(start, d, distance))
            && self.surfaces.clear_ray(start, d, distance)
            && self.volumes.trace(start, d, distance).is_none()
            && self.terrain_trace(start, direction, distance).is_none()
    }
    fn trace(&self, start: V, direction: V, distance: f64) -> Option<Hit> {
        let original_direction = direction;
        let direction = unit(direction);
        let surface = self.surfaces.trace(start, direction, distance);
        let material = self.volumes.trace(start, direction, distance);
        let surface = match (surface, material) {
            (Some(a), Some(b)) => Some(if a.distance < b.distance { a } else { b }),
            (a, b) => a.or(b),
        };
        let venue=self.venue.as_ref().and_then(|v|v.trace(start,direction,distance));
        let nearest = [surface, venue].into_iter().flatten()
            .map(|hit| hit.distance).fold(distance, f64::min);
        let terrain = self.terrain_trace_bounded(start, original_direction, distance, nearest);
        [terrain, surface, venue]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }
    fn wall_distance(&self, start: V, end: V, max_distance: f64) -> f64 {
        let delta = sub(end, start);
        let distance = length(delta);
        let end = if distance > max_distance {
            add(start, mul(unit(delta), max_distance))
        } else {
            end
        };
        self.intervals(start, end)
            .map(|rows| rows.iter().map(|r| r[1] - r[0]).sum())
            .unwrap_or(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn surface(edits: Value) -> Surface {
        Surface::parse(&json!({"revision":1,"origin":[0.,super::super::RADIUS,0.],"terrain":{"edits":edits},"triangles":[],"solids":[]})).unwrap()
    }
    #[test]
    fn ground_bound_keeps_venue_and_falls_back_at_earth_and_outside_plains() {
        let r = super::super::RADIUS;
        let origin = [0., r + 8., 0.];
        let s = Surface::parse(&json!({
            "revision":1,"origin":origin,"terrain":{"edits":[]},"triangles":[],"solids":[],
            "venue":{"revision":1,"origin":origin,"triangles":[],"solids":[{"min":[-1.,-1.,-1.],"max":[1.,1.,1.]}]}
        })).unwrap();
        let a = add(origin, [-24.,0.,0.]);
        let b = add(origin, [24.,0.,0.]);
        assert!(s.above_ground(a,b));
        assert_eq!(s.wall_distance(a,b,64.),2.);
        assert_eq!(s.trace(a,[1.,0.,0.],48.).unwrap().distance,23.);
        assert!(!s.above_ground(a,[0.,r,0.]));
        assert!(!s.above_ground(a,add(origin,[520.,0.,0.])));
        for x in -16..=16 {
            for z in -16..=16 {
                let x = x as f64 * 32.;
                let z = z as f64 * 32.;
                let top = super::super::regions::central_ceiling(x.abs(), z.abs()).unwrap()
                    + super::super::drainage::maximum_uplift() + 0.051;
                let point = [x, r + top, z];
                assert!(s.above_ground(point,point));
                assert!(s.signed_distance(point) > 0.05);
            }
        }
    }

    #[test]
    fn regional_listener_keeps_distant_source_enclosure() {
        let r = super::super::RADIUS;
        let listener = [0.,r+8.,-2000.];
        let source = [0.,r+8.,0.];
        let s = Surface::parse(&json!({
            "revision":1, "origin":listener, "terrain":{"edits":[]}, "triangles":[], "solids":[],
            "venue":{"revision":2,"origin":listener,"triangles":[],"solids":[],
                "source_venue":{"revision":3,"origin":source,"triangles":[],
                    "solids":[{"min":[-4.,-4.,-76.],"max":[4.,4.,-75.5],"material":"stone"}]}}
        })).unwrap();
        let path = s.connection(listener,source);
        assert_eq!(path.obstruction.unwrap(), [0.,r+8.,-76.]);
        assert!(!s.clear_connection(listener,source));
        assert!(path.bands[0] > path.bands[1] && path.bands[1] < 0.002);
        let bypass = add(source, [16.,0.,0.]);
        assert!(s.clear_connection(listener,bypass));
        assert_eq!(s.connection(listener,bypass).bands, [1.;3]);
    }

    #[test]
    fn distant_links_match_the_full_ground_scan() {
        let s = surface(json!([]));
        let r = super::super::RADIUS;
        for (start, end) in [
            ([0.,r+1.6,-800.], [16.,r+8.,47.]),
            ([-975.,r-1.,-87.], [8.,r+7.,25.]),
            ([-125.,r+0.1,0.], [130.,r+0.1,0.]),
            ([0.,r+1.,775.], [0.,r-0.2,0.]),
            ([0.,r+3.,-1100.], [0.,r+6.,42.]),
        ] {
            let d = unit(sub(end,start));
            let n = length(sub(end,start));
            let mut cuts = Vec::new();
            s.ground_intervals(start,d,n,&mut cuts);
            let (steps, sample) = ground_grid(n);
            for i in 0..=steps {
                let t = sample(i);
                let inside = s.signed_distance(add(start,mul(d,t))) <= 0.;
                assert_eq!(inside,cuts.iter().any(|&[a,b]| a<=t && t<=b),"{start:?} {t}");
            }
        }
    }

    #[test]
    fn continuous_terrain_supplies_hit_and_measured_solid_interval() {
        let s = surface(json!([]));
        let r = super::super::RADIUS;
        let hit = s.trace([0., r + 2., 0.], [0., -1., 0.], 4.).unwrap();
        assert!((hit.distance - 2.).abs() < 1e-6);
        assert!(hit.normal[1] > 0.99);
        assert!((s.wall_distance([0., r + 2., 0.], [0., r - 2., 0.], 4.) - 2.).abs() < 1e-6);
    }
    #[test]
    fn accepted_excavation_changes_hit_and_thickness_without_a_box() {
        let s = surface(json!([{"normal":[0.,1.,0.],"radius":2.,"depth":0.8}]));
        let r = super::super::RADIUS;
        let hit = s.trace([0., r + 2., 0.], [0., -1., 0.], 4.).unwrap();
        assert!((hit.distance - 2.8).abs() < 1e-6);
        assert!((s.wall_distance([0., r + 2., 0.], [0., r - 2., 0.], 4.) - 1.2).abs() < 1e-6);
    }
    #[test]
    fn bounded_terrain_trace_matches_full_grid_near_venue_and_excavation() {
        let venue = crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let r = super::super::RADIUS;
        let origin = [0.,r+0.5,0.];
        for edits in [json!([]),json!([{"normal":[0.,1.,0.],"radius":2.,"depth":0.8}])] {
            let s = Surface::parse(&json!({"revision":1,"origin":origin,"terrain":{"edits":edits},"triangles":[],"solids":[],"venue":venue.geometry_snapshot(origin)})).unwrap();
            for start in [[0.,r+2.,0.],[0.,r+8.,-52.],[0.,r+30.,-90.],[90.,r+3.,0.]] {
                for i in 0..40 {
                    let z = 1.-2.*(i as f64+0.5)/40.;
                    let angle = i as f64*2.39996323;
                    let d = [(1.-z*z).sqrt()*angle.cos(),z,(1.-z*z).sqrt()*angle.sin()];
                    for distance in [3.013,128.] {
                        let terrain=s.terrain_trace(start,d,distance);
                        let surfaces=s.surfaces.trace(start,unit(d),distance);
                        let material=s.volumes.trace(start,unit(d),distance);
                        let surface=match(surfaces,material){(Some(a),Some(b))=>Some(if a.distance<b.distance{a}else{b}),(a,b)=>a.or(b)};
                        let venue=s.venue.as_ref().and_then(|v|v.trace(start,unit(d),distance));
                        let reference=[terrain,surface,venue].into_iter().flatten().min_by(|a,b|a.distance.total_cmp(&b.distance));
                        let bits=|h:Option<Hit>|h.map(|h|(h.distance.to_bits(),h.position.map(f64::to_bits),h.normal.map(f64::to_bits)));
                        assert_eq!(bits(s.trace(start,d,distance)),bits(reference),"{start:?} {d:?} {distance}");
                    }
                }
            }
        }
        // The last sample bracket still crosses the nearest-hit bound.
        let s=surface(json!([]));
        for nearest in [0.,1.99999,2.,2.00001,4.] {
            let h=s.terrain_trace_bounded([0.,r+2.,0.],[0.,-1.,0.],4.013,nearest);
            if nearest>=2. {assert!((h.unwrap().distance-2.).abs()<1e-6);}
        }
    }

}
