//! Appearance of the material world. Landforms describe occupied volume; the
//! shared matter field supplies turf, soil, sediment and rock. No atlas terrain.
use crate::{
    physics::matter::world_field::{self, Field, Substance},
    terrain,
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap, sync::{Arc,OnceLock,Weak,mpsc}};
#[path="TerrainSurfaceFilter.rs"]
mod surface_filter;
#[path="SurfaceIllumination.rs"]
mod surface_illumination;
type V = [f64; 3];
type Vertex = [f32; 6];
fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(p: V) -> V {
    let l = dot(p, p).sqrt().max(1e-12);
    p.map(|v| v / l)
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}
fn vector(v: &Value, k: &str) -> V {
    std::array::from_fn(|i| v[k][i].as_f64().unwrap())
}
fn basis(n: V) -> (V, V) {
    let e = unit(cross(
        if n[1].abs() > 0.95 {
            [0., 0., -1.]
        } else {
            [0., 1., 0.]
        },
        n,
    ));
    (e, cross(n, e))
}
#[derive(Clone)]
struct Block {
    start: usize,
    end: usize,
    center: V,
    radius: f64,
}
#[derive(Clone)]
struct Geometry {
    point_ids:std::sync::OnceLock<GeometryPoints>,
    origin: V,
    anchor: [u64; 3],
    lod: i32,
    edits: Value,
    underground: Value,
    cave_window: [i64; 3],
    vertices: Vec<Vertex>,
    normals: Vec<V>,
    rocks: Vec<i8>,
    blocks: Vec<Block>,
}
#[derive(Clone)]
struct Distant {
    geometry: Arc<Geometry>,
    boundary: Vec<[f64; 6]>,
}
#[derive(Clone, Copy)]
struct MaterialSample {
    kind: Substance,
    color: [f32; 3],
    original_surface: bool,
    normal: V,
}
fn material_sample(point: V) -> MaterialSample {
    let kind = world_field::substance(point);
    let up = unit(point);
    let depth = terrain::RADIUS + terrain::height(up) - dot(point, point).sqrt();
    let normal = terrain::surface_normal(up);
    let color = if kind == Substance::Turf
        && dot(normal, up).abs() < 0.65
    {
        world_field::ROOT_COLOR
    } else {
        kind.color_at(point)
    };
    MaterialSample { kind, color, original_surface: depth.abs() < 0.001, normal }
}
#[derive(Default,Clone)]
struct Cache {
    near: Option<Arc<Geometry>>,
    unmined: Option<Arc<Geometry>>,
    distant: Option<Distant>,
}

// The physical workstation monitor starts from the player's frozen view.
// Its renderer has an independent terrain worker. Give the pair one chance
// to share their immutable first meshes without pooling camera state or
// keeping the spawn meshes alive after walking away. A direct DAW launch
// may use a different security camera and must build that view normally.
struct StartupMesh {
    near: Weak<Geometry>,
    unmined: Weak<Geometry>,
    distant: Option<(Weak<Geometry>, Vec<[f64; 6]>)>,
}
impl StartupMesh {
    fn capture(cache: &Cache) -> Self {
        Self {
            near: Arc::downgrade(cache.near.as_ref().unwrap()),
            unmined: Arc::downgrade(cache.unmined.as_ref().unwrap()),
            distant: cache.distant.as_ref().map(|d| (Arc::downgrade(&d.geometry),d.boundary.clone())),
        }
    }
    fn matching(&self, surface: &Value, camera: V, lod: i32, anchor: [u64; 3], deep: bool) -> Option<Cache> {
        let near = self.near.upgrade()?;
        // The same rounded anchor can still have a different relative
        // vertex origin or horizon. Require the original eye bit for bit.
        if near.origin.map(f64::to_bits) != camera.map(f64::to_bits)
            || near.lod != lod || near.anchor != anchor
            || !accepted_geometry(&near,surface,camera,deep) {
            return None;
        }
        let distant = match &self.distant {
            Some((mesh, boundary)) => Some(Distant { geometry: mesh.upgrade()?, boundary: boundary.clone() }),
            None => None,
        };
        Some(Cache { near: Some(near), unmined: Some(self.unmined.upgrade()?), distant })
    }
}

// Each scene owner gets a new slot, never a process-global cache. Transfer
// it once at thread creation. No locks or messaging on subsequent frames.
thread_local! {
    static FIRST_VIEW: RefCell<Option<Arc<OnceLock<StartupMesh>>>> = const { RefCell::new(None) };
}
pub(super) fn pair_first_views() -> impl FnOnce() {
    let slot = Arc::new(OnceLock::new());
    FIRST_VIEW.with(|v| *v.borrow_mut() = Some(slot.clone()));
    move || FIRST_VIEW.with(|v| *v.borrow_mut() = Some(slot))
}
pub(super) fn transfer_first_view() -> impl FnOnce() {
    let slot = FIRST_VIEW.with(RefCell::take);
    move || FIRST_VIEW.with(|v| *v.borrow_mut() = slot)
}

thread_local! {static CACHE:RefCell<Cache>=RefCell::new(Cache::default());}
// These are separate accepted geometry domains. Entering a cave must not
// discard the exterior mesh that can be reused on return (and vice versa).
// Each slot remains bounded to the existing near/unmined/distant cache.
thread_local! {
    static CAVE_CACHE:RefCell<Cache>=RefCell::new(Cache::default());
    static NIGHT_CACHE:RefCell<Cache>=RefCell::new(Cache::default());
    static NIGHT_CAVE_CACHE:RefCell<Cache>=RefCell::new(Cache::default());
}
fn geometry_cache(camera:V,deep:bool)->&'static std::thread::LocalKey<RefCell<Cache>> {
    match (terrain::nightworld::active(camera),deep) {
        (false,false)=>&CACHE,(false,true)=>&CAVE_CACHE,
        (true,false)=>&NIGHT_CACHE,(true,true)=>&NIGHT_CAVE_CACHE,
    }
}

#[cfg(test)]
mod startup_terrain_tests {
    use super::*;

    #[test]
    fn sharing_requires_exact_origin_and_accepted_world_and_does_not_pin_meshes() {
        let camera = [0., terrain::RADIUS + 2., 0.];
        let surface = json!({"edits":[], "underground":null});
        let mut g = finish(&surface, camera, Vec::new(), false);
        let anchor = terrain::mesh_anchor(camera).map(f64::to_bits);
        g.anchor = anchor;
        g.lod = 0;
        let near = Arc::new(g);
        let cache = Cache {
            near: Some(near.clone()), unmined: Some(near.clone()),
            distant: Some(Distant { geometry: Arc::new((*near).clone()), boundary: vec![[1.;6]] }),
        };
        let slot = StartupMesh::capture(&cache);
        let matched = slot.matching(&surface,camera,0,anchor,false).unwrap();
        assert!(Arc::ptr_eq(matched.near.as_ref().unwrap(),&near));
        assert!(Arc::ptr_eq(&matched.distant.as_ref().unwrap().geometry,&cache.distant.as_ref().unwrap().geometry));
        assert_eq!(matched.distant.as_ref().unwrap().boundary,vec![[1.;6]]);
        let mut moved = camera;
        moved[1] += 0.01;
        assert!(slot.matching(&surface,moved,0,anchor,false).is_none());
        assert!(slot.matching(&surface,camera,1,anchor,false).is_none());
        assert!(slot.matching(&surface,camera,0,anchor,true).is_none());
        for changed in [json!({"edits":[{"mined":true}]}),json!({"edits":[],"underground":{}})] {
            assert!(slot.matching(&changed,camera,0,anchor,false).is_none());
        }
        drop((matched,cache));
        assert!(slot.matching(&surface,camera,0,anchor,false).is_none(),"partial mesh expired");
        drop(near);
        assert!(slot.near.upgrade().is_none());
    }

    #[test]
    fn cold_observer_uses_game_mesh_but_its_own_camera_and_lighting() {
        let camera = [0.,terrain::RADIUS + 1.8,0.];
        let surface = json!({"edits":[], "underground":null});
        let game = json!({"position":camera,"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
        let observer = json!({"position":camera,"yaw":1.,"pitch":0.1,"aspect":1.3,"day_night":{"fraction":0.25}});
        let join = pair_first_views();
        let producer = std::thread::spawn(move || {
            join();
            let transfer = transfer_first_view();
            std::thread::spawn(move || {
                transfer();
                planet(&game,&json!({"edits":[],"underground":null}),None).unwrap();
                CACHE.with(|c| c.borrow().clone())
            }).join().unwrap()
        }).join().unwrap();
        let shared = planet(&observer,&surface,None).unwrap();
        let consumer = CACHE.with(RefCell::take);
        if std::env::var("WORMWOOD_GAME_SHARE_COLD_TERRAIN").as_deref()!=Ok("0") {
            assert!(Arc::ptr_eq(producer.near.as_ref().unwrap(),consumer.near.as_ref().unwrap()));
            assert!(Arc::ptr_eq(&producer.distant.as_ref().unwrap().geometry,&consumer.distant.as_ref().unwrap().geometry));
        }
        assert!(FIRST_VIEW.with(|v|v.borrow().is_none()));
        // Another world with identical inputs must independently acquire its initial meshes.
        let _other_owner = pair_first_views();
        let fresh = planet(&observer,&surface,None).unwrap();
        assert!(!CACHE.with(|c| Arc::ptr_eq(c.borrow().near.as_ref().unwrap(),consumer.near.as_ref().unwrap())));
        assert!(!shared.is_empty());
        assert_eq!(shared.len(),fresh.len());
        for (a,b) in shared.iter().zip(&fresh) { assert_eq!(a.map(f32::to_bits),b.map(f32::to_bits)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn landform_point(x:f64,z:f64)->V {
        let n=unit([x,terrain::RADIUS,z]);
        n.map(|v|v*(terrain::RADIUS+terrain::height(n)))
    }
    #[test]
    fn lod_terrain_material_keeps_shared_strata_colors_at_all_resolutions() {
        let surface=json!({"edits":[],"debris":[],"underground":null});
        let p=landform_point(0.,0.);
        for edge in [0.5,4.,8.,32.] {
            let mut b=landform_point(edge,0.);b[1]-=0.25;
            let mut c=landform_point(0.,edge);c[1]-=0.25;
            assert_eq!(world_field::substance(p),Substance::Turf);
            assert_eq!(world_field::substance(b),Substance::Dirt);
            assert_eq!(world_field::substance(c),Substance::Dirt);
            let tri=[p,b,c].map(|p|[p[0],p[1],p[2],1.,1.,1.]);
            let g=finish(&surface,p,vec![tri],false);
            assert_eq!(&g.vertices[0][3..],&world_field::TURF_COLOR,
                "a shared turf point cannot inherit its neighbors' dirt as face size changes");
            assert_eq!(&g.vertices[1][3..],&Substance::Dirt.color());
            assert_eq!(&g.vertices[2][3..],&Substance::Dirt.color());
        }
    }
    #[test]
    fn original_surface_lighting_is_independent_of_face_size() {
        let surface=json!({"edits":[],"debris":[],"underground":null});
        let p=landform_point(0.,0.);
        let expected=terrain::surface_normal(unit(p));
        for edge in [0.5,4.,32.,128.] {
            let tri=[p,landform_point(edge,0.),landform_point(0.,edge)]
                .map(|p|[p[0],p[1],p[2],1.,1.,1.]);
            let g=finish(&surface,p,vec![tri],false);
            assert_eq!(g.normals[0],expected);
        }
    }

    #[test]
    fn coarse_landform_preserves_the_detailed_ground_cover() {
        let underground:Value=serde_json::from_str(include_str!("../../Terrain/Fixtures/caves.json")).unwrap();
        let surface=json!({"edits":[],"debris":[],"underground":underground});
        let field=Field::from_surface(&surface).unwrap();
        let cave=field.caves.as_ref().unwrap();
        let mesh=cave.mesh([0.,terrain::RADIUS+2.,0.],&[]).unwrap();
        let point=mesh.iter().flatten().map(|v|[v[0],v[1],v[2]])
            .find(|p|p[0].abs()<12. && p[2].abs()<12. &&
                world_field::substance(*p)==Substance::Dirt &&
                (terrain::height(unit(*p))-terrain::underground::local(*p)[1]).abs()<0.5 &&
                !terrain::surface_cover::covered_by_roof(&mesh,*p))
            .expect("fixture needs visible dirt on the top surface");
        let up=unit(point);
        let p=up.map(|v|v*(terrain::RADIUS+terrain::height(up)));
        let expected=terrain::surface_cover::Sampler::new(cave).unwrap().color(p).unwrap();
        assert!(expected[0]>expected[1],"exercise a dirt patch on the otherwise grassy landform");
        for edge in [0.5,4.,8.,32.] {
            let tri=[p,landform_point(p[0]+edge,p[2]),landform_point(p[0],p[2]+edge)]
                .map(|p|[p[0],p[1],p[2],1.,1.,1.]);
            let g=finish(&surface,p,vec![tri],false);
            assert_eq!(g.vertices[0][3..],expected,"dirt must survive coarse geometry");
        }
    }

    #[test]
    fn distant_rings_include_dirt_without_loading_nearby_geometry() {
        let underground:Value=serde_json::from_str(include_str!("../../Terrain/Fixtures/caves.json")).unwrap();
        let surface=json!({"edits":[],"debris":[],"underground":underground});
        let camera=[0.,terrain::RADIUS+1.8,0.];
        let start=std::time::Instant::now();
        let distant=build_distant(&surface,camera,[0.,1.,0.],0).unwrap();
        let mut dirt=0;let mut grass=0;
        for v in &distant.geometry.vertices {
            if (v[0] as f64).hypot(v[2] as f64)>320. {continue;}
            if v[3]>v[4] {dirt+=1;} else {grass+=1;}
        }
        assert!(dirt>0 && grass>0,"distant rings must retain both ground materials: {dirt}/{grass}");
        eprintln!("cold distant material build: {:?}; dirt/grass vertices within 320 m: {dirt}/{grass}",start.elapsed());
    }

    #[test]
    fn lod_terrain_material_keeps_exposed_turf_wall_as_roots() {
        let surface=json!({"edits":[],"debris":[],"underground":null});
        let p=landform_point(0.,0.);
        let points=[[p[0],p[1]-0.02,p[2]],
            [p[0]+0.04,p[1]-0.02,p[2]],
            [p[0]+0.02,p[1]-0.06,p[2]]];
        assert!(points.iter().all(|p|world_field::substance(*p)==Substance::Turf));
        let tri=points.map(|p|[p[0],p[1],p[2],1.,1.,1.]);
        let g=finish(&surface,p,vec![tri],false);
        assert!(g.vertices.iter().all(|v|v[3..]==world_field::ROOT_COLOR));
    }
    #[test]
    fn distant_sampling_bounds_spacing_and_resolves_relief() {
        let radii = distant_radii(128., 40_000.);
        assert_eq!(radii.first(), Some(&128.));
        assert_eq!(radii.last(), Some(&40_000.));
        assert_eq!(next_distant_radius(32768.) - 32768., 256.);
        assert!(next_distant_radius(33024.) - 33024. < 300.);
        for pair in radii.windows(2) {
            assert!(pair[1] > pair[0]);
            if pair[0] >= 8192. && pair[1] <= 32768. {
                assert!(pair[1] - pair[0] <= 256.);
            }
        }
        // The full valid planetary extent stays bounded without a final giant gap.
        assert!(distant_radii(128., terrain::RADIUS * 1.45).len() < 320);
        let up = [0., 1., 0.];
        let ring_at = |r| sampled_ring(up, r, 8, &|n| {
            let radial = n[0].hypot(n[2]).atan2(n[1]) * terrain::RADIUS;
            100. * (-((radial - 10128.) / 32.).powi(2)).exp()
        });
        let a=ring_at(10_000.);let b=ring_at(10_256.);
        let mut rings=vec![a.clone()];let mut budget=8;
        append_relief_rings(&mut rings, 10_000., &a, 10_256., b, &ring_at, &mut budget);
        assert!(rings.len()>2, "mid-interval ridge must be sampled");
        assert!(rings.len()<=10, "refinement respects its allocation budget");
        assert!(rings.iter().flatten().any(|p| dot([p[0],p[1],p[2]],[p[0],p[1],p[2]]).sqrt()-terrain::RADIUS>90.));
    }

    #[test]
    fn camera_turns_reuse_terrain_and_preserve_shared_seam() {
        let y=terrain::RADIUS+terrain::height([0.,1.,0.])+1.8;
        let mut view=json!({"position":[0.,y,0.],"yaw":0.,"pitch":0.,"aspect":1.6,"forward":[1.,0.,0.]});
        let surface=json!({"edits":[],"debris":[],"underground":null});
        planet(&view,&surface,None).unwrap();
        let first=CACHE.with(|c| c.borrow().distant.as_ref().unwrap().geometry.clone());
        for forward in [[-1.,0.,0.],[0.,1.,0.],[0.,0.,-1.]] {
            view["forward"]=json!(forward);
            planet(&view,&surface,None).unwrap();
            CACHE.with(|c| {
                let c=c.borrow();let far=c.distant.as_ref().unwrap();
                assert!(Arc::ptr_eq(&first,&far.geometry), "a turn must not rebuild terrain");
                let near=c.unmined.as_ref().unwrap();
                for point in &far.boundary {
                    assert!(near.vertices.iter().any(|v| (0..3).all(|k|
                        (v[k] as f64-(point[k]-near.origin[k])).abs()<0.001)));
                }
            });
        }
    }

    #[test]
    fn deep_cave_view_has_rock_and_dark_boundary_without_exterior_turf() {
        let eye=terrain::underground::world([-51.,-44.,16.]);
        let view=json!({"position":eye,"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
        let caves:Value=serde_json::from_str(include_str!("../../Terrain/Fixtures/caves.json")).unwrap();
        let surface=json!({"edits":[],"debris":[],"underground":caves});
        let triangles=planet(&view,&surface,None).unwrap();
        assert!(triangles.iter().any(|t|t[15]<=-4096.));
        assert_eq!(triangles.iter().filter(|t|t[2]==0.99999 && t[6]==0.99999 && t[10]==0.99999).count(),2);
        assert!(triangles.iter().all(|t|t[13]<=t[12]*1.25 || t[13]<=t[14]*1.25),"outdoor green turf must not appear through the bounded deep-cave mesh");
    }

    #[test]
    fn ground_detail_extends_beyond_the_old_eighteen_metre_cutoff() {
        let y = terrain::RADIUS + terrain::height([0., 1., 0.]) + 1.8;
        let view = json!({"position":[0.,y,0.],"yaw":0.,"pitch":-0.1,"aspect":1.6});
        let surface = json!({"edits":[],"debris":[],"underground":null});
        let triangles = planet(&view, &surface, None).unwrap();
        assert!(triangles.iter().any(|t|
            (0..3).all(|i| t[i*4+3] > 20. && t[i*4+3] < 40.) &&
            (0..3).all(|i| t[15+i*4] >= 4096.)
        ));
    }

    #[test]
    fn numeric_material_skin_projects_identically_to_json() {
        let y = terrain::RADIUS + terrain::height([0., 1., 0.]) + 1.8;
        let view = json!({"position":[0.,y,0.],"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
        let skin = vec![
            [-0.2, y - 0.2, -1., 0.4, 0.3, 0.2],
            [0.2, y - 0.2, -1., 0.4, 0.3, 0.2],
            [0., y + 0.2, -1., 0.4, 0.3, 0.2],
        ];
        let rest = json!({"edits":[],"debris":[],"underground":null});
        let mut legacy = rest.clone();
        legacy["debris"] = json!(skin);
        let a = planet(&view, &rest, Some(&skin)).unwrap();
        let b = planet(&view, &legacy, None).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), planet(&view, &rest, None).unwrap().len() + 1);
    }
}

// A loading transition may change the radial chart while accepted edits are
// identical. Neither an old chart nor a cave-only mesh can stand in for the
// destination surface while a background geometry job finishes.
fn accepted_geometry(g:&Geometry,surface:&Value,camera:V,deep:bool)->bool {
    g.edits==surface["edits"] && g.underground==surface["underground"]
        && terrain::nightworld::active(g.origin)==terrain::nightworld::active(camera)
        && (g.lod == -1)==deep
}
pub(super) fn planet(
    view: &Value,
    surface: &Value,
    material: Option<&[[f64; 6]]>,
) -> Result<Vec<[f32; 24]>, String> {
    planet_with_canopy(view,surface,material,None)
}
pub(super) fn planet_with_canopy(
    view: &Value,
    surface: &Value,
    material: Option<&[[f64; 6]]>,
    canopy: Option<Arc<crate::vegetation::canopy::Canopy>>,
) -> Result<Vec<[f32;24]>,String> {
    planet_during_projection(view, surface, material, canopy, || {})
}
pub(super) fn planet_during_projection(
    view: &Value,
    surface: &Value,
    material: Option<&[[f64; 6]]>,
    canopy: Option<Arc<crate::vegetation::canopy::Canopy>>,
    alongside: impl FnOnce(),
) -> Result<Vec<[f32;24]>,String> {
    let shared_canopy=canopy.unwrap_or_else(||Arc::new(crate::vegetation::canopy::Canopy::from_view(view)));
    let camera = vector(view, "position");
    let deep = terrain::underground::deep_view(camera) && !surface["underground"].is_null();
    let distance = dot(camera, camera).sqrt();
    let altitude = (distance - terrain::RADIUS - terrain::height(unit(camera))).max(0.);
    let lod = if altitude < 35. {
        (altitude / 8.) as i32
    } else if altitude < 100. {
        5 + ((altitude - 35.) / 32.) as i32
    } else {
        8 + (altitude / 100.).ln().div_euclid(1.35f64.ln()) as i32
    };
    let lod=if deep {-1} else {lod};
    let anchor = terrain::mesh_anchor(camera).map(f64::to_bits);
    geometry_cache(camera,deep).with(|c| {
        let mut cache = c.borrow_mut();
        let asynchronous=crate::platform_profile::CURRENT.scene_workers()&&!cfg!(test)
            &&std::env::var("WORMWOOD_GAME_GEOMETRY_SYNC").as_deref()!=Ok("1");
        let accepted=cache.near.as_ref().is_some_and(|g|accepted_geometry(g,surface,camera,deep));
        let mut cold_trace = None;
        if asynchronous&&accepted {
            // Keep projecting accepted geometry with the CURRENT camera while
            // its next complete near/distant mesh is built. Never hold a camera
            // frame hostage to a view-cone or two-metre support-ring rebuild.
            stream_geometry(&mut cache,view,surface,camera,altitude,lod,anchor,deep)?;
        } else if cache.near.is_none() {
            let start = (std::env::var("WORMWOOD_GAME_MEASURE_TERRAIN").as_deref()==Ok("1"))
                .then(std::time::Instant::now);
            let slot = FIRST_VIEW.with(RefCell::take);
            let shared = slot.as_ref().and_then(|pair| pair.get());
            let matched = shared.and_then(|seed| seed.matching(surface,camera,lod,anchor,deep));
            let outcome = match matched {
                Some(seed) if std::env::var("WORMWOOD_GAME_SHARE_COLD_TERRAIN").as_deref()!=Ok("0") => {
                    *cache = seed;
                    "shared"
                }
                Some(_) => "matched-disabled",
                None if shared.is_some() => "different-or-expired",
                None if slot.is_some() => "first",
                None => "independent",
            };
            // Recheck all normal cache invariants, even after a match.
            prepare_cache(&mut cache,view,surface,camera,altitude,lod,anchor,deep)?;
            if let Some(pair) = slot && pair.get().is_none() {
                let _ = pair.set(StartupMesh::capture(&cache));
            }
            cold_trace = start.map(|s| (s.elapsed().as_micros(), outcome, std::time::Instant::now()));
        }else{
            prepare_cache(&mut cache,view,surface,camera,altitude,lod,anchor,deep)?;
        }
        let g = cache.near.as_deref().unwrap();
        let lighting = crate::base_system::layer_four::atmosphere::Lighting::from_view(view);
        let horizon = crate::base_system::layer_four::atmosphere::palette(lighting.fraction, 1.);
        let capacity=(g.vertices.len()+cache.distant.as_ref().map_or(0,|d|d.geometry.vertices.len())+material.map_or(0,|m|m.len()))/3;
        let mut local = view.clone();
        local["position"] = json!([0, 0, 0]);
        local["far"] = json!(distance + terrain::RADIUS * 2.);
        local["near"] = json!(0.05);
        local["two_sided"] = json!(true);
        let projector=super::projection::Projector::new(&local);
        let geometries:Vec<_>=std::iter::once(cache.near.as_ref().unwrap().clone())
            .chain(cache.distant.as_ref().map(|d|d.geometry.clone())).collect();
        let mut out=project_parallel(geometries,view,camera,deep,shared_canopy.clone(),alongside)?;
        if let Some((build_us, outcome, projection)) = cold_trace {
            eprintln!("terrain-cold outcome={outcome} build_us={build_us} project_us={} eye={camera:?} lod={lod} anchor={anchor:?} deep={deep} edits={} triangles={}",
                projection.elapsed().as_micros(),surface["edits"].as_array().map_or(0,Vec::len),out.len());
        }
        let append_material=|v:[f64;6]| {
            let mut p=[0.;6];
            for k in 0..3 {p[k]=(v[k]-camera[k]) as f32;p[3+k]=v[3+k] as f32;}
            p
        };
        let outdoor=surface_illumination::Illumination::new(&lighting);
        let canopy=shared_canopy.as_ref();
        let mut emit_material=|tri:[Vertex;3]| {
            let face=present_matter_triangle(&tri,&projector,camera,view,deep,&outdoor,&canopy,horizon);
            if in_frustum(&face) {out.push(face);}
        };
        if let Some(material)=material {
            for tri in material.chunks_exact(3) {emit_material(std::array::from_fn(|i|append_material(tri[i])));}
        } else {
            if let Some(rows)=surface["debris"].as_array() {
                for tri in rows.chunks_exact(3) {emit_material(std::array::from_fn(|i|append_material(std::array::from_fn(|k|tri[i][k].as_f64().unwrap()))));}
            }
        }
        if deep {
            for xy in [[[-1.,-1.],[1.,-1.],[1.,1.]],[[-1.,-1.],[1.,1.],[-1.,1.]]] {
                let mut face=[0.;24];
                for i in 0..3 {
                    face[i*4..i*4+4].copy_from_slice(&[xy[i][0],xy[i][1],0.99999,1.]);
                    face[12+i*4..16+i*4].copy_from_slice(&if view["diagnostic_cave_fullbright"]==true{[0.16,0.16,0.16,1.]}else{[0.004,0.008,0.016,1.]});
                }
                out.push(face);
            }
        }
        // Projection and material emission already reject every offscreen
        // face. The sky and cave background quads always span the viewport.
        audit_terrain_materials(&out,camera,view,"complete_ground");
        Ok(out)
    })
}
/// Accepted matter is the visible near ground, not just dynamic debris.
/// Preserve its exact positions/colors as inputs while giving it the same
/// outdoor illumination and metric surface sampling as the resting landform.
fn present_matter_triangle(
    tri:&[Vertex;3],projector:&super::projection::Projector,camera:V,view:&Value,deep:bool,
    outdoor:&surface_illumination::Illumination,canopy:&crate::vegetation::canopy::Canopy,horizon:V,
)->[f32;24] {
    let mut face=projector.triangle(tri).expect("two-sided material projector");
    if !in_frustum(&face) {return face;}
    let points:[V;3]=std::array::from_fn(|i|std::array::from_fn(|k|tri[i][k] as f64));
    let raw=cross(sub(points[1],points[0]),sub(points[2],points[0]));
    let normal=if dot(raw,raw)>1e-20 {unit(raw)}else{unit(camera)};
    let fullbright=view["diagnostic_cave_fullbright"]==true;
    let day=view["calendar"]["day_of_year"].as_f64().unwrap_or(180.);
    for (i,p) in tri.iter().enumerate() {
        let world=std::array::from_fn(|k|camera[k]+p[k] as f64);
        let albedo=std::array::from_fn(|k|p[3+k] as f64);
        let diffuse=if fullbright {albedo}else{outdoor.ground(albedo,normal,canopy.lighting(world),world,day)};
        let distance=dot(points[i],points[i]).sqrt();
        let fog=if fullbright {0.} else if deep {
            let t=((distance-24.)/10.).clamp(0.,1.);t*t*(3.-2.*t)
        } else {crate::base_system::layer_four::atmosphere::terrain_haze(distance)};
        let exposure=if deep&&!fullbright {0.}else{1.};
        for k in 0..3 {
            let haze=if deep {[0.004,0.008,0.016][k]}else{horizon[k]};
            face[12+i*4+k]=(diffuse[k]*exposure*(1.-fog)+haze*fog) as f32;
        }
    }
    // Only organic surface colors select this grass/loam path. Unknown or
    // mod-defined colors keep their own skin; no substance state is inferred.
    let organic=tri.iter().all(|p| {
        let [r,g,b]=[p[3],p[4],p[5]];
        (g>r*1.10&&b<g*0.9)||(r>g*1.10&&b<g*0.9)
    });
    if organic {pack_terrain_material(&mut face,tri,-1,camera);}
    face
}

#[cfg(test)]
mod accepted_matter_presentation_tests {
    use super::*;
    #[test]
    fn accepted_turf_retains_geometry_and_gets_surface_tag_and_live_light() {
        let camera=[0.,terrain::RADIUS+1.7,0.];
        let tri=[[-0.5,-1.7,-2.,0.18,0.34,0.08],[0.5,-1.7,-2.,0.18,0.34,0.08],[0.,-1.7,-3.,0.18,0.34,0.08]];
        let mut local=json!({"position":[0.,0.,0.],"yaw":0.,"pitch":0.,"aspect":1.6,"two_sided":true});
        let projector=super::super::projection::Projector::new(&local);
        let raw=projector.triangle(&tri).unwrap();
        local["position"]=json!(camera);local["day_night"]=json!({"fraction":0.5});
        let lighting=crate::base_system::layer_four::atmosphere::Lighting::from_view(&local);
        let noon=present_matter_triangle(&tri,&projector,camera,&local,false,&surface_illumination::Illumination::new(&lighting),&crate::vegetation::canopy::Canopy::default(),[0.5;3]);
        assert_eq!(&noon[..12],&raw[..12],"lighting must not move accepted matter");
        assert!([15,19,23].iter().all(|i|noon[*i]>=4096.),"near turf must reach the material shader");
        assert_ne!(noon[13].to_bits(),raw[13].to_bits());
        local["day_night"]=json!({"fraction":0.});
        let dark=crate::base_system::layer_four::atmosphere::Lighting::from_view(&local);
        let night=present_matter_triangle(&tri,&projector,camera,&local,false,&surface_illumination::Illumination::new(&dark),&crate::vegetation::canopy::Canopy::default(),[0.01;3]);
        assert!(noon[13]>night[13]*3.,"accepted ground must follow current irradiance");
        let gray=tri.map(|mut v|{v[3..].fill(0.3);v});
        let custom=present_matter_triangle(&gray,&projector,camera,&local,false,&surface_illumination::Illumination::new(&dark),&crate::vegetation::canopy::Canopy::default(),[0.01;3]);
        assert_eq!(custom[15],1.,"unknown custom skins must not be reassigned to grass/loam");
    }
}

fn pack_terrain_material(face:&mut [f32;24],tri:&[Vertex;3],rock:i8,camera:V) {
    if tri.iter().any(|v| v[..3].iter().any(|x|x.abs()>512.)) {return;}
    let points:[V;3]=std::array::from_fn(|i|std::array::from_fn(|k|tri[i][k] as f64));
    let n=cross(sub(points[1],points[0]),sub(points[2],points[0]));
    let axis=(0..3).max_by(|a,b|n[*a].abs().total_cmp(&n[*b].abs())).unwrap();
    let axes=[(axis+1)%3,(axis+2)%3];
    // The entire triangle shares a world-anchored four-metre base. Anchoring
    // its minimum, rather than its first vertex, also handles reverse winding.
    let base=axes.map(|a|((camera[a]+points.iter().map(|p|p[a]).fold(f64::INFINITY,f64::min))/4.).floor()*4.);
    let levels=if rock>=0 {1} else {3};
    for level in 0..levels {
        let scale=if rock>=0 {64.}else{[128.,32.,8.][level]};
        let limit=if rock>=0 {1024.}else{2048.};
        let uv:[[f64;2];3]=std::array::from_fn(|i|std::array::from_fn(|k|((camera[axes[k]]-base[k]+points[i][axes[k]])*scale).round()));
        if uv.iter().flatten().any(|x|!(0.0..limit).contains(x)) {continue;}
        for i in 0..3 {
            face[15+i*4]=if rock>=0 {
                let tag=rock as usize*6+axis*2+usize::from(n[axis]<0.);
                -(4096.+uv[i][0]+1024.*uv[i][1]+1048576.*tag as f64) as f32
            }else{
                // Two spare bits select 1/128,1/32,1/8m endpoint precision.
                // The highest used code is2, keeping every word exact in f32.
                (4096.+uv[i][0]+2048.*uv[i][1]+4194304.*level as f64) as f32
            };
        }
        return;
    }
}

#[cfg(test)]
mod adaptive_terrain_uv_tests {
    use super::*;
    fn unpack(word:f32)->(usize,[f64;2]) {
        let packed=(word-4096.) as u32;let level=(packed>>22) as usize;
        let code=packed&((1<<22)-1);let scale=[128.,32.,8.][level];
        (level,[(code&2047) as f64/scale,(code>>11) as f64/scale])
    }
    #[test]
    fn adaptive_terrain_uv_covers_174m_face_without_changing_geometry() {
        let camera=[4120.,6_371_167.,-118.];
        let tri=[[-155.,-47.,54.,0.2,0.35,0.1],[5.,20.,54.,0.2,0.35,0.1],[5.,2.,3.,0.2,0.35,0.1]];
        let mut face=[1.;24];let original=face;
        pack_terrain_material(&mut face,&tri,-1,camera);
        assert_eq!(&face[..12],&original[..12]);
        let base_x=((camera[0]-155.)/4.).floor()*4.;let base_z=((camera[2]+3.)/4.).floor()*4.;
        for i in 0..3 {
            let (level,uv)=unpack(face[15+i*4]);assert_eq!(level,2);
            // Dominant Y normal encodes Z,X in the existing cyclic convention.
            assert!((uv[0]+base_z-(camera[2]+tri[i][2] as f64)).abs()<=0.06251);
            assert!((uv[1]+base_x-(camera[0]+tri[i][0] as f64)).abs()<=0.06251);
            assert_eq!(face[15+i*4],(face[15+i*4] as u32) as f32);
            assert!(face[15+i*4]<16_777_216.);
        }
    }
    #[test]
    fn adaptive_terrain_uv_is_winding_independent_and_keeps_near_precision() {
        let camera=[4120.125,6_371_167.,-118.375];
        let tri=[[0.031,-1.,0.117,0.2,0.35,0.1],[-5.013,-1.,0.211,0.2,0.35,0.1],[1.071,-1.,2.012,0.2,0.35,0.1]];
        let mut a=[1.;24];let mut b=[1.;24];
        pack_terrain_material(&mut a,&tri,-1,camera);
        pack_terrain_material(&mut b,&[tri[2],tri[1],tri[0]],-1,camera);
        assert_eq!([a[15],a[19],a[23]],[b[23],b[19],b[15]]);
        for i in 0..3 {assert_eq!(unpack(a[15+i*4]).0,0);}
        let base_x=((camera[0]-5.013f32 as f64)/4.).floor()*4.;
        let base_z=((camera[2]+0.117f32 as f64)/4.).floor()*4.;
        for i in 0..3 {
            let (_,uv)=unpack(a[15+i*4]);
            assert!((uv[0]+base_z-(camera[2]+tri[i][2] as f64)).abs()<=0.003907);
            assert!((uv[1]+base_x-(camera[0]+tri[i][0] as f64)).abs()<=0.003907);
        }
    }
}

#[cfg(test)]
fn reference_planet(
    view: &Value,
    surface: &Value,
    material: Option<&[[f64; 6]]>,
) -> Result<Vec<[f32; 24]>, String> {
    let camera = vector(view, "position");
    let deep = terrain::underground::deep_view(camera) && !surface["underground"].is_null();
    let distance = dot(camera, camera).sqrt();
    let altitude = (distance - terrain::RADIUS - terrain::height(unit(camera))).max(0.);
    let lod = if altitude < 35. {
        (altitude / 8.) as i32
    } else if altitude < 100. {
        5 + ((altitude - 35.) / 32.) as i32
    } else {
        8 + (altitude / 100.).ln().div_euclid(1.35f64.ln()) as i32
    };
    let lod=if deep {-1} else {lod};
    let anchor = terrain::mesh_anchor(camera).map(f64::to_bits);
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        // Geometry follows the world anchor and edits, never the viewing direction.
        // Camera turns change projection and culling only.
        // Hills remain fixed while the precise two-metre support patch follows
        // the player. Only a short connecting annulus changes between them.
        let mut distant_changed = false;
        if !deep && altitude < 100. {
            let mut up = distant_anchor(camera);
            let near_up = terrain::mesh_anchor(camera);
            // The legacy local tangent basis changes reference axis near the
            // poles. Keep both seam rings on the same side of that boundary.
            if dot(basis(up).0, basis(near_up).0) < 0.99 {
                up = near_up;
            }
            let moved = cache.distant.as_ref().is_none_or(|d|
                d.geometry.anchor != up.map(f64::to_bits) || d.geometry.lod != lod);
            if moved || cache.near.as_ref().is_none_or(|g| g.edits != surface["edits"]) {
                // Cuts entirely inside the inner ring cannot alter distant triangles.
                let mut distant_surface = surface.clone();
                let center = up.map(|x| x * (terrain::RADIUS + terrain::height(up)));
                if let Some(edits) = distant_surface["edits"].as_array_mut() {
                    edits.retain(|e| terrain::material_domain::Domain::parse(e)
                        .is_none_or(|d| !d.mined || d.distance(center) > 68.));
                }
                if moved || cache.distant.as_ref().is_none_or(|d|d.geometry.edits != distant_surface["edits"]) {
                    cache.distant = Some(build_distant(&distant_surface, camera, up, lod)?);
                    distant_changed = true;
                }
            }
        } else if cache.distant.take().is_some() {
            distant_changed = true;
        }
        if distant_changed
            || cache.near.as_ref().is_none_or(|g| {
                g.anchor != anchor
                    || g.lod != lod
                    || g.edits != surface["edits"]
                    || g.underground != surface["underground"]
                    || g.cave_window != terrain::underground::mesh_window(camera)
            })
        {
            let mut rest = surface.clone();
            let cuts: Vec<_> = surface["edits"].as_array().into_iter().flatten()
                .filter(|e| e["mined"] == true).cloned().collect();
            if let Some(edits) = rest["edits"].as_array_mut() { edits.retain(|e| e["mined"] != true); }
            if rest["underground"].is_object() {
                rest["underground"]["material_domains"] = rest["edits"].clone();
            }
            if distant_changed || cache.unmined.as_ref().is_none_or(|g| g.anchor != anchor ||
                g.lod != lod || g.edits != rest["edits"] || g.underground != rest["underground"] ||
                g.cave_window != terrain::underground::mesh_window(camera)) {
                let mut base = build(&rest, camera, altitude, cache.distant.as_ref())?;
                base.anchor = anchor;
                base.lod = lod;
                cache.unmined = Some(Arc::new(base));
            }
            let base = cache.unmined.as_ref().unwrap();
            let mut g = if cuts.is_empty() {base.as_ref().clone()} else { cut_geometry(base, &cuts, &rest)? };
            g.edits = surface["edits"].clone();
            g.underground = surface["underground"].clone();
            cache.near = Some(Arc::new(g));
        }
        let g = cache.near.as_deref().unwrap();
        let lighting = crate::base_system::layer_four::atmosphere::Lighting::from_view(view);
        let horizon = crate::base_system::layer_four::atmosphere::palette(lighting.fraction, 1.);
        let mut rocks = Vec::new();
        let mut vertices = Vec::with_capacity(
            g.vertices.len()
                + cache
                    .distant
                    .as_ref()
                    .map_or(0, |d| d.geometry.vertices.len())
                + material.map_or_else(
                    || surface["debris"].as_array().map_or(0, Vec::len),
                    |m| m.len(),
                ),
        );
        let fullbright=view["diagnostic_cave_fullbright"]==true;
        let outdoor=surface_illumination::Illumination::new(&lighting);
        let canopy=crate::vegetation::canopy::Canopy::from_view(view);
        let lit = |mut v: Vertex, n: V, litter:f64| {
            // Review-only unlit albedo: preserve geometry, textures and culling.
            if fullbright {return v;}
            let world=std::array::from_fn(|i|camera[i]+v[i] as f64);
            let diffuse=outdoor.ground([v[3] as f64,v[4] as f64,v[5] as f64],n,canopy.ground_light(world,litter),world,view["calendar"]["day_of_year"].as_f64().unwrap_or(180.));
            let distance = v[..3]
                .iter()
                .map(|v| (*v as f64).powi(2))
                .sum::<f64>()
                .sqrt();
            // The finite underground mesh ends in darkness, not an outdoor sky.
            let fog = if deep {let t=((distance-24.)/10.).clamp(0.,1.);t*t*(3.-2.*t)}
                else {crate::base_system::layer_four::atmosphere::terrain_haze(distance)};
            let exposure=if deep {0.}else{terrain::underground::sky_exposure(std::array::from_fn(|i|camera[i]+v[i] as f64))};
            for k in 0..3 {
                v[3 + k] = (diffuse[k]
                    * exposure
                    * (1. - fog)
                    + if deep {[0.004,0.008,0.016][k]*fog} else {horizon[k]*fog*exposure}) as f32;
            }
            v
        };
        let culler = crate::vegetation::forest::View::from_input(view)?;
        for g in std::iter::once(g).chain(cache.distant.as_ref().map(|d|d.geometry.as_ref())) {
            let shift = sub(g.origin, camera);
            for block in &g.blocks {
                let center = std::array::from_fn(|k| g.origin[k] + block.center[k]);
                if !culler.visible(center, block.radius) {
                    continue;
                }
                for i in block.start..block.end {
                    let mut v = g.vertices[i];
                    for k in 0..3 {
                        v[k] = (v[k] as f64 + shift[k]) as f32;
                    }
                    let points=geometry_point_ids(g);
                    vertices.push(lit(v, g.normals[i],points.litter[points.ids[i]]));
                    rocks.push(g.rocks[i]);
                }
            }
        }
        let terrain_vertices = vertices.len();
        let mut matter=Vec::<[Vertex;3]>::new();
        let relative=|v:[f64;6]|std::array::from_fn(|k|if k<3 {(v[k]-camera[k]) as f32}else{v[k] as f32});
        if let Some(material)=material {
            for tri in material.chunks_exact(3) {matter.push(std::array::from_fn(|i|relative(tri[i])));}
        } else if let Some(rows)=surface["debris"].as_array() {
            for tri in rows.chunks_exact(3) {matter.push(std::array::from_fn(|i|relative(std::array::from_fn(|k|tri[i][k].as_f64().unwrap()))));}
        }
        let mut local = view.clone();
        local["position"] = json!([0, 0, 0]);
        local["far"] = json!(distance + terrain::RADIUS * 2.);
        local["near"] = json!(0.05);
        local["two_sided"] = json!(true);
        let mut out = super::projection::project(&vertices, &local);
        // Two-sided projection emits one triangle per input triangle. Nearby
        // terrain uses the spare alpha word for two fixed-point UV coordinates.
        for (face_index,(face,tri)) in out.iter_mut().zip(vertices[..terrain_vertices].chunks_exact(3)).enumerate() {
            pack_terrain_material(face,tri.try_into().unwrap(),rocks[face_index*3],camera);
        }

        let projector=super::projection::Projector::new(&local);
        for tri in matter {out.push(present_matter_triangle(&tri,&projector,camera,view,deep,&outdoor,&canopy,horizon));}
        if deep {
            for xy in [[[-1.,-1.],[1.,-1.],[1.,1.]],[[-1.,-1.],[1.,1.],[-1.,1.]]] {
                let mut face=[0.;24];
                for i in 0..3 {
                    face[i*4..i*4+4].copy_from_slice(&[xy[i][0],xy[i][1],0.99999,1.]);
                    face[12+i*4..16+i*4].copy_from_slice(&if view["diagnostic_cave_fullbright"]==true{[0.16,0.16,0.16,1.]}else{[0.004,0.008,0.016,1.]});
                }
                out.push(face);
            }
        }
        out.retain(in_frustum);
        Ok(out)
    })
}
fn in_frustum(t: &[f32; 24]) -> bool {
    if (0..3).all(|i| t[i * 4 + 3] <= 0.) {
        return false;
    }
    for axis in 0..3 {
        if crate::platform_profile::CURRENT.touch() && axis == 0 {
            continue;
        }
        if (0..3).all(|i| t[i * 4 + axis] > t[i * 4 + 3])
            || (0..3).all(|i| t[i * 4 + axis] < if axis == 2 { 0. } else { -t[i * 4 + 3] })
        {
            return false;
        }
    }
    true
}
fn push(g: &mut Geometry, points: [V; 3], color: [f32; 3], normal: Option<V>) {
    let n =
        normal.unwrap_or_else(|| unit(cross(sub(points[1], points[0]), sub(points[2], points[0]))));
    for p in points {
        let p = sub(p, g.origin);
        g.vertices.push([
            p[0] as f32,
            p[1] as f32,
            p[2] as f32,
            color[0],
            color[1],
            color[2],
        ]);
        g.normals.push(n);
        g.rocks.push(-1);
    }
}
fn distant_anchor(camera: V) -> V {
    let n = unit(camera);
    let axis = (0..3)
        .max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs()))
        .unwrap();
    let mut p = [0.; 3];
    p[axis] = n[axis].signum();
    for k in 0..3 {
        if k != axis {
            p[k] = (n[k] / n[axis].abs() * terrain::RADIUS / 32.).round() * 32. / terrain::RADIUS;
        }
    }
    unit(p)
}
fn ring(up: V, r: f64, count: usize) -> Vec<[f64; 6]> {
    sampled_ring(up, r, count, &terrain::height)
}
fn sampled_ring(up: V, r: f64, count: usize, height: &impl Fn(V)->f64) -> Vec<[f64; 6]> {
    let (east, north) = basis(up);
    let theta = r / terrain::RADIUS;
    let (st, ct) = theta.sin_cos();
    (0..count)
        .map(|j| {
            let (sa, ca) = (j as f64 / count as f64 * std::f64::consts::TAU).sin_cos();
            let n: V = std::array::from_fn(|k| up[k] * ct + (east[k] * ca + north[k] * sa) * st);
            let h = terrain::RADIUS + height(n);
            let p = n.map(|v| v * h);
            [p[0], p[1], p[2], 1., 1., 1.]
        })
        .collect()
}
fn connect(rings: &[Vec<[f64; 6]>], center: bool) -> Vec<[[f64; 6]; 3]> {
    let mut triangles = Vec::new();
    for (i, pair) in rings.windows(2).enumerate() {
        let a = &pair[0];
        let b = &pair[1];
        let ratio = b.len() / a.len();
        for j in 0..a.len() {
            let next = (j + 1) % a.len();
            let k = j * ratio;
            // Fan works for every integral refinement ratio, including the
            // first wide ring seen when flying far above the terrain.
            for s in 0..ratio {
                triangles.push([a[j], b[(k + s) % b.len()], b[(k + s + 1) % b.len()]]);
            }
            if !(center && i == 0) {
                triangles.push([a[j], b[(k + ratio) % b.len()], a[next]]);
            }
        }
    }
    triangles
}
fn extent(camera: V) -> f64 {
    let radius = terrain::RADIUS;
    let distance = dot(camera, camera).sqrt();
    ((radius / distance.max(radius + 0.1)).acos() * 1.6 + 0.001).clamp(0.002, 1.45) * radius
}
// Near rings retain their small support spacing. Beyond 8 km the old 20%
// growth skipped kilometres of relief; cap it through the visible regional
// landscape. The outer planet may become coarser, while remaining continuous.
fn next_distant_radius(r: f64) -> f64 {
    if r < 384. {r + 4.}
    else if r < 8192. {r + (r * 0.16).min(160.)}
    else if r < 32768. {(r + 256.).min(32768.)}
    // Grow from the same 256 m spacing at the transition, rather than
    // jumping straight to a multi-kilometre interval on the next ring.
    else {r + 256. + (r - 32768.) * 0.15}
}
fn distant_radii(start: f64, horizon: f64) -> Vec<f64> {
    let mut radii=vec![start];
    let mut r=next_distant_radius(start);
    while r < horizon {
        radii.push(r);
        r=next_distant_radius(r);
    }
    if horizon > start {radii.push(horizon);}
    radii
}

// Whole-ring refinement keeps adjacent sectors watertight. Test the actual
// relief at each radial midpoint against linear endpoint heights, independent
// of camera yaw. Extra rings have a fixed per-build allocation budget.
fn append_relief_rings(
    rings: &mut Vec<Vec<[f64;6]>>, a_radius: f64, a: &[[f64;6]],
    b_radius: f64, b: Vec<[f64;6]>, sample: &impl Fn(f64)->Vec<[f64;6]>,
    remaining: &mut usize,
) {
    if *remaining > 0 && b_radius-a_radius > 16. && a_radius >= 384. {
        let radius=(a_radius+b_radius)*0.5;
        let middle=sample(radius);
        let length=|p:&[f64;6]| dot([p[0],p[1],p[2]],[p[0],p[1],p[2]]).sqrt();
        let error=a.iter().zip(&b).zip(&middle).map(|((a,b),m)|
            (length(m)-(length(a)+length(b))*0.5).abs()).fold(0.,f64::max);
        let tolerance=(radius*0.001).max(1.);
        if error > tolerance {
            *remaining-=1;
            append_relief_rings(rings,a_radius,a,radius,middle.clone(),sample,remaining);
            append_relief_rings(rings,radius,&middle,b_radius,b,sample,remaining);
            return;
        }
    }
    rings.push(b);
}
fn build_distant(surface: &Value, camera: V, up: V, lod: i32) -> Result<Distant, String> {
    let field = Field::from_surface(surface)?;
    let radii=distant_radii(128.,extent(camera));
    let sample=|r|ring(up,r,512);
    let mut rings=vec![sample(radii[0])];
    let mut refinement_budget=96;
    for interval in radii.windows(2) {
        let a=rings.last().unwrap().clone();
        append_relief_rings(&mut rings,interval[0],&a,interval[1],sample(interval[1]),&sample,&mut refinement_budget);
    }
    let boundary = rings[0].clone();
    let triangles = terrain::material_domain::clip(connect(&rings, false), &field.domains);
    let mut geometry = finish(surface, camera, triangles, true);
    geometry.anchor = up.map(f64::to_bits);
    geometry.lod = lod;
    Ok(Distant { geometry:Arc::new(geometry), boundary })
}
fn build(
    surface: &Value,
    camera: V,
    altitude: f64,
    distant: Option<&Distant>,
) -> Result<Geometry, String> {
    let field = Field::from_surface(surface)?;
    if terrain::underground::deep_view(camera) {
        if let Some(cave)=&field.caves {
            let mut triangles=terrain::material_domain::clip(cave.mesh(camera,&[])?,&field.domains);
            triangles.extend(terrain::material_domain::shell(surface["edits"].as_array().map(Vec::as_slice).unwrap_or(&[]),field.caves.as_ref()));
            return Ok(finish(surface,camera,triangles,true));
        }
    }
    let up = terrain::mesh_anchor(camera);
    let extent = if distant.is_some() {
        64.
    } else {
        extent(camera)
    };
    // These rings are also sampled by the player support query. They are a
    // coarse mesh of the same material volume, not a second textured ground.
    let mut radii = vec![0.];
    let mut r = if altitude < 100. {
        0.5
    } else {
        (altitude * 0.02).max(1.)
    };
    while r < extent {
        radii.push(r);
        r = if r < 8. && altitude < 100. {
            r + 0.5
        } else if r < 96. && altitude < 100. {
            r + 2.
        } else if r < 128. {
            r * 1.20
        } else {
            next_distant_radius(r)
        };
    }
    radii.push(extent);
    // Keep the exact 64-sector, half-metre support patch near the feet.
    // Wider rings gain angular samples instead of kilometre-wide triangles.
    let segments = |r: f64| {
        if r <= 16. {
            64
        } else if r <= 32. {
            256
        } else {
            512
        }
    };
    let mut rings: Vec<Vec<_>> = radii.iter().map(|r| ring(up, *r, segments(*r))).collect();
    if let Some(distant) = distant {
        // Match both boundary polygons exactly. Intermediate radial samples
        // avoid one enormous, untexturable strip between independently anchored meshes.
        let inner = rings.last().unwrap().clone();
        let outer = &distant.boundary;
        for step in 1..32 {
            let t = step as f64 / 32.;
            rings.push(inner.iter().zip(outer).map(|(a,b)| {
                let up = unit(std::array::from_fn(|k| a[k]*(1.-t)+b[k]*t));
                let p = up.map(|x| x*(terrain::RADIUS+terrain::height(up)));
                [p[0],p[1],p[2],1.,1.,1.]
            }).collect());
        }
        rings.push(outer.clone());
    }
    let mut triangles = connect(&rings, true);
    if let Some(cave) = &field.caves {
        if cave.affected(camera, 32.) {
            triangles = cave.replace_patch(triangles, camera, &[])?;
        }
    }
    triangles = terrain::material_domain::clip(triangles, &field.domains);
    triangles.extend(terrain::material_domain::shell(
        surface["edits"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        field.caves.as_ref(),
    ));
    Ok(finish(
        surface,
        camera,
        triangles,
        altitude < 24.,
    ))
}
// Reuse the resting surface and grass. Only batches touching a removed cell
// need polygon clipping, and the newly exposed walls use the same lighting.
fn cut_geometry(base: &Geometry, cuts: &[Value], rest: &Value) -> Result<Geometry,String> {
    let domains = terrain::material_domain::from_edits(cuts);
    let mut g = base.clone();
    g.point_ids=std::sync::OnceLock::new();
    g.vertices.clear();
    g.normals.clear();
    g.rocks.clear();
    g.blocks.clear();
    for block in &base.blocks {
        let center = std::array::from_fn(|k| base.origin[k] + block.center[k]);
        let near: Vec<_> = domains.iter().filter(|d| d.distance(center) <= block.radius).cloned().collect();
        let start = g.vertices.len();
        if near.is_empty() {
            g.vertices.extend_from_slice(&base.vertices[block.start..block.end]);
            g.normals.extend_from_slice(&base.normals[block.start..block.end]);
            g.rocks.extend_from_slice(&base.rocks[block.start..block.end]);
        } else {
            for i in (block.start..block.end).step_by(3) {
                let tri = std::array::from_fn(|j| {
                    let v = base.vertices[i+j];
                    [base.origin[0]+v[0] as f64,base.origin[1]+v[1] as f64,base.origin[2]+v[2] as f64,
                        v[3] as f64,v[4] as f64,v[5] as f64]
                });
                for t in terrain::material_domain::clip(vec![tri], &near) {
                    for v in t {
                        g.vertices.push([(v[0]-base.origin[0]) as f32,(v[1]-base.origin[1]) as f32,
                            (v[2]-base.origin[2]) as f32,v[3] as f32,v[4] as f32,v[5] as f32]);
                        g.normals.push(base.normals[i]);
                        g.rocks.push(base.rocks[i]);
                    }
                }
            }
        }
        if g.vertices.len() > start {
            g.blocks.push(Block {start,end:g.vertices.len(),..block.clone()});
        }
    }
    let field = Field::from_surface(rest)?;
    let shell = terrain::material_domain::shell(cuts,field.caves.as_ref());
    let walls = finish(rest,base.origin,shell,true);
    let offset = g.vertices.len();
    g.vertices.extend(walls.vertices);
    g.normals.extend(walls.normals);
    g.rocks.extend(walls.rocks);
    g.blocks.extend(walls.blocks.into_iter().map(|b|Block {start:b.start+offset,end:b.end+offset,..b}));
    Ok(g)
}
fn surface_sample(p: V, camera: V, cover: Option<&terrain::surface_cover::Sampler<'_>>) -> MaterialSample {
    let mut sample=material_sample(p);
    if sample.original_surface {
        if let Some(color)=cover.and_then(|cover|cover.color(p)) {
            sample.color=color;
        }
        // Distant faces use a stable broad surface appearance. The
        // filter never changes height, collision or excavated walls.
        let appearance=surface_filter::filter(p,camera,
            surface_filter::Appearance {color:sample.color,normal:sample.normal},
            |candidate| {
                let up=unit(candidate);
                let radius = terrain::RADIUS + terrain::height(up);
                let point = up.map(|v| v * radius);
                let kind=world_field::substance(point);
                let color=cover.and_then(|cover|cover.color(point))
                    .unwrap_or_else(|| {
                        if sample.kind==Substance::Turf && sample.color==world_field::ROOT_COLOR && kind==Substance::Turf {
                            world_field::ROOT_COLOR
                        } else {kind.color_at(point)}
                    });
                (point,color)
            });
        sample.color=appearance.color;
        sample.normal=appearance.normal;
    }
    sample
}

// Classification and the eight-point footprint are independent per unique
// world position. Only precompute values here. The original serial pass
// still emits every triangle and applies lighting in exactly the same order.
fn parallel_samples(
    triangles: &[[[f64; 6]; 3]], camera: V, field: Option<&terrain::underground::Field>,
    workers: usize,
) -> HashMap<[u64; 3], MaterialSample> {
    let mut seen = std::collections::HashSet::new();
    let mut points = Vec::new();
    for v in triangles.iter().flatten() {
        let p = [v[0], v[1], v[2]];
        if seen.insert(p.map(f64::to_bits)) { points.push(p); }
    }
    drop(seen);
    let mut samples = HashMap::with_capacity(points.len());
    std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for index in 0..workers {
            let points = &points;
            // Interleave whole sectors so every job sees both near and far
            // material. Each sampler owns its thread-local tile lookups.
            let result = std::thread::Builder::new().name("mirror-surface".into())
                .stack_size(4*1024*1024).spawn_scoped(scope, move || {
                    let cover = field.and_then(terrain::surface_cover::Sampler::new);
                    points.chunks(512).skip(index).step_by(workers).flatten().map(|&p| {
                        (p.map(f64::to_bits), surface_sample(p, camera, cover.as_ref()))
                    }).collect::<Vec<_>>()
                });
            // Missing sectors use the same serial entry fallback below.
            if let Ok(job) = result { jobs.push(job); }
        }
        for job in jobs { samples.extend(job.join().expect("terrain material worker panicked")); }
    });
    samples
}

#[cfg(test)]
#[test]
fn parallel_material_matches_serial_at_shared_and_filtered_points() {
    let data = serde_json::from_str(include_str!("../../Terrain/Fixtures/caves.json")).unwrap();
    let field = terrain::underground::Field::parse(&data).unwrap().unwrap();
    let camera = [0., terrain::RADIUS+1.8, 0.];
    let rings = [8., 260., 1100.].map(|r| ring([0.,1.,0.],r,512));
    let triangles = connect(&rings, false);
    let computed = parallel_samples(&triangles, camera, Some(&field), 3);
    let cover = terrain::surface_cover::Sampler::new(&field);
    assert_eq!(computed.len(), 1536);
    for v in rings.iter().flatten() {
        let p = [v[0],v[1],v[2]];
        let a = computed[&p.map(f64::to_bits)];
        let b = surface_sample(p,camera,cover.as_ref());
        assert_eq!(a.kind,b.kind);
        assert_eq!(a.original_surface,b.original_surface);
        assert_eq!(a.color.map(f32::to_bits),b.color.map(f32::to_bits));
        assert_eq!(a.normal.map(f64::to_bits),b.normal.map(f64::to_bits));
    }
}

fn finish(
    surface: &Value,
    camera: V,
    mut triangles: Vec<[[f64; 6]; 3]>,
    texture: bool,
) -> Geometry {
    if surface["underground"]["theatre_basement"]==true && camera[1]>0. {
        crate::theatre::basement::trim_earth(&mut triangles);
    }
    let mut g = Geometry {
        point_ids:std::sync::OnceLock::new(),
        origin: camera,
        anchor: [0; 3],
        lod: 0,
        edits: surface["edits"].clone(),
        underground: surface["underground"].clone(),
        cave_window: terrain::underground::mesh_window(camera),
        vertices: Vec::new(),
        normals: Vec::new(),
        rocks: Vec::new(),
        blocks: Vec::new(),
    };
    let cover_field = Field::from_surface(surface).ok().and_then(|field|field.caves);
    let cover=cover_field.as_ref().and_then(terrain::surface_cover::Sampler::new);
    let workers = if triangles.len() >= 100_000 && crate::platform_profile::CURRENT.scene_workers()
        && std::env::var("WORMWOOD_GAME_MATERIAL_SYNC").as_deref() != Ok("1") {
        std::thread::available_parallelism().map_or(1, |n| (n.get()/2).clamp(1,8))
    } else { 1 };
    let mut substances = if workers > 1 {
        parallel_samples(&triangles, camera, cover_field.as_ref(), workers)
    } else { HashMap::new() };
    if workers == 1 && let Some(cover) = &cover {
        // Prime exact per-tile material data in parallel before the serial
        // mesh-color pass. Sampling, geometry and the eviction bound stay shared.
        cover.prime(triangles.iter().flatten().map(|p| [p[0], p[1], p[2]]));
    }
    for tri in triangles {
        let p = tri.map(|p| [p[0], p[1], p[2]]);
        let center: V = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.);
        let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let samples = p.map(|p| {
            *substances
                .entry(p.map(f64::to_bits))
                .or_insert_with(|| {
                    surface_sample(p, camera, cover.as_ref())
                })
        });
        let material = if samples[0].kind == samples[1].kind || samples[0].kind == samples[2].kind {
            samples[0].kind
        } else if samples[1].kind == samples[2].kind {
            samples[1].kind
        } else {
            world_field::substance(center)
        };
        let steep = dot(n, unit(center)).abs() < 0.65;
        let original_surface = samples.iter().all(|sample| sample.original_surface);
        let start = g.vertices.len();
        push(&mut g, p, [0.; 3], Some(n));
        if material == Substance::Stone && terrain::cave_formations::mineral_color(center).is_none() {
            g.rocks[start..].fill(terrain::rock::kind(center));
        }
        // Base material is a world-space field at every resolution. The rendered
        // triangle's slope and size must not turn a bank from grass into soil.
        // Newly exposed cuts keep the face-based root-mat side appearance.
        for (vertex, sample) in g.vertices[start..].iter_mut().zip(samples) {
            let tint = if !original_surface && sample.kind == Substance::Turf && steep {
                world_field::ROOT_COLOR
            } else {
                sample.color
            };
            vertex[3..].copy_from_slice(&tint);
        }
        if original_surface {
            // Shared world-space normals keep lighting independent of face size.
            for (normal, sample) in g.normals[start..].iter_mut().zip(samples) {
                *normal = sample.normal;
            }
        }
        // Only unresolved grain detail fades as triangles become larger.
        let edge_squared = (0..3).map(|i| {
            let edge = sub(p[i], p[(i + 1) % 3]);
            dot(edge, edge)
        }).fold(0.0_f64, f64::max);
        let coarse = ((edge_squared.sqrt() - 1.) / 7.).clamp(0., 1.) as f32;
        // Bake the diffuse pattern in world space, so adjoining faces meet
        // cleanly and the grain stays put when the camera moves.
        if texture && coarse < 1. && material != Substance::Stone {
            for (v, point) in g.vertices[start..].iter_mut().zip(p) {
                let [x,y,z] = point;
                let mottling = (x*1.7 + y*0.9).sin() * (z*2.3-y*0.6).cos();
                let grain = match material {
                    Substance::Stone | Substance::Bedrock => (y*15.0 + z*0.8 + mottling).sin(),
                    _ => (x*8.0-z*5.0+y*3.0).sin(),
                };
                let shade = 1.0 + (1.0 - coarse) * (0.12*mottling + 0.055*grain) as f32;
                for channel in &mut v[3..] { *channel *= shade; }
            }
        }
    }
    // Spatially coherent batches are rejected before per-vertex lighting and
    // projection. Rebuilt only with geometry, not for every camera rotation.
    for start in (0..g.vertices.len()).step_by(96) {
        let end = (start + 96).min(g.vertices.len());
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &g.vertices[start..end] {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k] as f64);
                hi[k] = hi[k].max(v[k] as f64);
            }
        }
        let center = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
        let radius = dot(sub(hi, center), sub(hi, center)).sqrt();
        g.blocks.push(Block {
            start,
            end,
            center,
            radius,
        });
    }
    g
}

#[cfg(test)]
mod scene_cpu_terrain_tests {
    use super::*;
    #[test]
    fn scene_cpu_fused_terrain_matches_original_with_motion_light_edits_and_caves() {
        let caves:Value=serde_json::from_str(include_str!("../../Terrain/Fixtures/caves.json")).unwrap();
        for (camera,yaw,pitch,underground,edits) in [
            ([0.,terrain::RADIUS+1.8,0.],0.,0.,Value::Null,json!([])),
            ([2.25,terrain::RADIUS+1.8,-1.5],1.1,0.15,Value::Null,json!([])),
            ([30.,terrain::RADIUS+85.,-50.],3.14,-0.25,Value::Null,json!([])),
            ([0.,terrain::RADIUS+1.8,0.],0.,0.,caves.clone(),json!([])),
            ([0.,terrain::RADIUS-40.,0.],0.2,0.1,caves.clone(),json!([])),
            ([0.,terrain::RADIUS+1.8,0.],0.,0.,Value::Null,json!([{"normal":[0.,1.,0.],"radius":2.,"depth":0.8,"mined":true}])),
        ] {
            let skin=[[camera[0]-0.2,camera[1]-0.2,camera[2]-1.,0.4,0.3,0.2],
                [camera[0]+0.2,camera[1]-0.2,camera[2]-1.,0.4,0.3,0.2],
                [camera[0],camera[1]+0.2,camera[2]-1.,0.4,0.3,0.2]];
            let surface=json!({"edits":edits,"debris":[],"underground":underground});
            for fraction in [0.,0.5] {
                let view=json!({"position":camera,"yaw":yaw,"pitch":pitch,"aspect":1.6,"day_night":{"fraction":fraction}});
                let old=reference_planet(&view,&surface,Some(&skin)).unwrap();
                let new=planet(&view,&surface,Some(&skin)).unwrap();
                assert_eq!(old.len(),new.len(),"{camera:?}");
                for (i,(a,b)) in old.iter().zip(&new).enumerate() {assert_eq!(a.map(f32::to_bits),b.map(f32::to_bits),"face {i} camera {camera:?}");}
            }
        }
    }
}

// Share immutable accepted geometry; only per-camera output belongs to a job.
// Contiguous block spans preserve the exact original face and draw order.
struct ProjectionInput {
    // Ordered (geometry, block) references, never a reordered triangle batch.
    // None keeps the original serial/frustum path as an equivalence check.
    visible:Option<Vec<(usize,usize)>>,
    geometries:Vec<Arc<Geometry>>,view:Value,camera:V,deep:bool,
    // One immutable spatial lookup per accepted view, shared by all spans.
    canopy:Arc<crate::vegetation::canopy::Canopy>,
}
type PointLightingCache=HashMap<[u32;3],[f64;2]>;
#[derive(Default)]
struct StablePointLighting {
    indexed:IndexedProjection,points:PointLightingCache,camera:Option<[u64;3]>,geometries:Vec<Arc<Geometry>>,range:std::ops::Range<usize>,
}
// The view owns direct light, canopy motion, season and fog. Cache the final
// RGB for one projection only. At hard edges or tint changes adjacent faces
// may share the point's canopy sample, but each must shade its own corner.
#[derive(Clone, Copy, Default)]
enum ViewShade {
    #[default]
    Pending,
    Shared([f32; 3]),
    Seam([f64; 3]),
}
#[derive(Clone,Default)]
struct IndexedPoint {projection_epoch:u64,light_epoch:u64,clip:[f32;4],lighting:[f64;2],shade:ViewShade}
#[derive(Default)]
struct IndexedProjection {sources:Vec<Arc<Geometry>>,points:Vec<Vec<IndexedPoint>>,epoch:u64,light_epoch:u64,camera:Option<[u64;3]>}
#[derive(Clone)]
struct GeometryPoints {
    ids: Vec<usize>,
    uniform: Vec<bool>,
    litter: Vec<f64>,
}
fn geometry_point_ids(g: &Geometry) -> &GeometryPoints {
    g.point_ids.get_or_init(|| {
        // Classify once on the immutable mesh. A material cut or streamed
        // replacement gets a fresh index, even if it reuses old positions.
        // Most interior points occur in six neighboring corners. Avoid
        // repeatedly growing and rehashing a large distant patch on arrival.
        let estimate = g.vertices.len() / 6;
        let mut points = HashMap::with_capacity(estimate);
        let mut uniform = Vec::with_capacity(estimate);
        let mut floor=crate::vegetation::canopy::ForestFloor::default();
        let mut litter=Vec::with_capacity(estimate);
        let ids = g.vertices.iter().enumerate().map(|(i, v)| {
            let position = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
            let (id, first) = *points.entry(position).or_insert_with(|| {
                uniform.push(true);
                litter.push(floor.cover(std::array::from_fn(|k|g.origin[k]+v[k] as f64)));
                (uniform.len() - 1, i)
            });
            if i != first && uniform[id] {
                uniform[id] = (3..6).all(|k| v[k].to_bits() == g.vertices[first][k].to_bits())
                    && g.normals[i].map(f64::to_bits) == g.normals[first].map(f64::to_bits);
            }
            id
        }).collect();
        GeometryPoints { ids, uniform, litter }
    })
}
fn prepare_indexed(cache:&mut IndexedProjection,input:&ProjectionInput,persistent:bool) {
 let same=cache.sources.len()==input.geometries.len()&&cache.sources.iter().zip(&input.geometries).all(|(a,b)|Arc::ptr_eq(a,b));
 if !same {
  // Replacing a streamed near tile must not discard point tables for the
  // unchanged distant geometry. Retain only this input's live allocations.
  let mut previous=std::mem::take(&mut cache.points);
  cache.points=input.geometries.iter().map(|g|{
      if let Some(i)=cache.sources.iter().position(|old|Arc::ptr_eq(old,g)) {
          if !previous[i].is_empty() {return std::mem::take(&mut previous[i]);}
      }
      vec![IndexedPoint::default();geometry_point_ids(g).uniform.len()]
  }).collect();
  cache.sources.clone_from(&input.geometries);
 }
 if cache.epoch==u64::MAX||cache.light_epoch==u64::MAX {for points in &mut cache.points{points.fill(IndexedPoint::default());}cache.epoch=0;cache.light_epoch=0;}
 cache.epoch+=1;
 let camera=input.camera.map(f64::to_bits);
 if !persistent||cache.camera!=Some(camera){cache.light_epoch+=1;}
 cache.camera=Some(camera);
}
thread_local!{static POINT_LIGHTING_CACHE:RefCell<StablePointLighting>=RefCell::new(StablePointLighting::default());}
fn indexed_projection(light_cache: bool) -> bool {
    light_cache && std::env::var("WORMWOOD_GAME_INDEXED_PROJECTION").as_deref() != Ok("0")
}

fn vertex_light_cache(deep: bool) -> bool {
    !deep && std::env::var("WORMWOOD_GAME_VERTEX_LIGHT_CACHE").as_deref() != Ok("0")
}

// A streamed patch is complete only once its shared-corner index is ready.
// Building that index on first draw blocks all projection workers on the
// same OnceLock. The stream worker can do this while the last accepted mesh
// is still being drawn. Camera and lighting values stay on the draw path.
fn index_streamed_meshes(cache: &Cache) {
    for mesh in cache.near.iter().chain(cache.distant.iter().map(|d| &d.geometry)) {
        geometry_point_ids(mesh);
    }
}
fn project_span(input:&ProjectionInput,range:std::ops::Range<usize>)->Result<Vec<[f32;24]>,String>{
    // Shared vertices reuse exact results. Projection is refreshed for every
    // job; lighting may survive only the exact eye/immutable-geometry key below.
    // Camera-relative rounding and world changes keep the original equations.
    POINT_LIGHTING_CACHE.with(|cache|{
        let mut cache=cache.borrow_mut();
        let enabled=vertex_light_cache(input.deep);
        // Fog/exposure depend on the exact eye and accepted geometry, not yaw,
        // pitch or light color. Mod-provided heights may change independently.
        let persistent=enabled&&!terrain::nightworld::enabled()
            &&std::env::var("WORMWOOD_GAME_STABLE_LIGHT_CACHE").as_deref()!=Ok("0");
        if indexed_projection(enabled) {
            prepare_indexed(&mut cache.indexed,input,persistent);
            return project_span_impl(input,range,None,Some(&mut cache.indexed));
        }
        let camera=input.camera.map(f64::to_bits);
        let same=persistent&&cache.camera==Some(camera)&&cache.range==range
            &&cache.geometries.len()==input.geometries.len()
            &&cache.geometries.iter().zip(&input.geometries).all(|(a,b)|Arc::ptr_eq(a,b));
        if !same {cache.points.clear();}
        cache.camera=Some(camera);cache.range=range.clone();cache.geometries.clone_from(&input.geometries);
        project_span_lit(input,range,enabled.then_some(&mut cache.points))
    })
}
fn point_lighting(v:Vertex,camera:V,deep:bool)->[f64;2] {
    let distance=v[..3].iter().map(|v|(*v as f64).powi(2)).sum::<f64>().sqrt();
    let fog=if deep{let t=((distance-24.)/10.).clamp(0.,1.);t*t*(3.-2.*t)}
        else{crate::base_system::layer_four::atmosphere::terrain_haze(distance)};
    let exposure=if deep{0.}else{terrain::underground::sky_exposure(std::array::from_fn(|i|camera[i]+v[i]as f64))};
    [fog,exposure]
}
fn project_span_lit(input:&ProjectionInput,range:std::ops::Range<usize>,point_cache:Option<&mut PointLightingCache>)->Result<Vec<[f32;24]>,String>{
    project_span_impl(input,range,point_cache,None)
}
fn project_span_impl(input:&ProjectionInput,range:std::ops::Range<usize>,mut point_cache:Option<&mut PointLightingCache>,mut indexed:Option<&mut IndexedProjection>)->Result<Vec<[f32;24]>,String>{
    let view=&input.view;let camera=input.camera;let deep=input.deep;
    let distance=dot(camera,camera).sqrt();
    let lighting=crate::base_system::layer_four::atmosphere::Lighting::from_view(view);
    let horizon=crate::base_system::layer_four::atmosphere::palette(lighting.fraction,1.);
        let fullbright=view["diagnostic_cave_fullbright"]==true;
        let outdoor=surface_illumination::Illumination::new(&lighting);
        let canopy=input.canopy.as_ref();
        let day=view["calendar"]["day_of_year"].as_f64().unwrap_or(180.);
        let mut lit = |v: Vertex, n: V, prepared:Option<[f64;2]>, canopy_light:Option<[f64;3]>| -> [f32;3] {
            let world=std::array::from_fn(|i|camera[i]+v[i] as f64);
            let diffuse=outdoor.ground([v[3] as f64,v[4] as f64,v[5] as f64],n,canopy_light.unwrap_or_else(||canopy.lighting(world)),world,day);
            let [fog,exposure]=if let Some(prepared)=prepared{prepared}else if let Some(cache)=point_cache.as_deref_mut(){
                *cache.entry([v[0].to_bits(),v[1].to_bits(),v[2].to_bits()])
                    .or_insert_with(||point_lighting(v,camera,deep))
            }else{point_lighting(v,camera,deep)};
            std::array::from_fn(|k| {
                (diffuse[k]
                    * exposure
                    * (1. - fog)
                    + if deep {[0.004,0.008,0.016][k]*fog} else {horizon[k]*fog*exposure}) as f32
            })
        };

    let mut local=view.clone();local["position"]=json!([0,0,0]);local["far"]=json!(distance+terrain::RADIUS*2.);
    local["near"]=json!(0.05);local["two_sided"]=json!(true);
    let projector=super::projection::Projector::new(&local);
    let mut out=PROJECT_OUTPUT.with(|slot|std::mem::take(&mut *slot.borrow_mut()));
    out.clear();out.reserve(range.len()*32);
    if range.start==0 && view["scene_sky_first"]==true {out.extend(lighting.sky(view));}
    let mut project_block=|gi:usize,block:&Block| {
            let g=&input.geometries[gi];
            let point_ids=geometry_point_ids(g);
            let shift=sub(g.origin,camera);
                for start in (block.start..block.end).step_by(3) {
                    let tri:[Vertex;3]=std::array::from_fn(|i| {
                        let mut v=g.vertices[start+i];
                        for k in 0..3 {v[k]=(v[k] as f64+shift[k]) as f32;}
                        v
                    });
                    let mut face=if let Some(cache)=indexed.as_deref_mut(){
                        let ids=&point_ids.ids;
                        let mut face=[0.;24];
                        for i in 0..3 {
                            let point=&mut cache.points[gi][ids[start+i]];
                            if point.projection_epoch!=cache.epoch {
                                point.clip=projector.position([tri[i][0],tri[i][1],tri[i][2]]);point.projection_epoch=cache.epoch;
                                point.shade=ViewShade::Pending;
                            }
                            face[i*4..i*4+4].copy_from_slice(&point.clip);
                            face[12+i*4..15+i*4].copy_from_slice(&tri[i][3..]);face[15+i*4]=1.;
                        }
                        face
                    }else{projector.triangle(&tri).unwrap()};
                    // Same final homogeneous clipping predicate as before.
                    // Reject hidden faces before expensive fog/color work.
                    if !in_frustum(&face) {continue;}
                    // Full-bright inspection keeps the original projected albedo.
                    if !fullbright {
                        for (i, &v) in tri.iter().enumerate() {
                            let normal = g.normals[start+i];
                            let rgb = if let Some(cache) = indexed.as_deref_mut() {
                                let points = point_ids;
                                let id = points.ids[start+i];
                                let point = &mut cache.points[gi][id];
                                match point.shade {
                                    ViewShade::Shared(rgb) => rgb,
                                    ViewShade::Seam(light) => lit(v, normal, Some(point.lighting), Some(light)),
                                    ViewShade::Pending => {
                                        if point.light_epoch != cache.light_epoch {
                                            point.lighting = point_lighting(v, camera, deep);
                                            point.light_epoch = cache.light_epoch;
                                        }
                                        let light = canopy.ground_light(std::array::from_fn(|k| camera[k]+v[k] as f64),points.litter[id]);
                                        let rgb = lit(v, normal, Some(point.lighting), Some(light));
                                        point.shade = if points.uniform[id] { ViewShade::Shared(rgb) }
                                            else { ViewShade::Seam(light) };
                                        rgb
                                    }
                                }
                            } else {
                                let points=point_ids;
                                let light=canopy.ground_light(std::array::from_fn(|k|camera[k]+v[k] as f64),points.litter[points.ids[start+i]]);
                                lit(v, normal, None, Some(light))
                            };
                            face[12+i*4..15+i*4].copy_from_slice(&rgb);
                        }
                    }
                    pack_terrain_material(&mut face,&tri,g.rocks[start],camera);
                    out.push(face);
                }
    };
    if let Some(visible)=&input.visible {
        for &(gi,bi) in &visible[range] {project_block(gi,&input.geometries[gi].blocks[bi]);}
    } else {
        let culler=crate::vegetation::forest::View::from_input(view)?;
        let mut block_index=0;
        for (gi,g) in input.geometries.iter().enumerate(){
            for block in &g.blocks {
                let i=block_index;block_index+=1;
                if !range.contains(&i) {continue;}
                let center=std::array::from_fn(|k|g.origin[k]+block.center[k]);
                if culler.visible(center,block.radius){project_block(gi,block);}
            }
        }
    }

    audit_terrain_materials(&out, input.camera, &input.view, "landform");
    Ok(out)
}
/// Explicit bounded capture aid. Never enabled by production settings; avoids
/// adding file writes or per-vertex logging to the normal presentation path.
pub(super) fn audit_terrain_materials(faces:&[[f32;24]],camera:V,view:&Value,stage:&str) {
    use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};
    static CAPTURES:AtomicUsize=AtomicUsize::new(0);
    static DUMPED:AtomicBool=AtomicBool::new(false);
    if std::env::var("WORMWOOD_TERRAIN_MATERIAL_AUDIT").as_deref()!=Ok("1") {return;}
    if stage=="landform" {return;}
    // The bounded vegetation replay first prepares the theatre. Save the
    // diagnostic allowance for its actual forest/meadow camera after that.
    if std::env::var_os("WORMWOOD_VEGETATION_REVIEW").is_some() && camera[0].abs()<500. {return;}
    if stage=="composed_scene" && !DUMPED.swap(true,Ordering::Relaxed) {
        if let Some(folder)=std::env::var_os("WORMWOOD_OUTPUT_ROOT") {
            let folder=std::path::PathBuf::from(folder);
            let bytes:Vec<u8>=faces.iter().flatten().flat_map(|v|v.to_le_bytes()).collect();
            let result=(||->Result<(),String>{
                std::fs::write(folder.join("terrain-composed.bin"),bytes).map_err(|e|e.to_string())?;
                let info=json!({"view":view,"triangle_count":faces.len(),"format":"little-endian f32, 24 floats per triangle: 12 clip-position then 12 RGBA/material"});
                std::fs::write(folder.join("terrain-composed-view.json"),serde_json::to_vec_pretty(&info).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
            })();
            if let Err(error)=result {eprintln!("terrain material audit dump failed: {error}");}
        }
    }
    let capture=CAPTURES.fetch_add(1,Ordering::Relaxed);
    if capture>=6{return;}
    let mut nearest:Vec<_>=faces.iter().filter(|f|f[15]>0.&&f[3]>0.&&f[7]>0.&&f[11]>0.).collect();
    nearest.sort_by(|a,b| (a[3]+a[7]+a[11]).total_cmp(&(b[3]+b[7]+b[11])));
    let samples:Vec<_>=nearest.iter().take(12).map(|face|face.as_slice()).collect();
    let pixel_hits:Vec<_>=[[-0.65f64,-0.5],[-0.4,-0.7],[-0.8,0.0]].into_iter().map(|pixel| {
        let mut hits=Vec::new();
        for (index,f) in faces.iter().enumerate() {
            if [f[3],f[7],f[11]].iter().any(|w|*w<=0.) {continue;}
            let xy:[[f64;2];3]=std::array::from_fn(|i|[f[i*4] as f64/f[i*4+3] as f64,f[i*4+1] as f64/f[i*4+3] as f64]);
            let d=(xy[1][1]-xy[2][1])*(xy[0][0]-xy[2][0])+(xy[2][0]-xy[1][0])*(xy[0][1]-xy[2][1]);
            if d.abs()<1e-14 {continue;}
            let a=((xy[1][1]-xy[2][1])*(pixel[0]-xy[2][0])+(xy[2][0]-xy[1][0])*(pixel[1]-xy[2][1]))/d;
            let b=((xy[2][1]-xy[0][1])*(pixel[0]-xy[2][0])+(xy[0][0]-xy[2][0])*(pixel[1]-xy[2][1]))/d;
            let weights=[a,b,1.-a-b];
            if weights.iter().any(|w|*w< -1e-7) {continue;}
            let depth=(0..3).map(|i|weights[i]*f[i*4+2] as f64/f[i*4+3] as f64).sum::<f64>();
            if !(0. ..=1.).contains(&depth) {continue;}
            let divisor=(0..3).map(|i|weights[i]/f[i*4+3] as f64).sum::<f64>();
            let rgb:[f64;3]=std::array::from_fn(|k|(0..3).map(|i|weights[i]*f[12+i*4+k] as f64/f[i*4+3] as f64).sum::<f64>()/divisor);
            hits.push((depth,index,rgb,f));
        }
        hits.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        json!({"ndc":pixel,"nearest":hits.iter().take(4).map(|(depth,index,rgb,f)|json!({"index":index,"depth":depth,"rgb":rgb,"tag":f[15],"clip_rgba":f.as_slice()})).collect::<Vec<_>>()})
    }).collect();
    eprintln!("terrain_material_audit {}",json!({
        "capture":capture,"camera":camera,"stage":stage,
        "view":{"forward":view["forward"],"up":view["up"],"aspect":view["aspect"],"fullbright":view["diagnostic_cave_fullbright"]},
        "faces":faces.len(),"soil_tagged":faces.iter().filter(|f|f[15]>=4096.).count(),
        "rock_tagged":faces.iter().filter(|f|f[15]<=-4096.).count(),
        "plain":faces.iter().filter(|f|f[15]==1.).count(),"nearest_clip_rgba":samples,"pixel_hits":pixel_hits
    }));
}
struct ProjectionWorker{
 input:Option<mpsc::SyncSender<(Arc<ProjectionInput>,std::ops::Range<usize>,Vec<[f32;24]>)>>,
 recycle:Vec<[f32;24]>,
 output:mpsc::Receiver<Result<Vec<[f32;24]>,String>>,
 thread:Option<std::thread::JoinHandle<()>>,
}
impl ProjectionWorker{
 fn new()->Result<Self,String>{
  let(tx,rx)=mpsc::sync_channel::<(Arc<ProjectionInput>,std::ops::Range<usize>,Vec<[f32;24]>)>(1);
  let(done_tx,done_rx)=mpsc::sync_channel(1);
  let thread=std::thread::Builder::new().name("mirror-project-terrain".into()).spawn(move||{
   let trace=std::env::var_os("WORMWOOD_GAME_MEASURE_SPANS").is_some();
   while let Ok((input,range,recycle))=rx.recv(){
    recycle_projection_output(recycle);
    let _scope=crate::host::performance_telemetry::Scope::new(crate::host::performance_telemetry::Category::GameGraphics);
    let start=trace.then(std::time::Instant::now);
    let result=project_span(&input,range.clone());
    if let Some(start)=start {
        eprintln!("terrain-span first={} blocks={} faces={} micros={}",range.start,range.len(),
            result.as_ref().map_or(0,|v|v.len()),start.elapsed().as_micros());
    }
    if done_tx.send(result).is_err(){break;}
   }
  }).map_err(|e|format!("terrain projection pool: {e}"))?;
  Ok(Self{input:Some(tx),output:done_rx,thread:Some(thread),recycle:Vec::new()})
 }
}
impl Drop for ProjectionWorker{fn drop(&mut self){self.input.take();if let Some(thread)=self.thread.take(){let _=thread.join();}}}
thread_local!{static PROJECT_OUTPUT:RefCell<Vec<[f32;24]>>=const{RefCell::new(Vec::new())};}
pub(super) fn recycle_projection_output(buffer:Vec<[f32;24]>){PROJECT_OUTPUT.with(|slot|*slot.borrow_mut()=buffer);}
thread_local!{static PROJECTION_POOL:RefCell<Vec<ProjectionWorker>>=const{RefCell::new(Vec::new())};}
/// Partition the work *after* conservative visibility testing. Dividing the
/// unculled terrain by block count can give one thread the whole camera view.
/// Whole blocks and stable contiguous ranges keep sky, winding and draw order.
fn visible_ranges(input:&mut ProjectionInput)->Result<[usize;4],String>{
    let culler=crate::vegetation::forest::View::from_input(&input.view)?;
    let mut visible=Vec::new();
    let mut weight=0;
    for (gi,g) in input.geometries.iter().enumerate(){
        for (bi,b) in g.blocks.iter().enumerate(){
            let center=std::array::from_fn(|k|g.origin[k]+b.center[k]);
            if culler.visible(center,b.radius) {
                visible.push((gi,bi));
                weight+=b.end-b.start;
            }
        }
    }
    let mut cuts=[0,0,0,visible.len()];
    let mut sum=0;
    let mut next=1;
    for (i,&(gi,bi)) in visible.iter().enumerate(){
        let b=&input.geometries[gi].blocks[bi];
        sum+=b.end-b.start;
        if next<3 && sum*3>=weight*next {cuts[next]=i+1; next+=1;}
    }
    if visible.len()>=3 {
        cuts[1]=cuts[1].clamp(1,visible.len()-2);
        cuts[2]=cuts[2].clamp(cuts[1]+1,visible.len()-1);
    }
    input.visible=Some(visible);
    Ok(cuts)
}

fn project_parallel(geometries:Vec<Arc<Geometry>>,view:&Value,camera:V,deep:bool,canopy:Arc<crate::vegetation::canopy::Canopy>,alongside: impl FnOnce())->Result<Vec<[f32;24]>,String>{
 let blocks=geometries.iter().map(|g|g.blocks.len()).sum::<usize>();
 let mut input=ProjectionInput{visible:None,geometries,view:view.clone(),camera,deep,canopy};
 // Preserve exact contiguous face order while projecting independent blocks.
 // Small jobs and single-core machines retain the serial path; 0 is the
 // explicit reference override for equivalence checks and measurements.
 if cfg!(test)||blocks<96||std::thread::available_parallelism().map_or(true,|n|n.get()<4)
     ||std::env::var("WORMWOOD_GAME_PROJECTION_PARALLEL").as_deref()==Ok("0"){
  alongside();
  return project_span(&input,0..blocks);
 }
 let cuts=if std::env::var("WORMWOOD_GAME_BALANCE_TERRAIN").as_deref()==Ok("0"){
     [0,blocks/3,blocks*2/3,blocks]
 }else{
     let ranges=visible_ranges(&mut input)?;
     // One owner for the sky even when the entire terrain is behind the eye.
     if ranges[3]<24 {alongside();return project_span(&input,0..ranges[3]);}
     ranges
 };
 let input=Arc::new(input);
 PROJECTION_POOL.with(|pool|{
  let mut pool=pool.borrow_mut();while pool.len()<3{pool.push(ProjectionWorker::new()?);}
  for (i,worker) in pool.iter_mut().enumerate(){
   worker.input.as_ref().unwrap().send((input.clone(),cuts[i]..cuts[i+1],std::mem::take(&mut worker.recycle))).map_err(|_|"terrain projector terminated".to_owned())?;
  }
  // The coordinator can prepare this view's vegetation while the spans run.
  // It uses no projection workers, Host calls, or graphics API. Each span has
  // a dedicated one-result channel, drained below in the original order.
  alongside();
  let mut output=PROJECT_OUTPUT.with(|slot|std::mem::take(&mut *slot.borrow_mut()));output.clear();let mut failure=None;
  for worker in pool.iter_mut(){
   match worker.output.recv().map_err(|_|"terrain projector terminated".to_owned()).and_then(|r|r){
    Ok(mut faces)=>{output.append(&mut faces);worker.recycle=faces;},Err(error)=>{failure=Some(error);},
   }
  }
  if let Some(error)=failure{Err(error)}else{Ok(output)}
 })
}

#[cfg(test)]mod parallel_projection_tests {
 use super::*;
 #[test]
 fn shared_corner_shades_match_uncached_seams_and_view_changes() {
    let camera = [0., terrain::RADIUS + 2., 0.];
    let corners = [
        [-1., 0., -4., 0.3, 0.4, 0.2],
        [ 1., 0., -4., 0.3, 0.4, 0.2],
        [ 0., 1., -4., 0.3, 0.4, 0.2],
    ];
    let mut mesh = Geometry {
        point_ids: std::sync::OnceLock::new(), origin: camera, anchor: [0;3],
        lod: 0, edits: json!([]), underground: Value::Null, cave_window: [0;3],
        vertices: corners.repeat(2), normals: vec![[0.,1.,0.];6], rocks: vec![-1;6],
        blocks: vec![Block {start:0, end:6, center:[0.,0.,-4.], radius:2.}],
    };
    // Coincident corners can have a hard edge, a tint change, or one shared shade.
    mesh.normals[3] = [1.,0.,0.];
    mesh.vertices[4][3] = 0.8;
    assert_eq!(geometry_point_ids(&mesh).uniform, [false, false, true]);
    let mut input = ProjectionInput {
        visible: Some(vec![(0,0)]), geometries: vec![Arc::new(mesh)],
        view: json!({"position":camera,"yaw":0.,"pitch":0.,"aspect":1.6}),
        camera, deep: false, canopy: Arc::new(crate::vegetation::canopy::Canopy::default()),
    };
    let mut cache = IndexedProjection::default();
    for (dx, fraction, fullbright) in [(0.,0.5,false), (0.,0.2,false), (0.137,0.3,true), (0.137,0.6,false)] {
        input.camera[0] = dx;
        input.view["position"] = json!(input.camera);
        input.view["day_night"] = json!({"fraction":fraction});
        input.view["diagnostic_cave_fullbright"] = json!(fullbright);
        prepare_indexed(&mut cache, &input, true);
        let actual = project_span_impl(&input, 0..1, None, Some(&mut cache)).unwrap();
        let reference = project_span_lit(&input, 0..1, None).unwrap();
        assert_eq!(actual.len(), 2);
        assert_eq!(actual, reference);
        if !fullbright {
            assert!(matches!(cache.points[0][2].shade, ViewShade::Shared(_)));
            assert!(matches!(cache.points[0][1].shade, ViewShade::Seam(_)));
        }
    }
 }
 #[test]fn exterior_accepted_mesh_stays_bounded_during_fast_turn_back(){
  let camera=[1.9316450851616325,6371002.039256963,-97.20798567522479];
  let surface=json!({"edits":[],"debris":[]});
  let distance=dot(camera,camera).sqrt();let altitude=(distance-terrain::RADIUS-terrain::height(unit(camera))).max(0.);
  let mut highest=terrain::height([0.,1.,0.]);
  for x in -8..=8 {for z in -8..=8 {if x*x+z*z<=64 {highest=highest.max(terrain::height(unit([x as f64*10.,terrain::RADIUS,z as f64*10.])));}}}
  let origin=[0.,terrain::RADIUS+highest+0.5,0.];
  let venue=crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  for heading in [0.,1.,2.,3.,4.,5.] {
   let mut cache=Cache::default();
   let warm=json!({"position":camera,"yaw":heading,"pitch":0.,"aspect":1.6});
   prepare_cache(&mut cache,&warm,&surface,camera,altitude,(altitude/8.)as i32,terrain::mesh_anchor(camera).map(f64::to_bits),false).unwrap();
   assert!(Arc::ptr_eq(cache.near.as_ref().unwrap(), cache.unmined.as_ref().unwrap()));
   index_streamed_meshes(&cache);
   assert!(cache.near.as_ref().unwrap().point_ids.get().is_some());
   assert!(cache.distant.as_ref().unwrap().geometry.point_ids.get().is_some());
   let view=json!({"position":camera,"yaw":0.,"pitch":0.,"aspect":1.6,
    "right":[-0.9896787608671664,0.000002486574636477075,0.14330369947160168],
    "up":[-0.011330833300355305,0.9968678134895165,-0.07826988338658865],
    "forward":[0.14285504018112113,0.07908579153329359,0.9865788742277035]});
   let geometries:Vec<_>=std::iter::once(cache.near.unwrap()).chain(cache.distant.map(|d|d.geometry)).collect();
   let blocks=geometries.iter().map(|g|g.blocks.len()).sum();
   let projected=project_span(&ProjectionInput{visible:None,geometries,view:view.clone(),camera,deep:false,canopy:Arc::new(crate::vegetation::canopy::Canopy::default())},0..blocks).unwrap();
   let venue=super::super::theatre_mesh(origin,&venue.vertices,&view).unwrap();
   let count=projected.len()+venue.len()+2;
   eprintln!("accepted heading {heading}: terrain {}, venue {}, total {count}",projected.len(),venue.len());
   assert!(projected.iter().flatten().all(|v|v.is_finite()));
   assert!(count<=crate::scene_limits::MAX_SCENE_TRIANGLES,"accepted mesh exceeded scene storage on fast turn: {count}");
  }
 }
 #[test]fn parallel_spans_preserve_exact_serial_vertices_and_face_order(){
  let geometry=Geometry{point_ids:std::sync::OnceLock::new(),origin:[0.,terrain::RADIUS,0.],anchor:[0;3],lod:0,edits:json!([]),underground:Value::Null,cave_window:[0;3],
   vertices:vec![[-1.,0.,-4.,0.3,0.4,0.2],[1.,0.,-4.,0.3,0.4,0.2],[0.,1.,-4.,0.3,0.4,0.2],[-1.,0.,-8.,0.6,0.2,0.1],[1.,0.,-8.,0.6,0.2,0.1],[0.,1.,-8.,0.6,0.2,0.1]],
   normals:vec![[0.,1.,0.];6],rocks:vec![-1;6],blocks:vec![Block{start:0,end:3,center:[0.,0.,-4.],radius:2.},Block{start:3,end:6,center:[0.,0.,-8.],radius:2.}]};
  let input=Arc::new(ProjectionInput{visible:None,geometries:vec![Arc::new(geometry)],view:json!({"position":[0.,terrain::RADIUS,0.],"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}}),camera:[0.,terrain::RADIUS,0.],deep:false,canopy:Arc::new(crate::vegetation::canopy::Canopy::default())});
  let expected=project_span(&input,0..2).unwrap();assert!(!expected.is_empty());
  // Repeated views reuse only camera-independent point values. Compare each
  // result to the fully uncached equations after turning, relighting or moving.
  for (dx,yaw,fraction) in [(0.,0.2,0.5),(0.,-0.1,0.2),(0.25,0.,0.8),(0.,0.,0.5)] {
   let camera=[dx,terrain::RADIUS,0.];
   let mut current=ProjectionInput{visible:None,geometries:input.geometries.clone(),
    view:json!({"position":camera,"yaw":yaw,"pitch":0.,"aspect":1.6,"day_night":{"fraction":fraction}}),camera,deep:false,canopy:Arc::new(crate::vegetation::canopy::Canopy::default())};
   let got=project_span(&current,0..2).unwrap();
   let reference=project_span_lit(&current,0..2,None).unwrap();
   assert_eq!(got,reference);
   let cuts=visible_ranges(&mut current).unwrap();
   assert_eq!(project_span(&current,0..cuts[3]).unwrap(),reference);
  }

  // Distribute enough visible geometry to fill all three spans. The
  // same input goes through the original uncached serial reference.
  let mut distributed=ProjectionInput{visible:None,geometries:vec![input.geometries[0].clone();50],
      view:input.view.clone(),camera:input.camera,deep:false,canopy:input.canopy.clone()};
  let expected=project_span_lit(&distributed,0..100,None).unwrap();
  let cuts=visible_ranges(&mut distributed).unwrap();
  assert!(cuts.windows(2).all(|w| w[0]<w[1]));
  let input=Arc::new(distributed);
  let workers:Vec<_>=(0..3).map(|_|ProjectionWorker::new().unwrap()).collect();
  for (i,w) in workers.iter().enumerate(){w.input.as_ref().unwrap().send((input.clone(),cuts[i]..cuts[i+1],Vec::new())).unwrap();}
  let mut got=Vec::new();for w in workers{got.extend(w.output.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap());}
  assert_eq!(got,expected);
 }
}

fn prepare_cache(cache:&mut Cache,view:&Value,surface:&Value,camera:V,altitude:f64,lod:i32,anchor:[u64;3],deep:bool)->Result<(),String>{
        // Geometry follows the world anchor and edits, never the viewing direction.
        // Camera turns change projection and culling only.
        // Hills remain fixed while the precise two-metre support patch follows
        // the player. Only a short connecting annulus changes between them.
        let mut distant_changed = false;
        if !deep && altitude < 100. {
            let mut up = distant_anchor(camera);
            let near_up = terrain::mesh_anchor(camera);
            // The legacy local tangent basis changes reference axis near the
            // poles. Keep both seam rings on the same side of that boundary.
            if dot(basis(up).0, basis(near_up).0) < 0.99 {
                up = near_up;
            }
            let moved = cache.distant.as_ref().is_none_or(|d|
                d.geometry.anchor != up.map(f64::to_bits) || d.geometry.lod != lod);
            if moved || cache.near.as_ref().is_none_or(|g| g.edits != surface["edits"]) {
                // Cuts entirely inside the inner ring cannot alter distant triangles.
                let mut distant_surface = surface.clone();
                let center = up.map(|x| x * (terrain::RADIUS + terrain::height(up)));
                if let Some(edits) = distant_surface["edits"].as_array_mut() {
                    edits.retain(|e| terrain::material_domain::Domain::parse(e)
                        .is_none_or(|d| !d.mined || d.distance(center) > 68.));
                }
                if moved || cache.distant.as_ref().is_none_or(|d|d.geometry.edits != distant_surface["edits"]) {
                    cache.distant = Some(build_distant(&distant_surface, camera, up, lod)?);
                    distant_changed = true;
                }
            }
        } else if cache.distant.take().is_some() {
            distant_changed = true;
        }
        if distant_changed
            || cache.near.as_ref().is_none_or(|g| {
                g.anchor != anchor
                    || g.lod != lod
                    || g.edits != surface["edits"]
                    || g.underground != surface["underground"]
                    || g.cave_window != terrain::underground::mesh_window(camera)
            })
        {
            let mut rest = surface.clone();
            let cuts: Vec<_> = surface["edits"].as_array().into_iter().flatten()
                .filter(|e| e["mined"] == true).cloned().collect();
            if let Some(edits) = rest["edits"].as_array_mut() { edits.retain(|e| e["mined"] != true); }
            if rest["underground"].is_object() {
                rest["underground"]["material_domains"] = rest["edits"].clone();
            }
            if distant_changed || cache.unmined.as_ref().is_none_or(|g| g.anchor != anchor ||
                g.lod != lod || g.edits != rest["edits"] || g.underground != rest["underground"] ||
                g.cave_window != terrain::underground::mesh_window(camera)) {
                let mut base = build(&rest, camera, altitude, cache.distant.as_ref())?;
                base.anchor = anchor;
                base.lod = lod;
                cache.unmined = Some(Arc::new(base));
            }
            let base = cache.unmined.as_ref().unwrap();
            // The ordinary unedited near surface is already immutable.
            // Share it only when the edit and underground descriptors agree.
            cache.near = Some(if cuts.is_empty() && base.edits == surface["edits"]
                && base.underground == surface["underground"] {
                Arc::clone(base)
            } else {
                let mut g = if cuts.is_empty() {base.as_ref().clone()} else {cut_geometry(base, &cuts, &rest)?};
                g.edits = surface["edits"].clone();
                g.underground = surface["underground"].clone();
                Arc::new(g)
            });
        }

    Ok(())
}
struct GeometryBuild {cache:Cache,view:Value,surface:Value,camera:V,altitude:f64,lod:i32,anchor:[u64;3],deep:bool}
struct GeometryWorker{
 input:Option<mpsc::SyncSender<GeometryBuild>>,output:mpsc::Receiver<Result<Cache,String>>,
 thread:Option<std::thread::JoinHandle<()>>,busy:bool,
}
static STREAM_REQUESTS:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
static STREAM_APPLIED:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
static STREAM_REJECTED:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
static STREAM_MAX_US:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
impl GeometryWorker{
 fn new()->Result<Self,String>{
  let(tx,rx)=mpsc::sync_channel::<GeometryBuild>(1);let(done_tx,done_rx)=mpsc::sync_channel(1);
  let thread=std::thread::Builder::new().name("mirror-build-terrain".into()).stack_size(16*1024*1024).spawn(move||{
   while let Ok(mut job)=rx.recv(){
    let _scope=crate::host::performance_telemetry::Scope::new(crate::host::performance_telemetry::Category::GameGraphics);
    let start=std::time::Instant::now();
    let result=prepare_cache(&mut job.cache,&job.view,&job.surface,job.camera,job.altitude,job.lod,job.anchor,job.deep).map(|_|{
        if indexed_projection(vertex_light_cache(job.deep)) {
            index_streamed_meshes(&job.cache);
        }
        job.cache
    });
    STREAM_MAX_US.fetch_max(start.elapsed().as_micros().min(u64::MAX as u128)as u64,std::sync::atomic::Ordering::Relaxed);
    if done_tx.send(result).is_err(){break;}
   }
  }).map_err(|e|format!("terrain geometry worker: {e}"))?;
  Ok(Self{input:Some(tx),output:done_rx,thread:Some(thread),busy:false})
 }
}
impl Drop for GeometryWorker{fn drop(&mut self){self.input.take();if let Some(thread)=self.thread.take(){let _=thread.join();}}}
thread_local!{static GEOMETRY_WORKER:RefCell<Option<GeometryWorker>>=const{RefCell::new(None)};}
/// Join the current scene thread's workers while the process can still run
/// them. Windows process teardown terminates other threads before destroying
/// main-thread TLS, so relying on the TLS destructors to join is too late.
pub(super) fn close_workers(){
 FIRST_VIEW.with(RefCell::take);
 let geometry=GEOMETRY_WORKER.with(|slot|slot.borrow_mut().take());
 drop(geometry);
 let projection=PROJECTION_POOL.with(|slot|std::mem::take(&mut *slot.borrow_mut()));
 drop(projection);
}

#[cfg(test)] mod worker_shutdown_tests {
 use super::*;
 fn start_workers_with_pending_projection(){
  GEOMETRY_WORKER.with(|slot|*slot.borrow_mut()=Some(GeometryWorker::new().unwrap()));
  let camera=[0.,terrain::RADIUS,0.];
  let input=Arc::new(ProjectionInput{visible:None,geometries:Vec::new(),view:json!({"position":camera,"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}}),camera,deep:false,
   canopy:Arc::new(crate::vegetation::canopy::Canopy::default())});
  PROJECTION_POOL.with(|slot|{
   let mut pool=slot.borrow_mut();
   for _ in 0..3 {
    let worker=ProjectionWorker::new().unwrap();
    worker.input.as_ref().unwrap().send((input.clone(),0..0,Vec::new())).unwrap();
    pool.push(worker);
   }
  });
 }
 fn assert_stopped(){
  GEOMETRY_WORKER.with(|slot|assert!(slot.borrow().is_none()));
  PROJECTION_POOL.with(|slot|assert!(slot.borrow().is_empty()));
 }
 #[test] fn scene_release_joins_pending_workers_and_can_restart(){
  for _ in 0..2 {
   start_workers_with_pending_projection();
   super::super::close_thread_workers();
   assert_stopped();
   super::super::close_thread_workers();
   assert_stopped();
  }
 }
 #[test] fn cli_error_joins_workers_before_returning(){
  // The unoptimized full desktop entry reserves a large debug stack before
  // parsing; this test does not use libtest's small default thread stack.
  std::thread::Builder::new().stack_size(64*1024*1024).spawn(||{
   start_workers_with_pending_projection();
   assert!(crate::run_cli(&["--style".into()]).is_err());
   assert_stopped();
  }).unwrap().join().unwrap();
 }
 #[test] fn nested_scene_owner_joins_before_thread_exit(){
  let(done_tx,done_rx)=mpsc::channel();
  let owner=std::thread::spawn(move||{
   {
    let _workers=super::super::ThreadWorkerScope;
    start_workers_with_pending_projection();
   }
   assert_stopped();
   done_tx.send(()).unwrap();
  });
  done_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
  owner.join().unwrap();
 }
}
fn stream_geometry(cache:&mut Cache,view:&Value,surface:&Value,camera:V,altitude:f64,lod:i32,anchor:[u64;3],deep:bool)->Result<(),String>{
 GEOMETRY_WORKER.with(|slot|{
  let mut slot=slot.borrow_mut();if slot.is_none(){*slot=Some(GeometryWorker::new()?);}
  let worker=slot.as_mut().unwrap();
  if worker.busy{
   match worker.output.try_recv(){
    Ok(result)=>{worker.busy=false;let ready=result?;
     if ready.near.as_ref().is_some_and(|g|accepted_geometry(g,surface,camera,deep)){
      *cache=ready;STREAM_APPLIED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
     }else{STREAM_REJECTED.fetch_add(1,std::sync::atomic::Ordering::Relaxed);}
    },
    Err(mpsc::TryRecvError::Empty)=>{},
    Err(mpsc::TryRecvError::Disconnected)=>return Err("terrain geometry worker terminated".into()),
   }
  }
  let near_changed=cache.near.as_ref().is_none_or(|g|g.anchor!=anchor||g.lod!=lod||g.cave_window!=terrain::underground::mesh_window(camera));
  let far_changed=if !deep&&altitude<100.{
   let mut up=distant_anchor(camera);let near=terrain::mesh_anchor(camera);if dot(basis(up).0,basis(near).0)<0.99{up=near;}
   cache.distant.as_ref().is_none_or(|d|d.geometry.anchor!=up.map(f64::to_bits)||d.geometry.lod!=lod)
  }else{cache.distant.is_some()};
  if !worker.busy&&(near_changed||far_changed){
   worker.input.as_ref().unwrap().try_send(GeometryBuild{cache:cache.clone(),view:view.clone(),surface:surface.clone(),camera,altitude,lod,anchor,deep})
    .map_err(|e|format!("terrain geometry queue: {e}"))?;
   worker.busy=true;STREAM_REQUESTS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
  }
  Ok(())
 })
}
pub(super) fn streaming_report()->Value{
 use std::sync::atomic::Ordering::Relaxed;
 json!({"requested":STREAM_REQUESTS.load(Relaxed),"applied":STREAM_APPLIED.load(Relaxed),"stale_world_results_discarded":STREAM_REJECTED.load(Relaxed),
  "max_build_ms":STREAM_MAX_US.load(Relaxed)as f64/1000.,"scope":"One background near/distant build. Completed meshes publish together; the current camera and lighting project the last accepted geometry meanwhile. World edits invalidate immediately; stale world results never overwrite them. No mesh simplification or ray-budget reduction."})
}

#[cfg(test)] mod nightworld_cache_tests {
 use super::*;
 #[test] fn nightworld_cache_rejects_foreign_chart_and_surface_mode(){
  let surface=json!({"edits":[],"underground":null});let camera=[0.,-terrain::RADIUS+90.,0.];
  let mut g=finish(&surface,camera,Vec::new(),false);g.lod= -1;
  assert!(accepted_geometry(&g,&surface,camera,true));
  assert!(!accepted_geometry(&g,&surface,[0.,terrain::RADIUS-90.,0.],true));
  assert!(!accepted_geometry(&g,&surface,[0.,-terrain::RADIUS-60.,0.],false));
 }
}

#[cfg(test)] mod cave_lighting_tests {
 use super::*;
 #[test] fn roofed_cave_is_independent_of_daylight_and_night_vision_reveals_geometry() {
  let eye=terrain::underground::world([-51.,-44.,16.]);
  let mut view=json!({"position":eye,"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
  let surface=json!({"edits":[],"debris":[],"underground":serde_json::from_str::<Value>(include_str!("../../Terrain/Fixtures/caves.json")).unwrap()});
  let day=planet(&view,&surface,None).unwrap();
  view["day_night"]["fraction"]=json!(0.);
  let night=planet(&view,&surface,None).unwrap();
  let rock_colors=|mesh: &Vec<[f32;24]>|mesh.iter().filter(|t|t[15]<=-4096.).map(|t|[t[12],t[13],t[14],t[16],t[17],t[18],t[20],t[21],t[22]]).collect::<Vec<_>>();
  assert!(!rock_colors(&day).is_empty());assert_eq!(rock_colors(&day),rock_colors(&night));
  view["diagnostic_cave_fullbright"]=json!(true);
  let bright=planet(&view,&surface,None).unwrap();
  assert_eq!(bright.len(),day.len());
  assert!(rock_colors(&bright).iter().flatten().sum::<f32>()>rock_colors(&day).iter().flatten().sum::<f32>()+1.);
 }
}
