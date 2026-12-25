//! DAW security camera selection and per-page pan behavior.
//! Outdoor locations use the shared Mirror terrain and drainage samplers.
use crate::audio::{add, mul};
use serde_json::{Value, json};
#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub id: &'static str,
    pub position: [f64; 3],
    pub yaw: f64,
}
// Outdoor poses are resolved once against Mirror's shared continuous landscape.
// Keep the original indices stable, including the explicit theatre shortcut.
pub(crate) const THEATRE_CAMERA: usize = 2;
pub(crate) const CAMERA_IDS: [&str; 13] = [
    "riverbank", "mountain", "theatre", "western_ridge", "ridge_foothills",
    "forest_edge", "forest_overlook", "north_sea_south", "north_sea_north",
    "desert_overlook", "coastal_bluff", "coastal_beach", "polar_edge",
];
fn outdoor_site(index: usize) -> Option<&'static Camera> {
    if index == THEATRE_CAMERA { None } else {
        sites().get(if index > THEATRE_CAMERA { index - 1 } else { index })
    }
}
pub(crate) fn sites() -> &'static [Camera; 12] {
    static SITES: std::sync::OnceLock<[Camera; 12]> = std::sync::OnceLock::new();
    SITES.get_or_init(|| {
        use crate::terrain::{self, drainage};
        let normal = |x: f64, z: f64| {
            crate::audio::unit([
                x,
                (terrain::RADIUS * terrain::RADIUS - x * x - z * z).sqrt(),
                z,
            ])
        };
        let mut mountain = (f64::NEG_INFINITY, 0., 0.);
        for z in -64..=64 {
            for x in -64..=64 {
                let (x, z) = (x as f64 * 64., z as f64 * 64.);
                let n = normal(x, z);
                let h = terrain::height(n);
                let ground=terrain::sample(n);
                // A grassy hilltop rather than the bare highest summit.
                if ground.color[1]>ground.color[0]*1.2 && ground.soil_depth>0.5 && h > mountain.0 {
                    mountain = (h, x, z);
                }
            }
        }
        let ([bx, bz], river_yaw) = drainage::camera_bank();
        let pose = |id, x: f64, z: f64, yaw| {
            let n = normal(x, z);
            Camera {
                id,
                position: crate::audio::mul(n, terrain::RADIUS + terrain::height(n) + 3.),
                yaw,
            }
        };
        // Named geographic sites use the same town-relative chart as the map.
        // Aim along a ridge/forest or out across water, rather than into a slope.
        let regional = |id, x: f64, z: f64, yaw| {
            pose(id, x + terrain::regions::TOWN_X, z + terrain::regions::TOWN_Z, yaw)
        };
        use terrain::regions as r;
        [
            pose("riverbank", bx, bz, river_yaw),
            pose("mountain", mountain.1, mountain.2, 225.),
            regional("western_ridge", r::RIDGE, -2_000., 270.),
            regional("ridge_foothills", r::RIDGE + 700., 1_800., 0.),
            regional("forest_edge", r::FOREST_START - 40., 600., 0.),
            regional("forest_overlook", 10_000., -3_000., 270.),
            regional("north_sea_south", 2_000., -r::NORTH_SEA_START + 40., 270.),
            regional("north_sea_north", 4_000., -r::NORTH_SEA_END - 40., 90.),
            regional("desert_overlook", r::DESERT_START + 1_200., 1_500., 0.),
            regional("coastal_bluff", r::shoreline(-2_000.) - 100., -2_000., 0.),
            regional("coastal_beach", r::shoreline(3_000.) - 55., 3_000., 0.),
            regional("polar_edge", 2_000., -r::POLAR_START - 500., 270.),
        ]
    })
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Page {
    camera: usize,
    yaw: f64,
    pitch: f64,
}
#[derive(Default)]
pub(crate) struct State {
    preferences: std::collections::BTreeMap<String,usize>,
    pages: std::collections::BTreeMap<String, Page>,
    cycle_down: bool,
    pub(crate) retained_key:Value,
    pub(crate) retained_view:Value,
}
impl State {
    // A preference is an initial view. Reapplying it every frame would undo
    // the user's live camera cycling and pan on that page.
    pub fn prefer(&mut self,page:&str,index:usize) {
        if !matches!(page,"timeline"|"piano_roll") || index>=CAMERA_IDS.len()
            || self.preferences.get(page)==Some(&index){return;}
        self.preferences.insert(page.into(),index);
        self.pages.insert(page.into(),Page{camera:index,yaw:outdoor_site(index).map_or(90.,|s|s.yaw),pitch:-8.});
    }

    pub fn update(
        &mut self,
        page: &str,
        origin: [f64; 3],
        _anchor: [f64; 3],
        input: &Value,
        dt: f64,
        blocked: bool,
        aspect: f64,
    ) -> Result<Value, String> {
        if !["timeline", "mixer", "piano_roll"].contains(&page)
            || !dt.is_finite()
            || !(0. ..=1.).contains(&dt)
            || !aspect.is_finite()
            || !(0.05..=20.).contains(&aspect)
        {
            return Err("invalid security camera view request".into());
        }
        let cycle = input["cycle"] == true;
        let next = (input["cycle_pressed"]==true || cycle && !self.cycle_down) && !blocked;
        self.cycle_down = cycle;
        let selected = self.pages.entry(page.into()).or_insert_with(|| {
            let camera = if page=="piano_roll" {1}else{0};
            Page {
                camera,
                yaw: sites()[camera].yaw,
                pitch: -8.,
            }
        });
        if let Some(name)=input["photo_camera"].as_str().filter(|name|std::env::var("WORMWOOD_PHOTO_CAMERA").as_deref()==Ok(*name)) {
            let index=CAMERA_IDS.iter().position(|id|*id==name).ok_or("unknown photo camera")?;
            selected.camera=index;selected.yaw=outdoor_site(index).map_or(90.,|site|site.yaw);selected.pitch=-8.;
        } else if input["theatre"]==true {
            selected.camera=THEATRE_CAMERA;selected.yaw=90.;selected.pitch=-8.;
        } else if next {
            selected.camera = (selected.camera + 1) % CAMERA_IDS.len();
            selected.yaw = outdoor_site(selected.camera).map_or(90., |site| site.yaw);
            selected.pitch = -8.;
        }
        if !blocked {
            let held = |i| if input["pan"][i] == true { 1. } else { 0. };
            selected.yaw = (selected.yaw + (held(1) - held(0)) * 84. * dt).rem_euclid(360.);
            selected.pitch = (selected.pitch + (held(2) - held(3)) * 66. * dt).clamp(-70., 70.);
        }
        let (yaw, pitch) = (selected.yaw.to_radians(), selected.pitch.to_radians());
        let forward = [
            yaw.cos() * pitch.cos(),
            pitch.sin(),
            yaw.sin() * pitch.cos(),
        ];
        let position = add(
            outdoor_site(selected.camera).map_or_else(|| add(origin, [0., 16.2, -44.]), |site| site.position),
            add([0., 0.18, 0.], mul(forward, 0.58)),
        );
        Ok(
            json!({"id":CAMERA_IDS[selected.camera],"index":selected.camera,"page":page,"position":position,"yaw":yaw+std::f64::consts::FRAC_PI_2,"pitch":pitch,"forward":forward,"aspect":aspect,"near":0.05,"far":1000.,"two_sided":true,"outdoor":selected.camera != THEATRE_CAMERA}),
        )
    }
    pub fn cancel_keys(&mut self) {
        self.cycle_down = false;
        self.retained_key=Value::Null;self.retained_view=Value::Null;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_pan_rates_limits_and_cycle_edges() {
        let mut s = State::default();
        let idle = json!({});
        let a = s
            .update("timeline", [0.; 3], [0., 8., -47.], &idle, 0., false, 1.)
            .unwrap();
        let turn = json!({"cycle":true,"pan":[false,true,true,false]});
        let b = s
            .update("timeline", [0.; 3], [0.; 3], &turn, 1., false, 1.)
            .unwrap();
        assert_ne!(a["id"], b["id"]);
        let c = s
            .update("timeline", [0.; 3], [0.; 3], &turn, 1., false, 1.)
            .unwrap();
        assert_eq!(b["id"], c["id"]);
        assert!((c["pitch"].as_f64().unwrap().to_degrees() - 70.).abs() < 1e-9);
    }
    #[test]
    fn page_views_restore_and_keyboard_owner_blocks_pan() {
        let mut s = State::default();
        let p = s
            .update(
                "timeline",
                [0.; 3],
                [0.; 3],
                &json!({"pan":[false,true,false,false]}),
                0.5,
                false,
                1.,
            )
            .unwrap();
        s.update(
            "piano_roll",
            [0.; 3],
            [0.; 3],
            &json!({"cycle":true}),
            0.,
            false,
            1.,
        )
        .unwrap();
        let restored = s
            .update(
                "timeline",
                [0.; 3],
                [0.; 3],
                &json!({"pan":[true,false,true,false]}),
                1.,
                true,
                1.,
            )
            .unwrap();
        assert_eq!(p, restored);
    }
    #[test]
    fn outdoor_lens_uses_world_terrain_coordinates() {
        let mut s = State::default();
        let p = s
            .update(
                "timeline",
                [0., 100., 0.],
                sites()[0].position,
                &Value::Null,
                0.,
                false,
                1.,
            )
            .unwrap();
        assert_eq!(p["id"], "riverbank");
        assert!(p["position"][1].as_f64().unwrap() > crate::terrain::RADIUS - 1000.);
        assert!(
            s.update("invalid", [0.; 3], [0.; 3], &Value::Null, 0., false, 1.)
                .is_err()
        );
    }
}

#[cfg(test)]
mod outdoor_tests {
    use super::*;
    #[test]
    fn outdoor_sites_are_distinct_and_above_shared_ground() {
        let sites = sites();
        assert_ne!(sites[0].position, sites[1].position);
        for c in sites {
            let radius = crate::audio::length(c.position);
            let ground =
                crate::terrain::RADIUS + crate::terrain::height(crate::audio::unit(c.position));
            assert!((radius - ground - 3.).abs() < 1e-6);
        }
        assert!(crate::terrain::height(crate::audio::unit(sites[1].position)) > 100.);
    }
}

#[cfg(test)] mod theatre_tests {
 use super::*;
 #[test] fn explicit_theatre_button_selects_the_camera_while_midi_owns_keys(){
  let mut state=State::default();
  let camera=state.update("timeline",[0.;3],[0.;3],&json!({"theatre":true,"pan":[true,false,true,false]}),1.,true,1.6).unwrap();
  assert_eq!(camera["id"],"theatre");
  assert!((camera["pitch"].as_f64().unwrap().to_degrees()+8.).abs()<1e-9);
  assert_eq!(state.update("timeline",[0.;3],[0.;3],&json!({}),0.,false,1.6).unwrap(),camera);
 }
 #[test] fn theatre_cycles_in_world_coordinates_and_restores_page_aim(){
  let mut state=State::default();let origin=[100.,200.,300.];
  let view=|state:&mut State,page,cycle|state.update(page,origin,[0.;3],&json!({"cycle":cycle}),0.,false,1.6).unwrap();
  assert_eq!(view(&mut state,"timeline",false)["id"],"riverbank");
  assert_eq!(view(&mut state,"timeline",true)["id"],"mountain");
  view(&mut state,"timeline",false);
  let theatre=view(&mut state,"timeline",true);
  assert_eq!(theatre["id"],"theatre");assert_eq!(theatre["outdoor"],false);
  let position=crate::audio::vector(&theatre["position"]).unwrap();
  assert!((position[0]-100.).abs()<1e-9);assert!(position[1]>216.&&position[1]<217.);assert!(position[2]>256.&&position[2]<257.);
  assert_eq!(view(&mut state,"timeline",true),theatre);
  view(&mut state,"piano_roll",false);
  assert_eq!(view(&mut state,"timeline",false),theatre);
  assert_eq!(view(&mut state,"timeline",true)["id"],"western_ridge");
  for _ in 4..CAMERA_IDS.len() {
   view(&mut state,"timeline",false);
   view(&mut state,"timeline",true);
  }
  view(&mut state,"timeline",false);
  assert_eq!(view(&mut state,"timeline",true)["id"],"riverbank");
 }
}

#[cfg(test)]mod piano_independent_camera_tests{use super::*;#[test]fn piano_and_timeline_have_separate_default_views_and_restore_pan(){let mut s=State::default();let a=s.update("timeline",[0.;3],[0.;3],&Value::Null,0.,false,1.6).unwrap();let b=s.update("piano_roll",[0.;3],[0.;3],&json!({"pan":[false,true,false,false]}),0.25,false,1.6).unwrap();assert_eq!(a["id"],"riverbank");assert_eq!(b["id"],"mountain");assert_eq!(a,s.update("timeline",[0.;3],[0.;3],&Value::Null,0.,false,1.6).unwrap());assert_eq!(b,s.update("piano_roll",[0.;3],[0.;3],&Value::Null,0.,false,1.6).unwrap());}}

#[cfg(test)]
mod scenic_camera_tests {
    use super::*;

    #[test]
    fn full_tour_visits_each_camera_once_and_wraps() {
        let mut state = State::default();
        for (index, id) in CAMERA_IDS.iter().enumerate() {
            state.update("timeline", [0.; 3], [0.; 3], &json!({}), 0., false, 1.6).unwrap();
            let view = state.update("timeline", [0.; 3], [0.; 3],
                &json!({"cycle": index != 0}), 0., false, 1.6).unwrap();
            assert_eq!(view["id"], *id);
            assert_eq!(view["index"], index);
            assert_eq!(view["outdoor"], index != THEATRE_CAMERA);
            if let Some(site) = outdoor_site(index) { assert_eq!(site.id, *id); }
            assert!(crate::audio::vector(&view["position"]).unwrap().iter().all(|v| v.is_finite()));
        }
        state.update("timeline", [0.; 3], [0.; 3], &json!({}), 0., false, 1.6).unwrap();
        let wrapped = state.update("timeline", [0.; 3], [0.; 3], &json!({"cycle":true}), 0., false, 1.6).unwrap();
        assert_eq!(wrapped["id"], CAMERA_IDS[0]);
    }

    #[test]
    fn scenic_sites_cover_authored_biomes_and_look_across_the_shores() {
        use crate::terrain::{self, regions as r};
        for (id, expected) in [
            ("western_ridge", r::Region::Plains),
            ("forest_edge", r::Region::Plains),
            ("forest_overlook", r::Region::Forest),
            ("north_sea_south", r::Region::Forest),
            ("north_sea_north", r::Region::Forest),
            ("desert_overlook", r::Region::Desert),
            ("coastal_bluff", r::Region::Coast),
            ("coastal_beach", r::Region::Coast),
            ("polar_edge", r::Region::Polar),
        ] {
            let site = sites().iter().find(|site| site.id == id).unwrap();
            let n = crate::audio::unit(site.position);
            assert_eq!(r::region(n), expected, "{id}");
            assert!(terrain::height(n) > -1., "{id} must be on land");
            if id.starts_with("coastal_") || id.starts_with("north_sea_") {
                let (x, z) = r::coordinates(n);
                let yaw = site.yaw.to_radians();
                let x = x + yaw.cos() * 500.;
                let z = z + yaw.sin() * 500.;
                let nx = (x + r::TOWN_X) / terrain::RADIUS;
                let nz = (z + r::TOWN_Z) / terrain::RADIUS;
                assert!(r::ocean([nx, (1. - nx*nx - nz*nz).sqrt(), nz]), "{id} faces water");
            }
        }
        for (i, site) in sites().iter().enumerate() {
            for other in &sites()[i+1..] {
                assert_ne!(site.id, other.id);
                assert!(crate::audio::length(std::array::from_fn(|axis| site.position[axis] - other.position[axis])) > 100.);
            }
        }
    }
}

#[cfg(test)] mod buffered_cycle_tests {
 use super::*;
 #[test] fn released_taps_cycle_all_thirteen(){let mut s=State::default();
  for index in 1..=13 {let v=s.update("timeline",[0.;3],[0.;3],&json!({"cycle":false,"cycle_pressed":true}),0.,false,1.6).unwrap();assert_eq!(v["index"],index%13);}
 }
}

#[test]
fn piano_independent_camera_preserves_live_pan() {
    let mut state=State::default();
    state.prefer("timeline",0);
    state.pages.get_mut("timeline").unwrap().yaw=17.;
    state.prefer("piano_roll",3);
    state.prefer("timeline",0);
    assert_eq!(state.pages["timeline"].yaw,17.);
    assert_eq!(state.pages["timeline"].camera,0);
    assert_eq!(state.pages["piano_roll"].camera,3);
    state.prefer("piano_roll",1);
    assert_eq!(state.pages["piano_roll"].camera,1);
}
