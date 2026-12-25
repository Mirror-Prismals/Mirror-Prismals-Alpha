//! Application-owned continuous ambient scripts; no work runs in the callback.
use crate::{
    audio::{V, add, mul},
    host::Host,
};
use serde_json::{Value, json};
const LAYERS: [(&str, usize); 5] = [
    ("wind", 2),
    ("flow", 8),
    ("ocean", 9),
    ("crickets", 10),
    ("depths", 11),
];
#[derive(Default)]
pub(crate) struct State {
    requests: [Option<u64>; 5],
    entities: [Option<u64>; 5],
    water: Value,
    next_water: f64,
    microphone_water: Value,
    next_microphone_water: f64,
}
impl State {
    pub fn microphone_sources(&mut self,host:&mut Host,position:V,up:V,time:f64)->Result<Vec<Value>,String> {
        if self.microphone_water.is_null() || time>=self.next_microphone_water {
            self.microphone_water=if host.system_enabled("TerrainSurfaceHydrologySystem") {
                host.invoke("TerrainSurfaceHydrologySystem.AudioSources",json!({"position":position}))?
            } else {json!({})};
            self.next_microphone_water=time+0.25;
        }
        Ok(sources(&self.entities,position,up,&self.microphone_water))
    }
    pub fn submerged(&self) -> bool {
        self.water["submerged"] == true
    }
    pub fn snapshot(&self) -> Value {
        json!({"requests":self.requests,"entities":self.entities,"water":self.water})
    }

    pub fn close(&mut self, host: &mut Host) -> Result<(), String> {
        let mut first = None;
        for i in 0..5 {
            if let Some(request) = self.requests[i] {
                if host.chuck.prepared_entity().is_some() {
                    if let Err(e) = host.invoke(
                        "ChuckConnectionSystem.Remove",
                        json!({"request":request,"discard_events":true}),
                    ) {
                        first.get_or_insert(e);
                        continue;
                    }
                }
                self.requests[i] = None;
            }
            if let Some(entity) = self.entities[i] {
                match host.invoke("EntitySystem.Remove", json!({"entity":entity})) {
                    Ok(_) => self.entities[i] = None,
                    Err(e) => {
                        first.get_or_insert(e);
                    }
                }
            }
        }
        if let Some(e) = first {
            Err(e)
        } else {
            *self = Self::default();
            Ok(())
        }
    }
    pub fn step(
        &mut self,
        host: &mut Host,
        position: V,
        up: V,
        time: f64,
    ) -> Result<Vec<Value>, String> {
        // Keep each infinite script alive once per session. Routing gates its
        // audibility without repeatedly compiling or resetting its sound.
        for (i, (name, channel)) in LAYERS.iter().enumerate() {
            if self.entities[i].is_none() {
                self.entities[i] = Some(
                    host.invoke(
                        "EntitySystem.Create",
                        json!({"kind":"sound","source":format!("chuck:ambient/{name}")}),
                    )?["entity"]
                        .as_u64()
                        .ok_or("ambient Entity missing")?,
                );
            }
            if self.requests[i].is_none() {
                self.requests[i]=Some(host.invoke("ChuckConnectionSystem.Compile",json!({"script":format!("Procedures/chuck/ambient/{name}.ck"),"channel":channel}))?["request"].as_u64().ok_or("ambient request missing")?);
            }
        }
        let events = host.invoke(
            "ChuckConnectionSystem.Poll",
            json!({"requests":self.requests.iter().flatten().collect::<Vec<_>>()}),
        )?;
        for event in events["events"]
            .as_array()
            .ok_or("ambient events missing")?
        {
            if matches!(
                event["stage"].as_str(),
                Some("failed" | "completed" | "cancelled")
            ) {
                return Err(format!("ambient script stopped: {event}"));
            }
        }
        if self.water.is_null() || time >= self.next_water {
            self.water = if host.system_enabled("TerrainSurfaceHydrologySystem") {
                host.invoke(
                    "TerrainSurfaceHydrologySystem.AudioSources",
                    json!({"position":position}),
                )?
            } else {
                json!({})
            };
            self.next_water = time + 0.25;
        }
        Ok(sources(&self.entities, position, up, &self.water))
    }
}
fn sources(entities: &[Option<u64>; 5], position: V, up: V, water: &Value) -> Vec<Value> {
    let submerged = water["submerged"] == true;
    let mut sources = Vec::new();
    for (i, (_, channel)) in LAYERS.iter().enumerate() {
        let (p, gain) = match i {
            0 => (
                add(position, mul(up, 2.)),
                if submerged { 0.08 } else { 1. },
            ),
            1 | 2 => {
                let row = &water[if i == 1 { "flow" } else { "ocean" }];
                let Ok(p) = crate::audio::vector(&row["position"]) else {
                    continue;
                };
                (
                    p,
                    row["strength"].as_f64().unwrap_or(0.) * if submerged { 0.15 } else { 1. },
                )
            }
            // The original script includes daytime insects as well as crickets.
            3 => (
                add(position, mul(up, -1.)),
                if submerged { 0.02 } else { 1. },
            ),
            _ => (position, if submerged { 1. } else { 0. }),
        };
        if gain > 0. {
            if let Some(id) = entities[i] {
                sources.push(json!({"id":id,"channel":channel,"position":p,"ambient_gain":gain,"outdoor_wind":i==0}));
            }
        }
    }
    sources
}

// A bounded world replay can spend its entire run on dry plains. Count actual
// listener buses on the control thread, independently of the raw VM peaks.
// Microphone-only sources and PA cabinets belong to other routes.
#[derive(Default)]
pub(super) struct SourceCheck {
    frames: u32,
    selected: [u32; 16],
    routed: [u32; 16],
    first_error: Option<String>,
}

impl SourceCheck {
    pub(super) fn observe(&mut self, state: &State, birds: &Value, sources: &[Value], routes: &Value) {
        self.frames += 1;
        if self.first_error.is_none() {
            if let Err(reason) = self.check_frame(state, birds, sources, routes) {
                self.first_error = Some(format!("frame {}: {reason}", self.frames));
            }
        }
    }

    fn check_frame(&mut self, state: &State, birds: &Value, sources: &[Value], routes: &Value) -> Result<(), String> {
        fn channel(row: &Value) -> Result<usize, String> {
            match row["channel"].as_u64() {
                Some(bus @ (2 | 8..=15)) => Ok(bus as usize),
                _ => Err(format!("invalid environment bus {}", row["channel"])),
            }
        }
        let mut ids = [None; 16];
        for source in sources {
            let bus = channel(source)?;
            let id = source["id"].as_u64().ok_or("source has no entity")?;
            if ids[bus].is_some() || ids.contains(&Some(id)) {
                return Err(format!("duplicate bus {bus} or source entity {id}"));
            }
            ids[bus] = Some(id);
            self.selected[bus] += 1;
        }

        // Use the accepted hydrology snapshot from this frame. Re-probing the
        // moving listener could disagree with the quarter-second water update.
        for (i, (name, bus)) in LAYERS.into_iter().enumerate() {
            let active = match name {
                "flow" | "ocean" => state.water[name]["strength"].as_f64().is_some_and(|s| s > 0.),
                "depths" => state.submerged(),
                _ => true,
            };
            let entity = state.entities[i].ok_or_else(|| format!("missing {name} entity"))?;
            if ids[bus] != active.then_some(entity) {
                return Err(format!("{name} bus {bus} expected active={active}, got {:?}", ids[bus]));
            }
        }
        let live = birds["instances"].as_array().ok_or("bird instances missing")?.len();
        if ids[12..].iter().flatten().count() != live {
            return Err(format!("bird buses disagree with {live} live instances"));
        }

        // Ray batches can lag discovery. Already removed sources must never
        // reach the mixer, but newly active ones need not arrive immediately.
        let mut seen = [false; 16];
        for row in routes["sources"].as_array().ok_or("listener routes missing")? {
            let bus = channel(row)?;
            if seen[bus] || ids[bus].is_none() || row["id"].as_u64() != ids[bus] {
                return Err(format!("duplicate or stale listener route on bus {bus}"));
            }
            seen[bus] = true;
            self.routed[bus] += 1;
        }
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        let missing: Vec<_> = (0..16).filter(|&bus| {
            self.frames > 0 && self.selected[bus] == self.frames && self.routed[bus] == 0
        }).collect();
        json!({
            "passed": self.frames > 0 && self.first_error.is_none() && missing.is_empty(),
            "frames": self.frames, "first_error": self.first_error,
            "persistent_buses_never_routed": missing,
            "selected_frames_by_bus": self.selected, "listener_frames_by_bus": self.routed
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(water: Value) -> (State, Vec<Value>) {
        let state = State { entities: [Some(1), Some(2), Some(3), Some(4), Some(5)], water, ..State::default() };
        let selected = sources(&state.entities, [0., 10., 0.], [0., 1., 0.], &state.water);
        (state, selected)
    }

    #[test]
    fn source_check_dry_and_wet_with_delayed_listener_and_live_birds() {
        let mut check = SourceCheck::default();
        let (dry, beds) = fixture(json!({}));
        let none = json!({"instances":[]});
        check.observe(&dry, &none, &beds, &json!({"sources":[]}));
        assert_eq!(check.report()["persistent_buses_never_routed"], json!([2,10]));
        check.observe(&dry, &none, &beds, &json!({"sources":beds}));
        assert_eq!(check.report()["passed"], true);

        let (wet, mut selected) = fixture(json!({"submerged":true,
            "flow":{"position":[1.,2.,3.],"strength":1.},
            "ocean":{"position":[3.,2.,1.],"strength":1.}}));
        selected.push(json!({"id":8,"channel":15}));
        check.observe(&wet, &json!({"instances":[{}]}), &selected, &json!({"sources":selected}));
        let result = check.report();
        assert_eq!(result["passed"], true, "{result}");
        for bus in [8usize,9,11,15] {
            assert_eq!(result["listener_frames_by_bus"][bus], 1);
        }
    }

    #[test]
    fn source_check_rejects_wrong_buses_even_when_count_is_plausible() {
        let (dry, beds) = fixture(json!({}));
        let (wet, water) = fixture(json!({"submerged":true}));
        let none = json!({"instances":[]});
        let fails = |state: &State, birds: &Value, selected: &[Value], routed: &[Value]| {
            let mut check = SourceCheck::default();
            check.observe(state, birds, selected, &json!({"sources":routed}));
            let report = check.report();
            assert_eq!(report["passed"], false);
            assert!(report["first_error"].is_string(), "{report}");
        };
        fails(&dry, &none, &water, &water); // spurious underwater source
        fails(&wet, &none, &beds, &beds); // missing depths
        fails(&dry, &none, &beds, &water); // stale listener route
        fails(&dry, &json!({"instances":[{}]}), &beds, &beds);
        fails(&dry, &none, &[beds[0].clone(), beds[0].clone()], &beds);
        let mut wrong = beds.clone();
        wrong[1]["channel"] = json!(17);
        fails(&dry, &none, &wrong, &wrong);
        wrong[1]["channel"] = json!(12);
        fails(&dry, &json!({"instances":[{}]}), &wrong, &wrong); // missing insects
    }

    #[test]
    fn source_check_rejects_no_frames_or_missing_persistent_route() {
        let mut check = SourceCheck::default();
        assert_eq!(check.report()["passed"], false);
        let (dry, beds) = fixture(json!({}));
        check.observe(&dry, &json!({"instances":[]}), &beds, &json!({"sources":[beds[0]]}));
        let report = check.report();
        assert_eq!(report["passed"], false);
        assert_eq!(report["persistent_buses_never_routed"], json!([10]));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ambient_scripts_compile_and_produce_pcm_on_each_bus() {
        use crate::audio::{
            chuck::{Event, Session},
            dsp::Route,
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let (mut vm, mut output) = Session::prepare(root, 48000).unwrap();
        let mut requests = Vec::new();
        for (name, channel) in LAYERS {
            requests.push(
                vm.compile(&format!("Procedures/chuck/ambient/{name}.ck"), channel)
                    .unwrap(),
            );
        }
        let mut compiled = std::collections::BTreeSet::new();
        let mut peaks = [0f32; 5];
        let mut left = [0f32; 512];
        let mut right = [0f32; 512];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let mut slot = 0;
        while std::time::Instant::now() < deadline
            && (compiled.len() < 5 || peaks.iter().any(|p| *p < 1e-7))
        {
            let mut routes = [Route::default(); 17];
            routes[LAYERS[slot].1] = Route {
                active: true,
                gain: 1.,
                alpha: 1.,
                ..Route::default()
            };
            output.set_routes(routes);
            output.render(&mut left, &mut right);
            for sample in left.iter().chain(right.iter()) {
                assert!(sample.is_finite());
                peaks[slot] = peaks[slot].max(sample.abs());
            }
            for event in vm.events() {
                match event {
                    Event::Compiled { request, .. } => {
                        compiled.insert(request);
                    }
                    Event::Failed { error, .. } => panic!("{error}"),
                    _ => {}
                }
            }
            slot = (slot + 1) % 5;
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(compiled.len(), 5);
        assert!(peaks.iter().all(|p| *p > 1e-7), "ambient peaks: {peaks:?}");
        for request in requests {
            vm.remove(request).unwrap();
        }
        vm.close().unwrap();
    }
    #[test]
    fn microphone_wind_anchor_is_independent_of_player() {
        let ids=[Some(1),Some(2),Some(3),Some(4),Some(5)];
        let capsule=[0.,6.55,24.];let up=[0.,1.,0.];
        let mic=sources(&ids,capsule,up,&json!({}));
        let player=sources(&ids,[100.,20.,0.],up,&json!({}));
        assert_eq!(mic.iter().find(|s|s["channel"]==2).unwrap()["position"],json!([0.,8.55,24.]));
        assert_ne!(mic,player);
        assert_eq!(mic,sources(&ids,capsule,up,&json!({})));
    }
    #[test]
    fn dry_land_has_no_water_audio_and_submersion_switches_depths() {
        let ids = [Some(1), Some(2), Some(3), Some(4), Some(5)];
        let dry = sources(&ids, [0., 10., 0.], [0., 1., 0.], &json!({}));
        assert_eq!(
            dry.iter()
                .map(|s| s["channel"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            vec![2, 10]
        );
        let wet = sources(
            &ids,
            [0., 10., 0.],
            [0., 1., 0.],
            &json!({"submerged":true,"flow":{"position":[1.,10.,0.],"strength":0.5}}),
        );
        assert!(wet.iter().any(|s| s["channel"] == 11));
        assert!(!wet.iter().any(|s| s["channel"] == 9));
        assert_eq!(
            wet.iter().find(|s| s["channel"] == 8).unwrap()["ambient_gain"],
            0.075
        );
    }
}
