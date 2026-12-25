//! Bounded numeric vegetation. Cache rest shapes, sample wind once per tree,
//! and spend separate budgets on reachable trees and whole hillsides.
use crate::vegetation::{
    self, State,
    geometry::{self, Detail},
    math::*,
    packet::Geometry,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
};
struct CachedTree {
    tree: vegetation::Tree,
    mesh: geometry::Mesh,
}
#[derive(Default)]
struct Cache {
    anchor: Option<[i64; 3]>,
    sites: Vec<vegetation::Site>,
    revision: u64,
    season: u64,
    meshes: HashMap<(u64, u8), Arc<CachedTree>>,
    mesh_sizes: HashMap<(u64, u8), usize>,
    used_meshes: HashSet<(u64, u8)>,
    forest: vegetation::forest::Forest,
    understory: vegetation::understory::Understory,
    vertex_capacity: usize,
    index_capacity: usize,
}
thread_local! {static CACHE:RefCell<Cache>=RefCell::new(Cache::default());}
pub(crate) fn frame(state: &State, input: &Value) -> Result<Value, String> {
    frame_numeric(state, input).map(Geometry::into_json)
}
pub(crate) fn frame_numeric(state: &State, input: &Value) -> Result<Geometry, String> {
    let view = vegetation::forest::View::from_input(input)?;
    let camera = view.eye;
    let time = input["time"].as_f64().unwrap_or(0.);
    let range = input["max_distance"].as_f64().unwrap_or(6000.);
    let budget = input["max_triangles"].as_u64().unwrap_or(vegetation::packet::LIVE_TRIANGLES as u64).min(vegetation::packet::LIVE_TRIANGLES as u64) as usize;
    if !time.is_finite()
        || time.abs() > 1e9
        || !range.is_finite()
        || !(1. ..=6000.).contains(&range)
        || budget < 64
        || camera.iter().any(|v| v.abs() > 1e9)
    {
        return Err("invalid vegetation frame bounds".into());
    }
    CACHE.with(|c| draw(&mut c.borrow_mut(), state, input, view, time, range, budget))
}
fn draw(
    cache: &mut Cache,
    state: &State,
    input: &Value,
    view: vegetation::forest::View,
    time: f64,
    range: f64,
    budget: usize,
) -> Result<Geometry, String> {
    let camera = view.eye;
    let anchor = camera.map(|v| (v / 24.).floor() as i64);
    if cache.anchor != Some(anchor) {
        // Only branch/leaf geometry needs the individual-site search.
        // Distant habitat uses a separate bounded hierarchy.
        cache.sites = vegetation::sites_near(camera, 200., 2048);
        cache.anchor = Some(anchor);
        let ids:HashSet<_>=cache.sites.iter().map(|s|s.id).collect();
        cache.mesh_sizes.retain(|(id,_),_|ids.contains(id));
    }
    let season = input["calendar"]["day_of_year"]
        .as_f64()
        .unwrap_or(180.)
        .to_bits()
        ^ input["calendar"]["year"].as_u64().unwrap_or(0);
    if cache.revision != state.revision || cache.season != season {
        cache.meshes.clear();
        cache.mesh_sizes.clear();
        cache.used_meshes.clear();
        cache.revision = state.revision;
        cache.season = season;
    }
    let mut sites = cache.sites.clone();
    // Keep explicit saved individuals discoverable after habitat changes.
    let mut known: HashSet<_> = sites.iter().map(|s| s.id).collect();
    for id in state.plants.keys() {
        if !known.contains(id) {
            if let Some(s) = vegetation::site_by_id(*id) {
                if length(sub(s.origin, camera)) < 180. {
                    sites.push(s);
                    known.insert(*id);
                }
            }
        }
    }
    sites.retain(|s| {
        length(sub(s.origin, camera)) < range.min(160.)
            && view.visible(add(s.origin, mul(s.normal, 12.)), 28.)
            && !state.materialized.contains(&s.id)
            && !state.reserved(*s)
    });
    sites.sort_by(|a, b| {
        length(sub(a.origin, camera))
            .total_cmp(&length(sub(b.origin, camera)))
            .then(a.id.cmp(&b.id))
    });
    // Detailed crowns are substantially richer than the retired leaf sheets.
    // Bound retained CPU geometry by bytes as well as by tree count.
    let resident_bytes = |tree: &CachedTree| tree.mesh.vertices.len()
        * std::mem::size_of::<geometry::Vertex>() + tree.mesh.indices.len() * 4;
    if cache.meshes.len() > 96
        || cache.meshes.values().map(|tree| resident_bytes(tree)).sum::<usize>() > 96 * 1024 * 1024
    {
        let visible: HashSet<_> = sites.iter().map(|s| s.id).collect();
        let mut keys: Vec<_> = cache.meshes.keys().copied().collect();
        keys.sort_by(|a,b| cache.used_meshes.contains(b).cmp(&cache.used_meshes.contains(a))
            .then_with(||length(sub(cache.meshes[a].tree.site.origin,camera))
            .total_cmp(&length(sub(cache.meshes[b].tree.site.origin,camera)))));
        let mut bytes=0;
        let mut keep=HashSet::new();
        for key in keys {
            let cost=resident_bytes(&cache.meshes[&key]);
            if visible.contains(&key.0) && keep.len()<96 && bytes+cost<=96*1024*1024 {
                keep.insert(key);bytes+=cost;
            }
        }
        cache.meshes.retain(|key,_|keep.contains(key));
    }
    cache.used_meshes.clear();
    let mut out = Geometry {
        origin: camera,
        revision: state.revision,
        vertices: Vec::with_capacity(cache.vertex_capacity.min(budget * 3)),
        indices: Vec::with_capacity(cache.index_capacity.min(budget * 3)),
        metadata: json!({}),
    };
    let mut replaced = HashSet::new();
    let mut instances = Vec::new();
    let mut built = 0;
    // Reserve dense ground flora and a distant forest before allocating nearby trees.
    let understory_budget = budget / 2;
    cache.understory.append(state, input, &view, range, understory_budget, &mut out);
    let understory_triangles = out.indices.len() / 3;
    let detailed_budget = budget * 7 / 8;
    for site in sites {
        let available = detailed_budget.saturating_sub(out.indices.len() / 3);
        // The distant envelope remains present if no detailed mesh fits.
        // Do this check BEFORE generating an entire branch graph.
        if available < 64 {
            break;
        }
        if !state.plant(site).alive {
            continue;
        }
        let distance = length(sub(site.origin, camera));
        let preferred = tree_detail(distance);
        let baked_fallback=crate::platform_profile::CURRENT.desktop_tree_atlas() && (2..6).contains(&site.profile)
            && state.plant(site).broken_branches.is_empty()
            && state.mechanics.rooted_tree(site.id).is_none();
        let mut selected = None;
        for detail in [preferred, Detail::Middle, Detail::Far] {
            // Healthy authored species use their baked real silhouette when
            // detailed branches no longer fit. Do not insert the inflated
            // six-spray Far crown between the real tree and that silhouette.
            if detail==Detail::Far && baked_fallback { break; }
            if preferred == Detail::Far && detail == Detail::Middle {
                continue;
            }
            let key = (
                site.id,
                match detail {
                    Detail::Near => 0,
                    Detail::Middle => 1,
                    Detail::Far => 2,
                },
            );
            // Mechanically moving rooted trees cannot reuse a rest frame.
            let moving = state.mechanics.rooted_tree(site.id).is_some();
            if moving {
                cache.meshes.remove(&key);
                cache.mesh_sizes.remove(&key);
            }
            // A rejected detail may exceed the resident cache. Remember its
            // measured size without retaining/rebuilding its full mesh on
            // every subsequent frame merely to reject it again.
            if cache.mesh_sizes.get(&key).is_some_and(|size|*size>available) {
                if detail==Detail::Far {break;}
                continue;
            }
            if !cache.meshes.contains_key(&key) {
                let Some(tree) = state.tree(site) else {
                    break;
                };
                let season = vegetation::season::Foliage::for_profile(input, site.id, vegetation::profiles::profile(site.profile));
                let mut profile = vegetation::profiles::profile(site.profile);
                profile.leaf_color = season.color;
                let mut mesh = geometry::build_seasonal(&tree, profile, detail, 0., season.cover);
                // The analytic bend leaves y unchanged, so undoing its
                // time-zero displacement recovers reusable rest positions.
                for v in &mut mesh.vertices {
                    v.position = sub(v.position, sub(tree.wind(v.position, 0.), v.position));
                }
                cache.mesh_sizes.insert(key,mesh.triangles());
                cache
                    .meshes
                    .insert(key, Arc::new(CachedTree { tree, mesh }));
                built += 1;
            }
            let cached = cache.meshes[&key].clone();
            if cached.mesh.triangles() <= available {
                selected = Some((cached, detail));
                break;
            }
            if detail == Detail::Far {
                break;
            }
        }
        let Some((cached, detail)) = selected else {
            continue;
        };
        cache.used_meshes.insert((site.id,match detail {Detail::Near=>0,Detail::Middle=>1,Detail::Far=>2}));
        let tree = &cached.tree;
        let mesh = &cached.mesh;
        let profile = vegetation::profiles::profile(site.profile);
        // Species selection and the bark atlas lookup are constant for every
        // vertex of this mesh, including its leaves.
        let bark = (profile.bark_ridge_scale + 1000. * profile.bark_tile() as f64) as f32;
        let (e, n) = basis(tree.site.normal);
        let axes = tree.frame.unwrap_or([e, tree.site.normal, n]);
        let direction = |v: V| {
            add(
                add(mul(axes[0], v[0]), mul(axes[1], v[1])),
                mul(axes[2], v[2]),
            )
        };
        let shift = sub(tree.site.origin, camera);
        let phase = random(site.id, 77) * std::f64::consts::TAU;
        let gust = (time * 0.83 + phase).sin() * 0.65 + (time * 1.71 + phase * 0.7).sin() * 0.35;
        let wind = [0.009 * gust, 0., 0.004 * (time * 0.63 + phase).sin()];
        let start = out.indices.len();
        let offset = out.vertices.len() as u32;
        for v in &mesh.vertices {
            let mut p = v.position;
            let mut normal = v.normal;
            if tree.frame.is_none() {
                let t = (p[1] / tree.height.max(0.1)).clamp(0., 1.);
                p = add(p, mul(wind, tree.height * t * t));
                if v.position[1] > 0. && v.position[1] < tree.height.max(0.1) {
                    normal = unit([
                        normal[0],
                        normal[1] - 2. * t * (wind[0] * normal[0] + wind[2] * normal[2]),
                        normal[2],
                    ]);
                }
            }
            let p = add(shift, direction(p));
            let normal = direction(normal);
            out.vertices.push([
                p[0] as f32,
                p[1] as f32,
                p[2] as f32,
                normal[0] as f32,
                normal[1] as f32,
                normal[2] as f32,
                v.uv[0],
                v.uv[1],
                v.color[0],
                v.color[1],
                v.color[2],
                v.material as f32,
                v.transmission,
                v.roughness,
                v.occlusion,
                bark,
            ]);
        }
        out.indices.extend(mesh.indices.iter().map(|i| i + offset));
        replaced.insert(site.id);
        instances.push(json!({"site_id":site.id,"profile":profile.name,"index_start":start,"index_count":mesh.indices.len(),"detail":format!("{detail:?}"),"height":tree.height,"crown_radius":tree.crown_radius}));
    }
    let detailed = out.indices.len() / 3;
    cache.forest.append(
        state,
        input,
        &view,
        range,
        budget - detailed,
        &replaced,
        &mut out,
    )?;
    out.metadata["instances"] = json!(instances);
    out.metadata["time"] = json!(time);
    out.metadata["triangles"] = json!(out.indices.len() / 3);
    out.metadata["triangle_budget"] = json!(budget);
    out.metadata["detailed_triangles"] = json!(detailed - understory_triangles);
    out.metadata["rest_meshes_built"] = json!(built);
    out.metadata["cached_rest_meshes"] = json!(cache.meshes.len());
    out.metadata["cached_rest_mesh_bytes"] = json!(cache.meshes.values().map(|tree| resident_bytes(tree)).sum::<usize>());
    cache.vertex_capacity=out.vertices.len();
    cache.index_capacity=out.indices.len();
    Ok(out)
}

// Keep reachable trees and the next row of crowns in branch geometry. The
// existing nearest-first allocation and packet cap still bound forest cost.
fn tree_detail(distance: f64) -> Detail {
    if distance < 24. {
        Detail::Near
    } else if distance < 112. {
        Detail::Middle
    } else {
        Detail::Far
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;
    #[test]
    fn nearby_crowns_keep_branch_detail_without_extending_distant_meshes() {
        assert_eq!(tree_detail(23.9), Detail::Near);
        assert_eq!(tree_detail(24.), Detail::Middle);
        assert_eq!(tree_detail(80.), Detail::Middle);
        assert_eq!(tree_detail(111.9), Detail::Middle);
        assert_eq!(tree_detail(112.), Detail::Far);
        assert_eq!(tree_detail(1000.), Detail::Far);
    }
    #[test]
    fn unchanged_forest_does_not_rebuild_budget_rejected_meshes() {
        let input=json!({"position":[4120.326870094787,6371167.127715875,-117.9561359520413],
            "forward":[0.0002442053066935842,0.3773684557418696,0.9260631668383993],
            "right":[-0.9999997908801556,0.0006467144787882317,0.00000016803546967169031],
            "up":[0.0005988350469811746,0.9260629732212489,-0.3773685347577444],
            "aspect":1.82,"time":0.,"calendar":{"day_of_year":326,"year":2026},
            "ground_cover_surface":{"edits":[],"debris":[]}});
        let state=State::default();let mut cache=Cache::default();
        let mut previous=None;
        for frame in 0..3 {
            let out=draw(&mut cache,&state,&input,vegetation::forest::View::from_input(&input).unwrap(),0.,6000.,vegetation::packet::LIVE_TRIANGLES).unwrap();
            assert!(out.indices.len()/3<=vegetation::packet::LIVE_TRIANGLES);
            if frame>0 {assert_eq!(out.metadata["rest_meshes_built"],json!(0),"steady forest must reuse accepted meshes and reject known oversized details");}
            if let Some((vertices,indices))=previous {assert!(out.vertices==vertices,"cache reuse must preserve vertices");assert!(out.indices==indices,"cache reuse must preserve indices");}
            previous=Some((out.vertices,out.indices));
        }
    }
}
