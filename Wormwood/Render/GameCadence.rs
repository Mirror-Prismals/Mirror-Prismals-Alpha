//! A FIFO drawable can become available in bursts. When a GPU-bound scene
//! alternates between one and two display intervals, pacing on its previous
//! submission gives the simulation a steadier clock. CPU updates still run
//! while the GPU works. Never insert a fixed sleep or request a readback.
use std::time::{Duration, Instant};

const WINDOW: usize = 16;
const FRAME_MS: f64 = 1000. / 60.;

#[derive(Default)]
pub(super) struct Cadence {
    last: Option<Instant>,
    samples: [(f64, f64); WINDOW],
    count: usize,
    drain: bool,
    burst: bool,
    pub(super) paced_draws: u64,
}

impl Cadence {
    pub(super) fn reset(&mut self) {
        self.count = 0;
        self.last = None;
        self.drain = false;
        self.burst = false;
    }

    pub(super) fn wait_for_previous(&self) -> bool {
        self.drain
    }

    pub(super) fn presented(&mut self, now: Instant, acquire_ms: f64, prior_ms: f64) {
        if self.drain { self.paced_draws += 1; }
        let Some(previous) = self.last.replace(now) else { return };
        let interval = now.duration_since(previous);
        if interval > Duration::from_millis(100) {
            // A long stall or focus change is not evidence about the new scene.
            self.reset();
            return;
        }
        self.samples[self.count] = (interval.as_secs_f64() * 1000., acquire_ms + prior_ms);
        self.count += 1;
        if self.count < WINDOW { return; }
        self.count = 0;
        let mean = self.samples.iter().map(|s| s.0).sum::<f64>() / WINDOW as f64;
        let wait = self.samples.iter().map(|s| s.1).sum::<f64>() / WINDOW as f64;
        if self.drain {
            // Restore overlap as soon as the work fits a single interval or
            // backpressure goes away. Very slow scenes need full overlap too.
            self.drain = mean > FRAME_MS * 1.05 && mean < FRAME_MS * 2. && wait > 2.;
            return;
        }
        if !(FRAME_MS * 1.10..FRAME_MS * 1.9).contains(&mean) {
            self.burst = false;
            return;
        }
        // Require both short and long deliveries. The extra wait must account
        // for most of the long interval, ruling out variable CPU work.
        let quick = self.samples.iter().filter(|&&(ms, _)| ms < mean * 0.8).count();
        let blocked = self.samples.iter().filter(|&&(ms, w)|
            ms > mean * 1.2 && w - wait >= (ms - mean) * 0.75).count();
        // A single busy window on load or camera change is insufficient.
        let burst = quick >= 3 && blocked >= 3;
        self.drain = burst && self.burst;
        self.burst = burst && !self.drain;
    }
}

#[cfg(test)]
mod game_cadence_tests {
    use super::*;

    fn sequence(state: &mut Cadence, pairs: [(u64, f64); 2]) {
        let mut t = *state.last.get_or_insert_with(Instant::now);
        for i in 0..WINDOW {
            let (ms, wait) = pairs[i % 2];
            t += Duration::from_millis(ms);
            state.presented(t, wait, 0.);
        }
    }

    #[test]
    fn stable_and_cpu_bound_scenes_keep_overlap() {
        let mut c = Cadence::default();
        for samples in [[(23, 14.); 2], [(17, 7.), (33, 7.)], [(11, 1.), (21, 11.)]] {
            sequence(&mut c, samples);
            sequence(&mut c, samples);
            assert!(!c.wait_for_previous());
        }
    }

    #[test]
    fn bursty_fifo_uses_previous_frame_until_headroom_returns() {
        let mut c = Cadence::default();
        sequence(&mut c, [(17, 7.), (33, 24.)]);
        assert!(!c.wait_for_previous());
        sequence(&mut c, [(17, 7.), (33, 24.)]);
        assert!(c.wait_for_previous());
        sequence(&mut c, [(24, 12.); 2]);
        assert!(c.wait_for_previous());
        sequence(&mut c, [(16, 4.); 2]);
        assert!(!c.wait_for_previous());
        sequence(&mut c, [(17, 7.), (33, 24.)]);
        sequence(&mut c, [(17, 7.), (33, 24.)]);
        assert!(c.wait_for_previous());
        c.presented(c.last.unwrap() + Duration::from_secs(1), 0., 0.);
        assert!(!c.wait_for_previous());
    }
}
