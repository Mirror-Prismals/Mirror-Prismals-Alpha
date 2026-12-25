//! Retain camera-independent venue lighting work; projection and world light stay live.
use crate::audio::{add, sub, mul, dot, cross, unit, length, vector};
use serde_json::Value;
use std::cell::RefCell;
type V = [f64; 3];
struct Face {
    center: V,
    normal: V,
    inside: bool,
    auditorium_inside:bool,
    auditorium_cullable:bool,
    uv: [[f64; 2]; 3],
    // Both sides are needed: the original shading normal faces the observer.
    lamp: [[[f64; 3]; 3]; 2],
    stage: [[f64;crate::theatre::lighting::COUNT];3],
}
// One projected rehearsal per mesh. A lighting cue can recolor fixtures and
// their receiving faces, but cannot move the camera or change depth ordering.
struct Rehearsal {
    key: Value,
    triangles: Vec<[f32;24]>,
    receivers: Vec<(usize,usize)>, // source face, projected destination
    relights: u64,
}

// A fixed-camera replay should increase this on every lighting update. A
// reprojection replaces the stored pose and starts the count again at zero.
pub(crate) fn venue_relights() -> u64 {
    VENUE_CACHE.with(|cache|cache.borrow().rehearsal.as_ref().map_or(0, |r|r.relights))
}
#[derive(Default)]
struct Cache { rehearsal:Option<Rehearsal>, source: Vec<[f32; 7]>, faces: Vec<Face>, bounds:Vec<Bounds>, owner:Option<std::sync::Arc<crate::theatre::Venue>>,
    exposure_origin:Option<V>,exposure:Vec<Option<f64>>,
    position_ids:Vec<usize>,projected:Vec<Option<([f32;3],[f32;4])>> }
struct Bounds {min:V,max:V,begin:usize,end:usize,children:Option<[usize;2]>}
fn bounds(vertices:&[[f32;7]],begin:usize,end:usize,nodes:&mut Vec<Bounds>)->usize {
 let min=std::array::from_fn(|k|vertices[begin*3..end*3].iter().map(|v|v[k]as f64).fold(f64::INFINITY,f64::min));
 let max=std::array::from_fn(|k|vertices[begin*3..end*3].iter().map(|v|v[k]as f64).fold(f64::NEG_INFINITY,f64::max));
 let id=nodes.len();nodes.push(Bounds{min,max,begin,end,children:None});
 if end-begin>64{let mid=(begin+end)/2;let a=bounds(vertices,begin,mid,nodes);let b=bounds(vertices,mid,end,nodes);nodes[id].children=Some([a,b]);}id
}
// make_interior.py: opaque side walls x=+-34, back z=50, ceiling y=18.
// The original room portal is in the front wall z=-58. Keep its complete potential
// view cone by never applying this rejection from the front of that wall.
fn auditorium_hidden(camera:V)->bool {
 // Both stairwells and the lobby have sight lines into the auditorium.
 // Keep the front portal visible from outside as well.
 camera[2]>-57.3 && (camera[1]>19.5 || camera[0].hypot(camera[2])>78.)
}
fn reflected_bounds(min:V,max:V,plane:[V;2])->(V,V) {
 let n=unit(plane[0]);let mut low=[f64::INFINITY;3];let mut high=[f64::NEG_INFINITY;3];
 for corner in 0..8 {let p=std::array::from_fn(|i|if corner&(1<<i)==0{min[i]}else{max[i]});let q=sub(p,mul(n,2.*dot(n,sub(p,plane[1]))));for i in 0..3{low[i]=low[i].min(q[i]);high[i]=high[i].max(q[i]);}}
 (low,high)
}
fn visible_ranges(cache:&Cache,camera:V,projector:&super::projection::Projector,cull:bool)->Vec<std::ops::Range<usize>> {
 visible_reflected_ranges(cache,camera,projector,cull,&[])
}
fn visible_reflected_ranges(cache:&Cache,camera:V,projector:&super::projection::Projector,cull:bool,planes:&[[V;2]])->Vec<std::ops::Range<usize>> {
 if !cull || std::env::var("WORMWOOD_TOWN_HIERARCHY").as_deref()==Ok("0"){return vec![0..cache.faces.len()];}
 let mut ranges=Vec::new();let mut stack=vec![0];
 while let Some(i)=stack.pop(){let Some(b)=cache.bounds.get(i)else{continue;};
  if !projector.bounds_visible(b.min,b.max,camera)&&!planes.iter().any(|p|{let (min,max)=reflected_bounds(b.min,b.max,*p);projector.bounds_visible(min,max,camera)}){continue;}
  if let Some([a,b])=b.children{stack.push(b);stack.push(a);}else{ranges.push(b.begin..b.end);}
 }ranges
}
thread_local! {
    // Each slot holds just one mesh. Projecting a camera housing through the
    // venue slot would evict the whole theatre on every frame within 180 m.
    // Only the immutable venue goes in VENUE_CACHE. Small props and arbitrary
    // diagnostic meshes share one bounded scratch slot, even across worlds.
    static VENUE_CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    static SCRATCH_CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    static CHAIR_CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    static LAB_CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    static ZOO_CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    #[cfg(test)]
    static PREPARATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn prepare(vertices: &[[f32; 7]]) -> Cache {
    #[cfg(test)]
    PREPARATIONS.with(|count| count.set(count.get()+1));
    let faces = vertices.chunks_exact(3).map(|triangle| {
        let p: [V; 3] = std::array::from_fn(|i| std::array::from_fn(|j| triangle[i][j] as f64));
        let center = mul(add(add(p[0], p[1]), p[2]), 1. / 3.);
        let normal = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let theatre_inside = center[0].hypot(center[2]) < 75.8 && center[1] < 17.9;
        // Civic interiors keep the same stable ambient fill as the venue.
        // Their local Y contains the surveyed foundation height, so only the
        // horizontal footprint classifies these static interior faces.
        let civic_inside = ((center[0]+240.).abs()<50.1 && center[2].abs()<90.5)
            || ((center[0]-330.).abs()<150.1 && center[2].abs()<118.5);
        let regional=triangle[0][6]==crate::theatre::regional_cities::CITY_TAG || triangle[0][6]==crate::theatre::regional_cities::GLASS_TAG || triangle[0][6]==72.;
        let basement_inside = center[1] < -0.2 && crate::theatre::basement::contains(center);
        let inside = !regional && (theatre_inside || civic_inside || basement_inside);
        let metres = match triangle[0][6] { 102.0 => 2., 103.0 => 3., 114.0 => 0.08, 104.0 => 0.55, _ => 1. };
        let axes = normal.map(f64::abs);
        let uv = p.map(|p| {
            let uv = if axes[1] >= axes[0].max(axes[2]) { [p[0],p[2]] }
                else if axes[0] >= axes[2] { [p[2],-p[1]] } else { [p[0],-p[1]] };
            uv.map(|n| n / metres)
        });
        let lamp = std::array::from_fn(|side| p.map(|p| {
            let mut shade = if basement_inside {[0.24,0.25,0.26]}else if civic_inside {[0.65,0.60,0.54]}else{[0.018,0.016,0.014]};
            if inside {
                let n = if side == 0 { normal } else { mul(normal,-1.) };
                let lamps: &[V] = if basement_inside {crate::theatre::basement::lamps()}else{&crate::theatre::lighting::HOUSE_LAMPS};
                for &lamp in lamps {
                    let delta = sub(lamp,p);
                    let (intensity,range_squared)=if basement_inside {(0.65,36.)}else{(1.2,250.)};
                    let gain = dot(n,unit(delta)).max(0.) * intensity / (1. + dot(delta,delta) / range_squared);
                    for i in 0..3 { shade[i] += gain * [1.,0.86,0.68][i]; }
                }
            }
            shade
        }));
        let stage=p.map(|point|crate::theatre::lighting::weights(point,normal));
        // Centroid lighting classification cannot establish that a whole
        // triangle is hidden. Roof and floor faces can span the room boundary.
        let auditorium_cullable = !regional && p.iter().all(|v|
            v[0].abs()<35. && v[2]>-59. && v[2]<51. && v[1]>=-0.1 && v[1]<19.);
        Face { center, normal, inside, auditorium_cullable, auditorium_inside:!regional && center[0].abs()<35. && center[2]>-59. && center[2]<51. && center[1]>=-0.1 && center[1]<19., uv, lamp, stage }
    }).collect();
    let mut nodes=Vec::new();if !vertices.is_empty(){bounds(vertices,0,vertices.len()/3,&mut nodes);}
    // Exact float-bit identity: no welding tolerance or geometry changes.
    let mut positions=std::collections::HashMap::new();
    let position_ids=vertices.iter().map(|v|{
        let next=positions.len();*positions.entry([v[0].to_bits(),v[1].to_bits(),v[2].to_bits()]).or_insert(next)
    }).collect();
    let projected=vec![None;positions.len()];
    Cache { rehearsal:None, source: vertices.to_vec(), faces, bounds:nodes,owner:None,exposure_origin:None,exposure:Vec::new(),position_ids,projected }
}
pub(super) fn project(origin: V, vertices: &[[f32; 7]], input: &Value) -> Result<Vec<[f32; 24]>,String> {
    project_cached(origin,vertices,input,None,&SCRATCH_CACHE)
}
pub(super) fn project_shared(origin:V,venue:&std::sync::Arc<crate::theatre::Venue>,input:&Value)->Result<Vec<[f32;24]>,String>{
    let mut out=Vec::new();project_shared_into(&mut out,origin,venue,input)?;Ok(out)
}
pub(super) fn project_shared_into(out:&mut Vec<[f32;24]>,origin:V,venue:&std::sync::Arc<crate::theatre::Venue>,input:&Value)->Result<(),String>{
    // Remote housings share the actual camera site's root and authored yaw.
    let eye=vector(&input["position"])?;
    let cache_exposure=std::env::var("WORMWOOD_THEATRE_EXPOSURE_CACHE").as_deref()!=Ok("0");
    for site in crate::theatre::cameras::sites() {
        if length(sub(site.position,eye))>180. {continue;}
        let mut vertices=Vec::with_capacity(108);
        let yaw=90.-site.yaw;
        for (center,size,color) in [([0.,-1.5,0.],[0.10,3.,0.10],[0.25,0.24,0.22]),([0.,0.,0.],[0.34,0.24,0.65],[0.6,0.63,0.67]),([0.,0.,0.34],[0.20,0.17,0.04],[0.025,0.028,0.03])] {
            let corners:[V;8]=std::array::from_fn(|i|{
                let q=std::array::from_fn(|axis|center[axis]+if i&(1<<axis)==0{-size[axis]*0.5}else{size[axis]*0.5});
                crate::audio::add(site.position,crate::theatre::orient(q,yaw,0.))
            });
            for f in [[0,4,6,2],[1,3,7,5],[0,1,5,4],[2,6,7,3],[0,2,3,1],[4,5,7,6]] {for t in [[0,1,2],[0,2,3]] {for i in t {let p=corners[f[i]];vertices.push([p[0] as f32,p[1] as f32,p[2] as f32,color[0],color[1],color[2],0.]);}}}
        }
        project_cached_into([0.;3],&vertices,input,None,&SCRATCH_CACHE,cache_exposure,out)?;
    }
    project_cached_into(origin,&venue.vertices,input,Some(venue),&VENUE_CACHE,cache_exposure,out)?;
    if let Some(site)=&venue.laboratory {
        let camera=sub(vector(&input["position"])?,origin);
        for (center,mesh,cache) in [(site.lab,&site.lab_vertices,&LAB_CACHE),(site.zoo,&site.zoo_vertices,&ZOO_CACHE)] {
            if length(sub(camera,center))<500. {project_cached_into(origin,mesh,input,Some(venue),cache,cache_exposure,out)?;}
        }
    }
    Ok(())
}

pub(super) fn project_chair(origin:V,vertices:&[[f32;7]],input:&Value)->Result<Vec<[f32;24]>,String>{
    project_cached(origin,vertices,input,None,&CHAIR_CACHE)
}
fn project_cached(origin:V,vertices:&[[f32;7]],input:&Value,owner:Option<&std::sync::Arc<crate::theatre::Venue>>,storage:&'static std::thread::LocalKey<RefCell<Cache>>)->Result<Vec<[f32;24]>,String>{
    let cache_exposure=std::env::var("WORMWOOD_THEATRE_EXPOSURE_CACHE").as_deref()!=Ok("0");
    project_cached_inner(origin,vertices,input,owner,storage,cache_exposure)
}
fn project_cached_inner(origin:V,vertices:&[[f32;7]],input:&Value,owner:Option<&std::sync::Arc<crate::theatre::Venue>>,storage:&'static std::thread::LocalKey<RefCell<Cache>>,cache_exposure:bool)->Result<Vec<[f32;24]>,String>{
    let mut out=Vec::new();
    project_cached_into(origin,vertices,input,owner,storage,cache_exposure,&mut out)?;
    Ok(out)
}
fn project_cached_into(origin:V,vertices:&[[f32;7]],input:&Value,owner:Option<&std::sync::Arc<crate::theatre::Venue>>,storage:&'static std::thread::LocalKey<RefCell<Cache>>,cache_exposure:bool,out:&mut Vec<[f32;24]>)->Result<(),String>{
    if vertices.len() > crate::theatre::MAX_TRIANGLES * 3 || vertices.len() % 3 != 0 {
        return Err("theatre mesh budget exceeded".into());
    }
    let stage_active=input["stage_lighting"].is_array();
    let fullbright=input["diagnostic_cave_fullbright"]==true;
    let stage_levels=crate::theatre::lighting::levels(input);
    let house_level=crate::theatre::lighting::house_level();
    let work_level=crate::theatre::lighting::work_level();
    let blackout=crate::theatre::lighting::blackout();
    let eye = vector(&input["position"])?;
    let camera = sub(eye,origin);
    let deep=crate::terrain::underground::deep_view(eye);
    let lighting = crate::base_system::layer_four::atmosphere::Lighting::from_view(input);
    storage.with(|cache| {
        let mut cache = cache.borrow_mut();
        // Exact contents, not an address-only key: reloads and in-place edits invalidate.
        // The rehearsal projection belongs to this same immutable mesh.
        let shared=owner.is_some_and(|v|cache.owner.as_ref().is_some_and(|old|std::sync::Arc::ptr_eq(v,old)));
        if !shared {
            if cache.source != vertices { *cache = prepare(vertices); }
            // Retaining the immutable owner prevents pointer reuse or in-place
            // mutation from turning this identity into a stale-content key.
            cache.owner=owner.cloned();
        }
        // Roof exposure depends on the immutable vertex's world position,
        // not the camera or current lighting. Keep per-vertex results only
        // while both the geometry owner and its placement remain unchanged.
        if cache.exposure_origin!=Some(origin) {
            cache.exposure=vec![None;vertices.len()];cache.exposure_origin=Some(origin);
        }
        let cache=&mut *cache;
        // Share the exact full renderer's shading, including chromaticity,
        // exposure, saturation and the fixture lenses. Only the first twelve
        // projected components (clip-space positions) survive a light update.
        let shade_face=|cache:&mut Cache,index:usize,projected:&mut [f32;24]| {
            let triangle=&vertices[index*3..index*3+3];
            let face=&cache.faces[index];
            let mut local=[[0.;6];3];
            let side = usize::from(dot(face.normal,sub(camera,face.center)) < 0.);
            let normal = if side == 0 { face.normal } else { mul(face.normal,-1.) };
            let tag = triangle[0][6];
            let image_surface = crate::scene_assets::is_object_surface(tag);
            let mut image_shades = [[1.;3];3];
            // The native walnut material uses the room lights. Preserve the
            // live stage-cue response for wood inside the rehearsal volume.
            let stage_wood = stage_active && (106.0..=111.0).contains(&tag)
                && face.center[0].abs() <= 34. && (19.8..=50.1).contains(&face.center[2])
                && (3.0..=17.0).contains(&face.center[1]);
            let outside = if !face.inside {
                let mut shade = lighting.tint.map(|n| n * 0.25 * lighting.brightness());
                let gain = dot(normal,lighting.primary).max(0.) * lighting.brightness();
                for i in 0..3 { shade[i] += gain * lighting.tint[i]; }
                shade
            } else { [0.;3] };
            for (i,v) in triangle.iter().enumerate() {
                let p = std::array::from_fn(|j| v[j] as f64);
                let r = sub(p,camera);
                if tag==207. || tag==208. {
                    let level=if tag==207.{house_level}else{work_level};
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,level as f32,(level*0.86) as f32,(level*0.68) as f32];continue;
                }
                if stage_active && (201.0..=206.0).contains(&tag) {
                    let l=stage_levels[(tag-201.) as usize];
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,
                        (l[0]*l[3]) as f32,(l[1]*l[3]) as f32,(l[2]*l[3]) as f32];continue;
                }
                if stage_wood {
                    let lit=crate::theatre::lighting::shade(face.stage[i],&stage_levels);
                    image_shades[i]=lit.map(|v|v*2.5+house_level*0.15+work_level*0.8);
                    let brightness=image_shades[i].iter().copied().fold(0.0_f64,f64::max);
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,v[3],v[4],brightness as f32];
                    continue;
                }
                if (106.0..=113.0).contains(&tag) || (115.0..=120.0).contains(&tag) {
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,v[3],v[4],v[5]];
                    continue;
                }
                let mut shade = if face.inside { face.lamp[side][i] } else { outside };
                if face.auditorium_inside {
                    let level=house_level;
                    for c in 0..3 {shade[c]=shade[c]*level+work_level*work_gain(p);}
                }
                if stage_active && p[0].abs()<=34. && (19.8..=50.1).contains(&p[2]) && (3.0..=17.0).contains(&p[1]) && (tag==0. || image_surface) {
                    let lit=crate::theatre::lighting::shade(face.stage[i],&stage_levels);
                    for c in 0..3 {shade[c]+=lit[c]*2.5;}
                }
                if blackout && face.inside {shade=[0.;3];}
                if fullbright {shade=[1.;3];}
                else if !face.inside {
                    // Roof transmission depends only on position. Shared mesh corners
                    // must not each repeat the same procedural terrain query.
                    let slot=cache.position_ids[index*3+i];
                    let exposure=if cache_exposure {
                        *cache.exposure[slot].get_or_insert_with(||crate::terrain::underground::sky_exposure(add(origin,p)))
                    }else{crate::terrain::underground::sky_exposure(add(origin,p))};
                    shade=shade.map(|v|v*exposure);
                }
                if deep && !fullbright {
                    let t=((length(r)-24.)/10.).clamp(0.,1.);
                    shade=shade.map(|v|v*(1.-t*t*(3.-2.*t)));
                }
                if tag == crate::theatre::regional_cities::GLASS_TAG { shade=shade.map(|v|v.max(0.8)); }
                if tag == 72. {shade=[1.;3];}
                if image_surface {
                    image_shades[i]=shade;
                    let brightness=shade.iter().copied().fold(0.0_f64,f64::max);
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,v[3],v[4],(brightness*v[5]as f64) as f32];
                } else if tag >= 100. {
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,face.uv[i][0] as f32,
                        face.uv[i][1] as f32,(shade[0]*0.35+shade[1]*0.55+shade[2]*0.10) as f32];
                } else {
                    local[i]=[r[0] as f32,r[1] as f32,r[2] as f32,
                        (v[3] as f64*shade[0]).min(1.) as f32,(v[4] as f64*shade[1]).min(1.) as f32,
                        (v[5] as f64*shade[2]).min(1.) as f32];
                }
            }
            for i in 0..3 {
                projected[12+i*4..16+i*4].copy_from_slice(&[local[i][3],local[i][4],local[i][5],1.]);
            }
            if image_surface || stage_wood {
                let tint=std::array::from_fn(|i|image_shades.iter().map(|s|s[i]).sum::<f64>()/3.);
                let material=image_tint_tag(if stage_wood {307.} else {tag.floor()},tint);
                for i in [15,19,23] {projected[i]=material;}
            } else if tag>=100. && tag!=207. && tag!=208. && !(stage_active&&(201.0..=206.0).contains(&tag)) {let level=if blackout && face.inside {0.}else if face.auditorium_inside {house_level}else{1.};
                let encoded=if (face.auditorium_inside || (blackout && face.inside)) && ((106.0..=113.0).contains(&tag)||(115.0..=120.0).contains(&tag)){tag+0.0009765625+(level.min(1.)/4.) as f32+if work_level>0. {0.5}else{0.}}else{tag};
                for i in [15,19,23] {projected[i]=encoded;}}
        };
        // The live camera includes the current wall clock, air and sun on
        // every cue. None affects visibility or projection. Keep the actual
        // camera basis, clipping policy and static lighting in this key.
        // Exterior faces below still follow the current sun on every relight.
        let rehearsal_key=(stage_active && input["stage_rehearsal"]==true &&
            std::env::var("WORMWOOD_WORKSTATION_WORLD_CACHE").as_deref()!=Ok("0")).then(||
            serde_json::json!([origin,eye,input["yaw"],input["pitch"],input["right"],input["forward"],
                input["up"],input["aspect"],input["near"],input["retain_offscreen_reflections"],
                input["reflection_planes"],input["water_instances"].as_array().is_some_and(|v|!v.is_empty()),
                fullbright,house_level,work_level,blackout]));
        let base=out.len();
        if let Some(mut saved)=cache.rehearsal.take().filter(|saved|rehearsal_key.as_ref()==Some(&saved.key)) {
            out.extend_from_slice(&saved.triangles);
            for &(index,destination) in &saved.receivers {
                shade_face(cache,index,&mut out[base+destination]);
            }
            saved.relights=saved.relights.saturating_add(1);
            cache.rehearsal=Some(saved);
            return Ok(());
        }
        let mut receivers=Vec::new();
        let reuse_projection=cache_exposure&&std::env::var("WORMWOOD_THEATRE_VERTEX_REUSE").as_deref()!=Ok("0");
        cache.projected.fill(None);
        let mut view=input.clone();view["position"]=serde_json::json!([0.,0.,0.]);
        view["two_sided"]=serde_json::json!(true);
        view["far"]=serde_json::json!(length(eye)+2.*crate::terrain::RADIUS);
        let projector=super::projection::Projector::new(&view);
        out.reserve(vertices.len()/3);
        // Reflections may need faces outside the primary camera. Until their
        // reflected frustum is supplied, retain the complete venue for water.
        let cull=if input["retain_offscreen_reflections"].is_boolean(){input["retain_offscreen_reflections"]!=true}
            else{input["water_instances"].as_array().is_none_or(Vec::is_empty)};
        let planes:Vec<[V;2]>=serde_json::from_value(input["reflection_planes"].clone()).ok().filter(|p:&Vec<[V;2]>|p.len()<=16&&p.iter().all(|p|p.iter().flatten().all(|n|n.is_finite())&&length(p[0])>0.9)).unwrap_or_default();
        let reflected=!planes.is_empty()&&std::env::var("WORMWOOD_REFLECTION_CULL").as_deref()!=Ok("0");
        let hide_auditorium=std::env::var("WORMWOOD_AUDITORIUM_OCCLUSION").as_deref()!=Ok("0")
            && auditorium_hidden(camera)&&(cull||!planes.is_empty())
            && planes.iter().all(|plane|{let n=unit(plane[0]);auditorium_hidden(sub(camera,mul(n,2.*dot(n,sub(camera,plane[1])))))});

        for range in visible_reflected_ranges(&cache,camera,&projector,cull||reflected,if reflected{&planes}else{&[]}) {
        for index in range {
            let triangle=&vertices[index*3..index*3+3];let face=&cache.faces[index];
            if face.auditorium_cullable&&hide_auditorium {continue;}
            // The finite deep terrain mesh replaces the exterior surface. Keep
            // subterranean slide/grotto faces without leaking the surface town
            // through the intentionally unmeshed distant world.
            if deep && triangle.iter().all(|v|crate::terrain::underground::local(add(origin,[v[0] as f64,v[1] as f64,v[2] as f64]))[1]>=-18.) {continue;}

            let mut local=[[0.;6];3];
            for (i,v) in triangle.iter().enumerate() {
                let id=cache.position_ids[index*3+i];
                if reuse_projection {
                    let (relative,_) = *cache.projected[id].get_or_insert_with(||{
                        let r=sub(std::array::from_fn(|j|v[j] as f64),camera).map(|x|x as f32);
                        (r,projector.position(r))
                    });
                    local[i][..3].copy_from_slice(&relative);
                } else {
                    let r=sub(std::array::from_fn(|j|v[j] as f64),camera);
                    for j in 0..3 {local[i][j]=r[j] as f32;}
                }
            }
            let mut projected=if reuse_projection {
                let mut face=[0.;24];
                for i in 0..3 {face[i*4..i*4+4].copy_from_slice(&cache.projected[cache.position_ids[index*3+i]].unwrap().1);face[15+i*4]=1.;}
                face
            }else{projector.triangle(&local).unwrap()};
            if cull && !super::projection::in_frustum(&projected) {continue;}
            if rehearsal_key.is_some() &&
                (!face.inside || (201.0..=206.0).contains(&triangle[0][6]) ||
                 face.stage.iter().flatten().any(|w| *w != 0.)) {
                receivers.push((index,out.len()-base));
            }
            shade_face(cache,index,&mut projected);
            out.push(projected);
        }
        }
        cache.rehearsal=rehearsal_key.map(|key|Rehearsal{
            key, triangles:out[base..].to_vec(), receivers, relights:0
        });
        Ok(())
    })
}

// Fractional RGB555 chromaticity keeps image sampling independent of light color.
// At material tags 300..315, these 1/32768 steps are exactly representable in f32.
fn image_tint_tag(tag:f32,tint:[f64;3])->f32 {
    let maximum=tint.iter().copied().fold(0.0_f64,f64::max);
    if maximum<=0. {return tag;}
    let q=tint.map(|v|((v/maximum).clamp(0.,1.)*31.).round() as u32);
    tag+((q[0]<<10)|(q[1]<<5)|q[2]) as f32/32768.
}

#[cfg(test)]
mod tests {
use super::*;
use crate::base_system::layer_four::appearance_system::projection;
thread_local!{static UNCACHED:RefCell<Cache>=RefCell::new(Cache::default());}
// Historical pre-roof/civic-lighting renderer retained for reference. It no
// longer defines current scene colors; cache equivalence uses the current
// uncached path and an independent cache owner below.
#[allow(dead_code)]
fn reference(origin:[f64;3],vertices:&[[f32;7]],input:&Value)->Result<Vec<[f32;24]>,String> {
    use crate::audio::{add,sub,mul,dot,cross,unit,length,vector};
    if vertices.len()>crate::theatre::MAX_TRIANGLES*3 || vertices.len()%3!=0{return Err("theatre mesh budget exceeded".into());}
    let eye=vector(&input["position"])?;
    let camera=sub(eye,origin);
    let lighting=crate::base_system::layer_four::atmosphere::Lighting::from_view(input);
    let mut local=Vec::with_capacity(vertices.len());
    for triangle in vertices.chunks_exact(3) {
        let p: [[f64;3];3]=std::array::from_fn(|i|std::array::from_fn(|j|triangle[i][j] as f64));
        let center=mul(add(add(p[0],p[1]),p[2]),1./3.);
        let mut normal=unit(cross(sub(p[1],p[0]),sub(p[2],p[0])));
        if dot(normal,sub(camera,center))<0.{normal=mul(normal,-1.);}
        let inside=center[0].hypot(center[2])<75.8 && center[1]<17.9;
        let tag = triangle[0][6];
        let metres = match tag { 102.0 => 2.0, 103.0 => 3.0, 114.0 => 0.08, 104.0 => 0.55, _ => 1.0 };
        let axes = normal.map(f64::abs);
        for (v,p) in triangle.iter().zip(p) {
            if (106.0..=113.0).contains(&tag) || (115.0..=120.0).contains(&tag) {
                let r=sub(p,camera);
                local.push([r[0] as f32,r[1] as f32,r[2] as f32,v[3],v[4],v[5]]);
                continue;
            }
            // Evaluate smooth illumination at shared vertices, avoiding visible
            // lighting diagonals across large Blender-authored planar surfaces.
            let mut shade=if inside{[0.34,0.30,0.26]}else{lighting.tint.map(|n|n*0.25*lighting.brightness())};
            if inside {
                for lamp in [[-23.,15.,-24.],[23.,15.,-24.],[-18.,15.,18.],[18.,15.,18.],[0.,13.,-49.]] {
                    let delta=sub(lamp,p);let gain=dot(normal,unit(delta)).max(0.)*1.2/(1.+dot(delta,delta)/250.);
                    for i in 0..3{shade[i]+=gain*[1.,0.86,0.68][i];}
                }
            }else{
                let gain=dot(normal,lighting.primary).max(0.)*lighting.brightness();
                for i in 0..3{shade[i]+=gain*lighting.tint[i];}
            }
            if tag >= 100.0 {
                let uv = if axes[1] >= axes[0].max(axes[2]) { [p[0], p[2]] }
                    else if axes[0] >= axes[2] { [p[2], -p[1]] } else { [p[0], -p[1]] };
                let r = sub(p,camera);
                local.push([r[0] as f32,r[1] as f32,r[2] as f32,(uv[0]/metres) as f32,
                    (uv[1]/metres) as f32,(shade[0]*0.35+shade[1]*0.55+shade[2]*0.10) as f32]);
                continue;
            }
            let relative=sub(p,camera);
            local.push([relative[0]as f32,relative[1]as f32,relative[2]as f32,
                (v[3]as f64*shade[0]).min(1.)as f32,(v[4]as f64*shade[1]).min(1.)as f32,(v[5]as f64*shade[2]).min(1.)as f32]);
        }
    }
    let mut view=input.clone();view["position"]=serde_json::json!([0.,0.,0.]);view["two_sided"]=serde_json::json!(true);
    view["far"]=serde_json::json!(length(eye)+2.*crate::terrain::RADIUS);
    let mut projected = projection::project(&local,&view);
    // two_sided projection preserves triangle order.
    for (face, triangle) in projected.iter_mut().zip(vertices.chunks_exact(3)) {
        let tag=triangle[0][6];
        if tag >= 100.0 { for i in [15,19,23] { face[i]=tag; } }
    }
    Ok(projected)
}

#[test]
fn authored_object_images_keep_uvs_after_world_projection() {
    let vertices=[[-1.,3.02,30.,0.13,0.27,1.,300.],[1.,3.02,30.,0.83,0.27,1.,300.],[0.,3.02,32.,0.43,0.97,1.,300.]];
    let origin=[0.,crate::terrain::RADIUS,0.];
    let view=serde_json::json!({"position":add(origin,[0.,7.,40.]),"yaw":0.,"pitch":-0.4,"aspect":1.6,"day_night":{"fraction":0.5}});
    let image=project(origin,&vertices,&view).unwrap();assert_eq!(image.len(),1);
    for k in 0..3 {
        assert_eq!(image[0][12+k*4],vertices[k][3]);assert_eq!(image[0][13+k*4],vertices[k][4]);
        assert_eq!(image[0][15+k*4].floor(),300.);assert!(image[0][14+k*4]>0.);
    }
    assert_eq!(image[0][15],image[0][19]);assert_eq!(image[0][19],image[0][23]);
}

#[test]
fn textured_stage_wood_keeps_rehearsal_light_response() {
    let vertices=[[-1.,3.02,30.,0.,0.,3.02,106.],[1.,3.02,30.,1.,0.,3.02,106.],[0.,3.02,32.,0.5,1.,3.02,106.]];
    let origin=[0.,crate::terrain::RADIUS,0.];
    let mut view=serde_json::json!({"position":add(origin,[0.,7.,40.]),"yaw":0.,"pitch":-0.4,"aspect":1.6,"day_night":{"fraction":0.5},"stage_lighting":[[1.,0.,0.,1.],[1.,0.,0.,1.],[1.,0.,0.,1.],[1.,0.,0.,1.],[1.,0.,0.,1.],[1.,0.,0.,1.]]});
    let red=project(origin,&vertices,&view).unwrap();assert_eq!(red.len(),1);
    view["stage_lighting"]=serde_json::json!([[0.,0.,1.,1.],[0.,0.,1.,1.],[0.,0.,1.,1.],[0.,0.,1.,1.],[0.,0.,1.,1.],[0.,0.,1.,1.]]);
    let blue=project(origin,&vertices,&view).unwrap();
    assert_ne!(red[0][15],blue[0][15]);
    assert_eq!(red[0][15].floor(),307.);assert_eq!(blue[0][15].floor(),307.);
}

#[test]
fn rehearsal_relighting_matches_fresh_geometry_for_every_material_and_pose() {
    let origin=[0.,crate::terrain::RADIUS,0.];
    let mut mesh=Vec::new();
    for tag in [106.,300.,0.,201.,206.,207.,102.] {
        mesh.extend([[-1.,3.02,30.,0.,0.,1.,tag],[1.,3.02,30.,1.,0.,1.,tag],[0.,3.02,32.,0.5,1.,1.,tag]]);
    }
    let mut view=serde_json::json!({"position":add(origin,[0.,7.,40.]),"yaw":0.,"pitch":-0.4,"aspect":1.6,"day_night":{"fraction":0.5},"stage_rehearsal":true});
    // An exterior surface follows daylight, independently of the stage cue.
    mesh.extend([[-1.,22.,30.,1.,1.,1.,0.],[1.,22.,30.,1.,1.,1.,0.],[0.,22.,32.,1.,1.,1.,0.]]);
    // Keep the high exterior triangle in the comparison even when the camera
    // is looking down at the stage. Without it this test covers only lamps.
    view["retain_offscreen_reflections"]=serde_json::json!(true);
    let mut previous_exterior=None;
    let mut first=None;
    let mut previous=None;
    for (angle,color) in [(0.,[1.,0.,0.,1.]),(0.,[0.,0.,1.,0.5]),(0.2,[0.,1.,0.,1.]),(0.2,[0.;4])] {
        view["yaw"]=serde_json::json!(angle);
        let same_pose=previous==Some(angle);
        previous=Some(angle);
        view["calendar"]=serde_json::json!({"unix_seconds":if same_pose {43200.}else{0.}});
        view["day_night"]["fraction"]=serde_json::json!(if same_pose {0.5}else{0.});
        view["stage_lighting"]=serde_json::json!([color,color,color,color,color,color]);
        let mut uncached=view.clone();
        uncached["stage_rehearsal"]=serde_json::json!(false);
        let expected=project_cached_inner(origin,&mesh,&uncached,None,&UNCACHED,true).unwrap();
        let mut actual=vec![[0.;24]]; // An earlier mesh already filled a slot.
        project_cached_into(origin,&mesh,&view,None,&SCRATCH_CACHE,true,&mut actual).unwrap();
        let enabled=std::env::var("WORMWOOD_WORKSTATION_WORLD_CACHE").as_deref()!=Ok("0");
        SCRATCH_CACHE.with(|cache|assert_eq!(cache.borrow().rehearsal.as_ref().map(|r|r.relights),
            enabled.then_some(u64::from(same_pose))));
        assert_eq!(actual.len(),1+mesh.len()/3);
        let exterior=actual.last().unwrap()[12];
        if same_pose {assert_ne!(previous_exterior,Some(exterior));}
        previous_exterior=Some(exterior);
        assert_eq!(&actual[1..],expected.as_slice());
        assert_eq!(actual[0],[0.;24]);
        if let Some(red)=&first {assert_ne!(red,&actual);} else {first=Some(actual);}
    }
}

#[test]
fn crossing_camera_range_keeps_the_venue_prepared() {
    let mut venue=crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    // Keep the fixture small while exercising the real housing and shared-owner path.
    venue.vertices.truncate(3);
    venue.laboratory=None;
    let venue=std::sync::Arc::new(venue);
    let origin=crate::theatre::cameras::sites()[0].position;
    let view=|distance:f64| serde_json::json!({
        "position":add(origin,[0.,0.,distance]),"yaw":0.,"pitch":0.,"aspect":1.6,
        "day_night":{"fraction":0.5},"retain_offscreen_reflections":true
    });
    let outside=project_shared(origin,&venue,&view(181.)).unwrap();
    let inside=project_shared(origin,&venue,&view(179.)).unwrap();
    assert_eq!(inside.len(),outside.len()+36);
    let builds=PREPARATIONS.with(|count| count.get());
    for _ in 0..2 {
        assert_eq!(project_shared(origin,&venue,&view(181.)).unwrap(),outside);
        assert_eq!(project_shared(origin,&venue,&view(179.)).unwrap(),inside);
    }
    PREPARATIONS.with(|count| assert_eq!(count.get(),builds));

    // Compare the output with independent projections, including the original
    // housing-first draw order and its world-space rather than local origin.
    let housing=SCRATCH_CACHE.with(|slot|slot.borrow().source.clone());
    let mut expected=project_cached_inner([0.;3],&housing,&view(179.),None,&UNCACHED,false).unwrap();
    expected.extend(project_cached_inner(origin,&venue.vertices,&view(179.),None,&UNCACHED,false).unwrap());
    assert_eq!(inside,expected);
}

#[test]
fn cached_venue_matches_uncached_across_views_light_and_replacement() {
    let venue = crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut vertices = venue.vertices.clone();
    let origin = [0.,crate::terrain::RADIUS,0.];
    for (index, camera) in [[0.,6.,-52.],[0.,25.,100.],[30.,8.,20.],[-40.,8.,-20.]].into_iter().enumerate() {
        for fraction in [0.,0.25,0.5,0.75] {
            let input = serde_json::json!({"position":add(origin,camera),"yaw":0.2,"pitch":-0.1,"aspect":1.6,"day_night":{"fraction":fraction}});
            let expected=project_cached_inner(origin,&vertices,&input,None,&UNCACHED,false).unwrap();
            for _ in 0..2 { assert_eq!(project(origin,&vertices,&input).unwrap(),expected,"camera {index}, fraction {fraction}"); }
        }
        if !vertices.is_empty() { vertices[0][1] += 0.125; }
    }
}
#[test]
fn cached_exposure_follows_changed_world_placement() {
    let vertices=[[100.,1.,-10.,0.4,0.5,0.6,0.],[101.,1.,-10.,0.4,0.5,0.6,0.],[100.,2.,-10.,0.4,0.5,0.6,0.]];
    for height in [0.,-5.,10.,0.] {
        let origin=[0.,crate::terrain::RADIUS+height,0.];
        let input=serde_json::json!({"position":add(origin,[100.,2.,0.]),"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
        let expected=project_cached_inner(origin,&vertices,&input,None,&UNCACHED,false).unwrap();
        assert!(!expected.is_empty());
        for _ in 0..2{assert_eq!(project(origin,&vertices,&input).unwrap(),expected);}
    }
}
}

#[cfg(test)]mod reflection_culling_tests {
 use super::*;
 #[test]fn offscreen_venue_is_preserved_when_planar_reflections_need_it(){
  let origin=[0.,crate::terrain::RADIUS,0.];
  let vertices=vec![[0.,0.,10.,1.,1.,1.,102.],[1.,0.,10.,1.,1.,1.,102.],[0.,1.,10.,1.,1.,1.,102.]];
  let mut view=serde_json::json!({"position":origin,"yaw":0.,"pitch":0.,"aspect":1.6,"retain_offscreen_reflections":false});
  assert!(project(origin,&vertices,&view).unwrap().is_empty());
  view["retain_offscreen_reflections"]=serde_json::json!(true);
  assert_eq!(project(origin,&vertices,&view).unwrap().len(),1);
 }
}

#[cfg(test)]mod hierarchy_tests {
 use super::*;
 #[test]fn hierarchy_never_drops_an_original_visible_face_and_retains_order(){
  let vertices:Vec<[f32;7]>=(0..4096).flat_map(|i|{let x=((i*73)%501)as f32-250.;let y=((i*31)%151)as f32-75.;let z=((i*59)%601)as f32-300.;[[x,y,z,1.,1.,1.,0.],[x+3.,y,z,1.,1.,1.,0.],[x,y+4.,z+1.,1.,1.,1.,0.]]}).collect();
  let cache=prepare(&vertices);
  for n in 0..48 {let eye=[(n as f64*0.7).sin()*300.,(n as f64*0.3).cos()*100.,(n as f64*0.7).cos()*300.];
   let view=serde_json::json!({"position":[0.,0.,0.],"yaw":n as f64*0.31,"pitch":(n as f64*0.4).sin(),"aspect":if n%2==0{1.6}else{0.7},"two_sided":true});
   let p=super::super::projection::Projector::new(&view);
   let mut candidate=vec![false;cache.faces.len()];let mut previous=0;
   for range in visible_ranges(&cache,eye,&p,true){assert!(range.start>=previous);previous=range.end;for i in range {candidate[i]=true;}}
   for (i,t)in vertices.chunks_exact(3).enumerate(){let local: [[f32;6];3]=std::array::from_fn(|j|std::array::from_fn(|k|if k<3{(t[j][k]as f64-eye[k])as f32}else{0.}));let projected=p.triangle(&local).unwrap();if super::super::projection::in_frustum(&projected){assert!(candidate[i],"view {n}, face {i}");}}
  }
 }
}

#[cfg(test)]mod reflected_hierarchy_tests {
 use super::*;
 #[test]fn reflection_union_keeps_every_primary_or_reflected_visible_face(){
  let vertices:Vec<[f32;7]>=(0..2048).flat_map(|i|{let x=((i*73)%501)as f32-250.;let y=((i*31)%151)as f32-75.;let z=((i*59)%601)as f32-300.;[[x,y,z,1.,1.,1.,0.],[x+3.,y,z,1.,1.,1.,0.],[x,y+4.,z+1.,1.,1.,1.,0.]]}).collect();
  let cache=prepare(&vertices);
  for n in 0..24 {
   let eye=[(n as f64*0.7).sin()*300.,30.,(n as f64*0.7).cos()*300.];
   let view=serde_json::json!({"position":[0.,0.,0.],"yaw":n as f64*0.31,"pitch":(n as f64*0.4).sin(),"aspect":1.6,"two_sided":true});
   let projector=super::super::projection::Projector::new(&view);
   let planes=[[[0.,1.,0.],[0.,-10.,0.]],[[0.01,0.9999,0.01],[25.,12.,30.]]];
   let mut retained=vec![false;vertices.len()/3];for range in visible_reflected_ranges(&cache,eye,&projector,true,&planes){for i in range{retained[i]=true;}}
   for (i,t) in vertices.chunks_exact(3).enumerate(){
    let visible=|plane:Option<[V;2]>| {
     let t:Vec<_>=t.iter().map(|v|{let p=[v[0]as f64,v[1]as f64,v[2]as f64];let p=if let Some(plane)=plane{let normal=unit(plane[0]);sub(p,mul(normal,2.*dot(normal,sub(p,plane[1]))))}else{p};let p=sub(p,eye);[p[0]as f32,p[1]as f32,p[2]as f32,1.,1.,1.]}).collect();
     super::super::projection::in_frustum(&projector.triangle(&t).unwrap())
    };
    if visible(None)||planes.iter().any(|p|visible(Some(*p))){assert!(retained[i],"reflection face {i} lost in view {n}");}
   }
  }
 }
}

#[cfg(test)]mod auditorium_occlusion_tests {
 use super::*;
 #[test]fn auditorium_interior_and_front_portal_are_preserved(){
  assert!(!auditorium_hidden([0.,10.,0.]));assert!(!auditorium_hidden([0.,12.,-100.]));
  assert!(!auditorium_hidden([120.,30.,-60.]));
  assert!(auditorium_hidden([580.,80.,355.]));assert!(auditorium_hidden([0.,30.,0.]));assert!(!auditorium_hidden([0.,-5.,0.]));
  for i in 0..=24 {
   let t=i as f64;
   assert!(!auditorium_hidden([38.,1.7-t/4.,-60.+t]));
  }
 }
}

fn work_gain(p:V)->f64 {
 if p[2]<18. {return 0.;}
 crate::theatre::lighting::WORK_LAMPS.iter().map(|&l|{let d=sub(l,p); 0.6/(1.+dot(d,d)/140.)}).sum()
}
