//! Non-real-time audio preparation. The native callback never enters this
//! module: it consumes the existing fixed SPSC queues without taking a lock.
use super::State;
use crate::host::AudioPreparationContext;
use std::{
    sync::{Arc, Mutex, mpsc, atomic::{AtomicBool, Ordering}},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// Keep bounded observations on the producer. A device block can expire
// between pumps (including while parked), before the document is available,
// or during rendering. Session maxima alone cannot distinguish those cases.
#[derive(Default, serde::Serialize)]
pub(super) struct Timing {
    document_wait_max_us: u64,
    work_max_us: u64,
    #[serde(skip)]
    previous_underruns: u64,
    #[serde(skip)]
    previous_skips: u64,
    recent: std::collections::VecDeque<Observation>,
}

#[derive(serde::Serialize)]
struct Observation {
    device_frame: u64,
    parked_us: u64,
    state_wait_us: u64,
    document_wait_us: u64,
    work_us: u64,
    queued_before: usize,
    queued_after: usize,
    new_underruns: u64,
    skipped_frames: u64,
}

impl Timing {
    fn observe(&mut self, mut entry: Observation, budget_us: u64) {
        self.document_wait_max_us = self.document_wait_max_us.max(entry.document_wait_us);
        self.work_max_us = self.work_max_us.max(entry.work_us);
        let (underruns, skips) = (entry.new_underruns, entry.skipped_frames);
        entry.new_underruns = underruns.saturating_sub(self.previous_underruns);
        entry.skipped_frames = skips.saturating_sub(self.previous_skips);
        self.previous_underruns = underruns;
        self.previous_skips = skips;
        if entry.new_underruns != 0 || entry.skipped_frames != 0 ||
            entry.parked_us + entry.state_wait_us + entry.document_wait_us + entry.work_us >= budget_us {
            if self.recent.len() == 8 { self.recent.pop_front(); }
            self.recent.push_back(entry);
        }
    }
}

pub(super) struct Worker {
    pub(super) state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    // Return the context to the joining control thread. Its final document
    // reference can own native plugin editors, which must die on that thread.
    thread: Option<JoinHandle<AudioPreparationContext>>,
}
impl Worker {
    pub(super) fn start(mut state: State, mut context: AudioPreparationContext) -> Result<Self, (State, String)> {
        state.preparation_active = true;
        let shared = Arc::new(Mutex::new(state));
        let stop = Arc::new(AtomicBool::new(false));
        let inner = shared.clone();
        let stopping = stop.clone();
        let (ready_tx,ready_rx)=mpsc::sync_channel(1);
        let spawned = thread::Builder::new().name("mirror-audio-prepare".into()).spawn(move || {
            let qos=crate::audio::worker_scheduling::request();
            {
                let mut state=inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                state.preparation_qos=Some(qos);
                state.preparation_ready=true;
            }
            // Acknowledge only after startup is complete and release the state
            // guard before the control thread can activate native callbacks.
            let _=ready_tx.send(());
            let mut parked = Instant::now();
            while !stopping.load(Ordering::Acquire) {
                {
                    // Measure lock contention independently of the actual mix work.
                    let waiting = Instant::now();
                    let mut state = inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let start = Instant::now();
                    let state_wait_us = (start - waiting).as_micros() as u64;
                    state.preparation_wait_max_us = state.preparation_wait_max_us.max(state_wait_us);
                    if stopping.load(Ordering::Acquire) { break; }
                    if state.playback_error.is_none() {
                        let queued_before = state.transport.as_ref().map_or(0, |t| t.preparation_counters().0);
                        let mut acquired = start;
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| context.with_document(|document| {
                            acquired = Instant::now();
                            state.pump(document, false)
                        })));
                        let end = Instant::now();
                        state.preparation_ticks = state.preparation_ticks.saturating_add(1);
                        state.preparation_max_us = state.preparation_max_us.max((end - start).as_micros() as u64);
                        let (queued_after, underruns) = state.transport.as_ref().map_or((0,0), |t| t.preparation_counters());
                        let observation = Observation {
                            device_frame: state.capture.as_ref().map_or(0, |c| c.next_device_frame()),
                            parked_us: (waiting - parked).as_micros() as u64,
                            state_wait_us,
                            document_wait_us: (acquired - start).as_micros() as u64,
                            work_us: (end - acquired).as_micros() as u64,
                            queued_before,
                            queued_after,
                            new_underruns: underruns,
                            skipped_frames: state.monitor_skipped_frames,
                        };
                        let budget_us = state.render_quantum() as u64 * 1_000_000 / state.rate.max(1);
                        state.preparation_detail.observe(observation, budget_us);
                        let failure = match result {
                            Err(_) => Some("audio preparation worker panicked; playback stopped".to_owned()),
                            Ok(Err(error)) => Some(error),
                            Ok(Ok(())) => None,
                        };
                        if let Some(error) = failure {
                            if let Some(transport) = state.transport.as_mut() {
                                transport.set_playing(false);
                                transport.set_recording(false);
                            }
                            state.recording = false;
                            state.playback_error = Some(error);
                        }
                    }
                }
                // Polling happens only on this allocating preparation thread.
                // No callback syscall, notification, mutex or allocation is added.
                parked = Instant::now();
                thread::park_timeout(Duration::from_millis(1));
            }
            context
        });
        match spawned {
            Ok(thread) => {
                let mut worker=Self { state: shared, stop, thread: Some(thread) };
                // No worker or document guard is held while waiting. On failure
                // join before returning resource ownership to the caller.
                match ready_rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(()) => Ok(worker),
                    Err(error) => { let state=worker.take_state();Err((state,format!("audio preparation worker did not become ready: {error}"))) }
                }
            },
            Err(error) => {
                let mut state = Arc::try_unwrap(shared).ok().expect("failed worker has no second owner")
                    .into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
                state.preparation_active = false;
                Err((state, format!("cannot start audio preparation worker: {error}")))
            }
        }
    }
    pub(super) fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let result = thread.join();
            let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            state.preparation_active = false;
            state.preparation_ready = false;
            if result.is_err() {
                state.playback_error = Some("audio preparation worker terminated unexpectedly".into());
            }
            // A successful result drops the context here, on the control thread.
        }
    }
    pub(super) fn take_state(&mut self) -> State {
        self.stop();
        std::mem::take(&mut *self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}
impl Drop for Worker { fn drop(&mut self) { self.stop(); } }
