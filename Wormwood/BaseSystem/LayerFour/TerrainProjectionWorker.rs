//! Persistent CPU terrain preparation. Exactly one submitted job is joined in
//! the same View; no stale camera, dropped scene, quality or geometry change.
use serde_json::Value;
use std::sync::{Arc, mpsc};
struct Input {
    view: Value,
    surface: Value,
    material: Option<Arc<Vec<[f64; 6]>>>,
    canopy: Option<Arc<crate::vegetation::canopy::Canopy>>,
    plants: Option<crate::vegetation::State>,
    recycle: Vec<[f32; 24]>,
}
type Output = (Vec<[f32; 24]>, Option<crate::vegetation::packet::ValidatedPacket>);

fn prepare(input: Input) -> Result<Output, String> {
    super::environment_geometry::recycle_projection_output(input.recycle);
    let mut vegetation = None;
    let terrain = super::environment_geometry::planet_during_projection(
        &input.view, &input.surface, input.material.as_deref().map(Vec::as_slice), input.canopy,
        || vegetation = Some(super::vegetation_packet(&input.view, &input.surface, input.plants.as_ref())),
    )?;
    // Propagate vegetation errors only after draining all terrain spans. A
    // failed view must never leave an old response for the next camera.
    Ok((terrain, vegetation.ok_or("terrain projection missed vegetation")??))
}

struct Worker {
    input: Option<mpsc::SyncSender<Input>>,
    output: mpsc::Receiver<Result<Output, String>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    fn start() -> Result<Self, String> {
        let (tx, rx) = mpsc::sync_channel::<Input>(1);
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        let join_first_view = super::environment_geometry::transfer_first_view();
        let thread = std::thread::Builder::new()
            .name("mirror-terrain-scene".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let _workers = super::ThreadWorkerScope;
                join_first_view();
                while let Ok(input) = rx.recv() {
                    let _scope = crate::host::performance_telemetry::Scope::new(
                        crate::host::performance_telemetry::Category::GameGraphics,
                    );
                    let result = prepare(input);
                    if done_tx.send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("terrain scene worker: {e}"))?;
        Ok(Self {
            input: Some(tx),
            output: done_rx,
            thread: Some(thread),
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.input.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
thread_local! {static WORKER:std::cell::RefCell<Option<Worker>>=const{std::cell::RefCell::new(None)};}
pub(super) fn enabled() -> bool {
    crate::platform_profile::CURRENT.scene_workers()
        && !cfg!(test)
        && std::env::var("WORMWOOD_GAME_TERRAIN_SYNC").as_deref() != Ok("1")
}
pub(super) fn begin(
    view: Value,
    surface: Value,
    material: Option<Arc<Vec<[f64; 6]>>>,
    canopy: Option<Arc<crate::vegetation::canopy::Canopy>>,
    plants: Option<crate::vegetation::State>,
    recycle: Vec<[f32; 24]>,
) -> Result<Job, String> {
    WORKER.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(Worker::start()?);
        }
        slot.as_ref()
            .unwrap()
            .input
            .as_ref()
            .unwrap()
            .send(Input {
                view,
                surface,
                material,
                canopy,
                plants,
                recycle,
            })
            .map_err(|_| "terrain scene worker terminated".to_owned())?;
        Ok(Job { pending: true })
    })
}
pub(super) struct Job {
    pending: bool,
}
impl Job {
    pub fn finish(mut self) -> Result<Output, String> {
        self.pending = false;
        receive()
    }
}
fn receive() -> Result<Output, String> {
    WORKER.with(|slot| {
        slot.borrow()
            .as_ref()
            .ok_or("terrain scene worker missing")?
            .output
            .recv()
            .map_err(|_| "terrain scene worker terminated".to_owned())?
    })
}
// On a fallible scene dependency, drain this one job before reusing the worker.
impl Drop for Job {
    fn drop(&mut self) {
        if self.pending {
            let _ = receive();
        }
    }
}
pub(super) fn close() {
    WORKER.with(|slot| {
        slot.borrow_mut().take();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn joined_projection_keeps_serial_ground_and_vegetation() {
        let _scope = super::super::ThreadWorkerScope;
        let view = json!({"position":crate::vegetation::forest_test_position(), "time":0.125,
            "yaw":0., "pitch":-0.2, "aspect":1.5, "day_night":{"fraction":0.5},
            "calendar":{"year":2026,"day_of_year":185}});
        let surface = json!({"edits":[], "debris":[], "underground":null});
        let plants = crate::vegetation::State::default();
        let mut terrain_view = view.clone();
        terrain_view["detailed_vegetation"] = json!(true);
        terrain_view["scene_sky_first"] = json!(true);
        let job = begin(terrain_view.clone(), surface.clone(), None, None, Some(plants.clone()), Vec::new()).unwrap();
        let expected = super::super::vegetation_packet(&view, &surface, Some(&plants)).unwrap().unwrap().into_packet();
        let ground = super::super::environment_geometry::planet_with_canopy(&terrain_view, &surface, None, None).unwrap();
        let (actual_ground, packet) = job.finish().unwrap();
        let actual = packet.unwrap().into_packet();
        assert!(!actual.indices.is_empty());
        assert!(actual_ground == ground);
        assert_eq!(actual.scene.bytes().unwrap(), expected.scene.bytes().unwrap());
        assert_eq!(actual.origin, expected.origin);
        assert_eq!(actual.revision, expected.revision);
        assert!(actual.vertex_data() == expected.vertex_data());
        assert!(actual.index_data() == expected.index_data());
    }
}
