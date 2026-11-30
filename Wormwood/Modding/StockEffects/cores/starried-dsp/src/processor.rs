#![allow(non_upper_case_globals)]
use crate::params::*;
use crate::{finite, CEngine, CParams, QEngine, QParams, Stereo, TEngine, TParams, Telemetry, PI};
#[derive(Clone, Copy, Debug)]
pub struct ParameterPoint {
    pub offset: usize,
    pub value: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct ParameterLane<'a> {
    pub id: usize,
    pub points: &'a [ParameterPoint],
}
pub struct Processor {
    q: QEngine,
    r: CEngine,
    t: TEngine,
    values: Values,
    sr: f64,
    limit_gain: f64,
    release: f64,
    bypass: f64,
    bypass_step: f64,
    weights: [f64; 3],
    selected: usize,
    weight_sum: f64,
    weights_moving: bool,
    chain_order: [usize; 3],
    desired_order: [usize; 3],
    chain_gate: f64,
    order_dirty: bool,
    order_pending: bool,
    look: usize,
    clock: u64,
    audio_delay: Vec<Stereo>,
    dry_delay: Vec<Stereo>,
    peak_queue: Vec<f64>,
    peak_time: Vec<u64>,
    head: usize,
    tail: usize,
    delay_write: usize,
    delay_read: usize,
    test_remaining: u32,
    test_total: u32,
    noise: u32,
    dirty: u8,
    restoring: bool,
    // Cleared only by a full reset; never re-enters the empty path during a tail.
    pristine: bool,
}
impl Processor {
    pub fn new(sr: f64) -> Result<Self, &'static str> {
        if !sr.is_finite() || !(8000.0..=384000.0).contains(&sr) {
            return Err("sample rate must be 8000..384000 Hz");
        };
        let look = (0.003 * sr).round().max(1.) as usize;
        let mut p = Self {
            q: QEngine::new(sr),
            r: CEngine::new(sr),
            t: TEngine::new(sr),
            values: default_values(),
            sr,
            limit_gain: 1.,
            release: 1. - (-1. / (0.12 * sr)).exp(),
            bypass: 0.,
            bypass_step: 1. / (0.01 * sr),
            weights: [1.; 3],
            selected: 0,
            weight_sum: 3.,
            weights_moving: false,
            chain_order: [0, 1, 2],
            desired_order: [0, 1, 2],
            chain_gate: 1.,
            order_dirty: true,
            order_pending: false,
            look,
            clock: 0,
            audio_delay: vec![Stereo::default(); look + 1],
            dry_delay: vec![Stereo::default(); look + 1],
            peak_queue: vec![0.; look + 3],
            peak_time: vec![0; look + 3],
            head: 0,
            tail: 0,
            delay_write: 0,
            delay_read: 0,
            test_remaining: 0,
            test_total: 0,
            noise: 2463534242,
            dirty: 7,
            restoring: false,
            pristine: true,
        };
        p.sync();
        p.reset_delays();
        Ok(p)
    }
    pub fn latency_samples(&self) -> usize {
        self.look
    }
    /// Direct engine access conservatively disables pristine-silence skipping.
    pub fn engines_mut(&mut self) -> (&mut QEngine, &mut CEngine, &mut TEngine) {
        self.pristine = false;
        (&mut self.q, &mut self.r, &mut self.t)
    }
    pub fn tail_samples(&self) -> u64 {
        (self.sr * 180.) as u64
    }
    pub fn values(&self) -> &Values {
        &self.values
    }
    pub fn parameter(&self, id: usize) -> Option<f64> {
        definition(id).map(|_| self.values[id])
    }
    pub fn state(&self) -> Vec<u8> {
        encode_state(&self.values)
    }
    pub fn set_state(&mut self, state: &[u8]) -> Result<(), &'static str> {
        let v = decode_state(state)?;
        self.set_values(v)
    }
    /// Apply a preset without clearing audio, matching the running plugin's pending-state path.
    pub fn set_values(&mut self, v: Values) -> Result<(), &'static str> {
        if !valid_values(&v) {
            return Err("invalid parameter values");
        }
        self.restoring = true;
        for d in DEFINITIONS {
            if d.scale != Scale::Action {
                self.set_parameter(d.id, v[d.id]);
            }
        }
        self.restoring = false;
        self.sync();
        Ok(())
    }
    pub fn hard_reset(&mut self) {
        self.dirty = 7;
        self.sync();
        self.q.hard_reset();
        self.r.hard_reset();
        self.t.hard_reset();
        self.reset_delays();
    }
    pub fn telemetry(&self, engine: usize) -> Option<Telemetry> {
        match engine {
            0 => Some(self.q.telemetry()),
            1 => Some(self.r.telemetry()),
            2 => Some(self.t.telemetry()),
            _ => None,
        }
    }
    pub fn selected_engine(&self) -> usize {
        self.selected
    }
    pub fn limiting_gain(&self) -> f64 {
        self.limit_gain
    }
    fn reset_delays(&mut self) {
        self.pristine = true;
        self.audio_delay.fill(Stereo::default());
        self.dry_delay.fill(Stereo::default());
        self.peak_queue.fill(0.);
        self.peak_time.fill(0);
        self.clock = 0;
        self.head = 0;
        self.tail = 0;
        self.delay_write = 0;
        self.delay_read = 0;
        self.limit_gain = 1.;
        self.test_remaining = 0;
        self.weight_sum = 0.;
        for e in 0..3 {
            self.weights[e] = if self.values[BranchEnabled0 + e] > 0.5 {
                1.
            } else {
                0.
            };
            self.weight_sum += self.weights[e];
        }
        self.weights_moving = false;
        self.order_dirty = true;
        self.update_order(true);
        self.chain_gate = 1.;
        self.order_pending = false;
        self.bypass = self.values[Bypass];
    }
    fn sync(&mut self) {
        let v = &self.values;
        if self.dirty & 1 != 0 {
            self.q.set_params(QParams {
                space: plain(v, QSpace),
                decay: plain(v, QDecay),
                flux: plain(v, QFlux),
                damping: plain(v, QDamping),
                wet: plain(v, QWet),
                level: plain(v, QLevel),
            });
        }
        if self.dirty & 2 != 0 {
            self.r.set_params(CParams {
                size: plain(v, CSize),
                decay: plain(v, CDecay),
                damping: plain(v, CDamping),
                motion: plain(v, CMotion),
                drive: plain(v, CDrive),
                character: plain(v, CCharacter),
                wet: plain(v, CWet),
                level: plain(v, CLevel),
                cnot: plain(v, CCnot) > 0.5,
            });
        }
        if self.dirty & 4 != 0 {
            self.t.set_params(TParams {
                size: plain(v, TSize),
                decay: plain(v, TDecay),
                heat: plain(v, THeat),
                cooling: plain(v, TCooling),
                motion: plain(v, TMotion),
                color: plain(v, TColor),
                wet: plain(v, TWet),
                output: plain(v, TOutput),
                speed: plain(v, TSpeed),
                momentum: plain(v, TMomentum),
                tension: plain(v, TTension),
                curiosity: plain(v, TCuriosity),
                damping: plain(v, TDamping),
                width: plain(v, TWidth),
                predelay: plain(v, TPredelay),
                input: plain(v, TInput),
                mode: plain(v, TMode) as i32,
                freeze: plain(v, THold) > 0.5,
            });
        }
        self.dirty = 0;
    }
    fn reset_engine(&mut self, e: usize, hard: bool) {
        match (e, hard) {
            (0, true) => self.q.hard_reset(),
            (0, false) => self.q.clear(),
            (1, true) => self.r.hard_reset(),
            (1, false) => self.r.clear(),
            (_, true) => self.t.hard_reset(),
            (_, false) => self.t.clear(),
        }
    }
    fn set_branch(&mut self, e: usize, enabled: f64) {
        let id = BranchEnabled0 + e;
        let v = if enabled > 0.5 { 1. } else { 0. };
        let newly = v > 0.5 && self.values[id] < 0.5;
        if v != self.values[id] {
            self.weights_moving = true
        }
        self.values[id] = v;
        if newly && self.weights[e] < 1e-6 {
            self.reset_engine(e, true)
        }
    }
    fn solo_engine(&mut self, e: usize) {
        for j in 0..3 {
            self.set_branch(j, if e == j { 1. } else { 0. })
        }
        self.values[ParallelMode] = 0.;
    }
    fn update_order(&mut self, immediate: bool) {
        if !self.order_dirty {
            return;
        }
        self.order_dirty = false;
        let mut proposed = [0; 3];
        let mut seen = [false; 3];
        for slot in 0..3 {
            let e = plain(&self.values, OrderSlot0 + slot) as usize;
            if e >= 3 || seen[e] {
                return;
            }
            seen[e] = true;
            proposed[slot] = e;
        }
        self.desired_order = proposed;
        if immediate {
            self.chain_order = proposed;
            self.order_pending = false;
            self.chain_gate = 1.;
        } else {
            let audible =
                |e: usize| self.weights[e] > 1e-6 || self.values[BranchEnabled0 + e] > 0.5;
            let mut old = [0; 3];
            let mut new = [0; 3];
            let mut old_n = 0;
            let mut new_n = 0;
            for e in self.chain_order {
                if audible(e) {
                    old[old_n] = e;
                    old_n += 1
                }
            }
            for e in proposed {
                if audible(e) {
                    new[new_n] = e;
                    new_n += 1
                }
            }
            if old_n == new_n && old == new {
                self.chain_order = proposed;
                self.order_pending = false;
            } else {
                self.order_pending = proposed != self.chain_order;
            }
        }
    }
    pub fn set_parameter(&mut self, id: usize, mut v: f64) {
        let Some(d) = definition(id) else { return };
        if !v.is_finite() {
            return;
        }
        v = v.clamp(0., 1.);
        if id == LegacyEngine || id == SevenEngine {
            self.values[id] = v;
            if !self.restoring {
                let target = d.plain(v) as usize;
                if target < 3 {
                    if id == LegacyEngine || self.values[ParallelMode] < 0.5 {
                        self.solo_engine(target)
                    }
                    self.values[LegacyEngine] = target as f64 / 2.;
                    self.values[SevenEngine] = target as f64 / 6.;
                    self.set_parameter(Engine, target as f64 / 2.);
                }
            }
            return;
        }
        if (BranchEnabled0..BranchEnabled0 + 3).contains(&id) {
            if !self.restoring {
                self.values[ParallelMode] = 1.
            }
            self.set_branch(id - BranchEnabled0, v);
            return;
        }
        if d.scale == Scale::Action {
            if v > 0.5 && self.values[id] < 0.5 {
                self.command(id)
            }
            self.values[id] = v;
            return;
        }
        if d.scale == Scale::Metadata {
            self.values[id] = v;
            if id == QPattern {
                self.q.set_seed(d.plain(v) as u32)
            }
            if id == TPattern {
                self.t.set_seed(d.plain(v) as u32)
            }
            return;
        }
        if d.scale == Scale::Choice || d.scale == Scale::Boolean {
            v = d.normalized(d.plain(v))
        }
        if id == Engine && !self.restoring {
            let next = d.plain(v) as usize;
            self.values[LegacyEngine] = next as f64 / 2.;
            self.values[SevenEngine] = next as f64 / 6.;
            if self.values[ParallelMode] < 0.5 {
                self.solo_engine(next)
            }
        }
        if self.values[id] == v {
            return;
        }
        self.values[id] = v;
        if (QSpace..=QLevel).contains(&id) {
            self.dirty |= 1
        } else if (CSize..=CCnot).contains(&id) {
            self.dirty |= 2
        } else if (TSize..=THold).contains(&id) {
            self.dirty |= 4
        }
        if (OrderSlot0..OrderSlot0 + 3).contains(&id) {
            self.order_dirty = true
        }
        if id == Engine {
            self.selected = plain(&self.values, Engine) as usize
        }
    }
    pub fn command(&mut self, id: usize) {
        match id {
            ClearTail => self.reset_engine(self.selected, false),
            NewPattern => {
                if self.selected == 0 {
                    self.q.new_pattern();
                    self.values[QPattern] = definition(QPattern)
                        .unwrap()
                        .normalized(self.q.seed() as f64)
                } else if self.selected == 2 {
                    self.t.new_pattern();
                    self.values[TPattern] = definition(TPattern)
                        .unwrap()
                        .normalized(self.t.seed() as f64)
                }
            }
            DumpHeat => self.t.dump_heat(),
            TestBurst => {
                self.noise = 2463534242;
                self.test_total = (0.016 * self.sr) as u32;
                self.test_remaining = self.test_total;
            }
            _ => {}
        }
    }
    fn protect(&mut self, mut x: Stereo) -> Stereo {
        if !x.l.is_finite() || !x.r.is_finite() {
            x = Stereo::default();
            for e in 0..3 {
                self.reset_engine(e, false)
            }
        }
        let qs = self.peak_queue.len();
        self.audio_delay[self.delay_write] = x;
        let peak = x.l.abs().max(x.r.abs());
        while self.head != self.tail {
            let j = if self.tail == 0 {
                qs - 1
            } else {
                self.tail - 1
            };
            if self.peak_queue[j] > peak {
                break;
            }
            self.tail = j;
        }
        self.peak_queue[self.tail] = peak;
        self.peak_time[self.tail] = self.clock;
        self.tail += 1;
        if self.tail == qs {
            self.tail = 0
        }
        while self.head != self.tail
            && self.clock > self.look as u64
            && self.peak_time[self.head] < self.clock - self.look as u64
        {
            self.head += 1;
            if self.head == qs {
                self.head = 0
            }
        }
        let mx = self.peak_queue[self.head];
        let target = if mx > 0.8 { 0.8 / mx } else { 1. };
        self.limit_gain = if target < self.limit_gain {
            target
        } else {
            self.limit_gain + (target - self.limit_gain) * self.release
        };
        if self.clock < self.look as u64 {
            return Stereo::default();
        }
        let y = self.audio_delay[self.delay_read];
        Stereo {
            l: y.l * self.limit_gain,
            r: y.r * self.limit_gain,
        }
    }
    pub fn has_signal_history(&self) -> bool {
        !self.pristine
    }
    /// Render a block through the complete graph without per-sample idle checks.
    /// Silence skipping stays disabled until a full reset, including after tails.
    pub fn active_block(&mut self) -> ActiveBlock<'_> {
        self.pristine = false;
        ActiveBlock { processor: self }
    }
    #[inline(always)]
    pub fn tick(&mut self, l: f64, r: f64) -> Stereo {
        if self.pristine && l == 0. && r == 0. && self.test_remaining == 0 {
            self.tick_mode::<true>(l, r)
        } else {
            self.pristine = false;
            self.tick_mode::<false>(l, r)
        }
    }
    #[inline(never)]
    fn tick_mode<const EMPTY: bool>(&mut self, mut l: f64, mut r: f64) -> Stereo {
        self.sync();
        l = finite(l);
        r = finite(r);
        self.dry_delay[self.delay_write] = Stereo { l, r };
        if self.test_remaining != 0 {
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let env = (PI * self.test_remaining as f64 / self.test_total as f64).sin();
            let x = 0.35 * (self.noise as f64 / 2147483648. - 1.) * env;
            l += x;
            r += x * 0.93;
            self.test_remaining -= 1;
        }
        self.update_order(false);
        let reorder_step = 1. / (0.005 * self.sr);
        if self.order_pending || self.chain_gate < 1. {
            self.chain_gate = (self.chain_gate
                + if self.order_pending {
                    -reorder_step
                } else {
                    reorder_step
                })
            .clamp(0., 1.);
            if self.order_pending && self.chain_gate <= 0. {
                self.chain_order = self.desired_order;
                self.order_pending = false;
            }
        }
        if self.weights_moving {
            let fade_step = 1. / (0.04 * self.sr);
            self.weight_sum = 0.;
            self.weights_moving = false;
            for j in 0..3 {
                let target = if self.values[BranchEnabled0 + j] > 0.5 {
                    1.
                } else {
                    0.
                };
                self.weights[j] += (target - self.weights[j]).clamp(-fade_step, fade_step);
                self.weight_sum += self.weights[j];
                self.weights_moving |= self.weights[j] != target;
            }
        }
        let mut mixed = Stereo { l, r };
        for j in self.chain_order {
            if self.weights[j] > 0. {
                let y = match j {
                    0 => {
                        if EMPTY {
                            self.q.tick_silent(mixed.l, mixed.r)
                        } else {
                            self.q.tick(mixed.l, mixed.r)
                        }
                    }
                    1 => {
                        if EMPTY {
                            self.r.tick_silent(mixed.l, mixed.r)
                        } else {
                            self.r.tick(mixed.l, mixed.r)
                        }
                    }
                    _ => {
                        if EMPTY {
                            self.t.tick_silent(mixed.l, mixed.r)
                        } else {
                            self.t.tick(mixed.l, mixed.r)
                        }
                    }
                };
                mixed.l += (y.l - mixed.l) * self.weights[j];
                mixed.r += (y.r - mixed.r) * self.weights[j];
            }
        }
        if self.weight_sum > 0. {
            mixed.l *= self.chain_gate;
            mixed.r *= self.chain_gate
        }
        let mut safe = self.protect(mixed);
        let dry = if self.clock >= self.look as u64 {
            self.dry_delay[self.delay_read]
        } else {
            Stereo::default()
        };
        let bridge = (1. - self.weight_sum).clamp(0., 1.);
        if bridge >= 1. {
            safe = dry
        } else if bridge > 0. {
            safe.l += (dry.l - safe.l) * bridge;
            safe.r += (dry.r - safe.r) * bridge;
        }
        if self.bypass != self.values[Bypass] {
            self.bypass +=
                (self.values[Bypass] - self.bypass).clamp(-self.bypass_step, self.bypass_step)
        }
        if self.bypass >= 1. {
            safe = dry
        } else if self.bypass > 0. {
            safe.l += (dry.l - safe.l) * self.bypass;
            safe.r += (dry.r - safe.r) * self.bypass;
        }
        safe.l = finite(safe.l);
        safe.r = finite(safe.r);
        self.clock += 1;
        let ds = self.dry_delay.len();
        self.delay_write += 1;
        if self.delay_write == ds {
            self.delay_write = 0
        }
        if self.clock > self.look as u64 {
            self.delay_read += 1;
            if self.delay_read == ds {
                self.delay_read = 0
            }
        }
        safe
    }
    pub fn process_stereo(&mut self, left: &mut [f64], right: &mut [f64]) {
        assert_eq!(left.len(), right.len());
        if self.pristine {
            for (l, r) in left.iter_mut().zip(right) {
                let y = self.tick(*l, *r);
                *l = y.l;
                *r = y.r;
            }
        } else {
            for (l, r) in left.iter_mut().zip(right) {
                let y = self.tick_mode::<false>(*l, *r);
                *l = y.l;
                *r = y.r;
            }
        }
    }
    /// Block automation matches the original interpolation from previous sample offset -1.
    /// Point offsets must be sorted within each lane; malformed lanes are ignored.
    pub fn process_automated(
        &mut self,
        left: &mut [f64],
        right: &mut [f64],
        lanes: &[ParameterLane<'_>],
    ) {
        assert_eq!(left.len(), right.len());
        let n = left.len();
        let mut indices = [0usize; ParamCapacity];
        let mut prev_offset = [-1isize; ParamCapacity];
        let mut prev_value = [0.; ParamCapacity];
        for (k, lane) in lanes.iter().take(ParamCapacity).enumerate() {
            if lane.id < ParamCapacity {
                prev_value[k] = self.values[lane.id];
            }
        }
        for i in 0..n {
            for (lane_num, lane) in lanes.iter().take(ParamCapacity).enumerate() {
                let Some(def) = definition(lane.id) else {
                    continue;
                };
                if lane.points.windows(2).any(|w| w[0].offset > w[1].offset) {
                    continue;
                }
                let at = &mut indices[lane_num];
                while *at < lane.points.len()
                    && lane.points[*at].offset.min(n.saturating_sub(1)) <= i
                {
                    let point = lane.points[*at];
                    self.set_parameter(lane.id, point.value);
                    prev_offset[lane_num] = point.offset.min(n.saturating_sub(1)) as isize;
                    prev_value[lane_num] = point.value;
                    *at += 1;
                }
                if *at < lane.points.len()
                    && (def.scale == Scale::Linear || def.scale == Scale::Log)
                {
                    let point = lane.points[*at];
                    let offset = point.offset.min(n.saturating_sub(1)) as isize;
                    if offset > prev_offset[lane_num] {
                        let fraction = (i as isize - prev_offset[lane_num]) as f64
                            / (offset - prev_offset[lane_num]) as f64;
                        self.set_parameter(
                            lane.id,
                            prev_value[lane_num] + (point.value - prev_value[lane_num]) * fraction,
                        );
                    }
                }
            }
            let y = self.tick(left[i], right[i]);
            left[i] = y.l;
            right[i] = y.r;
        }
    }
}

/// A full-processing block scope. Dropping it conservatively retains history,
/// even if the processor was reset and then fed new audio inside this scope.
pub struct ActiveBlock<'a> {
    processor: &'a mut Processor,
}
impl ActiveBlock<'_> {
    #[inline(always)]
    pub fn tick(&mut self, l: f64, r: f64) -> Stereo {
        self.processor.tick_mode::<false>(l, r)
    }
}
impl std::ops::Deref for ActiveBlock<'_> {
    type Target = Processor;
    fn deref(&self) -> &Processor {
        self.processor
    }
}
impl std::ops::DerefMut for ActiveBlock<'_> {
    fn deref_mut(&mut self) -> &mut Processor {
        self.processor
    }
}
impl Drop for ActiveBlock<'_> {
    fn drop(&mut self) {
        self.processor.pristine = false;
    }
}
