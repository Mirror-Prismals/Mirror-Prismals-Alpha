//! Bounded analytic canopy reception for terrain. Real vegetation shadow maps
//! remain separate. These projected crown volumes provide broad shade and sky
//! occlusion where the terrain's CPU presentation cannot sample a shadow map.
use super::{Site, State, math::*};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap};

const RANGE: f64 = 200.;
const LIMIT: usize = 256;
const CELL: f64 = 12.;
// Fallen leaves spread beyond the vertical crown projection. Store their
// continuous ground footprint separately from the sharp lighting envelopes.
const LITTER_CELL: f64 = 6.;
const LITTER_SIDE: usize = 73;
const LITTER_CENTER: i32 = (LITTER_SIDE / 2) as i32;
#[derive(Clone, Copy)]
struct Bounds {
    root: V,
    up: V,
    center: V,
    radius: f64,
    vertical: f64,
    height: f64,
    surviving: f64,
    tree_height: f64,
}
#[derive(Default)]
struct Cache {
    anchor: Option<[i64; 3]>,
    sites: Vec<Site>,
    bounds: HashMap<u64, (u64, Option<Bounds>)>,
}
impl Cache {
    fn bound(
        &mut self,
        id: u64,
        stamp: u64,
        build: impl FnOnce() -> Option<Bounds>,
    ) -> (Option<Bounds>, bool) {
        if let Some((old, bound)) = self.bounds.get(&id) {
            if *old == stamp {
                return (*bound, false);
            }
        }
        let bound = build();
        self.bounds.insert(id, (stamp, bound));
        (bound, true)
    }
}
thread_local! {static CACHE:RefCell<Cache>=RefCell::new(Cache::default());}

fn structure_stamp(state: &State, site: Site) -> u64 {
    // Per-plant content avoids rebuilding every static tree when a single
    // mechanically moving tree advances the global vegetation revision.
    let mut stamp = hash(site.profile as u64);
    if let Some(p) = state.plants.get(&site.id) {
        stamp = hash(stamp ^ p.age_years.to_bits() ^ p.generation ^ u64::from(p.alive));
        for id in &p.broken_branches {
            stamp = hash(stamp ^ u64::from(*id));
        }
    }
    for x in site.origin {
        stamp = hash(stamp ^ x.to_bits());
    }
    stamp
}
fn shape(tree: &super::Tree, profile: super::profiles::Profile) -> Option<Bounds> {
    let mut count = 0usize;
    let mut center = [0.; 3];
    // Rest bounds are cached. Wind translates the envelope cheaply each frame;
    // building detailed branches and scanning them is not render-tick work.
    for b in tree.branches.iter().filter(|b| b.order >= 2) {
        for p in [b.start, b.end] {
            center = add(center, tree.world(p));
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    center = mul(center, 1. / count as f64);
    let up = tree.site.normal;
    let (east, north) = basis(up);
    let mut rx = 0.0_f64;
    let mut ry = 0.0_f64;
    let mut rz = 0.0_f64;
    for b in tree.branches.iter().filter(|b| b.order >= 2) {
        for p in [b.start, b.end] {
            let d = sub(tree.world(p), center);
            rx = rx.max(dot(d, east).abs());
            ry = ry.max(dot(d, up).abs());
            rz = rz.max(dot(d, north).abs());
        }
    }
    let leaf_reach = (profile.leaf_length * 2. + tree.height * 0.045).min(1.8);
    let full = super::species::asset(profile)
        .map_or(18, |a| a.branches.iter().filter(|b| b.order >= 2).count())
        .max(1);
    Some(Bounds {
        root: tree.site.origin,
        up,
        center,
        radius: ((rx + rz) * 0.5 + leaf_reach).clamp(0.4, 22.),
        vertical: (ry + leaf_reach).clamp(0.5, 22.),
        height: dot(sub(center, tree.site.origin), up).max(0.2),
        surviving: ((count / 2) as f64 / full as f64).clamp(0., 1.),
        tree_height: tree.height,
    })
}

/// Structural bounds are cached by stable site and plant-content fingerprint.
/// The 24m anchor only refreshes site discovery; season and sun projection are
/// cheap scalar updates. Physical bodies (at most32) are sampled separately.
pub(crate) fn describe(state: &State, view: &Value) -> Value {
    let Ok(eye) = serde_json::from_value::<V>(view["position"].clone()) else {
        return Value::Null;
    };
    if !eye.iter().all(|v| v.is_finite()) || length(eye) < 1. {
        return Value::Null;
    }
    let up = unit(eye);
    let light = unit(crate::base_system::layer_four::atmosphere::Lighting::from_view(view).primary);
    let time = view["time"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(0.);
    let anchor = eye.map(|v| (v / 24.).floor() as i64);
    CACHE.with(|storage|{
        let mut cache=storage.borrow_mut();
        if cache.anchor!=Some(anchor) {
            cache.sites=super::sites_near(eye,248.,512);cache.anchor=Some(anchor);
            if cache.bounds.len()>1024 {
                let ids:std::collections::HashSet<_>=cache.sites.iter().map(|s|s.id).collect();
                cache.bounds.retain(|id,_|ids.contains(id));
            }
        }
        let mut sites:Vec<_>=cache.sites.iter().copied().filter(|s|length(sub(s.origin,eye))<RANGE).collect();
        sites.sort_by(|a,b|length(sub(a.origin,eye)).total_cmp(&length(sub(b.origin,eye))).then(a.id.cmp(&b.id)));
        // Do not ask State::tree for all static individuals to detect physical
        // motion: only the bounded existing body list needs pose reconstruction.
        let moving:HashMap<_,_>=state.mechanics.bodies.iter().filter(|b|b.rooted).map(|b|{
            let t=b.tree();(t.site.id,t)
        }).collect();
        let mut rows=Vec::with_capacity(LIMIT);let mut rebuilt=0usize;
        for site in sites.into_iter().take(LIMIT) {
            if state.materialized.contains(&site.id)||state.reserved(site)
                || state.plants.get(&site.id).is_some_and(|p|!p.alive) {continue;}
            let profile=super::profiles::profile(site.profile);
            let physical=moving.get(&site.id);
            let bound=if let Some(tree)=physical {shape(tree,profile)} else {
                let stamp=structure_stamp(state,site);
                let (bound,built)=cache.bound(site.id,stamp,||state.tree(site).and_then(|t|shape(&t,profile)));
                rebuilt+=usize::from(built);bound
            };
            let Some(b)=bound else{continue;};
            let cover=(super::season::Foliage::for_profile(view,site.id,profile).cover*b.surviving.sqrt()).clamp(0.,1.);
            // Bare winter crowns still define their accumulated litter footprint.
            let center=if physical.is_some(){b.center}else{
                // One world-coherent envelope offset, not full per-branch wind.
                add(b.center,mul(super::ground_cover::wind_velocity(b.root,time),b.tree_height*0.009))
            };
            let elevation=dot(light,b.up);let horizontal=sub(light,mul(b.up,elevation));
            let (east,_)=basis(b.up);
            let axis_u=if length(horizontal)>1e-6{unit(horizontal)}else{east};
            let axis_v=unit(cross(b.up,axis_u));let sun=elevation>0.08;
            let shadow_center=if sun{sub(center,mul(light,b.height/elevation))}else{b.root};
            let stretch=if sun{b.vertical*length(horizontal)/elevation}else{0.};
            rows.push(json!({"site":site.id,"root":b.root,"crown_center":center,"up":b.up,
                "shadow_center":shadow_center,"axis_u":axis_u,"axis_v":axis_v,
                "radius_u":(b.radius*b.radius+stretch*stretch).sqrt().min(96.),"radius_v":b.radius,
                "crown_radius":b.radius,"height":b.height,"cover":cover,"sun_shadow":sun}));
        }
        json!({"origin":eye,"up":up,"range_m":RANGE,"clearings":state.clearings,"trees":rows,"structural_rebuilds":rebuilt,
            "cached_bounds":cache.bounds.len(),"physical_bounds":moving.len(),"vegetation_revision":state.revision,
            "model":"cached analytic surviving-crown shade; separate from native shadow maps"})
    })
}

#[derive(Clone)]
struct Crown {
    root: V,
    shadow: V,
    up: V,
    u: V,
    v: V,
    ru: f64,
    rv: f64,
    radius: f64,
    height: f64,
    cover: f64,
    seed: u64,
    sun: bool,
}
// Resolve the persistent forest floor from the same 14 m sites as distant
// trees. Cache roots only during mesh preparation, never build branches here.
#[derive(Default)]
pub(crate) struct ForestFloor(HashMap<u64,Option<V>>);
impl ForestFloor {
    pub(crate) fn cover(&mut self, world: V) -> f64 {
        let n=unit(world);
        if !crate::terrain::regions::forest(n) {return 0.;}
        let axis=(0..3).max_by(|&a,&b| n[a].abs().total_cmp(&n[b].abs())).unwrap();
        let scale=crate::terrain::RADIUS/(14.*n[axis].abs());
        let x=(n[(axis+1)%3]*scale).floor() as i64;
        let z=(n[(axis+2)%3]*scale).floor() as i64;
        let mut bare=1.;
        for i in x-1..=x+1 {for j in z-1..=z+1 {
            let Some(id)=super::site_identity(axis,n[axis]<0.,i,j) else {continue};
            let Some(root)=*self.0.entry(id).or_insert_with(||super::site_by_id(id).map(|s|s.normal)) else {continue};
            let r=length(sub(root,n))*crate::terrain::RADIUS/14.;
            bare*=1.-0.97*(1.-smooth(0.32,1.,r));
        }}
        1.-bare
    }
}
pub(crate) struct Canopy {
    origin: V,
    east: V,
    north: V,
    range: f64,
    clearings: Vec<(V,f64)>,
    crowns: Vec<Crown>,
    sun_cells: HashMap<(i32, i32), Vec<usize>>,
    sky_cells: HashMap<(i32, i32), Vec<usize>>,
    litter: Vec<f64>,
    litter_phase: [f64;2],
}
impl Default for Canopy {
    fn default() -> Self {
        Self {
            origin: [0.; 3],
            east: [1., 0., 0.],
            north: [0., 0., 1.],
            range: RANGE,
            clearings: Vec::new(),
            crowns: vec![],
            sun_cells: HashMap::new(),
            sky_cells: HashMap::new(),
            litter: vec![0.; LITTER_SIDE * LITTER_SIDE],
            litter_phase: [0.;2],
        }
    }
}
fn vector(value: &Value) -> Option<V> {
    let v = serde_json::from_value::<V>(value.clone()).ok()?;
    v.iter().all(|x| x.is_finite()).then_some(v)
}
impl Canopy {
    /// Direct light, visible sky and persistent crown litter, sharing the
    /// spatial lookup. Leaf loss changes illumination but does not remove the
    /// forest floor deposited beneath a living crown.
    pub(crate) fn ground_light(&self, world: V, floor: f64) -> [f64;3] {
        let mut light=self.lighting(world);
        if floor==0. && light[2]==0. {return light;}
        // Blend before the limited set of detailed crowns runs out. Shadows
        // still use only the local canopy, even from a high aerial view.
        let blend=smooth(0.3*self.range,0.55*self.range,length(sub(world,self.origin)));
        let cleared=floor>0. && self.clearings.iter().any(|&(center,radius)| {
            let d=sub(world,center);
            let up=unit(world);
            length(sub(d,mul(up,dot(d,up))))<radius
        });
        let broad=if cleared {0.}else{floor};
        light[2]+=(broad-light[2])*blend;
        light
    }
    pub(crate) fn lighting(&self, world: V) -> [f64; 3] {
        if !world.iter().all(|x| x.is_finite()) || length(sub(world,self.origin))>self.range {
            return [1.,1.,0.];
        }
        let cell=self.cell(world);
        let mut light=1.;
        if let Some(candidates)=self.sun_cells.get(&cell) {
            for &i in candidates {
                let c=&self.crowns[i];
                if dot(sub(world,c.root),c.up)>c.height+3. {continue;}
                let d=sub(world,c.shadow);
                let x=dot(d,c.u)/c.ru;let y=dot(d,c.v)/c.rv;
                let r2=x*x+y*y;
                if r2>=1. {continue;}
                let edge=1.-smooth(0.45,1.,r2);
                let dapple=0.62+0.38*noise(dot(d,c.u)*0.65,dot(d,c.v)*0.65,c.seed);
                light*=1.-0.76*c.cover*edge*dapple;
            }
        }
        let mut sky=1.;
        if let Some(candidates)=self.sky_cells.get(&cell) {
            for &i in candidates {
                let c=&self.crowns[i];let d=sub(world,c.root);let h=dot(d,c.up);
                if h>c.height || h< -20. {continue;}
                let horizontal=sub(d,mul(c.up,h));let r=length(horizontal)/c.radius;
                if r>=1. {continue;}
                let edge=1.-smooth(0.25,1.,r);
                sky*=1.-0.48*c.cover*edge;
            }
        }
        [light.clamp(0.08,1.),sky.clamp(0.20,1.),self.litter_at(world)]
    }
    pub(crate) fn from_view(view: &Value) -> Self {
        Self::from_description(&view["canopy_shadows"])
    }
    pub(crate) fn from_description(data: &Value) -> Self {
        let Some(origin) = vector(&data["origin"]) else {
            return Self::default();
        };
        let Some(up) = vector(&data["up"]).filter(|v| length(*v) > 0.1) else {
            return Self::default();
        };
        let (east, north) = basis(unit(up));
        let axis=(0..3).max_by(|&a,&b|up[a].abs().total_cmp(&up[b].abs())).unwrap();
        let mut pole=[0.;3];pole[axis]=origin[axis].signum()*crate::terrain::RADIUS;
        let offset=sub(origin,pole);
        let mut out = Self {
            origin,
            east,
            north,
            clearings:serde_json::from_value(data["clearings"].clone()).unwrap_or_default(),
            litter_phase:[dot(offset,east).rem_euclid(LITTER_CELL),dot(offset,north).rem_euclid(LITTER_CELL)],
            ..Self::default()
        };
        let Some(rows) = data["trees"].as_array() else {
            return out;
        };
        for row in rows.iter().take(LIMIT) {
            let parsed = || -> Option<Crown> {
                let root = vector(&row["root"])?;
                let shadow = vector(&row["shadow_center"])?;
                let up = unit(vector(&row["up"])?);
                let u = unit(vector(&row["axis_u"])?);
                let v = unit(vector(&row["axis_v"])?);
                let ru = row["radius_u"].as_f64()?;
                let rv = row["radius_v"].as_f64()?;
                let radius = row["crown_radius"].as_f64()?;
                let height = row["height"].as_f64()?;
                let cover = row["cover"].as_f64()?;
                if ![ru, rv, radius, height, cover]
                    .iter()
                    .all(|x| x.is_finite())
                    || ru < 0.1
                    || ru > 96.
                    || rv < 0.1
                    || rv > 24.
                    || radius < 0.1
                    || radius > 24.
                    || height < 0.
                    || height > 100.
                    || cover < 0.
                    || cover > 1.
                    || length(up) < 0.9
                    || length(u) < 0.9
                    || length(v) < 0.9
                    || length(sub(root, origin)) > RANGE + 50.
                {
                    return None;
                }
                Some(Crown {
                    root,
                    shadow,
                    up,
                    u,
                    v,
                    ru,
                    rv,
                    radius,
                    height,
                    cover,
                    seed: row["site"].as_u64().unwrap_or(0),
                    sun: row["sun_shadow"].as_bool().unwrap_or(false),
                })
            };
            let Some(c) = parsed() else {
                continue;
            };
            let index = out.crowns.len();
            if c.sun {
                out.insert(index, c.shadow, c.ru.max(c.rv), false);
            }
            out.insert(index, c.root, c.radius, true);
            out.deposit_litter(&c);
            out.crowns.push(c);
        }
        out
    }
    fn coordinates(&self, p: V) -> (f64, f64) {
        let d = sub(p, self.origin);
        (dot(d, self.east), dot(d, self.north))
    }
    fn deposit_litter(&mut self, crown: &Crown) {
        let (x,y)=self.coordinates(crown.root);
        let x=x+self.litter_phase[0];let y=y+self.litter_phase[1];
        let radius=crown.radius*1.65+6.;
        let begin=|v:f64|(((v-radius)/LITTER_CELL).floor() as i32+LITTER_CENTER).clamp(0,LITTER_SIDE as i32-1);
        let end=|v:f64|(((v+radius)/LITTER_CELL).ceil() as i32+LITTER_CENTER).clamp(0,LITTER_SIDE as i32-1);
        for j in begin(y)..=end(y) {for i in begin(x)..=end(x) {
            let dx=(i-LITTER_CENTER) as f64*LITTER_CELL-x;
            let dy=(j-LITTER_CENTER) as f64*LITTER_CELL-y;
            let r=(dx*dx+dy*dy).sqrt()/radius;
            let cover=0.97*(1.-smooth(0.32,1.,r));
            let cell=&mut self.litter[j as usize*LITTER_SIDE+i as usize];
            *cell=1.-(1.-*cell)*(1.-cover);
        }}
    }
    fn litter_at(&self, p:V)->f64 {
        let (x,y)=self.coordinates(p);
        let x=(x+self.litter_phase[0])/LITTER_CELL+LITTER_CENTER as f64;
        let y=(y+self.litter_phase[1])/LITTER_CELL+LITTER_CENTER as f64;
        let ix=x.floor() as i32;let iy=y.floor() as i32;
        if ix<0||iy<0||ix>=LITTER_SIDE as i32-1||iy>=LITTER_SIDE as i32-1 {return 0.;}
        let fx=x-ix as f64;let fy=y-iy as f64;
        let a=self.litter[iy as usize*LITTER_SIDE+ix as usize];
        let b=self.litter[iy as usize*LITTER_SIDE+ix as usize+1];
        let c=self.litter[(iy as usize+1)*LITTER_SIDE+ix as usize];
        let d=self.litter[(iy as usize+1)*LITTER_SIDE+ix as usize+1];
        (a*(1.-fx)+b*fx)*(1.-fy)+(c*(1.-fx)+d*fx)*fy
    }
    fn cell(&self, p: V) -> (i32, i32) {
        let (x, y) = self.coordinates(p);
        ((x / CELL).floor() as i32, (y / CELL).floor() as i32)
    }
    fn insert(&mut self, index: usize, p: V, r: f64, sky: bool) {
        let (x, y) = self.coordinates(p);
        let map = if sky {
            &mut self.sky_cells
        } else {
            &mut self.sun_cells
        };
        for i in ((x - r) / CELL).floor() as i32..=((x + r) / CELL).floor() as i32 {
            for j in ((y - r) / CELL).floor() as i32..=((y + r) / CELL).floor() as i32 {
                map.entry((i, j)).or_default().push(index);
            }
        }
    }
    /// Fraction of direct light transmitted to a ground point. No-op beyond
    /// this observer's bounded receiving volume, or outside projected crowns.
    pub(crate) fn transmission(&self, world: V) -> f64 {
        if !world.iter().all(|x| x.is_finite()) || length(sub(world, self.origin)) > self.range {
            return 1.;
        }
        let Some(candidates) = self.sun_cells.get(&self.cell(world)) else {
            return 1.;
        };
        let mut light = 1.;
        for &i in candidates {
            let c = &self.crowns[i];
            let d = sub(world, c.shadow);
            if dot(sub(world, c.root), c.up) > c.height + 3. {
                continue;
            }
            let x = dot(d, c.u) / c.ru;
            let y = dot(d, c.v) / c.rv;
            let r2 = x * x + y * y;
            if r2 >= 1. {
                continue;
            }
            let edge = 1. - smooth(0.45, 1., r2);
            let dapple = 0.62 + 0.38 * noise(dot(d, c.u) * 0.65, dot(d, c.v) * 0.65, c.seed);
            light *= 1. - 0.76 * c.cover * edge * dapple;
        }
        light.clamp(0.08, 1.)
    }
    /// Hemispherical sky restriction beneath surviving crowns. Sun projection
    /// is intentionally not used for this ambient term.
    pub(crate) fn sky_visibility(&self, world: V) -> f64 {
        if !world.iter().all(|x| x.is_finite()) || length(sub(world, self.origin)) > self.range {
            return 1.;
        }
        let Some(candidates) = self.sky_cells.get(&self.cell(world)) else {
            return 1.;
        };
        let mut sky = 1.;
        for &i in candidates {
            let c = &self.crowns[i];
            let d = sub(world, c.root);
            let h = dot(d, c.up);
            if h > c.height || h < -20. {
                continue;
            }
            let horizontal = sub(d, mul(c.up, h));
            let r = length(horizontal) / c.radius;
            if r >= 1. {
                continue;
            }
            sky *= 1. - 0.48 * c.cover * (1. - smooth(0.25, 1., r));
        }
        sky.clamp(0.20, 1.)
    }
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let i = x.floor() as i64;
    let j = y.floor() as i64;
    let at = |a: i64, b: i64| {
        random(
            seed ^ (a as u64).wrapping_mul(0x632be59bd9b4e019)
                ^ (b as u64).wrapping_mul(0x9e3779b97f4a7c15),
            0,
        )
    };
    let u = smooth(0., 1., x - x.floor());
    let v = smooth(0., 1., y - y.floor());
    let a = at(i, j) * (1. - u) + at(i + 1, j) * u;
    let b = at(i, j + 1) * (1. - u) + at(i + 1, j + 1) * u;
    a * (1. - v) + b * v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structural_cache_reuses_bounds_and_rebuilds_only_changed_plant() {
        let mut cache = Cache::default();
        let mut builds = 0;
        let bound = Bounds {
            root: [0., 1000., 0.],
            up: [0., 1., 0.],
            center: [0., 1012., 0.],
            radius: 4.,
            vertical: 5.,
            height: 12.,
            surviving: 1.,
            tree_height: 20.,
        };
        for i in 0..10000 {
            let (value, rebuilt) = cache.bound(9, 1, || {
                builds += 1;
                Some(bound)
            });
            assert_eq!(value.unwrap().height, 12.);
            assert_eq!(rebuilt, i == 0);
        }
        assert_eq!(builds, 1);
        assert!(
            cache
                .bound(9, 2, || {
                    builds += 1;
                    Some(bound)
                })
                .1
        );
        assert_eq!(builds, 2);
        cache.bound(10, 1, || None);
        assert!(
            !cache
                .bound(10, 1, || panic!("absent crown must also remain cached"))
                .1
        );
    }
    fn scene(shadow: V, sun: bool) -> Value {
        json!({"canopy_shadows":{"origin":[0.,1000.,0.],"up":[0.,1.,0.],"trees":[{
        "site":9,"root":[0.,1000.,0.],"shadow_center":shadow,"up":[0.,1.,0.],"axis_u":[1.,0.,0.],"axis_v":[0.,0.,1.],
        "radius_u":6.,"radius_v":4.,"crown_radius":4.,"height":12.,"cover":1.,"sun_shadow":sun}]}})
    }
    #[test]
    fn projected_shadows_follow_light_and_leave_other_ground_unchanged() {
        let c = Canopy::from_view(&scene([10., 1000., 0.], true));
        assert!(c.transmission([10., 1000., 0.]) < 0.6);
        assert_eq!(c.transmission([0., 1000., 0.]), 1.);
        assert_eq!(c.transmission([30., 1000., 0.]), 1.);
        assert!(c.sky_visibility([0., 1000., 0.]) < 0.6);
        assert_eq!(c.sky_visibility([10., 1000., 0.]), 1.);
    }
    #[test]
    fn canopy_is_deterministic_finite_and_disabled_direct_light_is_unshadowed() {
        let v = scene([0., 1000., 0.], true);
        let a = Canopy::from_view(&v);
        let b = Canopy::from_view(&v);
        for x in -100..100 {
            let p = [x as f64 * 0.17, 1000., 0.5];
            let t = a.transmission(p);
            assert!((0.08..=1.).contains(&t));
            assert_eq!(t, b.transmission(p));
            assert!((0.20..=1.).contains(&a.sky_visibility(p)));
        }
        assert_eq!(
            Canopy::from_view(&scene([0., 1000., 0.], false)).transmission([0., 1000., 0.]),
            1.
        );
        assert_eq!(
            Canopy::from_view(&Value::Null).transmission([0., 1000., 0.]),
            1.
        );
    }
    #[test]
    fn malformed_and_far_descriptors_are_ignored() {
        let mut v = scene([0., 1000., 0.], true);
        v["canopy_shadows"]["trees"][0]["radius_u"] = json!(-1.);
        assert_eq!(Canopy::from_view(&v).transmission([0., 1000., 0.]), 1.);
        let c = Canopy::from_view(&scene([0., 1000., 0.], true));
        assert_eq!(c.transmission([1000., 1000., 0.]), 1.);
    }
    #[test]
    fn shared_sample_preserves_light_and_keeps_winter_litter() {
        let mut view=scene([2.,1000.,0.],true);
        let canopy=Canopy::from_view(&view);
        for i in -80..80 {
            let p=[i as f64*0.13,1000.,0.5];let sample=canopy.lighting(p);
            assert_eq!(sample[0],canopy.transmission(p));
            assert_eq!(sample[1],canopy.sky_visibility(p));
            assert!((0. ..=1.).contains(&sample[2]));
        }
        view["canopy_shadows"]["trees"][0]["cover"]=json!(0.);
        let sample=Canopy::from_view(&view).lighting([0.,1000.,0.]);
        assert_eq!(&sample[..2],&[1.,1.]);
        assert!(sample[2]>0.8,"leaf drop must not erase the forest floor");
        assert_eq!(Canopy::from_view(&view).lighting([1000.,1000.,0.]),[1.,1.,0.]);
    }
    #[test]
    fn forest_floor_outlives_local_shadow_range() {
        let tree=super::super::sites_near(super::super::forest_test_position(),200.,256)[0];
        let floor=ForestFloor::default().cover(tree.origin);
        assert!(floor>0.9);
        let mut canopy=Canopy::default();
        for metres in [150.,199.,201.,800.] {
            canopy.origin=add(tree.origin,mul(tree.normal,metres));
            assert_eq!(canopy.ground_light(tree.origin,floor),[1.,1.,floor]);
        }
        canopy.clearings.push((tree.origin,30.));
        assert_eq!(canopy.ground_light(tree.origin,floor)[2],0.);
    }
    #[test]
    fn litter_spreads_past_crown_without_extending_its_shadow() {
        let canopy=Canopy::from_view(&scene([0.,1000.,0.],true));
        let outside=[5.,1000.,0.];
        assert_eq!(canopy.sky_visibility(outside),1.);
        assert!(canopy.lighting(outside)[2]>0.35);
        assert_eq!(canopy.lighting([35.,1000.,0.])[2],0.);
        for x in -18..18 {
            let a=canopy.litter_at([x as f64,1000.,0.]);
            let b=canopy.litter_at([x as f64+1e-6,1000.,0.]);
            assert!((a-b).abs()<1e-5,"litter grid must interpolate at cell boundaries");
        }
        let mut shifted=scene([0.,1000.,0.],true);
        shifted["canopy_shadows"]["origin"]=json!([1.3,1000.,0.7]);
        let moved=Canopy::from_view(&shifted);
        for x in -15..15 {
            let p=[x as f64,1000.,0.2];
            assert!((canopy.litter_at(p)-moved.litter_at(p)).abs()<1e-12,"camera translation must not move the litter field");
        }
    }
}
