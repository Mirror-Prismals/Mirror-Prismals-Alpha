//! Main-thread workstation pacing. No callback scheduling or display-mode changes.
use serde_json::{Value,json};
use std::time::{Duration,Instant};
// Explicit finite diagnostic only; one process-local monotonic clock shared by
// the application, event pump and renderer. It never controls scheduling.
pub(crate) fn timeline_enabled()->bool{static ENABLED:std::sync::OnceLock<bool>=std::sync::OnceLock::new();*ENABLED.get_or_init(||std::env::var("WORMWOOD_WORKSTATION_FRAME_TIMELINE").as_deref()==Ok("1"))}
pub(crate) fn timeline_stamp(t:Instant)->f64{static ORIGIN:std::sync::OnceLock<Instant>=std::sync::OnceLock::new();t.saturating_duration_since(*ORIGIN.get_or_init(||t)).as_secs_f64()*1000.}

#[derive(Clone,Copy,Default,Debug)]
pub(crate) struct Display {
 pub current_mode_hz:f64,pub maximum_hz:f64,pub minimum_interval:f64,pub maximum_interval:f64,
 pub id:u32,pub source:&'static str,
}
fn valid(hz:f64)->bool {hz.is_finite()&&(24.0..=1000.0).contains(&hz)}
impl Display {
 pub fn target_hz(self)->f64 {
  if valid(self.current_mode_hz){self.current_mode_hz}
  else if self.minimum_interval>0.&&valid(1./self.minimum_interval){1./self.minimum_interval}
  else if valid(self.maximum_hz){self.maximum_hz}else{60.}
 }
 pub fn info(self)->Value {json!({"current_mode_hz":self.current_mode_hz,"maximum_hz":self.maximum_hz,
  "minimum_refresh_interval_seconds":self.minimum_interval,"maximum_refresh_interval_seconds":self.maximum_interval,
  "display_id":self.id,"source":self.source,"active_target_hz":self.target_hz(),"physical_scanout_hz":Value::Null,
  "scope":"Window screen metadata; a supported variable-refresh ceiling is not measured scanout. Rechecked every0.5s; unknown information falls back to60Hz."})}
}
pub(crate) fn budget(display_aware:bool,active:bool,target_hz:f64)->Duration {
 // Keep the existing60Hz audio/input service cadence when quiet, suspended or
 // on a slower display. Do not spin to catch up after an over-budget frame.
 let hz=if display_aware&&active&&valid(target_hz){target_hz.max(60.)}else{60.};
 Duration::from_secs_f64(1./hz)
}
/// Maintain a monotonic deadline across ordinary timer oversleep. Starting a
/// new period at each wake lets even a 1 ms scheduling delay accumulate forever.
#[derive(Default)]
struct Clock {
    previous: Option<Instant>,
    period: Duration,
}

impl Clock {
    fn deadline(&mut self, start: Instant, now: Instant, period: Duration) -> Instant {
        let anchor = self.previous
            .filter(|&t| self.period == period && start >= t && start - t < period / 2)
            .unwrap_or(start);
        let deadline = anchor + period;
        // After a stall the next call starts fresh. Never issue catch-up
        // draws, busy-wait, or extend the wait after a keyboard interrupt.
        self.previous = (now < deadline).then_some(deadline);
        self.period = period;
        deadline
    }
}

// FIFO can alternate very long drawable waits with very short frames, even
// when the average throughput looks healthy. Waiting for a submitted frame
// and acquiring the next drawable happen serially, in either order. A stall
// can migrate between the two when the GPU finishes during acquisition.
fn backpressure_ms(window: &Value) -> f64 {
    let surface = &window["draw_status"]["surface_acquire"];
    surface["call_wall_ms"].as_f64().unwrap_or(0.)
        + surface["prior_frame_wait_ms"].as_f64().unwrap_or(0.)
}

const SAMPLE_COUNT: usize = 16;

// Only the synchronous workstation Pump owns this slot. A command may
// skip drawing or return early, so never carry its target into another Pump.
thread_local! {
    static PRESENT_AT: std::cell::Cell<Option<Instant>> = const {std::cell::Cell::new(None)};
}
pub(crate) struct PresentationScope;
impl Drop for PresentationScope {
    fn drop(&mut self) { PRESENT_AT.set(None); }
}

// The GPU already has the commands. Use part of the existing end-of-loop
// slack here so a quick frame after a drawable stall cannot present in a
// burst. A late submission presents immediately. Never sleep on an audio
// thread or wait for an explicit GPU completion here.
pub(crate) fn pace_present() -> Duration {
    let Some(at) = PRESENT_AT.take() else {return Duration::ZERO};
    let now = Instant::now();
    if at <= now {return Duration::ZERO;}
    std::thread::sleep(at - now);
    now.elapsed()
}
#[derive(Default)]
struct SurfacePacing {
    display_id: u64,
    nominal: Duration,
    samples: [(f64, f64); SAMPLE_COUNT], // (work including waits, total GPU and drawable wait) in ms
    count: usize,
    divisor: u32,
    headroom: u32,
}

impl SurfacePacing {
    fn period(&mut self, nominal: Duration, display_id: u64, work: Duration, wait_ms: f64) -> Duration {
        let limit = budget(false, false, 60.);
        if self.nominal != nominal || self.display_id != display_id {
            *self = Self { nominal, display_id, divisor: 1, ..Self::default() };
        }
        if nominal >= limit { return nominal; }
        self.samples[self.count] = (work.as_secs_f64() * 1000., wait_ms);
        self.count += 1;
        if self.count == SAMPLE_COUNT {
            self.count = 0;
            let native_ms = nominal.as_secs_f64() * 1000.;
            let limit_ms = limit.as_secs_f64() * 1000.;
            // Round to the nearest sustainable whole display interval. Limit
            // outliers so a single startup or resize stall cannot drive it.
            let mean = self.samples.iter().map(|&(ms, _)| ms.min(2. * limit_ms)).sum::<f64>()
                / SAMPLE_COUNT as f64;
            let candidate = ((mean / native_ms).round() as u32)
                .min((limit_ms / native_ms).ceil() as u32);
            let target = (native_ms * candidate as f64).min(limit_ms);
            // Require both sides of the oscillation. Regular FIFO delivery at
            // a lower refresh, or CPU work alone, should not incur extra sleep.
            let short = self.samples.iter().filter(|&&(ms, _)| ms < target * 0.875).count();
            let blocked = self.samples.iter().filter(|&&(ms, wait)|
                ms > target * 1.125 && wait >= (ms - target) * 0.5).count();
            if candidate > self.divisor && mean >= target * 0.875 && short >= 3 && blocked >= 3 {
                self.divisor = candidate;
                self.headroom = 0;
            } else if self.divisor > 1 {
                // Require sustained headroom before moving back up. Sleeping
                // itself relieves the FIFO, so one cheap frame proves little.
                let faster = native_ms * (self.divisor - 1) as f64;
                if self.samples.iter().all(|&(ms, _)| ms < faster) {
                    self.headroom += 1;
                    if self.headroom == 3 {
                        self.divisor -= 1;
                        self.headroom = 0;
                    }
                } else {
                    self.headroom = 0;
                }
            }
        }
        (nominal * self.divisor).min(limit)
    }
}

#[derive(Default)]
pub(crate) struct Stats {
    pub loops:u64,pub draws:u64,pub paced:u64,pub idle:u64,pub sleep_seconds:f64,
    pub active_target_hz:f64,pub display:Value,pub last_pace:Value,
    clock: Clock,
    surface: SurfacePacing,
    adjusted: u64,
    present_sleep: Duration,
}
impl Stats {
    pub fn observe(&mut self,window:&Value){self.loops+=1;self.draws+=u64::from(window["drawn"]==true);self.display=window["display_cadence"].clone();}
    pub fn interrupt(&mut self) {
        self.clock = Clock::default();
    }
    pub fn presentation_scope(&self, start: Instant, allowed: bool) -> PresentationScope {
        // Only when repeatedly alternating long/short draws forced the
        // display to a slower cadence. Leave the final quarter of each
        // period for presentation, event dispatch and timer jitter.
        let target = self.clock.previous.filter(|&anchor| allowed && self.surface.divisor > 1
            && start >= anchor && start-anchor < self.clock.period/2)
            .map(|anchor| anchor+self.clock.period*3/4);
        PRESENT_AT.set(target);
        PresentationScope
    }
    pub fn pace(&mut self, enabled: bool, adaptive: bool, window: &Value, start: Instant) {
        let now = Instant::now();
        let elapsed = now.duration_since(start);
        let present_sleep = Duration::from_secs_f64(
            window["draw_status"]["surface_acquire"]["present_sleep_ms"].as_f64().unwrap_or(0.) / 1000.);
        self.present_sleep += present_sleep;
        self.sleep_seconds += present_sleep.as_secs_f64();
        let active = window["drawn"] == true && window["suspended"] != true;
        let target = window["display_cadence"]["active_target_hz"].as_f64().unwrap_or(60.);
        let nominal = budget(enabled, active, target);
        let period = if adaptive {
            let id = window["display_cadence"]["display_id"].as_u64().unwrap_or(0);
            self.surface.period(nominal, id, elapsed.saturating_sub(present_sleep), backpressure_ms(window))
        } else { nominal };
        self.paced += 1;
        self.idle += u64::from(!active);
        self.adjusted += u64::from(period > nominal);
        self.active_target_hz = 1. / nominal.as_secs_f64();
        let deadline = self.clock.deadline(start, now, period);
        let trace = timeline_enabled();
        let before = Instant::now();
        let requested = deadline.saturating_duration_since(before);
        let mut sleep_times = None;
        if !requested.is_zero() {
            std::thread::sleep(requested);
            let after = Instant::now();
            self.sleep_seconds += after.duration_since(before).as_secs_f64();
            if trace { sleep_times = Some([timeline_stamp(before), timeline_stamp(after)]); }
        }
        if trace {
            self.last_pace = json!({"call_ms":[timeline_stamp(now),timeline_stamp(Instant::now())],
                "budget_ms":period.as_secs_f64()*1000., "nominal_budget_ms":nominal.as_secs_f64()*1000.,
                "elapsed_argument_ms":elapsed.as_secs_f64()*1000., "requested_sleep_ms":requested.as_secs_f64()*1000.,
                "sleep_ms":sleep_times,"anchor":"absolute deadline, reset after missed frame, input interruption or period change"});
        }
    }
    pub fn info(&self,enabled:bool,benchmark_paced:bool)->Value {json!({"display_aware":enabled,"benchmark_paced":benchmark_paced,
        "loops":self.loops,"draws":self.draws,"paced_iterations":self.paced,"idle_paced_iterations":self.idle,
        "sleep_seconds":self.sleep_seconds,"present_sleep_seconds":self.present_sleep.as_secs_f64(),"last_target_hz":self.active_target_hz,"display":self.display,
        "adjusted_iterations":self.adjusted,"last_scheduled_hz":(!self.clock.period.is_zero()).then(||1./self.clock.period.as_secs_f64()),
        "scope":"Last target is the nominal display budget. Last scheduled rate includes any adjustment for sustained drawable waits. Input and audio keep at least a 60 Hz polling target. Benchmarks only pace when explicitly enabled."})}
}
#[cfg(test)] mod cadence_tests {
 use super::*;
 #[test]
 fn presentation_slot_requires_adaptation_and_expires_even_without_drawing() {
     let mut s=Stats::default();
     let start=Instant::now();
     let period=Duration::from_millis(16);
     s.clock.previous=Some(start);
     s.clock.period=period;
     {let _scope=s.presentation_scope(start,true);assert_eq!(PRESENT_AT.get(),None);}
     s.surface.divisor=2;
     {let _scope=s.presentation_scope(start,false);assert_eq!(PRESENT_AT.get(),None);}
     {let _scope=s.presentation_scope(start,true);assert_eq!(PRESENT_AT.get(),Some(start+period*3/4));}
     assert_eq!(PRESENT_AT.get(),None);
     {let _scope=s.presentation_scope(start+period,true);assert_eq!(PRESENT_AT.get(),None);}
 }
 #[test] fn fixed_display_mode_wins_over_hardware_maximum(){let d=Display{current_mode_hz:60.,maximum_hz:120.,minimum_interval:1./120.,..Default::default()};assert_eq!(d.target_hz(),60.);}
 #[test] fn variable_display_uses_reported_ceiling(){let d=Display{minimum_interval:1./120.,maximum_interval:1./48.,..Default::default()};assert!((d.target_hz()-120.).abs()<1e-9);}
 #[test] fn unknown_or_invalid_metadata_falls_back(){for hz in [0.,-1.,f64::NAN,f64::INFINITY,10001.]{assert_eq!(Display{current_mode_hz:hz,maximum_hz:hz,..Default::default()}.target_hz(),60.);}}
 #[test] fn high_refresh_only_applies_to_active_opt_in_frames(){assert!(budget(true,true,120.)<Duration::from_millis(9));assert!(budget(true,true,165.)<Duration::from_millis(7));for (enabled,active) in [(false,true),(true,false),(false,false)]{assert_eq!(budget(enabled,active,120.),budget(false,false,60.));}}
 #[test] fn slow_display_keeps_audio_service_and_overrun_does_not_catch_up(){assert_eq!(budget(true,true,30.),budget(false,false,60.));assert!(budget(true,true,120.).checked_sub(Duration::from_millis(10)).is_none());}

 #[test]
 fn timer_oversleep_does_not_accumulate() {
     let mut clock = Clock::default();
     let origin = Instant::now();
     let mut start = origin;
     let period = budget(false, true, 60.);
     for step in 1..=120 {
         let deadline = clock.deadline(start, start + Duration::from_millis(10), period);
         assert_eq!(deadline, origin + period * step);
         start = deadline + Duration::from_micros(1200);
     }
 }

 #[test]
 fn stalls_rate_changes_and_keyboard_interruptions_start_new_deadlines() {
     let mut stats = Stats::default();
     let start = Instant::now();
     let period = budget(true, true, 120.);
     let stalled = start + period * 3;
     assert!(stats.clock.deadline(start, stalled, period) <= stalled);
     assert_eq!(stats.clock.deadline(stalled, stalled, period), stalled + period);
     let late = stalled + period + Duration::from_millis(1);
     stats.interrupt();
     assert_eq!(stats.clock.deadline(late, late, period), late + period);
     let changed = late + period + Duration::from_millis(1);
     assert_eq!(stats.clock.deadline(changed, changed, period * 2), changed + period * 2);
 }

 #[test]
 fn only_repeated_drawable_stalls_reduce_the_scheduled_rate() {
     let mut surface = SurfacePacing::default();
     let native = budget(true, true, 120.);
     for i in 0..SAMPLE_COUNT {
         let work = Duration::from_millis(if i % 2 == 0 { 11 } else { 21 });
         assert_eq!(surface.period(native, 1, work, if i == 1 { 10. } else { 0. }), native);
     }
     for _ in 0..SAMPLE_COUNT {
         assert_eq!(surface.period(native, 1, Duration::from_millis(16), 6.), native);
     }
     for i in 0..SAMPLE_COUNT {
         let (work, wait) = if i % 2 == 0 { (11, 1.) } else { (21, 10.) };
         let period = surface.period(native, 1, Duration::from_millis(work), wait);
         assert_eq!(period, if i + 1 == SAMPLE_COUNT { native * 2 } else { native });
     }
     for i in 0..(SAMPLE_COUNT * 3) {
         let period = surface.period(native, 1, Duration::from_millis(6), 0.);
         assert_eq!(period, if i + 1 == SAMPLE_COUNT * 3 { native } else { native * 2 });
     }
 }

 #[test]
 fn prior_completion_waits_also_detect_bursty_delivery_without_a_profiler() {
     assert_eq!(backpressure_ms(&Value::Null), 0.);
     for (acquire, prior) in [(0., 8.), (1., 7.), (8., 0.)] {
         let mut surface = SurfacePacing::default();
         let native = budget(true, true, 120.);
         let window = json!({"draw_status":{"surface_acquire":{
             "call_wall_ms":acquire, "prior_frame_wait_ms":prior
         }}});
         assert_eq!(backpressure_ms(&window), 8.);
         for _ in 0..SAMPLE_COUNT / 2 {
             surface.period(native, 1, Duration::from_millis(12), 0.);
             surface.period(native, 1, Duration::from_millis(21), backpressure_ms(&window));
         }
         assert_eq!(surface.divisor, 2);
     }
 }

 #[test]
 fn display_switch_and_idle_reset_surface_history() {
     let mut surface = SurfacePacing::default();
     let native = budget(true, true, 144.);
     for display in [1, 2] {
         for i in 0..SAMPLE_COUNT {
             let (work, wait) = if i % 2 == 0 { (10, 0.) } else { (18, 7.) };
             let period = surface.period(native, display, Duration::from_millis(work), wait);
             assert_eq!(period, if i + 1 == SAMPLE_COUNT { native * 2 } else { native });
         }
     }
     let idle = budget(true, false, 144.);
     assert_eq!(surface.period(idle, 2, Duration::ZERO, 0.), idle);
     assert_eq!(surface.period(native, 2, Duration::ZERO, 0.), native);
 }
}
