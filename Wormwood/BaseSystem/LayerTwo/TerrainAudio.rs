//! RayTracedAudioSystem adapter for accepted continuous terrain snapshots.
use super::ray_traced_audio_system::{State, listener};
use crate::audio::{acoustic::Source, geometry::Geometry, vector};
use serde_json::Value;
// Per receiver, on the acoustic control/worker side, never the audio callback.
#[derive(Default)]
pub(crate) struct WindCover {
    height: f64,
    last_time: Option<f64>,
    next_probe: f64,
    target: f64,
    opening: crate::audio::V,
    openness: f64,
    offset: crate::audio::V,
}
impl WindCover {
    fn position(&mut self, geometry: &impl Geometry, position: crate::audio::V, up: crate::audio::V, time: f64) -> crate::audio::V {
        use crate::audio::{add, mul, unit, cross, length};
        let up = unit(up);
        let dt = self.last_time.map_or(0., |t| (time-t).clamp(0., 0.25));
        if self.last_time.is_none() || time >= self.next_probe {
            // Look down from outside rather than stopping at the first ceiling:
            // this clears thick roofs, multiple storeys and underground cover.
            let top = add(position, mul(up, 128.));
            self.target = geometry.trace(top, mul(up, -1.), 127.95)
                .map_or(2., |hit| (128.-hit.distance+1.).max(2.));
            // Direct escape probes sample solid angle, not reflected rays that
            // can eventually escape a remote corridor. Use the receiver's local up.
            let right = unit(cross(up, if up[0].abs()<0.8 {[1.,0.,0.]}else{[0.,0.,1.]}));
            let forward = cross(right, up);
            let mut sum=[0.;3]; let mut escaped=0.;
            if self.target>2. {
                for i in 0..96 {
                    let y=(i as f64+0.5)/96.;
                    let a=i as f64*2.399963229728653;
                    let r=(1.-y*y).sqrt();
                    let direction=add(mul(up,y),add(mul(right,r*a.cos()),mul(forward,r*a.sin())));
                    if geometry.trace(position,direction,64.).is_none()
                        && geometry.trace(add(position,mul(direction,64.)),up,128.).is_none() {
                        escaped+=1.; sum=add(sum,direction);
                    }
                }
            }
            self.openness=(escaped/12_f64).clamp(0.,1.);
            self.opening=if length(sum)>0.001 {unit(sum)}else{up};
            self.next_probe = time + 0.2;
        }
        // One continuous pose smoother handles both sides of an opening;
        // a roof-edge hold would lift the source again just after leaving a door.
        self.height = self.target.max(2.);
        self.last_time = Some(time);
        let outside=mul(up,self.height);
        let doorway=mul(self.opening,2.);
        let target=add(mul(outside,1.-self.openness),mul(doorway,self.openness));
        if dt==0. {self.offset=target;}else{
            self.offset=add(self.offset,mul(crate::audio::sub(target,self.offset),1.-(-dt/0.35).exp()));
        }
        add(position,self.offset)
    }
}
pub(crate) fn advance(state: &mut State, input: &Value) -> Result<Value, String> {
    advance_parts(state, &input["geometry"], &input["listener"], &input["sources"], input["time"].as_f64().ok_or("audio time required")?)
}
pub(crate) fn advance_parts(state: &mut State, geometry_input: &Value, listener_input: &Value, sources_input: &Value, time: f64) -> Result<Value, String> {
    advance_rig(state, geometry_input, listener_input, sources_input, time, &[])
}

pub(crate) fn advance_rig(
    state: &mut State, geometry_input: &Value, listener_input: &Value,
    sources_input: &Value, time: f64, cabinets: &[crate::audio::line_array::Cabinet],
) -> Result<Value, String> {
    let revision = geometry_input["revision"]
        .as_u64()
        .ok_or("geometry revision required")?;
    // Freeze accepted geometry through one multi-frame ray batch. Moving
    // fragments and wind must not invalidate the batch before it can publish.
    if state.terrain_geometry.is_none()
        || (!state.engine.batch_active()
            && state
                .terrain_geometry
                .as_ref()
                .is_none_or(|g| g.revision() != revision))
    {
        state.terrain_geometry = Some(std::sync::Arc::new(crate::terrain::material_geometry::Surface::parse(
            geometry_input,
        )?));
    }
    let geometry = state
        .terrain_geometry
        .as_deref()
        .ok_or("terrain geometry missing")?;
    let rows = sources_input
        .as_array()
        .filter(|rows| rows.len() <= 17)
        .ok_or("bounded acoustic sources required")?;
    let receiver = listener(listener_input)?;
    let mut sources = Vec::with_capacity(rows.len());
    for row in rows {
        sources.push(Source {
            id: row["id"].as_u64().ok_or("source id required")?,
            channel: row["channel"]
                .as_u64()
                .filter(|n| *n < 17)
                .ok_or("source channel required")? as usize,
            position: if row["outdoor_wind"] == true {
                state.wind_cover.position(geometry, receiver.position, receiver.up, time)
            } else { vector(&row["position"])? },
        });
    }
    // Keep the full reflection batch, spreading its terrain queries across frames.
    state.engine.advance_with_cabinets(
        geometry,
        receiver,
        &sources,
        cabinets,
        time,
        1.,
        2,
    )?;
    Ok(state.snapshot())
}

// A single in-flight job. The game never waits on an acoustic query and the
// worker never owns a Host, graphics object, native callback or mutable world.
use std::sync::{Arc,mpsc};
struct Request { geometry:Arc<Value>,listener:Value,sources:Value,time:f64,cabinets:Vec<crate::audio::line_array::Cabinet>,radiators:Option<[crate::audio::V;2]>,mono:bool,retired:Option<Arc<Value>> }
struct Completed {
    snapshot:Value,
    geometry:Arc<crate::terrain::material_geometry::Surface>,
    responses:std::collections::BTreeMap<u64,crate::audio::acoustic::Response>,
    segments:Vec<crate::audio::acoustic::Segment>,
    version:u64,escape:Option<f64>,rig:Vec<crate::audio::acoustic::CabinetResponse>,plate:crate::audio::line_array::Routes,
}
pub(crate) struct Worker {
    requests:Option<mpsc::SyncSender<Request>>,
    completed:mpsc::Receiver<Result<Completed,String>>,
    thread:Option<std::thread::JoinHandle<()>>,
    busy:bool,
    geometry:Option<Arc<Value>>,
    snapshot:Value,
}
impl Worker {
    fn start()->Result<Self,String> {
        let(tx,rx)=mpsc::sync_channel::<Request>(1);
        let(done_tx,done_rx)=mpsc::sync_channel(1);
        let thread=std::thread::Builder::new().name("mirror-terrain-acoustics".into()).spawn(move|| {
            let mut state=State::default();
            let mut plate=crate::audio::acoustic::State::default();
            while let Ok(request)=rx.recv() {
                let _scope=crate::host::performance_telemetry::Scope::new(crate::host::performance_telemetry::Category::Audio);
                let result=advance_rig(&mut state,&request.geometry,&request.listener,&request.sources,request.time,&request.cabinets)
                    .and_then(|snapshot|{
                        let geometry=state.terrain_geometry.as_ref().ok_or("acoustic geometry missing")?;
                        let rig=state.engine.rig.clone();
                        let plate_routes=if let Some(radiators)=request.radiators {
                            crate::audio::plate_room::routes(&mut plate,geometry.as_ref(),listener(&request.listener)?,radiators,request.time,request.mono)?
                        }else{crate::audio::line_array::Routes::default()};
                        Ok(Completed{plate:plate_routes,snapshot,rig,geometry:state.terrain_geometry.as_ref().ok_or("acoustic geometry missing")?.clone(),
                        responses:state.engine.responses.clone(),segments:state.engine.debug.clone(),version:state.engine.version,escape:state.engine.escape})});
                if done_tx.send(result).is_err(){break;}
            }
        }).map_err(|e|format!("cannot start terrain acoustics: {e}"))?;
        Ok(Self{requests:Some(tx),completed:done_rx,thread:Some(thread),busy:false,geometry:None,
            snapshot:serde_json::json!({"version":0,"batch_active":false,"escape":null,"sources":[],"segments":[]})})
    }
}
impl Drop for Worker {
    fn drop(&mut self){
        self.requests.take();
        // With at most one outstanding job there is space for its one reply;
        // no result-send deadlock during close. Joining never happens in Frame.
        if let Some(thread)=self.thread.take(){let _=thread.join();}
    }
}
pub(crate) fn advance_async(state:&mut State,geometry:&Arc<Value>,listener:&Value,sources:&Value,time:f64,cabinets:&[crate::audio::line_array::Cabinet],radiators:Option<[crate::audio::V;2]>,mono:bool)->Result<Value,String> {
    if state.terrain_worker.is_none(){state.terrain_worker=Some(Worker::start()?);}
    let worker=state.terrain_worker.as_mut().unwrap();
    match worker.completed.try_recv(){
        Ok(result)=>{
            worker.busy=false;
            let result=result?;
            worker.snapshot=result.snapshot;
            state.terrain_geometry=Some(result.geometry);
            state.engine.rig=result.rig;
            state.terrain_plate=result.plate;
            state.engine.responses=result.responses;state.engine.debug=result.segments;
            state.engine.version=result.version;state.engine.escape=result.escape;
        },
        Err(mpsc::TryRecvError::Empty)=>{},
        Err(mpsc::TryRecvError::Disconnected)=>return Err("terrain acoustic worker terminated".into()),
    }
    if !worker.busy {
        let revision=geometry["revision"].as_u64().ok_or("geometry revision required")?;
        let retired=if worker.geometry.as_ref().is_none_or(|g|g["revision"].as_u64()!=Some(revision)) {
            worker.geometry.replace(geometry.clone())
        }else{None};
        worker.requests.as_ref().ok_or("terrain acoustic worker closed")?.try_send(Request{
            geometry:worker.geometry.as_ref().unwrap().clone(),listener:listener.clone(),sources:sources.clone(),time,
            cabinets:cabinets.to_vec(),radiators,mono,retired
        }).map_err(|e|format!("terrain acoustic queue: {e}"))?;
        worker.busy=true;
    }
    Ok(worker.snapshot.clone())
}

#[cfg(test)]mod worker_tests {
 use super::*;
 fn geometry()->Value {serde_json::json!({"revision":1,"origin":[0.,crate::terrain::RADIUS,0.],"terrain":{"edits":[]},"underground":null,"triangles":[],"solids":[],"tetrahedra":[],"wood":[],"venue":null})}
 #[test]fn off_thread_acoustics_matches_the_same_synchronous_batch_step(){
  let geometry=Arc::new(geometry());
  let listener=serde_json::json!({"position":[0.,crate::terrain::RADIUS+10.,0.],"forward":[0.,0.,1.],"up":[0.,1.,0.]});
  let sources=serde_json::json!([{"id":1,"channel":0,"position":[2.,crate::terrain::RADIUS+10.,0.]}]);
  let expected=advance_parts(&mut State::default(),&geometry,&listener,&sources,0.).unwrap();
  let worker=Worker::start().unwrap();
  worker.requests.as_ref().unwrap().send(Request{geometry,listener,sources,time:0.,cabinets:vec![],radiators:None,mono:false,retired:None}).unwrap();
  let got=worker.completed.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();
  assert_eq!(got.snapshot,expected);assert_eq!(got.geometry.revision(),1);
 }
 #[test]fn worker_and_sync_use_the_same_listener_transmission(){
  let mut scene=geometry();
  let position=[0.,crate::terrain::RADIUS+10_000.,0.];
  scene["origin"]=serde_json::json!(position);
  scene["venue"]=serde_json::json!({"revision":1,"origin":position,"triangles":[],
    "solids":[{"min":[0.8,-0.6,-0.3],"max":[1.2,0.6,0.3]}]});
  let input=Arc::new(scene);
  let cabinet=crate::audio::line_array::Cabinet{id:1,bus:0,position:[2.,position[1],0.],forward:[-1.,0.,0.],up:[0.,1.,0.],horizontal:[90.;3],vertical:[60.;3],off_axis_pressure:[0.;3],band_gain:[1.;3],gain:1.};
  let surface=crate::terrain::material_geometry::Surface::parse(&input).unwrap();
  assert!(!surface.visible(position,cabinet.position,64.));
  let mut sync=State::default();
  advance_rig(&mut sync,&input,&serde_json::json!({"position":position,"forward":[0.,0.,1.],"up":[0.,1.,0.]}),
              &serde_json::json!([]),0.,std::slice::from_ref(&cabinet)).unwrap();
  let expected=sync.engine.rig[0];
  assert!(expected.obstruction.is_some() && expected.pre_falloff.iter().all(|&level| level > 0. && level < 1.));
  let worker=Worker::start().unwrap();
  worker.requests.as_ref().unwrap().send(Request{geometry:input,listener:serde_json::json!({"position":position,"forward":[0.,0.,1.],"up":[0.,1.,0.]}),sources:serde_json::json!([]),time:0.,cabinets:vec![cabinet],radiators:None,mono:false,retired:None}).unwrap();
  let got=worker.completed.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();
  assert_eq!(got.rig,vec![expected]);
 }
 #[test]fn worker_plate_routes_match_direct_solver(){
  let input=Arc::new(geometry());let position=[0.,crate::terrain::RADIUS+10.,0.];
  let receiver=crate::audio::acoustic::Listener{position,forward:[0.,0.,1.],up:[0.,1.,0.]};
  let radiators=[[0.,crate::terrain::RADIUS+10.,3.],[0.2,crate::terrain::RADIUS+10.,3.]];
  let surface=crate::terrain::material_geometry::Surface::parse(&input).unwrap();
  let expected=crate::audio::plate_room::routes(&mut crate::audio::acoustic::State::default(),&surface,receiver,radiators,0.,true).unwrap();
  let worker=Worker::start().unwrap();
  worker.requests.as_ref().unwrap().send(Request{geometry:input,listener:serde_json::json!({"position":position,"forward":receiver.forward,"up":receiver.up}),sources:serde_json::json!([]),time:0.,cabinets:vec![],radiators:Some(radiators),mono:true,retired:None}).unwrap();
  let got=worker.completed.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
  assert!(crate::audio::plate_room::valid(&got.plate));assert_eq!(got.plate.count,expected.count);
  for (a,b) in got.plate.voices.iter().zip(expected.voices.iter()){assert_eq!(a.bands,b.bands);assert_eq!(a.delay,b.delay);assert_eq!(a.left,b.left);assert_eq!(a.right,b.right);}
 }
 #[test]fn worker_reports_bad_geometry_and_joins_with_a_pending_reply(){
  let worker=Worker::start().unwrap();
  worker.requests.as_ref().unwrap().send(Request{geometry:Arc::new(Value::Null),listener:Value::Null,sources:Value::Null,time:0.,cabinets:vec![],radiators:None,mono:false,retired:None}).unwrap();
  assert!(worker.completed.recv_timeout(std::time::Duration::from_secs(5)).unwrap().is_err());
  worker.requests.as_ref().unwrap().send(Request{geometry:Arc::new(Value::Null),listener:Value::Null,sources:Value::Null,time:0.,cabinets:vec![],radiators:None,mono:false,retired:None}).unwrap();
  drop(worker);
 }
}

#[cfg(test)]
mod wind_cover_tests {
    use super::*;
    use crate::audio::{V, geometry::{Hit, Snapshot}};
    use serde_json::json;
    fn roofs() -> Snapshot {
        Snapshot::parse(&json!({"revision":1,"origin":[0.,0.,0.],"triangles":[],
            "solids":[{"min":[-100.,3.,-100.],"max":[100.,4.,100.]},
                      {"min":[-100.,8.,-100.],"max":[100.,10.,100.]}]})).unwrap()
    }
    #[test]
    fn wind_clears_highest_roof_and_eases_back_outdoors() {
        let geometry=roofs(); let mut cover=WindCover::default();
        let up=[0.,1.,0.];
        assert_eq!(cover.position(&geometry,[0.,0.,0.],up,0.),[0.,11.,0.]);
        let edge=cover.position(&geometry,[200.,0.,0.],up,0.2);
        assert!(edge[1]>2. && edge[1]<11.);
        let falling=cover.position(&geometry,[200.,0.,0.],up,0.8);
        assert!(falling[1]>2. && falling[1]<11.);
        for n in 1..80 {cover.position(&geometry,[200.,0.,0.],up,0.8+n as f64*0.1);}
        assert!((cover.offset[1]-2.).abs()<1e-6);
    }
    #[test]
    fn underground_and_microphone_have_independent_cover() {
        let geometry=roofs(); let up=[0.,1.,0.];
        let mut player=WindCover::default(); let mut microphone=WindCover::default();
        assert_eq!(player.position(&geometry,[0.,-20.,0.],up,0.),[0.,11.,0.]);
        assert_eq!(microphone.position(&geometry,[200.,0.,0.],up,0.),[200.,2.,0.]);
    }
    fn room(open:bool)->Snapshot {
        let mut solids=vec![
            json!({"min":[-100.,5.,-8.],"max":[0.,6.,8.]}),
            json!({"min":[-100.,-1.,-8.],"max":[0.,0.,8.]}),
            json!({"min":[-101.,0.,-8.],"max":[-100.,6.,8.]}),
            json!({"min":[-100.,0.,-9.],"max":[0.,6.,-8.]}),
            json!({"min":[-100.,0.,8.],"max":[0.,6.,9.]}),
            json!({"min":[0.,0.,-8.],"max":[0.2,6.,-1.]}),
            json!({"min":[0.,0.,1.],"max":[0.2,6.,8.]}),
            json!({"min":[0.,3.,-1.],"max":[0.2,6.,1.]})];
        if !open {solids.push(json!({"min":[0.,0.,-1.],"max":[0.2,3.,1.]}));}
        Snapshot::parse(&json!({"revision":1,"origin":[0.,0.,0.],"triangles":[],"solids":solids})).unwrap()
    }
    #[test]
    fn open_door_draws_wind_down_toward_outside_but_closed_door_and_deep_room_do_not() {
        let up=[0.,1.,0.];let near=[-0.4,1.6,0.];
        let mut door=WindCover::default();let a=door.position(&room(true),near,up,0.);
        let mut closed=WindCover::default();let b=closed.position(&room(false),near,up,0.);
        assert!(a[0]>near[0]+0.2 && a[1]<b[1]-0.5,"{a:?} {b:?}");
        assert_eq!(closed.openness,0.);assert!(b[1]>=7.-1e-6);
        let mut deep=WindCover::default();deep.position(&room(true),[-80.,1.6,0.],up,0.);
        assert_eq!(deep.openness,0.);
    }
    #[test]
    fn closing_door_eases_pose_without_an_instant_threshold_jump() {
        let mut cover=WindCover::default();let p=[-0.4,1.6,0.];let up=[0.,1.,0.];
        let a=cover.position(&room(true),p,up,0.);
        let b=cover.position(&room(false),p,up,0.2);
        assert!(b[1]>a[1] && b[1]<7.);
        for n in 1..60 {cover.position(&room(false),p,up,0.2+n as f64*0.1);}
        assert!((cover.offset[1]-5.4).abs()<1e-5);
    }
    #[test]
    fn wind_uses_local_up_and_bounded_probes() {
        struct Ceiling;
        impl Geometry for Ceiling {
            fn revision(&self)->u64 {0}
            fn trace(&self,o:V,d:V,limit:f64)->Option<Hit> {
                if limit==64. {return Some(Hit{position:crate::audio::add(o,crate::audio::mul(d,1.)),normal:crate::audio::mul(d,-1.),distance:1.});}
                assert_eq!(o,[128.,0.,0.]); assert_eq!(d,[-1.,0.,0.]); assert!(limit<128.);
                Some(Hit{position:[10.,0.,0.],normal:[1.,0.,0.],distance:118.})
            }
            fn wall_distance(&self,_:V,_:V,_:f64)->f64 {0.}
        }
        assert_eq!(WindCover::default().position(&Ceiling,[0.;3],[1.,0.,0.],0.),[11.,0.,0.]);
    }
}

#[cfg(test)]
#[test]
#[ignore = "timing diagnostic for the acoustic worker, no device"]
fn cabinet_listener_workload() {
    for origin in [[0., crate::terrain::RADIUS + 10_000., 0.], crate::theatre::foundation_origin()] {
        eprintln!("theatre height {:.2} m", origin[1] - crate::terrain::RADIUS);
        measure_rig(origin);
    }
}

#[cfg(test)]
fn measure_rig(origin: crate::audio::V) {
    use crate::audio::{acoustic::Listener, add};
    let venue = crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let surface = crate::terrain::material_geometry::Surface::parse(&serde_json::json!({
        "revision":1,"origin":origin,"terrain":{"edits":[]},"underground":null,
        "triangles":[],"solids":[],"tetrahedra":[],"wood":[],"venue":venue.geometry_snapshot(origin)
    })).unwrap();
    let rig = super::theatre_system::State {venue:Some(Arc::new(venue)), origin,..Default::default()}.cabinets();
    assert_eq!(rig.len(),24);
    let _ = crate::terrain::height([0.,1.,0.]);
    for (name, start, step) in [
        ("aisle", [0., 2., -8.], 0.04),
        ("wing", [-19., 4., 25.], 0.04),
        ("still", [-19., 4., 25.], 0.),
        ("outside", [0., 1.6, -180.], 0.04),
        ("distant", [0., 1.6, -800.], 0.04),
        ("remote", [0., 1.6, -2000.], 0.04),
    ] {
        let mut times = Vec::new();
        let mut engine = crate::audio::acoustic::State::default();
        let sources = [Source {id:1,position:add(origin,[0.,3.,0.]),channel:0}];
        for i in 0..120 {
            let position = add(origin, add(start,[i as f64*step,0.,0.]));
            let listener = Listener {position,forward:[0.,0.,1.],up:[0.,1.,0.]};
            let clock=std::time::Instant::now();
            engine.advance_with_cabinets(&surface,listener,&sources,&rig,i as f64/60.,1.,2).unwrap();
            std::hint::black_box(&engine.rig);
            times.push(clock.elapsed().as_secs_f64()*1000.);
        }
        times.sort_by(f64::total_cmp);
        eprintln!("PA worker {name} ms mean {:.3} p50 {:.3} p95 {:.3} max {:.3}",times.iter().sum::<f64>()/120.,times[60],times[113],times[119]);
    }
}


#[cfg(test)]
#[test]
fn theatre_entry_and_sealed_entry_use_the_same_rig_and_listener() {
    use crate::audio::{acoustic::{Listener, RAYS, State as ListenerState}, add};
    let venue = crate::theatre::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    let origin = crate::theatre::foundation_origin();
    let rig = super::theatre_system::State { venue:Some(Arc::new(venue)), origin,..Default::default() };
    let mut scene = serde_json::json!({
        "revision":1,"origin":origin,"terrain":{"edits":[]},"underground":null,
        "triangles":[],"solids":[],"tetrahedra":[],"wood":[],
        "venue":rig.venue.as_ref().unwrap().geometry_snapshot(origin)
    });
    let cabinets = rig.cabinets();
    let listener = Listener {position:add(origin,[0.,1.6,-183.]),forward:[0.,0.,1.],up:[0.,1.,0.]};
    let measure = |scene:&Value| {
        let geometry=crate::terrain::material_geometry::Surface::parse(scene).unwrap();
        let mut state=ListenerState::default();
        for _ in 0..7 {
            state.advance_with_cabinets(&geometry,listener,&[],&cabinets,0.,1.,RAYS).unwrap();
            if !state.batch_active() { break; }
        }
        assert!(!state.batch_active());
        assert_eq!(state.rig.len(),24);
        let mut mean=[0f32;3];
        for response in &state.rig {
            for (m,g) in mean.iter_mut().zip(response.pre_falloff) { *m += g / 24.; }
        }
        mean
    };
    let open=measure(&scene);
    // Leave both opening hints in place. A sealed aperture must fail the
    // clear-leg checks even if the original architecture still lists it.
    scene["venue"]["solids"].as_array_mut().unwrap().push(serde_json::json!({
        "min":[-5.5,-0.1,-76.6],"max":[5.5,6.1,-75.4],"material":"stone"
    }));
    scene["revision"]=serde_json::json!(2);
    let closed=measure(&scene);
    eprintln!("theatre exterior mean transmission (low/mid/high) open {open:?}, sealed {closed:?}");
    assert!(open[1] > 0. && open[1] > 2.*closed[1]);
    assert!(closed[0] > closed[1] && closed[1] > closed[2]);
}
