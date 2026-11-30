//! The patch document is edited off the audio thread. The worker owns its DSP
//! instances. Host automation and MIDI continue to use the original lock-free ABI.
use super::{bank, read, Action, HyKernel, Shared};
use hyacinth_dsp::graph::{self, GraphPatch, GraphRenderer, Slot};
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering::*},
    Mutex,
};

const INACTIVE: usize = usize::MAX;
const MAX_DOCUMENT: usize = 256 * 1024;

pub(super) struct GraphHost {
    document: Mutex<Option<GraphPatch>>,
    revision: AtomicU64,
    session: AtomicU64,
    front: AtomicUsize,
}

impl GraphHost {
    pub fn new() -> Self {
        Self {
            document: Mutex::new(None),
            revision: AtomicU64::new(1),
            session: AtomicU64::new(1),
            front: AtomicUsize::new(INACTIVE),
        }
    }

    pub fn session(&self) -> u64 {
        if self.front.load(Acquire) == INACTIVE {
            0
        } else {
            self.session.load(Acquire)
        }
    }

    pub fn detach_if_front_changed(&self, engine: usize) {
        let previous = self.front.load(Acquire);
        if previous != engine
            && previous != INACTIVE
            && self
                .front
                .compare_exchange(previous, INACTIVE, AcqRel, Acquire)
                .is_ok()
        {
            self.revision.fetch_add(1, Release);
            self.session.fetch_add(1, Release);
        }
    }
}

fn current_document(shared: &Shared) -> Option<GraphPatch> {
    let host = &shared.graph;
    let guard = host.document.lock().ok()?;
    let front = host.front.load(Acquire);
    if front == INACTIVE || front != read(shared, 0) as usize {
        return None;
    }
    let mut patch = guard.clone()?;
    let primary = patch.slots.iter_mut().find(|s| s.id == 0)?;
    let spec = graph::specs(front);
    primary.params.resize_with(spec.len(), || 0.);
    for index in 0..spec.len() {
        let value =
            (read(shared, 100 + front * 32 + index) as f64).clamp(spec[index].lo, spec[index].hi);
        if let Some(face) = patch.faces.iter_mut().find(|face| face.index == index) {
            face.value = graph::normalize(front, index, value);
        } else {
            primary.params[index] = value;
        }
    }
    primary.seed = std::array::from_fn(|i| shared.seeds[front][i].load(Relaxed));
    primary.rhythm = std::array::from_fn(|i| shared.rhythm[i].load(Relaxed) as u8);
    Some(patch)
}

fn single_document(shared: &Shared) -> GraphPatch {
    let e = read(shared, 0) as usize;
    let bank = bank(shared, e);
    let mut slot = Slot::new(0, e);
    slot.params = graph::specs(e)
        .iter()
        .zip(bank.values)
        .map(|(s, v)| v.clamp(s.lo, s.hi))
        .collect();
    slot.seed = bank.seed;
    slot.rhythm = std::array::from_fn(|i| shared.rhythm[i].load(Relaxed) as u8);
    GraphPatch {
        name: super::Engine::from_index(e).name().to_owned(),
        slots: vec![slot],
        ..GraphPatch::default()
    }
}

// kind 0 reads the active graph, 1 captures the selected ordinary engine,
// 2 onwards select factory patches. Pass null to query the UTF-8 byte count.
#[no_mangle]
pub unsafe extern "C" fn hy_graph_get(
    k: *const HyKernel,
    kind: u32,
    dst: *mut u8,
    capacity: u32,
) -> u32 {
    let Some(k) = k.as_ref() else {
        return 0;
    };
    let doc = match kind {
        0 => current_document(&k.shared),
        1 => Some(single_document(&k.shared)),
        n => graph::factory_graphs().into_iter().nth((n - 2) as usize),
    };
    let Some(doc) = doc else {
        return 0;
    };
    let Ok(json) = serde_json::to_vec(&doc) else {
        return 0;
    };
    if !dst.is_null() && capacity as usize >= json.len() {
        std::ptr::copy_nonoverlapping(json.as_ptr(), dst, json.len());
    }
    json.len() as u32
}

#[no_mangle]
pub unsafe extern "C" fn hy_graph_revision(k: *const HyKernel) -> u64 {
    k.as_ref()
        .map_or(0, |k| k.shared.graph.revision.load(Acquire))
}

unsafe fn parse_document(src: *const u8, size: u32) -> Option<GraphPatch> {
    if src.is_null() || size == 0 || size as usize > MAX_DOCUMENT {
        return None;
    }
    let json = std::str::from_utf8(std::slice::from_raw_parts(src, size as usize)).ok()?;
    GraphPatch::from_json(json).ok()
}

#[no_mangle]
pub unsafe extern "C" fn hy_graph_validate(src: *const u8, size: u32) -> bool {
    parse_document(src, size).is_some()
}

#[no_mangle]
pub unsafe extern "C" fn hy_graph_set(k: *const HyKernel, src: *const u8, size: u32) -> bool {
    let Some(k) = k.as_ref() else {
        return false;
    };
    let doc = if size == 0 {
        None
    } else {
        let Some(mut graph) = parse_document(src, size) else {
            return false;
        };
        for slot in &mut graph.slots {
            for spec in &graph::specs(slot.engine)[slot.params.len()..] {
                slot.params.push(spec.default);
            }
        }
        Some(graph)
    };
    let shared = &k.shared;
    let host = &shared.graph;
    let Ok(mut current) = host.document.lock() else {
        return false;
    };
    let previous_engine = read(shared, 0) as usize;
    let front = doc
        .as_ref()
        .and_then(|p| p.slots.iter().find(|s| s.id == 0))
        .map_or(INACTIVE, |s| s.engine);
    if let Some(patch) = &doc {
        let primary = patch.slots.iter().find(|s| s.id == 0).unwrap();
        for (i, v) in primary.params.iter().enumerate() {
            let value = patch
                .faces
                .iter()
                .find(|face| face.index == i)
                .map_or(*v, |face| graph::denormalize(front, i, face.value));
            shared.params[100 + front * 32 + i].store((value as f32).to_bits(), Relaxed);
        }
        for (dst, v) in shared.seeds[front].iter().zip(primary.seed) {
            dst.store(v, Relaxed);
        }
        for (dst, v) in shared.rhythm.iter().zip(primary.rhythm) {
            dst.store(v as u32, Relaxed);
        }
        shared.params[0].store((front as f32).to_bits(), Release);
    }
    let switching = host.front.load(Acquire) != front;
    *current = doc;
    if switching {
        host.session.fetch_add(1, Release);
        // Opening the board with the same front engine continues the queued
        // audio and the live model. A different instrument invalidates that queue.
        if front != INACTIVE && previous_engine != front {
            shared.epoch.fetch_add(1, Release);
        }
    }
    host.front.store(front, Release);
    host.revision.fetch_add(1, Release);
    shared.revision.fetch_add(1, Release);
    true
}

pub(super) struct GraphWorker {
    pub renderer: Option<GraphRenderer>,
    rate: f64,
    revision: u64,
    session: u64,
    front: usize,
    controls: Vec<f32>,
    show_note: bool,
    seed: [u32; 4],
    rhythm: [u8; 16],
}

impl GraphWorker {
    pub fn new(rate: f64) -> Self {
        Self {
            renderer: None,
            rate,
            revision: 0,
            session: 0,
            front: INACTIVE,
            controls: vec![],
            show_note: false,
            seed: [0; 4],
            rhythm: [0; 16],
        }
    }
    pub fn active(&self) -> bool {
        self.renderer.is_some()
    }
    pub fn owns_front(&self, engine: usize) -> bool {
        self.active() && self.front == engine
    }
    pub fn front_action(&mut self, action: Action) {
        if let Some(renderer) = &mut self.renderer {
            renderer.action(0, action);
        }
    }
    pub fn realtime(&mut self, realtime: bool) {
        if let Some(renderer) = &mut self.renderer {
            renderer.set_omni_realtime(realtime);
        }
    }
    pub fn sync(&mut self, shared: &Shared, legacy: &mut super::Rack) {
        let revision = shared.graph.revision.load(Acquire);
        let front = shared.graph.front.load(Acquire);
        if front == INACTIVE {
            if let Some(mut renderer) = self.renderer.take() {
                renderer.all_notes_off();
                renderer.swap_front_rack(legacy);
            }
            self.front = INACTIVE;
            self.revision = revision;
            self.session = 0;
            return;
        }
        let seed = std::array::from_fn(|i| shared.seeds[front][i].load(Relaxed));
        let rhythm = std::array::from_fn(|i| shared.rhythm[i].load(Relaxed) as u8);
        if revision != self.revision || seed != self.seed || rhythm != self.rhythm {
            let Some(doc) = current_document(shared) else {
                return;
            };
            let session = shared.graph.session();
            if self.session != session {
                if let Some(mut previous) = self.renderer.take() {
                    previous.all_notes_off();
                    previous.swap_front_rack(legacy);
                }
            }
            let entering = self.renderer.is_none();
            let renderer = self
                .renderer
                .get_or_insert_with(|| GraphRenderer::new(self.rate));
            renderer.set_omni_realtime(!shared.offline.load(Relaxed));
            if renderer.configure(&doc).is_err() {
                self.renderer = None;
                return;
            }
            if entering {
                renderer.swap_front_rack(legacy);
            }
            self.front = front;
            self.show_note =
                super::pitch_index(super::Engine::from_index(front)).is_some_and(|pitch| {
                    !doc.faces.iter().any(|f| {
                        f.index == pitch
                            || f.targets.iter().any(|t| t.slot == 0 && t.param == pitch)
                    })
                });

            self.revision = revision;
            self.session = session;
            self.seed = seed;
            self.rhythm = rhythm;
            self.controls = (0..graph::specs(front).len())
                .map(|i| read(shared, 100 + front * 32 + i))
                .collect();
        }
        if let Some(renderer) = &mut self.renderer {
            renderer.set_running(read(shared, 1) >= 0.5);
            for (i, previous) in self.controls.iter_mut().enumerate() {
                let value = read(shared, 100 + front * 32 + i);
                if *previous != value {
                    renderer.set_face(i, graph::normalize(front, i, value as f64));
                    *previous = value;
                }
            }
        }
    }
    pub fn action(
        &mut self,
        shared: &Shared,
        session: u64,
        slot: Option<usize>,
        action: Action,
        midi: bool,
    ) {
        if self.session != session {
            return;
        }
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        if self.show_note && slot.unwrap_or(0) == 0 {
            if let Action::Note(note, true, _) = action {
                super::publish_note(shared, self.front, note);
            }
        }
        if let Some(slot) = slot {
            renderer.action(slot, action);
            return;
        }
        match action {
            Action::Note(..) => renderer.broadcast(action),
            Action::Hold(on) if midi => renderer.midi_pedal(on),
            Action::Quiet if midi => renderer.all_notes_off(),
            Action::Trigger(_) => renderer.broadcast(action),
            _ => renderer.action(0, action),
        }
    }
    pub fn publish(&mut self, shared: &Shared) {
        if let Some(renderer) = &mut self.renderer {
            if let Ok(mut target) = shared.view.try_lock() {
                if let Some(v) = renderer.view(0) {
                    *target = (self.front, v);
                }
            }
        }
    }
}
