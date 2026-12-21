//! Material reflection routing on a dedicated worker. No geometry or allocation
//! reaches the native callback; it receives only complete fixed-size snapshots.
use super::{V, acoustic::Listener, geometry::Geometry, line_array::Cabinet,
    reflection_dsp::Route, reflections::{Prepared, Tap, MAX_TAPS}};
use std::sync::{Arc, mpsc};

pub(crate) const BUSES: usize = 17;
#[derive(Clone)]
pub(crate) struct Emitter {
    pub position: V,
    pub id: u64,
    pub bus: usize,
    pub gain: f32,
    cabinet: Option<Cabinet>,
}
impl Emitter {
    pub fn omni(position: V, bus: usize, gain: f32) -> Self {
        Self { position, id: bus as u64, bus, gain, cabinet: None }
    }
    pub fn cabinet(cabinet: &Cabinet) -> Self {
        Self { position: cabinet.position, id: cabinet.id, bus: cabinet.bus, gain: cabinet.gain,
            cabinet: Some(cabinet.clone()) }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Snapshot {
    pub routes: [Route; BUSES],
    pub right: V,
}
impl Default for Snapshot {
    fn default() -> Self { Self { routes: [Route::default(); BUSES], right: [0.;3] } }
}
struct Request {
    geometry: Arc<crate::terrain::material_geometry::Surface>,
    listener: Listener,
    emitters: Vec<Emitter>,
    mono: bool,
}
struct Completed { revision: u64, signature: Vec<(usize,u64)>, snapshot: Snapshot }
struct Running {
    requests: Option<mpsc::SyncSender<Request>>,
    completed: mpsc::Receiver<Completed>,
    thread: Option<std::thread::JoinHandle<()>>,
    busy: bool,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}
#[derive(Default)]
pub(crate) struct Worker {
    running: Option<Running>,
    snapshot: Option<Snapshot>,
    revision: Option<u64>,
    next_update: f64,
    signature: Vec<(usize,u64)>,
    last_request: Option<u64>,
}

/// Per-bus early arrivals retain each physical emitter's propagation time.
/// Selection only bounds work; it never averages different arrivals together.
pub(crate) fn prepare<G: Geometry>(prepared: &Prepared, geometry: &G,
    listener: Listener, emitters: &[Emitter], mono: bool) -> Snapshot {
    let mut result = Snapshot { right: super::unit(super::cross(listener.forward, listener.up)),
        ..Snapshot::default() };
    let mut taps: [Vec<Tap>; BUSES] = std::array::from_fn(|_| Vec::new());
    for emitter in emitters {
        if emitter.bus >= BUSES || !emitter.gain.is_finite() || emitter.gain <= 0. { continue; }
        // The theatre reserves four independent PA buses. The mechanical
        // plate and ambient sources use separate buses and source models.
        result.routes[emitter.bus].cabinet |= emitter.cabinet.is_some();
        for mut tap in prepared.solve(geometry, emitter.position, listener.position) {
            let receiver = if mono {
                (0.5 * (1. + super::dot(tap.direction, super::unit(listener.forward)))).clamp(0., 1.) as f32
            } else { 1. };
            for band in 0..3 {
                let polar = emitter.cabinet.as_ref().map_or(1., |cabinet|
                    cabinet.polar(super::add(emitter.position, tap.departure_direction), band));
                // Keep pathological authored gains inside the renderer's
                // finite contract; normal theatre presets remain unchanged.
                tap.bands[band] = (tap.bands[band] * emitter.gain * receiver * polar).clamp(0.,4.);
            }
            taps[emitter.bus].push(tap);
        }
    }
    for (bus, candidates) in taps.iter_mut().enumerate() {
        candidates.sort_by(|a,b| energy(b).total_cmp(&energy(a))
            .then_with(||a.delay_seconds.total_cmp(&b.delay_seconds)));
        candidates.truncate(MAX_TAPS);
        candidates.sort_by(|a,b|a.delay_seconds.total_cmp(&b.delay_seconds));
        let route = &mut result.routes[bus];
        route.active = !candidates.is_empty();
        route.gain = 1.;
        route.count = candidates.len();
        route.taps[..route.count].copy_from_slice(candidates);
    }
    result
}
fn energy(tap: &Tap) -> f32 { tap.bands.iter().map(|gain|gain*gain).sum() }

impl Worker {
    /// Poll without waiting, then submit at most one 150 ms observation. The
    /// last complete snapshot remains audible while a moving scene is sampled.
    pub fn update(&mut self, geometry: Arc<crate::terrain::material_geometry::Surface>,
        listener: Listener, emitters: Vec<Emitter>, mono: bool, time: f64)
        -> Result<Option<Snapshot>, String> {
        if crate::platform_profile::CURRENT.browser_host() {
            let key=request_key(geometry.revision(),listener,&emitters,mono);
            if self.last_request!=Some(key) && time>=self.next_update {
                self.snapshot=Some(prepare(&Prepared::new(geometry.as_ref()),geometry.as_ref(),listener,&emitters,mono));
                self.last_request=Some(key);self.next_update=time+0.15;
            }
            return Ok(Some(self.snapshot.unwrap_or_default()));
        }
        if self.running.is_none() {
            let (tx, rx) = mpsc::sync_channel::<Request>(1);
            let (done_tx, done_rx) = mpsc::sync_channel(1);
            let thread = std::thread::Builder::new().name("mirror-reflection-routing".into())
                .spawn(move || {
                    let mut prepared: Option<(u64, Prepared)> = None;
                    while let Ok(request) = rx.recv() {
                        let revision = request.geometry.revision();
                        if prepared.as_ref().is_none_or(|(old,_)|*old != revision) {
                            prepared = Some((revision, Prepared::new(request.geometry.as_ref())));
                        }
                        let snapshot = prepare(&prepared.as_ref().unwrap().1,
                            request.geometry.as_ref(), request.listener, &request.emitters, request.mono);
                        let signature=signature(&request.emitters);
                        if done_tx.send(Completed { revision, signature, snapshot }).is_err() { break; }
                    }
                }).map_err(|error| format!("cannot start reflection routing: {error}"))?;
            self.running = Some(Running { requests: Some(tx), completed: done_rx,
                thread: Some(thread), busy: false });
        }
        let revision = geometry.revision();
        let request_key=request_key(revision,listener,&emitters,mono);
        let signature=signature(&emitters);
        if self.revision != Some(revision) || self.signature != signature {
            self.snapshot = None;
            self.revision = Some(revision);
            self.signature = signature;
            self.next_update = 0.;
        }
        let running = self.running.as_mut().unwrap();
        match running.completed.try_recv() {
            Ok(done) => {
                running.busy = false;
                if done.revision == revision && done.signature == self.signature { self.snapshot = Some(done.snapshot); }
            },
            Err(mpsc::TryRecvError::Empty) => {},
            Err(mpsc::TryRecvError::Disconnected) => return Err("reflection routing worker terminated".into()),
        }
        if !running.busy && self.last_request != Some(request_key)
            && (time >= self.next_update || time < self.next_update - 0.3) {
            running.requests.as_ref().unwrap().try_send(Request { geometry, listener, emitters, mono })
                .map_err(|error|format!("reflection routing queue: {error}"))?;
            running.busy = true;
            self.last_request = Some(request_key);
            self.next_update = time + 0.15;
        }
        // An invalidated source set must clear the callback now rather than
        // letting its old routes feed the replacement source on the same bus.
        Ok(Some(self.snapshot.unwrap_or_default()))
    }
}

fn signature(emitters:&[Emitter])->Vec<(usize,u64)> {
    emitters.iter().map(|emitter|(emitter.bus,emitter.id)).collect()
}
fn request_key(revision:u64,listener:Listener,emitters:&[Emitter],mono:bool)->u64 {
    use std::hash::{Hash,Hasher};
    let mut hash=std::collections::hash_map::DefaultHasher::new();
    revision.hash(&mut hash);mono.hash(&mut hash);
    for value in listener.position {value.to_bits().hash(&mut hash);}
    // Stereo orientation only pans already-computed arrivals at render time;
    // it cannot change their propagation paths. Microphone pickup is directional.
    if mono {for value in listener.forward.into_iter().chain(listener.up) {
        value.to_bits().hash(&mut hash);
    }}
    for emitter in emitters {
        emitter.id.hash(&mut hash);emitter.bus.hash(&mut hash);emitter.gain.to_bits().hash(&mut hash);
        emitter.position.map(f64::to_bits).hash(&mut hash);
        if let Some(cabinet)=&emitter.cabinet {
            cabinet.forward.map(f64::to_bits).hash(&mut hash);cabinet.up.map(f64::to_bits).hash(&mut hash);
            cabinet.off_axis_pressure.map(f32::to_bits).hash(&mut hash);
            cabinet.band_gain.map(f32::to_bits).hash(&mut hash);
            cabinet.horizontal.map(f32::to_bits).hash(&mut hash);cabinet.vertical.map(f32::to_bits).hash(&mut hash);
        }
    }
    hash.finish()
}

#[cfg(test)] mod tests {
    use super::*;
    use super::super::{geometry::Snapshot as GeometrySnapshot, reflections};
    fn wall() -> GeometrySnapshot {
        GeometrySnapshot::parse(&serde_json::json!({"revision":1,"origin":[0,0,0],
            "solids":[],"triangles":[[[0,-20,-20],[0,20,-20],[0,20,20]],
            [[0,-20,-20],[0,20,20],[0,-20,20]]],"triangle_materials":["stone","stone"]})).unwrap()
    }
    #[test]
    fn cabinet_and_stone_echo_lose_treble_over_their_own_flight_distances() {
        use super::super::{line_array, reflection_dsp};
        let mut direct = line_array::Mixer::new(48000).unwrap();
        let mut wet = reflection_dsp::Mixer::new(48000, 1).unwrap();
        let geometry = wall();
        let prepared = Prepared::new(&geometry);
        let mut render = |distance: f64, hz: f64, mono: bool| {
            // Source and echo receiver coincide. Only the round trip to the
            // wall is long. The direct receiver is a full path length away.
            let c = Cabinet { id: 1, bus: 0, position: [distance/2.,0.,0.],
                forward: [-1.,0.,0.], up: [0.,1.,0.], horizontal: [90.;3],
                vertical: [30.;3], off_axis_pressure: [0.;3], band_gain: [1.;3], gain: 1. };
            let ear = Listener { position: c.position, forward: c.forward, up: c.up };
            let echo = prepare(&prepared, &geometry, ear, &[Emitter::cabinet(&c)], mono);
            assert_eq!(echo.routes[0].count, 1);
            assert!((echo.routes[0].taps[0].delay_seconds * 343. - distance as f32).abs() < 0.001);
            let mut routes = line_array::Routes::default();
            routes.count = 1;
            let receiver = [-distance/2.,0.,0.];
            routes.voices[0] = if mono {
                c.microphone(receiver, [1.,0.,0.], [1.;3])
            } else {
                c.route(receiver, [0.,0.,1.], [1.;3])
            };
            direct.reset();
            direct.set_routes(routes);
            wet.reset();
            let start = (distance * 48000. / 343.).round() as usize + 12000;
            let mut power = [0_f64; 2];
            for i in 0..start+6144 {
                let tone = (std::f64::consts::TAU * hz * i as f64 / 48000.).sin() as f32;
                let dry = direct.frame([tone,0.,0.,0.]);
                let bounce = wet.frame(&[tone], &echo.routes, echo.right, mono);
                if i >= start {
                    for (p, [l,r]) in power.iter_mut().zip([dry,bounce]) {
                        *p += f64::from(l*l + r*r);
                    }
                }
            }
            power
        };
        for mono in [false,true] {
            // 20 dB from pressure spreading, plus 308.7 m of air.
            for (hz, expected) in [(375.,20.65), (6000.,39.08), (8000.,52.50)] {
                let near = render(34.3,hz,mono);
                let far = render(343.,hz,mono);
                for channel in 0..2 {
                    let loss = 10. * (near[channel]/far[channel]).log10();
                    assert!((loss-expected).abs() < 1.4, "mono={mono}, path {channel}, {hz} Hz: {loss} dB");
                }
            }
        }
    }
    #[test] fn cabinet_departure_and_microphone_arrival_use_the_reflected_path() {
        let wall=wall();let prepared=Prepared::new(&wall);
        let listener=Listener{position:[2.,0.,0.],forward:[-1.,0.,0.],up:[0.,1.,0.]};
        let cabinet=Cabinet{id:1,bus:0,position:[3.,0.,0.],forward:[-1.,0.,0.],up:[0.,1.,0.],
            horizontal:[30.;3],vertical:[30.;3],off_axis_pressure:[0.;3],band_gain:[1.;3],gain:1.};
        let front=prepare(&prepared,&wall,listener,&[Emitter::cabinet(&cabinet)],true);
        assert_eq!(front.routes[0].count,1);
        assert!((front.routes[0].taps[0].delay_seconds-5./343.).abs()<1e-6);
        let away=Cabinet{forward:[1.,0.,0.],..cabinet};
        let back=prepare(&prepared,&wall,listener,&[Emitter::cabinet(&away)],true);
        assert!(back.routes[0].taps[0].bands[1]<front.routes[0].taps[0].bands[1]*0.001);
        let mic_back=prepare(&prepared,&wall,Listener{forward:[1.,0.,0.],..listener},
            &[Emitter::omni([3.,0.,0.],0,1.)],true);
        assert_eq!(mic_back.routes[0].taps[0].bands,[0.;3]);
    }
    #[test] fn same_bus_keeps_distinct_physical_speaker_arrival_times() {
        let wall=wall();let prepared=reflections::Prepared::new(&wall);
        let listener=Listener{position:[2.,0.,0.],forward:[-1.,0.,0.],up:[0.,1.,0.]};
        let result=prepare(&prepared,&wall,listener,&[Emitter::omni([3.,0.,0.],0,1.),
            Emitter::omni([7.,0.,0.],0,1.)],false);
        assert_eq!(result.routes[0].count,2);
        assert!(result.routes[0].taps[1].delay_seconds>result.routes[0].taps[0].delay_seconds);
    }
    #[test] fn authored_theatre_routes_valid_material_reflections_for_its_physical_rig() {
        let venue=crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let prepared=Prepared::new(&venue);
        let emitters=venue.speakers.iter().enumerate().map(|(id,speaker)| {
            let cabinet=Cabinet {id:id as u64,bus:speaker.bus as usize,
                position:speaker.acoustic_position(),forward:speaker.forward(),up:[0.,1.,0.],
                horizontal:speaker.horizontal.map(|v|v as f32),vertical:speaker.vertical.map(|v|v as f32),
                off_axis_pressure:speaker.off_axis_pressure.map(|v|v as f32),band_gain:speaker.bands.map(|v|v as f32),gain:speaker.gain as f32};
            Emitter::cabinet(&cabinet)
        }).collect::<Vec<_>>();
        let listener=Listener{position:[0.,2.,-10.],forward:[0.,0.,1.],up:[0.,1.,0.]};
        let start=std::time::Instant::now();
        let result=prepare(&prepared,&venue,listener,&emitters,false);
        assert!(result.routes.iter().all(super::super::reflection_dsp::valid));
        let count:usize=result.routes.iter().map(|route|route.count).sum();
        assert!(count>0,"authored theatre must provide audible reflected paths");
        eprintln!("authored theatre: {count} selected material arrivals from {} cabinets in {:?}",emitters.len(),start.elapsed());

        // The front fills are hidden by the stage lip and wing here. Nearby
        // trim used to evict every room surface that could reach this point.
        let wing = Listener {position:[-19.,4.,25.], ..listener};
        let fills: Vec<_> = emitters.into_iter().filter(|e| e.bus == 2).collect();
        assert_eq!(fills.len(), 4);
        assert!(fills.iter().all(|e| !venue.visible(e.position, wing.position, 180.)));
        let wet = prepare(&prepared, &venue, wing, &fills, false);
        let route = &wet.routes[2];
        assert!(route.count > 0 && route.taps[..route.count].iter().any(|tap| energy(tap) > 0.));
        assert!(super::super::reflection_dsp::valid(route));
    }
    #[test] fn continuous_surface_worker_geometry_accepts_the_same_authored_theatre() {
        let venue=crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        // A high-altitude placement isolates the real continuous terrain query
        // cost without putting this local fixture inside unexcavated earth.
        let origin=[0.,crate::terrain::RADIUS+10_000.,0.];
        let geometry=crate::terrain::material_geometry::Surface::parse(&serde_json::json!({
            "revision":1,"origin":origin,"terrain":{"edits":[]},"underground":null,
            "triangles":[],"solids":[],"tetrahedra":[],"wood":[],
            "venue":venue.geometry_snapshot(origin)})).unwrap();
        let prepared=Prepared::new(&geometry);
        let emitters=venue.speakers.iter().enumerate().map(|(id,speaker)| {
            let cabinet=Cabinet {id:id as u64,bus:speaker.bus as usize,
                position:super::super::add(origin,speaker.acoustic_position()),forward:speaker.forward(),up:[0.,1.,0.],
                horizontal:speaker.horizontal.map(|v|v as f32),vertical:speaker.vertical.map(|v|v as f32),
                off_axis_pressure:speaker.off_axis_pressure.map(|v|v as f32),band_gain:speaker.bands.map(|v|v as f32),gain:speaker.gain as f32};
            Emitter::cabinet(&cabinet)
        }).collect::<Vec<_>>();
        let listener=Listener{position:super::super::add(origin,[0.,2.,-10.]),
            forward:[0.,0.,1.],up:[0.,1.,0.]};
        let start=std::time::Instant::now();
        let result=prepare(&prepared,&geometry,listener,&emitters,false);
        let elapsed=start.elapsed();
        assert!(result.routes.iter().all(super::super::reflection_dsp::valid));
        assert!(result.routes.iter().map(|route|route.count).sum::<usize>()>0);
        eprintln!("continuous surface theatre routing {} emitters: {elapsed:?}",emitters.len());
    }
}

/// Repeatable fixed-input level check using real theatre geometry, all four
/// front fills, three simultaneous tones, and the playback mixers. No device.
#[cfg(test)]
#[test]
#[ignore = "offline theatre response measurement"]
fn theatre_cabinet_walk() {
    use super::{add, line_array, reflection_dsp};
    let venue = crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let state = crate::base_system::layer_two::theatre_system::State {
        venue: Some(Arc::new(venue)),
        ..Default::default()
    };
    let venue = state.venue.as_deref().unwrap();
    let cabinets: Vec<_> = state.cabinets().into_iter().filter(|c| c.bus == 2).collect();
    let sources: Vec<_> = cabinets.iter().map(Emitter::cabinet).collect();
    let room = Prepared::new(venue);
    let p = cabinets[0].position;
    for (name, pos) in [
        ("front", add(p, [0., 0., -2.])),
        ("above", add(p, [0., 2., 0.])),
        ("rear", add(p, [0., 0., 2.])),
        ("wing", [-19., 4., 25.]),
        ("aisle", [0., 2., -8.]),
    ] {
        let listener = Listener {
            position: pos,
            forward: [0., 0., 1.],
            up: [0., 1., 0.],
        };
        let wet = prepare(&room, venue, listener, &sources, false);
        let routes = line_array::settled_routes(venue, listener, &cabinets, false);
        let mut dry = line_array::Mixer::new(48000).unwrap();
        dry.set_routes(routes);
        let mut echo = reflection_dsp::Mixer::new(48000, 1).unwrap();
        let mut power = [0f64; 3];
        for n in 0..48000 {
            let x = [180., 700., 4000.]
                .map(|f| (std::f64::consts::TAU * f * n as f64 / 48000.).sin() as f32)
                .iter()
                .sum::<f32>()
                * 0.1;
            let a = dry.frame([0., 0., x, 0.]);
            let b = echo.frame(&[x], &wet.routes[2..3], wet.right, false);
            if n >= 24000 {
                for ear in 0..2 {
                    for (sum, y) in power.iter_mut().zip([a[ear], b[ear], a[ear] + b[ear]]) {
                        *sum += (y as f64).powi(2);
                    }
                }
            }
        }
        let db = power.map(|v| 10. * (v / 48000.).max(1e-24).log10());
        eprintln!(
            "PA {name} transmitted/echo/total dBFS {db:.2?}, taps {}, first bands {:?}",
            wet.routes[2].count, routes.voices[0].bands
        );
        assert!(power.iter().all(|v| v.is_finite() && *v > 0.));
        if matches!(name, "above" | "rear") {
            assert!(routes.voices[0].bands.iter().all(|v| *v > 0.));
        }
    }
}
