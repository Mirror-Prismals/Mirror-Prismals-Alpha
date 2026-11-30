//! The Hyacinth engine rack behind a bounded, render-ahead C ABI.
//! The audio callback only reads atomics and pops samples; simulations and
//! rasterization remain on one worker, as in the VST. prepare/destroy require
//! the host to stop rendering first. All other exported calls are concurrent.
mod modular;
use crossbeam_queue::ArrayQueue;
use hyacinth_dsp::{
    engines::{Action, Engine, Patch, Rack, View, ENGINE_COUNT, SPECS},
    Material, Params,
};
pub use modular::{hy_graph_get, hy_graph_revision, hy_graph_set, hy_graph_validate};
use modular::{GraphHost, GraphWorker};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
const COUNT: usize = 100 + ENGINE_COUNT * 32;
const AHEAD: usize = 1024;
// One block beyond maximum queued audio keeps new events ahead of computation.
const EVENT_LATENCY: u64 = (AHEAD + 128) as u64;
const MEMORY: [(f32, f32, f32); 8] = [
    (1., 0., 1.),
    (180., 20., 1200.),
    (0.46, 0., 1.),
    (0.42, 0., 1.),
    (0.58, 0., 1.),
    (0., 0., 1.),
    (0.018, 0.004, 0.12),
    (0.18, 0., 0.4),
];
struct Command {
    midi: bool,
    // A note-off can target both the current graph and a previously selected
    // engine. Avoid a second release if that previous engine moved into slot 0.
    already_sent_to_graph: bool,
    slot: Option<usize>,
    // Zero targets the ordinary engine bank. Other values identify a live graph session.
    graph_session: u64,
    engine: usize,
    action: Action,
    at: u64,
}
struct Shared {
    graph: GraphHost,
    params: [AtomicU32; COUNT],
    seeds: [[AtomicU32; 4]; ENGINE_COUNT],
    midi_owners: [AtomicU32; 128],
    piano_note_counts: [AtomicU32; 128],
    rhythm: [AtomicU32; 16],
    revision: AtomicU64,
    epoch: AtomicU64,
    consumed: AtomicU64,
    stop: AtomicBool,
    failed: AtomicBool,
    offline: AtomicBool,
    underruns: AtomicU64,
    commands: ArrayQueue<Command>,
    audio: ArrayQueue<(u64, u64, [f32; 2])>,
    view: Mutex<(usize, View)>,
}
pub struct HyKernel {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
    rate: AtomicU32,
}
fn read(s: &Shared, id: usize) -> f32 {
    f32::from_bits(s.params[id].load(Relaxed))
}
fn bank(s: &Shared, e: usize) -> Patch {
    let mut p = Patch::new(Engine::from_index(e));
    for i in 0..24 {
        p.values[i] = read(s, 100 + e * 32 + i) as f64;
    }
    p.seed = std::array::from_fn(|i| s.seeds[e][i].load(Relaxed));
    p
}
fn material(s: &Shared) -> Params {
    Params {
        running: read(s, 1) >= 0.5,
        sustain: read(s, 100) >= 0.5,
        rate: read(s, 101) as f64,
        drive: read(s, 102) as f64,
        yield_resistance: read(s, 103) as f64,
        coupling: read(s, 104) as f64,
        recovery: read(s, 105) as f64,
        loss: read(s, 106) as f64,
        level: read(s, 107) as f64,
    }
}
fn pitch_index(engine: Engine) -> Option<usize> {
    match engine {
        Engine::Ember => Some(15),
        Engine::Learning | Engine::Garden | Engine::Prism | Engine::Loom => Some(0),
        _ => None,
    }
}

fn publish_note(shared: &Shared, engine: usize, note: u8) {
    let Some(index) = pitch_index(Engine::from_index(engine)) else {
        return;
    };
    let spec = &SPECS[engine][index];
    let value = if engine == Engine::Ember as usize {
        note as f32
    } else {
        440.0_f32 * 2.0_f32.powf((note as f32 - 69.) / 12.)
    };
    let bits = value.clamp(spec.lo as f32, spec.hi as f32).to_bits();
    if shared.params[100 + engine * 32 + index].swap(bits, AcqRel) != bits {
        shared.revision.fetch_add(1, Release);
    }
}
fn publish(r: &mut Rack, s: &Shared) {
    let mut v = r.view();
    if r.engine == Engine::Memory {
        let m = r.material.snapshot();
        v.a = m.x.to_vec();
        v.b = m.hard.to_vec();
        let mut eq = Material::default();
        eq.rest = m.rest;
        eq.hard = m.hard;
        eq.equilibrium(m.coupling);
        v.lines = m
            .rest
            .iter()
            .enumerate()
            .map(|(i, &x)| [i as f64, x, if i < 6 { eq.shape[i] } else { 0. }, m.hard[i]])
            .collect();
        v.info = format!("Six masses · energy {:0.5}", m.energy);
        v.fault = m.fault;
    }
    if let Ok(mut target) = s.view.try_lock() {
        *target = (r.engine as usize, v);
    }
}
fn spawn(s: Arc<Shared>, sr: f64) -> JoinHandle<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("Hyacinth models".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut rack = Rack::new(sr);
                let mut graph = GraphWorker::new(sr);
                let mut revision = 0;
                let mut epoch = s.epoch.load(Acquire);
                let mut block = [[0.; 2]; 128];
                let mut blocks = 0;
                let mut frame = 0u64;
                let mut pending: Vec<Command> = Vec::with_capacity(256);
                loop {
                    if s.stop.load(Acquire) {
                        break;
                    }
                    let realtime = !s.offline.load(Relaxed);
                    rack.set_omni_realtime(realtime);
                    let next = s.revision.load(Acquire);
                    if next != revision {
                        let e = read(&s, 0) as usize;
                        graph.sync(&s, &mut rack);
                        if !graph.active() {
                            rack.configure(Engine::from_index(e), bank(&s, e), read(&s, 1) >= 0.5);
                            rack.material.configure(material(&s));
                            rack.set_rhythm(std::array::from_fn(|i| {
                                s.rhythm[i].load(Relaxed) as u8
                            }));
                        }
                        revision = next;
                        epoch = s.epoch.load(Acquire);
                    }
                    graph.realtime(realtime);
                    while pending.len() < 256 {
                        match s.commands.pop() {
                            Some(c) => pending.push(c),
                            None => break,
                        }
                    }
                    pending.sort_by_key(|c| c.at);
                    if s.audio.len() < AHEAD {
                        let mut offset = 0;
                        while offset < block.len() {
                            while pending.first().map(|c| c.at <= frame).unwrap_or(false) {
                                let c = pending.remove(0);
                                if c.graph_session != 0 {
                                    graph.action(&s, c.graph_session, c.slot, c.action, c.midi);
                                    continue;
                                }
                                if graph.owns_front(c.engine) {
                                    if !c.already_sent_to_graph {
                                        graph.front_action(c.action);
                                    }
                                    continue;
                                }
                                let active = rack.engine;
                                rack.engine = Engine::from_index(c.engine);
                                rack.action(c.action);
                                if let Action::Note(note, true, _) = c.action {
                                    publish_note(&s, c.engine, note);
                                }
                                rack.engine = active;
                            }
                            let count = pending
                                .first()
                                .map(|c| (c.at - frame) as usize)
                                .unwrap_or(block.len())
                                .min(block.len() - offset);
                            let output = &mut block[offset..offset + count];
                            if let Some(renderer) = &mut graph.renderer {
                                renderer.render(output);
                            } else {
                                rack.render(output);
                            }
                            for x in &block[offset..offset + count] {
                                let _ = s.audio.push((epoch, frame, *x));
                                frame += 1;
                            }
                            offset += count;
                        }
                        blocks += 1;
                        if blocks % 12 == 0 || blocks == 8 {
                            if graph.active() {
                                graph.publish(&s);
                            } else {
                                publish(&mut rack, &s);
                            }
                        }
                        if blocks == 8 {
                            let _ = ready_tx.try_send(());
                        }
                    } else {
                        thread::sleep(Duration::from_micros(250));
                    }
                }
            }));
            if result.is_err() {
                s.failed.store(true, Release);
            }
        })
        .expect("worker thread");
    // Creation/preparation happens outside the audio callback.
    let _ = ready_rx.recv_timeout(Duration::from_secs(15));
    handle
}
#[no_mangle]
pub extern "C" fn hy_create(rate: f32) -> *mut HyKernel {
    let rate = if rate.is_finite() && (8000. ..=192000.).contains(&rate) {
        rate
    } else {
        48000.
    };
    let shared = Arc::new(Shared {
        graph: GraphHost::new(),
        params: std::array::from_fn(|_| AtomicU32::new(0)),
        piano_note_counts: std::array::from_fn(|_| AtomicU32::new(0)),
        midi_owners: std::array::from_fn(|_| AtomicU32::new(0)),
        seeds: std::array::from_fn(|e| {
            let p = Patch::new(Engine::from_index(e));
            std::array::from_fn(|i| AtomicU32::new(p.seed[i]))
        }),
        rhythm: std::array::from_fn(|i| {
            AtomicU32::new(if i == 0 {
                2
            } else if i % 4 == 0 {
                1
            } else {
                0
            })
        }),
        revision: AtomicU64::new(1),
        epoch: AtomicU64::new(1),
        consumed: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        offline: AtomicBool::new(false),
        underruns: AtomicU64::new(0),
        commands: ArrayQueue::new(256),
        audio: ArrayQueue::new(4096),
        view: Mutex::new((0, View::default())),
    });
    for e in 0..ENGINE_COUNT {
        for i in 0..if e == 0 { 8 } else { SPECS[e].len() } {
            let v = if e == 0 {
                MEMORY[i].0
            } else {
                SPECS[e][i].default as f32
            };
            shared.params[100 + e * 32 + i].store(v.to_bits(), Relaxed);
        }
    }
    let worker = spawn(shared.clone(), rate as f64);
    Box::into_raw(Box::new(HyKernel {
        shared,
        worker: Mutex::new(Some(worker)),
        rate: AtomicU32::new(rate.to_bits()),
    }))
}
#[no_mangle]
pub unsafe extern "C" fn hy_destroy(p: *mut HyKernel) {
    if p.is_null() {
        return;
    }
    let k = Box::from_raw(p);
    k.shared.stop.store(true, Release);
    if let Some(h) = k.worker.lock().unwrap().take() {
        let _ = h.join();
    };
}
#[no_mangle]
pub unsafe extern "C" fn hy_prepare(p: *const HyKernel, rate: f32) {
    let Some(k) = p.as_ref() else { return };
    if !rate.is_finite()
        || !(8000. ..=192000.).contains(&rate)
        || k.rate.load(Relaxed) == rate.to_bits()
    {
        return;
    }
    let mut worker = k.worker.lock().unwrap();
    k.shared.stop.store(true, Release);
    if let Some(h) = worker.take() {
        let _ = h.join();
    }
    while k.shared.audio.pop().is_some() {}
    k.shared.consumed.store(0, Release);
    k.shared.stop.store(false, Release);
    k.shared.failed.store(false, Release);
    k.shared.revision.fetch_add(1, Release);
    k.shared.epoch.fetch_add(1, Release);
    k.rate.store(rate.to_bits(), Release);
    *worker = Some(spawn(k.shared.clone(), rate as f64));
}
#[no_mangle]
pub unsafe extern "C" fn hy_set(p: *const HyKernel, id: u32, value: f32) {
    let Some(k) = p.as_ref() else { return };
    if !value.is_finite() {
        return;
    }
    let id = id as usize;
    let (lo, hi, integer) = match id {
        0 => (0., (ENGINE_COUNT - 1) as f32, true),
        1 => (0., 1., true),
        id if (100..COUNT).contains(&id) => {
            let e = (id - 100) / 32;
            let i = (id - 100) % 32;
            if e == 0 {
                if i >= 8 {
                    return;
                }
                (MEMORY[i].1, MEMORY[i].2, i == 0)
            } else {
                let Some(spec) = SPECS[e].get(i) else { return };
                (spec.lo as f32, spec.hi as f32, !spec.choices.is_empty())
            }
        }
        _ => return,
    };
    let mut v = value.clamp(lo, hi);
    if integer {
        v = v.round();
    }
    let old = k.shared.params[id].swap(v.to_bits(), AcqRel);
    if old != v.to_bits() {
        if id == 0 {
            k.shared.graph.detach_if_front_changed(v as usize);
        }
        if id == 0 || id == 1 {
            k.shared.epoch.fetch_add(1, Release);
        }
        k.shared.revision.fetch_add(1, Release);
    }
}
#[no_mangle]
pub unsafe extern "C" fn hy_get(p: *const HyKernel, id: u32) -> f32 {
    p.as_ref()
        .filter(|_| (id as usize) < COUNT)
        .map(|k| read(&k.shared, id as usize))
        .unwrap_or(0.)
}
#[no_mangle]
pub unsafe extern "C" fn hy_seed(p: *const HyKernel, e: u32, i: u32, value: u32, set: bool) -> u32 {
    let Some(k) = p.as_ref() else { return 0 };
    if e as usize >= ENGINE_COUNT || i >= 4 {
        return 0;
    }
    let a = &k.shared.seeds[e as usize][i as usize];
    if set {
        a.store(value, Relaxed);
        k.shared.revision.fetch_add(1, Release);
    }
    a.load(Relaxed)
}
#[no_mangle]
pub unsafe extern "C" fn hy_pattern(p: *const HyKernel, i: u32, value: u32, set: bool) -> u32 {
    let Some(k) = p.as_ref() else { return 0 };
    if i >= 16 {
        return 0;
    }
    let a = &k.shared.rhythm[i as usize];
    if set {
        a.store(value.min(2), Relaxed);
        k.shared.revision.fetch_add(1, Release);
    }
    a.load(Relaxed)
}
fn decode_action(kind: u32, value: f64, velocity: f64) -> Option<Action> {
    if !value.is_finite() || !velocity.is_finite() {
        return None;
    }
    Some(match kind {
        0 => Action::Reset,
        1 => Action::Trigger(value),
        2 => Action::Quiet,
        3 => Action::Reverse,
        4 => Action::Clear,
        5 => Action::Cold,
        6 => Action::Measure(value.clamp(0., 5.) as usize),
        7 => Action::Note(value.clamp(0., 127.) as u8, true, velocity.clamp(0., 1.)),
        8 => Action::Note(value.clamp(0., 127.) as u8, false, 0.),
        9 => Action::Hold(value >= 0.5),
        10 => Action::NewSeed,
        _ => return None,
    })
}

#[no_mangle]
pub unsafe extern "C" fn hy_graph_slot_action(
    p: *const HyKernel,
    slot: u32,
    kind: u32,
    value: f64,
    velocity: f64,
) -> bool {
    let Some(k) = p.as_ref() else {
        return false;
    };
    let Some(action) = decode_action(kind, value, velocity) else {
        return false;
    };
    if slot >= 8 {
        return false;
    }
    let session = k.shared.graph.session();
    if session == 0 {
        return slot == 0 && hy_action(p, kind, value, velocity);
    }
    k.shared
        .commands
        .push(Command {
            engine: 0,
            graph_session: session,
            slot: Some(slot as usize),
            midi: false,
            already_sent_to_graph: false,
            action,
            at: k.shared.consumed.load(Acquire) + EVENT_LATENCY,
        })
        .is_ok()
}
#[no_mangle]
pub unsafe extern "C" fn hy_action(
    p: *const HyKernel,
    kind: u32,
    value: f64,
    velocity: f64,
) -> bool {
    let Some(k) = p.as_ref() else { return false };
    let Some(a) = decode_action(kind, value, velocity) else {
        return false;
    };
    k.shared
        .commands
        .push(Command {
            engine: read(&k.shared, 0) as usize,
            graph_session: k.shared.graph.session(),
            midi: false,
            already_sent_to_graph: false,
            slot: None,
            action: a,
            at: k.shared.consumed.load(Acquire) + EVENT_LATENCY,
        })
        .is_ok()
}
// Match the original engine's channel-agnostic note handling, while routing
// note-offs back to every engine that received that pitch before a switch.
#[no_mangle]
pub unsafe extern "C" fn hy_midi(p: *const HyKernel, status: u8, note: u8, velocity: u8) {
    let Some(k) = p.as_ref() else { return };
    if note > 127 {
        return;
    }
    let kind = status & 0xf0;
    let graph = k.shared.graph.session();
    let queue = |engine: usize, graph_session: u64, action: Action| {
        let _ = k.shared.commands.push(Command {
            engine,
            graph_session,
            midi: true,
            already_sent_to_graph: graph != 0 && graph_session == 0,
            slot: None,
            action,
            at: k.shared.consumed.load(Acquire) + EVENT_LATENCY,
        });
    };
    let enqueue = |engine, action| queue(engine, 0, action);
    if graph != 0 {
        let routed = |action| queue(0, graph, action);
        match kind {
            0x90 if velocity != 0 => {
                routed(Action::Note(note, true, velocity.min(127) as f64 / 127.));
                return;
            }
            0x80 | 0x90 => routed(Action::Note(note, false, 0.)),
            0xb0 if note == 64 => routed(Action::Hold(velocity >= 64)),
            0xb0 if note == 120 || note == 123 => {
                routed(Action::Hold(false));
                routed(Action::Quiet);
            }
            _ => {}
        }
        // A release may also belong to a legacy voice played before opening a graph.
    }
    if kind == 0x90 && velocity > 0 {
        let engine = read(&k.shared, 0) as usize;
        if engine == Engine::Piano as usize {
            k.shared.piano_note_counts[note as usize].fetch_add(1, AcqRel);
        }
        k.shared.midi_owners[note as usize].fetch_or(1 << engine, AcqRel);
        enqueue(
            engine,
            Action::Note(note, true, velocity.min(127) as f64 / 127.),
        );
    } else if kind == 0x80 || (kind == 0x90 && velocity == 0) {
        let mut owners = k.shared.midi_owners[note as usize].swap(0, AcqRel);
        if k.shared.piano_note_counts[note as usize]
            .fetch_update(AcqRel, Acquire, |n| n.checked_sub(1))
            .is_ok()
        {
            owners |= 1 << Engine::Piano as usize;
        }
        for e in 0..ENGINE_COUNT {
            if owners & (1 << e) != 0 {
                enqueue(e, Action::Note(note, false, 0.));
            }
        }
    } else if kind == 0xb0 && note == 64 {
        let engine = read(&k.shared, 0) as usize;
        if engine == Engine::Piano as usize || velocity < 64 {
            enqueue(Engine::Piano as usize, Action::Hold(velocity >= 64));
        }
    } else if kind == 0xb0 && (note == 120 || note == 123) {
        let piano = Engine::Piano as usize;
        if kind == 0xb0 && note == 120 {
            enqueue(piano, Action::Quiet);
        }
        for n in 0..128 {
            let repeats = k.shared.piano_note_counts[n].swap(0, AcqRel);
            if repeats > 0 {
                enqueue(piano, Action::Hold(false));
                for _ in 0..repeats.min(256) {
                    enqueue(piano, Action::Note(n as u8, false, 0.));
                }
            }
            let owners = k.shared.midi_owners[n].swap(0, AcqRel) & !(1 << piano);
            for e in 0..ENGINE_COUNT {
                if owners & (1 << e) != 0 {
                    enqueue(e, Action::Hold(false));
                    enqueue(e, Action::Note(n as u8, false, 0.));
                }
            }
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn hy_offline(p: *const HyKernel, offline: bool) {
    if let Some(k) = p.as_ref() {
        k.shared.offline.store(offline, Release);
    }
}
#[no_mangle]
pub unsafe extern "C" fn hy_process(p: *const HyKernel, l: *mut f32, r: *mut f32, n: u32) {
    if l.is_null() {
        return;
    }
    let Some(k) = p.as_ref() else {
        std::ptr::write_bytes(l, 0, n as usize);
        if !r.is_null() {
            std::ptr::write_bytes(r, 0, n as usize);
        }
        return;
    };
    let s = &k.shared;
    let epoch = s.epoch.load(Acquire);
    let stereo = !r.is_null() && r != l;
    for i in 0..n as usize {
        let x = loop {
            match s.audio.pop() {
                Some((e, frame, x)) => {
                    s.consumed.store(frame + 1, Release);
                    if e == epoch {
                        break x;
                    }
                }
                None if s.offline.load(Relaxed)
                    && !s.failed.load(Acquire)
                    && !s.stop.load(Acquire) =>
                {
                    thread::yield_now()
                }
                None => {
                    s.underruns.fetch_add(1, Relaxed);
                    break [0.; 2];
                }
            }
        };
        *l.add(i) = if stereo { x[0] } else { (x[0] + x[1]) * 0.5 };
        if stereo {
            *r.add(i) = x[1];
        }
    }
}
// Flat variable-length transfer: [engine,aCount,bCount,lineCount,scopeCount,fault,
// underruns], followed by a, b, four numbers per line, then the oscilloscope.
#[no_mangle]
pub unsafe extern "C" fn hy_view(p: *const HyKernel, out: *mut f64, capacity: u32) -> u32 {
    let Some(k) = p.as_ref() else { return 0 };
    if out.is_null() {
        return 0;
    }
    let Ok(view) = k.shared.view.try_lock() else {
        return 0;
    };
    let (engine, v) = &*view;
    let len = 7 + v.a.len() + v.b.len() + v.lines.len() * 4 + v.scope.len();
    if len > capacity as usize {
        return 0;
    }
    let dst = std::slice::from_raw_parts_mut(out, len);
    dst[..7].copy_from_slice(&[
        *engine as f64,
        v.a.len() as f64,
        v.b.len() as f64,
        v.lines.len() as f64,
        v.scope.len() as f64,
        (v.fault || k.shared.failed.load(Acquire)) as u8 as f64,
        k.shared.underruns.load(Relaxed) as f64,
    ]);
    let mut i = 7;
    for x in
        v.a.iter()
            .chain(v.b.iter())
            .copied()
            .chain(v.lines.iter().flat_map(|x| x.iter().copied()))
            .chain(v.scope.iter().map(|x| *x as f64))
    {
        dst[i] = x;
        i += 1;
    }
    len as u32
}
#[no_mangle]
pub unsafe extern "C" fn hy_info(p: *const HyKernel, out: *mut u8, capacity: u32) -> u32 {
    let Some(k) = p.as_ref() else { return 0 };
    let Ok(view) = k.shared.view.try_lock() else {
        return 0;
    };
    let v = &view.1;
    if out.is_null() || capacity == 0 {
        return 0;
    }
    let len = v.info.len().min(capacity as usize - 1);
    std::ptr::copy_nonoverlapping(v.info.as_ptr(), out, len);
    *out.add(len) = 0;
    len as u32
}
