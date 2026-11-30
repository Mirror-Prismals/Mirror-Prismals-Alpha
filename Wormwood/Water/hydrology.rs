//! Real continuous terrain/soil/trough triangle queries. This module neither
//! samples old terrain code nor acquires the soil-owned native OGC context.
use super::{
    math::*,
    types::{Snapshot, Triangle},
};
#[derive(Default, Clone)]
pub(crate) struct State {
    pub snapshot: Option<Snapshot>,
    pub bodies: super::bodies::State,
    pub material_domains: Vec<crate::terrain::material_domain::Domain>,
    pub triangles: Vec<Triangle>,
    pub revision: u64,
    pub slide_revision: u64,
    pub(crate) surface_cache: Option<([u64;3], super::math::Frame, super::surface_mesh::Mesh)>,
    pub(crate) surface_samples: Option<super::surface_mesh::SurfaceSamples>,
    bins: std::collections::HashMap<[i32; 3], Vec<usize>>,
    // Bounds cover populated buckets only. Large triangles remain in their
    // independent list and participate even outside these bounds.
    bin_bounds: Option<([i32; 3], [i32; 3])>,
    large: Vec<usize>,
    index_origin: V,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub fraction: f64,
    pub point: V,
    pub normal: V,
}
pub(crate) fn closest(p: V, t: [V; 3]) -> V {
    let [a, b, c] = t;
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0. && d2 <= 0. {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0. && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return add(a, mul(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0. && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return add(a, mul(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && (d4 - d3) >= 0. && (d5 - d6) >= 0. {
        return add(b, mul(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let inv = 1. / (va + vb + vc);
    add(a, add(mul(ab, vb * inv), mul(ac, vc * inv)))
}
impl State {
    pub(crate) fn free_surface_visible(&mut self,focus:V,forward:V,mean:f64,wave:&super::ocean::State,view:Option<&super::visibility::View>)->(Frame,super::surface_mesh::Mesh){
        if view.is_none(){return self.free_surface(focus,forward,mean,wave);}
        if !static_cache_enabled(){return super::surface_mesh::free_surfaces_visible(focus,forward,&self.bodies,mean,wave,self,view);}
        // Only local samples are retained. Cull the current view and rebuild
        // distant ocean waves, authored flumes, parcels and masks every time.
        // Northern inland drainage is ocean-disconnected; 500 m conservatively
        // encloses the +/-240 m grid. Other oceans always use fresh samples.
        let inland=self.bodies.generated && unit(focus)[1]>0.951
            && crate::terrain::regions::ocean_distance(unit(focus)) < -500.;
        if self.bodies.ocean && !inland {
            return super::surface_mesh::free_surfaces_visible(focus,forward,&self.bodies,mean,wave,self,view);
        }
        let mut samples=self.surface_samples.take();
        let result=super::surface_mesh::free_surfaces_cached(focus,forward,&self.bodies,mean,wave,self,view,&mut samples);
        self.surface_samples=samples;
        result
    }

    pub(crate) fn free_surface(&mut self,focus:V,forward:V,mean:f64,wave:&super::ocean::State)->(Frame,super::surface_mesh::Mesh){
        // The extractor's forward parameter is deliberately unused; a camera
        // turn cannot change a world-centred river/lake mesh.
        let key=focus.map(f64::to_bits);
        // A high inland observer can see seas beyond the old 16 km apron.
        // Cache whole surfaces only when the altitude-aware apron cannot reach
        // any ocean; otherwise its detailed waves must remain live.
        let inland=self.bodies.generated && !super::horizon::can_reach_ocean(focus,mean);
        let static_surface=!self.bodies.ocean || inland;
        if static_surface {
            if let Some((old,frame,mesh))=&self.surface_cache {
                if *old==key{return (*frame,mesh.clone());}
            }
        }
        let (frame,mesh)=super::surface_mesh::free_surfaces(focus,forward,&self.bodies,mean,wave,self);
        if static_surface {self.surface_cache=Some((key,frame,mesh.clone()));}
        (frame,mesh)
    }
    pub fn update(&mut self, snapshot: Snapshot, slide: &super::slides::Mesh, slide_revision: u64) {
        self.surface_cache=None;
        self.surface_samples=None;
        let mut triangles:Vec<_> = snapshot
            .triangles
            .iter()
            .map(|t| {
                Triangle::new(t.map(|i| {
                    add(
                        snapshot.origin,
                        snapshot.vertices[i as usize].map(f64::from),
                    )
                }))
            })
            .collect();
        triangles.extend(
            slide
                .triangles
                .iter()
                .map(|t| Triangle::new(t.map(|i| slide.vertices[i as usize].position))),
        );
        // Terrain is the stable prefix; moving material and slides follow it.
        // Keep its spatial memberships until an actual triangle/origin changes.
        let unchanged=if self.index_origin==snapshot.origin {
            self.triangles.iter().zip(&triangles).take_while(|(a,b)|a.p==b.p).count()
        } else {0};
        self.triangles=triangles;
        self.index_origin = snapshot.origin;
        if unchanged==0 {
            // Preserve bucket allocations across moving collision patches.
            // The local metre-space bin keys mostly repeat after origin shifts.
            for ids in self.bins.values_mut(){ids.clear();}self.large.clear();
        }
        else {
            for ids in self.bins.values_mut(){let keep=ids.partition_point(|&i|i<unchanged);ids.truncate(keep);}
            self.large.retain(|&i|i<unchanged);
        }
        for (i, t) in self.triangles.iter().enumerate().skip(unchanged) {
            let low = self.bin(t.min);
            let high = self.bin(t.max);
            let volume: i64 = (0..3)
                .map(|j| high[j] as i64 - low[j] as i64 + 1)
                .fold(1i64, |a, b| a.saturating_mul(b));
            if volume > 4096 {
                self.large.push(i);
                continue;
            }
            for z in low[2]..=high[2] {
                for y in low[1]..=high[1] {
                    for x in low[0]..=high[0] {
                        self.bins.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
        // Remove unused keys only after refill, so overlapping empty buckets
        // can reuse their existing storage without retaining obsolete regions.
        let mut bounds: Option<([i32; 3], [i32; 3])> = None;
        self.bins.retain(|key,ids| {
            if ids.is_empty() { return false; }
            if let Some((low, high)) = &mut bounds {
                for i in 0..3 {
                    low[i] = low[i].min(key[i]);
                    high[i] = high[i].max(key[i]);
                }
            } else {
                bounds = Some((*key, *key));
            }
            true
        });
        self.bin_bounds = bounds;
        self.revision = snapshot.revision;
        self.slide_revision = slide_revision;
        self.snapshot = Some(snapshot);
    }
    fn bin(&self, p: V) -> [i32; 3] {
        std::array::from_fn(|i| ((p[i] - self.index_origin[i]) / 2.).floor() as i32)
    }
    fn candidates(&self, low: V, high: V) -> Vec<usize> {
        self.candidates_with_bounds(low, high, bin_bounds_enabled())
    }
    fn candidates_with_bounds(&self, low: V, high: V, bounded: bool) -> Vec<usize> {
        let mut low = self.bin(low);
        let mut high = self.bin(high);
        let volume: i64 = (0..3)
            .map(|i| high[i] as i64 - low[i] as i64 + 1)
            .fold(1i64, |a, b| a.saturating_mul(b));
        if volume > 16384 {
            return (0..self.triangles.len()).collect();
        }
        let mut indices = self.large.clone();
        if bounded {
            // Preserve the original wide-query fallback above, candidate
            // ordering below, and all large triangles. Only omit lookups for
            // buckets proven empty when this index was last updated.
            if let Some((occupied_low, occupied_high)) = self.bin_bounds {
                for i in 0..3 {
                    low[i] = low[i].max(occupied_low[i]);
                    high[i] = high[i].min(occupied_high[i]);
                }
            } else {
                low = [1; 3];
                high = [0; 3];
            }
        }
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                for x in low[0]..=high[0] {
                    if let Some(rows) = self.bins.get(&[x, y, z]) {
                        indices.extend(rows);
                    }
                }
            }
        }
        indices.sort_unstable();
        indices.dedup();
        indices
    }
    pub fn covered(&self, p: V, r: f64) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.contains(p, r))
    }
    pub fn sweep(&self, start: V, end: V, radius: f64) -> Option<Hit> {
        let motion = sub(end, start);
        let speed = len(motion);
        let mut result: Option<Hit> = None;
        let low: V = std::array::from_fn(|i| start[i].min(end[i]) - radius);
        let high: V = std::array::from_fn(|i| start[i].max(end[i]) + radius);
        for i in self.candidates(low, high) {
            let tri = &self.triangles[i];
            if (0..3).any(|i| tri.max[i] < low[i] || tri.min[i] > high[i]) {
                continue;
            }
            let mut t = 0.;
            for _ in 0..48 {
                if t > 1. || result.is_some_and(|h| t > h.fraction) {
                    break;
                }
                let p = add(start, mul(motion, t));
                let q = closest(p, tri.p);
                let delta = sub(p, q);
                let distance = len(delta);
                let n = safe_unit(
                    delta,
                    safe_unit(
                        cross(sub(tri.p[1], tri.p[0]), sub(tri.p[2], tri.p[0])),
                        unit(p),
                    ),
                );
                if distance <= radius + 1e-7 {
                    // Existing support permits tangential/retreat motion. Other
                    // triangles still participate, including the trough walls.
                    if distance >= radius - 1e-6 && dot(motion, n) >= -1e-9 {
                        break;
                    }
                    result = Some(Hit {
                        fraction: t,
                        point: add(q, mul(n, radius + 1e-6)),
                        normal: n,
                    });
                    break;
                }
                if speed < 1e-12 {
                    break;
                }
                t += ((distance - radius) / speed).max(1e-8);
            }
        }
        result
    }
    /// First actual triangle hit along a finite ray; usable under overhangs.
    pub fn ray(&self, start: V, direction: V, distance: f64) -> Option<Hit> {
        self.ray_with_bounds(start, direction, distance, bin_bounds_enabled())
    }
    fn ray_with_bounds(&self, start: V, direction: V, distance: f64, bounded: bool) -> Option<Hit> {
        let direction = unit(direction);
        let mut best = distance;
        let mut hit = None;
        let end = add(start, mul(direction, distance));
        let low = std::array::from_fn(|i| start[i].min(end[i]));
        let high = std::array::from_fn(|i| start[i].max(end[i]));
        for i in self.candidates_with_bounds(low, high, bounded) {
            let t = &self.triangles[i];
            let [a, b, c] = t.p;
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let h = cross(direction, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = sub(start, a);
            let u = dot(s, h) / det;
            if !(0.0..=1.).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = dot(direction, q) / det;
            if v < 0. || u + v > 1. {
                continue;
            }
            let d = dot(e2, q) / det;
            if d < 0. || d > best {
                continue;
            }
            best = d;
            let mut normal = unit(cross(e1, e2));
            if dot(normal, direction) > 0. {
                normal = mul(normal, -1.);
            }
            hit = Some(Hit {
                fraction: d / distance,
                point: add(start, mul(direction, d)),
                normal,
            });
        }
        hit
    }
}
fn bin_bounds_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("WORMWOOD_WATER_BIN_BOUNDS").as_deref() != Ok("0"))
}
pub(crate) fn static_cache_enabled()->bool {
    static ENABLED:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *ENABLED.get_or_init(||std::env::var("WORMWOOD_WATER_STATIC_CACHE").as_deref()!=Ok("0"))
}

#[cfg(test)]
mod occupied_bin_tests {
    use super::*;

    fn snapshot(origin: V, faces: &[[[f32; 3]; 3]], revision: u64) -> Snapshot {
        Snapshot {
            origin,
            vertices: faces.iter().flatten().copied().collect(),
            triangles: (0..faces.len()).map(|i| [i as u32 * 3, i as u32 * 3 + 1, i as u32 * 3 + 2]).collect(),
            revision,
            min: [-1000.; 3],
            max: [1000.; 3],
        }
    }

    fn assert_candidates(state: &State, low: V, high: V) {
        let actual = state.candidates_with_bounds(low, high, true);
        assert_eq!(actual, state.candidates_with_bounds(low, high, false), "query {low:?}..{high:?}");
        assert!(actual.windows(2).all(|v| v[0] < v[1]));
    }

    fn hit_bits(hit: Option<Hit>) -> Option<([u64; 3], [u64; 3], u64)> {
        hit.map(|h| (h.point.map(f64::to_bits), h.normal.map(f64::to_bits), h.fraction.to_bits()))
    }

    #[test]
    fn occupied_bins_preserve_order_for_outside_tangent_negative_and_wide_queries() {
        let origin = [8., crate::terrain::RADIUS, -6.];
        let faces = [
            [[-6., 0., -6.], [0., 0., -6.], [-6., 0., 0.]],
            [[0., 0., -6.], [0., 0., 0.], [-6., 0., 0.]],
            [[2., -2., 2.], [8., -2., 2.], [2., -2., 8.]],
            [[-400., -4., -400.], [400., -4., -400.], [-400., -4., 400.]],
        ];
        let mut state = State::default();
        state.update(snapshot(origin, &faces, 1), &Default::default(), 0);
        assert_eq!(state.large, vec![3]);
        assert_eq!(state.bin_bounds, Some(([-3, -1, -3], [4, 0, 4])));
        for (low, high) in [
            ([-6., 0., -6.], [-6., 0., -6.]),
            ([-6.0001, -128., -6.0001], [-6., 8., -6.]),
            ([-2., -128., -2.], [-2., 8., -2.]),
            ([2., -2., 2.], [2., -2., 2.]),
            ([50., -128., 50.], [50., 8., 50.]),
            ([-50., -128., -50.], [-50., 8., -50.]),
            ([-500.; 3], [500.; 3]),
        ] {
            assert_candidates(&state, add(origin, low), add(origin, high));
        }
        for i in 0..257 {
            let x = ((i * 73) % 503) as f64 / 8. - 30.;
            let z = ((i * 137) % 509) as f64 / 8. - 30.;
            assert_candidates(&state, add(origin, [x, -128., z]), add(origin, [x + 1., 8., z + 1.]));
            let start = add(origin, [x, 8., z]);
            for direction in [[0., -1., 0.], [0.125, -1., -0.25]] {
                assert_eq!(hit_bits(state.ray_with_bounds(start, direction, 128., true)),
                           hit_bits(state.ray_with_bounds(start, direction, 128., false)));
            }
        }
    }

    #[test]
    fn occupied_bins_refresh_after_tail_removal_rebase_empty_and_large_only_updates() {
        let first = [[-6., 0., -6.], [0., 0., -6.], [-6., 0., 0.]];
        let second = [[20., 4., 20.], [26., 4., 20.], [20., 4., 26.]];
        let large = [[-400., 0., -400.], [400., 0., -400.], [-400., 0., 400.]];
        let mut state = State::default();
        for (revision, origin, faces) in [
            (1, [0.; 3], vec![first, second]),
            (2, [0.; 3], vec![first]),
            (3, [4., 100., -8.], vec![first]),
            (4, [4., 100., -8.], vec![]),
            (5, [4., 100., -8.], vec![large]),
        ] {
            state.update(snapshot(origin, &faces, revision), &Default::default(), 0);
            let start = add(origin, [-4., 4., -4.]);
            let low = add(origin, [-4., -124., -4.]);
            assert_candidates(&state, low, start);
            assert_candidates(&state, add(origin, [50., -100., 50.]), add(origin, [50., 20., 50.]));
            assert_eq!(hit_bits(state.ray_with_bounds(start, [0., -1., 0.], 128., true)),
                       hit_bits(state.ray_with_bounds(start, [0., -1., 0.], 128., false)));
            if revision == 2 || revision == 3 {
                assert_eq!(state.bin_bounds, Some(([-3, 0, -3], [0, 0, 0])));
            }
            if revision >= 4 { assert!(state.bin_bounds.is_none()); }
            if revision == 5 { assert_eq!(state.candidates_with_bounds(low, start, true), vec![0]); }
        }
    }

    #[test]
    #[ignore = "explicit release repeated-bed-ray benchmark; no native FPS is inferred"]
    fn occupied_bin_bed_ray_benchmark() {
        use std::{hint::black_box, time::Instant};
        let mut faces = Vec::new();
        for z in -24..24 {
            for x in -24..24 {
                let vertex = |x: i32, z: i32| [x as f32 * 3., (x + z) as f32 * 0.03, z as f32 * 3.];
                let [a, b, c, d] = [vertex(x, z), vertex(x + 1, z), vertex(x + 1, z + 1), vertex(x, z + 1)];
                faces.extend([[a, b, c], [a, c, d]]);
            }
        }
        let origin = [0., crate::terrain::RADIUS, 0.];
        let mut state = State::default();
        state.update(snapshot(origin, &faces, 1), &Default::default(), 0);
        let starts: Vec<_> = (0..4096).map(|i| {
            add(origin, [((i * 73) % 4093) as f64 / 24. - 85., 8., ((i * 137) % 4091) as f64 / 24. - 85.])
        }).collect();
        for &start in &starts {
            assert_eq!(hit_bits(state.ray_with_bounds(start, [0., -1., 0.], 128., true)),
                       hit_bits(state.ray_with_bounds(start, [0., -1., 0.], 128., false)));
        }
        let mut elapsed = [Vec::new(), Vec::new()];
        for round in 0..8 {
            for variant in if round % 2 == 0 { [0, 1] } else { [1, 0] } {
                let started = Instant::now();
                for &start in &starts {
                    black_box(state.ray_with_bounds(black_box(start), [0., -1., 0.], 128., variant == 1));
                }
                elapsed[variant].push(started.elapsed().as_secs_f64() * 1000.);
            }
        }
        for values in &mut elapsed { values.sort_by(f64::total_cmp); }
        let median = |v: &[f64]| (v[3] + v[4]) * 0.5;
        eprintln!("water bed rays: rays={} triangles={} reference_median_ms={:.4} bounded_median_ms={:.4} ratio={:.3}",
                  starts.len(), faces.len(), median(&elapsed[0]), median(&elapsed[1]), median(&elapsed[0]) / median(&elapsed[1]));
    }
}

#[cfg(test)]mod free_surface_cache_tests {
 use super::*;
 fn river_state()->State {
  let r=crate::terrain::RADIUS;
  let mut state=State::default();
  state.update(Snapshot{origin:[0.,r,0.],vertices:vec![[-250.,0.,-250.],[250.,0.,-250.],[250.,0.,250.],[-250.,0.,250.]],
   triangles:vec![[0,1,2],[0,2,3]],revision:1,min:[-250.,-5.,-250.],max:[250.,5.,250.]},&super::super::slides::Mesh::default(),0);
  state.bodies.rivers.push(super::super::bodies::River{id:1,points:vec![[-200.,r+1.,-20.],[200.,r+1.,-20.]],width:10.});
  state
 }
 fn camera(focus:V,turned:bool)->super::super::visibility::View {
  super::super::visibility::View::parse(&serde_json::json!({"position":focus,"right":if turned{[0.,0.,1.]}else{[1.,0.,0.]},
   "up":[0.,1.,0.],"forward":if turned{[1.,0.,0.]}else{[0.,0.,-1.]},"aspect":1.6})).unwrap()
 }
 #[test]fn visible_cache_matches_fresh_geometry_and_keeps_authored_sheets_live(){
  let mut state=river_state();let focus=[0.,crate::terrain::RADIUS+5.,0.];let view=camera(focus,false);
  let mut wave=super::super::ocean::State::default();
  let first=state.free_surface_visible(focus,[0.,0.,-1.],0.,&wave,Some(&view)).1;
  assert!(!first.vertices.is_empty());
  let cached=state.surface_samples.as_ref().unwrap().points.as_ptr();
  // Neither ocean time nor tide can alter this non-ocean river.
  wave.time=8.;
  state.bodies.sheets.push([[0.,crate::terrain::RADIUS+1.,-18.],[1.,crate::terrain::RADIUS+1.,-18.],[0.,crate::terrain::RADIUS+1.,-19.]]);
  let got=state.free_surface_visible(focus,[0.,0.,-1.],2.,&wave,Some(&view)).1;
  let expected=super::super::surface_mesh::free_surfaces_visible(focus,[0.,0.,-1.],&state.bodies,2.,&wave,&state,Some(&view)).1;
  assert_eq!(got,expected);assert!(got.vertices.len()>first.vertices.len());
  assert_eq!(cached,state.surface_samples.as_ref().unwrap().points.as_ptr());
  state.bodies.sheets[0][0][1]+=0.25;
  let got=state.free_surface_visible(focus,[0.,0.,-1.],2.,&wave,Some(&view)).1;
  assert_eq!(got,super::super::surface_mesh::free_surfaces_visible(focus,[0.,0.,-1.],&state.bodies,2.,&wave,&state,Some(&view)).1);
 }
 #[test]fn visible_cache_tracks_pose_and_collision_changes_and_never_freezes_ocean(){
  let mut state=river_state();let wave=super::super::ocean::State::default();
  for (focus,turned) in [([0.,crate::terrain::RADIUS+5.,0.],false),([0.,crate::terrain::RADIUS+5.,0.],true),([0.25,crate::terrain::RADIUS+5.,0.],false)] {
   let view=camera(focus,turned);
   let got=state.free_surface_visible(focus,[0.,0.,-1.],0.,&wave,Some(&view)).1;
   assert_eq!(got,super::super::surface_mesh::free_surfaces_visible(focus,[0.,0.,-1.],&state.bodies,0.,&wave,&state,Some(&view)).1);
   assert_eq!(state.surface_samples.as_ref().unwrap().focus,focus.map(f64::to_bits));
  }
  let mut snapshot=state.snapshot.clone().unwrap();snapshot.revision+=1;
  for v in &mut snapshot.vertices{v[1]-=2.;}
  state.update(snapshot,&super::super::slides::Mesh::default(),0);
  assert!(state.surface_samples.is_none());
  state.bodies.rivers.clear();state.bodies.ocean=true;
  let focus=[0.,crate::terrain::RADIUS+5.,0.];let view=camera(focus,false);let mut wave=wave;
  let first=state.free_surface_visible(focus,[0.,0.,-1.],3.,&wave,Some(&view)).1;
  wave.time=2.;let second=state.free_surface_visible(focus,[0.,0.,-1.],3.,&wave,Some(&view)).1;
  assert_ne!(first,second);
  assert!(state.surface_samples.is_none());
  assert_eq!(second,super::super::surface_mesh::free_surfaces_visible(focus,[0.,0.,-1.],&state.bodies,3.,&wave,&state,Some(&view)).1);
 }
 #[test]fn inland_samples_are_reused_while_distant_ocean_and_visibility_stay_live(){
  let mut state=river_state();state.bodies.generated=true;state.bodies.ocean=true;
  let focus=[0.,crate::terrain::RADIUS+5.,0.];let mut wave=super::super::ocean::State::default();
  let view=camera(focus,false);
  let first=state.free_surface_visible(focus,[0.,0.,-1.],-3.5,&wave,Some(&view)).1;
  assert_eq!(first,super::super::surface_mesh::free_surfaces_visible(focus,[0.,0.,-1.],&state.bodies,-3.5,&wave,&state,Some(&view)).1);
  let cached=state.surface_samples.as_ref().unwrap().points.as_ptr();
  wave.time=2.;let view=camera(focus,true);
  let second=state.free_surface_visible(focus,[1.,0.,0.],-3.4,&wave,Some(&view)).1;
  assert_eq!(cached,state.surface_samples.as_ref().unwrap().points.as_ptr());
  assert_eq!(second,super::super::surface_mesh::free_surfaces_visible(focus,[1.,0.,0.],&state.bodies,-3.4,&wave,&state,Some(&view)).1);
  assert_ne!(first,second);
 }
 #[test]fn static_water_cache_matches_extractor_and_never_freezes_ocean_time(){
  let mut state=State::default();
  state.bodies=super::super::bodies::State::parse(&serde_json::json!({"ocean":false,"generated":true,"rivers":[],"sources":[]})).unwrap();
  let focus=[0.,crate::terrain::RADIUS+8.,-52.];let forward=[0.,0.,1.];let mut wave=super::super::ocean::State::default();
  let (_,expected)=super::super::surface_mesh::free_surfaces(focus,forward,&state.bodies,0.,&wave,&state);
  assert_eq!(state.free_surface(focus,forward,0.,&wave).1,expected);
  assert!(state.surface_cache.is_some());wave.time=10.;
  assert_eq!(state.free_surface(focus,forward,100.,&wave).1,expected);
  state.bodies.ocean=true;
  let (_,expected)=super::super::surface_mesh::free_surfaces(focus,forward,&state.bodies,2.,&wave,&state);
  assert_eq!(state.free_surface(focus,forward,2.,&wave).1,expected);
 }
}
