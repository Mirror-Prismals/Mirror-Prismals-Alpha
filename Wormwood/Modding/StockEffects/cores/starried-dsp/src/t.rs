use crate::{bounded, finite, Stereo, Telemetry, TAU};
#[derive(Clone, Copy, Debug)]
pub struct TParams {
    pub size: f64,
    pub decay: f64,
    pub wet: f64,
    pub speed: f64,
    pub momentum: f64,
    pub color: f64,
    pub tension: f64,
    pub curiosity: f64,
    pub damping: f64,
    pub width: f64,
    pub predelay: f64,
    pub motion: f64,
    pub input: f64,
    pub output: f64,
    pub heat: f64,
    pub cooling: f64,
    pub mode: i32,
    pub freeze: bool,
}
impl Default for TParams {
    fn default() -> Self {
        Self {
            size: 0.48,
            decay: 5.5,
            wet: 0.42,
            speed: 0.5,
            momentum: 0.7,
            color: 0.35,
            tension: 0.42,
            curiosity: 0.35,
            damping: 0.45,
            width: 0.9,
            predelay: 18.,
            motion: 0.6,
            input: 0.,
            output: -9.,
            heat: 0.65,
            cooling: 3.,
            mode: 0,
            freeze: false,
        }
    }
}
const TIMES: [f64; 8] = [0.029, 0.037, 0.043, 0.053, 0.061, 0.071, 0.083, 0.097];
const IN_R: [f64; 8] = [1., -1., 1., -1., 1., -1., 1., -1.];
const OUT_L: [f64; 8] = [1., 1., -1., -1., 1., 1., -1., -1.];
const OUT_R: [f64; 8] = [1., -1., -1., 1., -1., 1., 1., -1.];
const PAIRS: [[usize; 2]; 8] = [
    [0, 1],
    [1, 2],
    [0, 2],
    [4, 5],
    [5, 6],
    [4, 6],
    [2, 6],
    [3, 7],
];
const INV_ROOT_8: f64 = 0.35355339059327376220042218105242;
#[inline(always)]
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
#[inline(always)]
fn rotate<const N: usize>(a: &mut [f64; N], i: usize, j: usize, c: f64, s: f64) {
    let (x, y) = (a[i], a[j]);
    a[i] = c * x - s * y;
    a[j] = s * x + c * y;
}
#[inline(always)]
fn cayley(a: &mut [f64; 8], i: usize, j: usize, t: f64) {
    let reciprocal = 1. / (1. + t * t);
    rotate(a, i, j, (1. - t * t) * reciprocal, 2. * t * reciprocal)
}
#[inline(always)]
fn hadamard(a: &mut [f64; 8]) {
    let mut h = 1;
    while h < 8 {
        for i in (0..8).step_by(h * 2) {
            for j in i..i + h {
                let (x, y) = (a[j], a[j + h]);
                a[j] = x + y;
                a[j + h] = x - y;
            }
        }
        h *= 2;
    }
    for x in a {
        *x *= INV_ROOT_8
    }
}
#[inline(always)]
fn coloring(a: &mut [f64; 8], amount: f64, mode: i32) {
    if amount < 1e-6 || mode == 0 {
        return;
    }
    if mode == 2 {
        let d = 1. + amount * 22.;
        for x in a {
            *x = mix(*x, (d * *x).sin() / d, amount)
        }
    } else if mode == 1 {
        cayley(a, 0, 1, amount * 5. * (a[2] - a[3]));
        cayley(a, 1, 2, amount * 4. * a[0]);
        cayley(a, 4, 5, amount * 5. * (a[6] + a[7]));
        cayley(a, 5, 6, -amount * 4. * a[4]);
    } else {
        cayley(a, 0, 4, amount * 9. * (a[1] * a[5] + a[2]));
        cayley(a, 1, 5, amount * 9. * (a[2] * a[6] - a[3]));
        cayley(a, 2, 6, amount * 9. * (a[0] * a[4] + a[7]));
    }
}
#[derive(Default)]
struct Mechanics {
    pos: [f64; 6],
    q: [f64; 6],
    velocity: [f64; 6],
    energy: [f64; 6],
    seed: u32,
    clock: f64,
    total_energy: f64,
    heat_in: f64,
    heat_out: f64,
    supplied: f64,
    dissipated: f64,
    speed_cache: Option<(f64, f64)>,
    cooling_cache: Option<(f64, f64)>,
    cooling_lambda: [f64; 6],
    cooling_loss: [f64; 6],
}
impl Mechanics {
    fn reset(&mut self) {
        self.pos.fill(0.);
        self.q.fill(0.);
        self.velocity.fill(0.);
        self.energy.fill(0.);
        self.clock = 0.;
        self.total_energy = 0.;
        self.heat_in = 0.;
        self.heat_out = 0.;
        self.supplied = 0.;
        self.dissipated = 0.;
    }
    fn step(&mut self, dt: f64, p: TParams, input_power: f64, bands: [f64; 6]) {
        let cool = [1.4, 0.8, 0.4, 1.65, 1., 0.5];
        let frequency = [0.76, 0.94, 1.13, 0.83, 1.06, 1.28];
        let heat_pairs = [[0, 3], [1, 4], [2, 5], [0, 1], [1, 2], [3, 4], [4, 5]];
        // Parameters can settle for millions of samples. Reuse identical libm
        // results rather than reevaluating the same powers/exponentials.
        let speed = match self.speed_cache {
            Some((parameter, value)) if parameter == p.speed => value,
            _ => {
                let value = 0.1 * 120_f64.powf(p.speed);
                self.speed_cache = Some((p.speed, value));
                value
            }
        };
        let budget = 1024. * p.heat * p.heat * p.heat * input_power.max(0.);
        let before = self.total_energy;
        self.clock += dt * speed;
        // Zero energy implies all q/velocity components were reset or flushed
        // to zero by the ordinary step below. With no heat budget they cannot
        // evolve. Preserve clock, frozen positions and cumulative counters.
        if budget == 0. && self.total_energy == 0. {
            self.q.fill(0.);
            self.velocity.fill(0.);
            self.energy.fill(0.);
            if !p.freeze {
                self.pos.fill(0.);
            }
            self.heat_in = 0.;
            self.heat_out = 0.;
            return;
        }
        if self.cooling_cache != Some((p.cooling, dt)) {
            for i in 0..6 {
                self.cooling_lambda[i] = 2_f64.ln() / (p.cooling * cool[i]);
                self.cooling_loss[i] = -(-self.cooling_lambda[i] * dt).exp_m1();
            }
            self.cooling_cache = Some((p.cooling, dt));
        }
        let band_total = bands.iter().map(|x| x.max(0.)).sum::<f64>();
        for i in 0..6 {
            let old = (self.q[i] * self.q[i] + self.velocity[i] * self.velocity[i]) / 6.25;
            let share = if band_total > 1e-20 {
                bands[i].max(0.) / band_total
            } else {
                1. / 6.
            };
            let lambda = self.cooling_lambda[i];
            let loss = self.cooling_loss[i];
            let next = (old * (1. - loss) + budget * share * loss / lambda).min(1.);
            if old > 1e-24 {
                let scale = (next / old).sqrt();
                self.q[i] *= scale;
                self.velocity[i] *= scale;
            } else if next > 0. {
                let phase = (self.seed % 65536) as f64 * 0.731
                    + i as f64 * 1.047
                    + p.curiosity * (self.clock * 0.31 + i as f64).sin();
                let radius = 2.5 * next.sqrt();
                self.q[i] = radius * phase.sin();
                self.velocity[i] = radius * phase.cos();
            } else {
                self.q[i] = 0.;
                self.velocity[i] = 0.;
            }
            let wander =
                1. + 0.25 * p.curiosity * (self.clock * (0.19 + i as f64 * 0.023) + i as f64).sin();
            let hz = (speed
                * (0.2 + 1.8 * p.tension)
                * frequency[i]
                * (0.2 + 0.8 * next.sqrt())
                * wander)
                .min(35.);
            let angle = TAU * hz * dt;
            let (c, s) = (angle.cos(), angle.sin());
            let (x, v) = (self.q[i], self.velocity[i]);
            self.q[i] = c * x + s * v;
            self.velocity[i] = -s * x + c * v;
            self.velocity[i] *=
                (-dt * (0.04 + 0.7 * (1. - p.momentum) * (1. - p.momentum) * TAU * hz)).exp();
        }
        let exchange = dt * speed * (0.05 + 0.9 * p.color) * (0.15 + 0.85 * p.curiosity);
        for (j, pair) in heat_pairs.iter().enumerate() {
            let angle = exchange
                * (self.clock * 0.17 + j as f64 * 0.91 + (self.seed % 65536) as f64 * 0.07).sin();
            let (c, s) = (angle.cos(), angle.sin());
            rotate(&mut self.q, pair[0], pair[1], c, s);
            rotate(&mut self.velocity, pair[0], pair[1], c, s);
        }
        self.total_energy = 0.;
        for i in 0..6 {
            let mut e = (self.q[i] * self.q[i] + self.velocity[i] * self.velocity[i]) / 6.25;
            if e > 1. {
                let scale = 1. / e.sqrt();
                self.q[i] *= scale;
                self.velocity[i] *= scale;
                e = 1.;
            }
            if e < 1e-16 {
                self.q[i] = 0.;
                self.velocity[i] = 0.;
                e = 0.;
            }
            self.energy[i] = e;
            self.total_energy += e;
            if !p.freeze {
                self.pos[i] = self.q[i]
            }
        }
        self.heat_in = budget;
        self.heat_out = ((before + budget * dt - self.total_energy) / dt).max(0.);
        self.supplied += budget * dt;
        self.dissipated += self.heat_out * dt;
    }
}
struct Tank {
    lines: [Vec<f64>; 8],
    length: [usize; 8],
    at: [usize; 8],
    filter: [f64; 8],
    a: [f64; 8],
    gain: [f64; 8],
    inject: [f64; 8],
    size: f64,
    leak: f64,
    out_l: f64,
    out_r: f64,
    energy: f64,
    tuned_decay: f64,
    tuned_rate: f64,
}
impl Default for Tank {
    fn default() -> Self {
        Self {
            lines: Default::default(),
            length: [0; 8],
            at: [0; 8],
            filter: [0.; 8],
            a: [0.; 8],
            gain: [0.; 8],
            inject: [0.; 8],
            size: 0.48,
            leak: 0.,
            out_l: 0.,
            out_r: 0.,
            energy: 0.,
            tuned_decay: -1.,
            tuned_rate: -1.,
        }
    }
}
impl Tank {
    fn clear(&mut self) {
        for line in &mut self.lines {
            line.fill(0.)
        }
        self.at.fill(0);
        self.filter.fill(0.);
        self.a.fill(0.);
        self.energy = 0.;
        self.out_l = 0.;
        self.out_r = 0.;
    }
    fn resize(&mut self, size: f64, sr: f64, next_prime: &[u32]) {
        self.size = size;
        self.tuned_decay = -1.;
        for i in 0..8 {
            let n = (((TIMES[i] * (0.35 + 1.8 * size) * sr + 0.5).floor() as usize) | 1).max(17);
            self.length[i] = next_prime[n] as usize;
        }
        self.clear();
    }
    fn tune(&mut self, decay: f64, sr: f64) {
        if decay == self.tuned_decay && sr == self.tuned_rate {
            return;
        }
        self.leak = (-6.907755 / (sr * decay.min(1.))).exp();
        for i in 0..8 {
            self.gain[i] = (-6.907755 * self.length[i] as f64 / (sr * decay)).exp();
            self.inject[i] = (1. - self.gain[i] * self.gain[i]).max(0.).sqrt() * INV_ROOT_8;
        }
        self.tuned_decay = decay;
        self.tuned_rate = sr;
    }
    #[inline(always)]
    fn tick<const EMPTY: bool>(&mut self, l: f64, r: f64, p: TParams, cs: [f64; 8], sn: [f64; 8]) {
        if EMPTY {
            for i in 0..8 {
                self.at[i] += 1;
                if self.at[i] >= self.length[i] {
                    self.at[i] = 0;
                }
            }
            self.out_l = 0.;
            self.out_r = 0.;
            self.energy = 0.;
            return;
        }
        let k = 0.5 * p.damping;
        let (mut left, mut right, mut e) = (0., 0., 0.);
        for i in 0..8 {
            let x = self.lines[i][self.at[i]];
            let z = self.filter[i];
            self.a[i] = (1. - k) * x + k * z;
            self.filter[i] = (k * x + (1. - k) * z) * self.leak;
            left += OUT_L[i] * self.a[i];
            right += OUT_R[i] * self.a[i];
        }
        self.out_l = left * INV_ROOT_8;
        self.out_r = right * INV_ROOT_8;
        hadamard(&mut self.a);
        for i in 0..8 {
            rotate(&mut self.a, PAIRS[i][0], PAIRS[i][1], cs[i], sn[i]);
        }
        coloring(&mut self.a, p.color, p.mode);
        for i in 0..8 {
            self.a[i] = self.gain[i] * self.a[i] + self.inject[i] * (l + IN_R[i] * r);
            e += self.a[i] * self.a[i];
        }
        let guard = if e > 16. { 4. / e.sqrt() } else { 1. };
        for i in 0..8 {
            self.lines[i][self.at[i]] = self.a[i] * guard;
            self.at[i] += 1;
            if self.at[i] >= self.length[i] {
                self.at[i] = 0
            }
        }
        self.energy = e.min(16.) / 8.;
    }
}
#[derive(Default)]
struct Allpass {
    line: Vec<f64>,
    at: usize,
}
impl Allpass {
    fn clear(&mut self) {
        self.line.fill(0.);
        self.at = 0;
    }
    #[inline(always)]
    fn tick(&mut self, x: f64) -> f64 {
        let b = self.line[self.at];
        let y = b - 0.6 * x;
        self.line[self.at] = x + 0.6 * y;
        self.at += 1;
        if self.at == self.line.len() {
            self.at = 0
        }
        y
    }
}
#[derive(Default)]
pub struct TEngine {
    want: TParams,
    p: TParams,
    mechanics: Mechanics,
    tanks: [Tank; 2],
    diff: [[Allpass; 3]; 2],
    pre: [Vec<f64>; 2],
    next_prime: Vec<u32>,
    cs: [f64; 8],
    sn: [f64; 8],
    target_c: [f64; 8],
    target_s: [f64; 8],
    target_angle: [f64; 8],
    target_angle_valid: bool,
    activity: [f64; 8],
    bands: [f64; 6],
    dc: [f64; 2],
    previous: [f64; 2],
    low: [f64; 2],
    high: [f64; 2],
    sr: f64,
    rotation_a: f64,
    gain_a: f64,
    dc_r: f64,
    dc_g: f64,
    low_a: f64,
    high_a: f64,
    activity_a: f64,
    controls_dt: f64,
    controls_smooth: f64,
    delay_target: f64,
    fade_step: f64,
    delay: f64,
    input_gain: f64,
    output_gain: f64,
    sum: f64,
    fade: f64,
    size_wait: f64,
    last_size: f64,
    wet_gate: f64,
    gain_input: f64,
    gain_output: f64,
    pre_at: usize,
    count: u64,
    active: usize,
    faults: u32,
    prepared: bool,
    clear_pending: bool,
    has_processed: bool,
}
impl TEngine {
    pub fn new(sr: f64) -> Self {
        let mut e = Self::default();
        e.prepare(sr);
        e
    }
    fn is_prime(n: usize) -> bool {
        if n < 2 {
            return false;
        }
        if n == 2 {
            return true;
        }
        if n & 1 == 0 {
            return false;
        }
        let mut d = 3;
        while d * d <= n {
            if n % d == 0 {
                return false;
            }
            d += 2
        }
        true
    }
    fn make_prime_lookup(&mut self) {
        let mut largest = ((TIMES[7] * 2.15 * self.sr + 0.5).floor() as usize) | 1;
        largest = largest.max(17);
        while !Self::is_prime(largest) {
            largest += 2
        }
        let mut prime = vec![true; largest + 1];
        prime[0] = false;
        prime[1] = false;
        let mut i = 2;
        while i * i <= largest {
            if prime[i] {
                for j in (i * i..=largest).step_by(i) {
                    prime[j] = false
                }
            }
            i += 1;
        }
        self.next_prime = vec![0; largest + 1];
        let mut next = largest as u32;
        for n in (0..=largest).rev() {
            if prime[n] {
                next = n as u32
            }
            self.next_prime[n] = next;
        }
    }
    fn prime_samples(&self, samples: f64) -> usize {
        let n = (((samples + 0.5).floor() as usize) | 1).max(17);
        self.next_prime[n] as usize
    }
    fn clear_audio(&mut self) {
        for t in &mut self.tanks {
            t.clear()
        }
        for c in &mut self.diff {
            for d in c {
                d.clear()
            }
        }
        for a in &mut self.pre {
            a.fill(0.)
        }
        self.dc.fill(0.);
        self.previous.fill(0.);
        self.low.fill(0.);
        self.high.fill(0.);
        self.bands.fill(0.);
        self.activity.fill(0.);
        self.sum = 0.;
    }
    fn controls(&mut self, initial: bool) {
        let dt = self.controls_dt;
        let a = if initial { 1. } else { self.controls_smooth };
        macro_rules! sm{($($f:ident),*)=>{$(self.p.$f=mix(self.p.$f,self.want.$f,a);)*}}
        sm!(
            decay, wet, speed, momentum, color, tension, curiosity, damping, width, predelay,
            motion, input, output, heat, cooling
        );
        self.p.size = self.want.size;
        self.p.mode = self.want.mode;
        self.p.freeze = self.want.freeze;
        self.delay_target = self.p.predelay * self.sr / 1000.;
        if !initial {
            self.mechanics.step(dt, self.p, self.sum / 64., self.bands)
        }
        self.sum = 0.;
        self.bands.fill(0.);
        for i in 0..8 {
            let motion = if i < 6 {
                self.mechanics.pos[i]
            } else {
                (self.mechanics.pos[i - 6] - self.mechanics.pos[i - 3]) * 0.45
            };
            let angle = if i % 2 != 0 { -0.23 } else { 0.31 }
                + self.p.color * ((i % 3) as i32 - 1) as f64 * 0.6
                + self.p.motion * (0.25 + 0.9 * self.p.color) * motion;
            // Reuse the exact trig result while a target stays still. Bit keys
            // also distinguish signed zero, so this cannot change sin's sign.
            if !self.target_angle_valid || self.target_angle[i].to_bits() != angle.to_bits() {
                self.target_angle[i] = angle;
                self.target_c[i] = angle.cos();
                self.target_s[i] = angle.sin();
            }
            if initial {
                self.cs[i] = self.target_c[i];
                self.sn[i] = self.target_s[i];
            }
        }
        self.target_angle_valid = true;
        if (self.last_size - self.want.size).abs() > 0.002 {
            self.last_size = self.want.size;
            self.size_wait = 0.
        } else {
            self.size_wait += dt
        }
        if self.fade >= 1.
            && self.size_wait > 0.12
            && (self.tanks[self.active].size - self.want.size).abs() > 0.008
        {
            self.active = 1 - self.active;
            self.tanks[self.active].resize(self.want.size, self.sr, &self.next_prime);
            self.fade = 0.;
        }
        for t in &mut self.tanks {
            t.tune(self.p.decay, self.sr)
        }
        if self.p.input != self.gain_input {
            self.input_gain = 10_f64.powf(self.p.input / 20.);
            self.gain_input = self.p.input
        }
        if self.p.output != self.gain_output {
            self.output_gain = 10_f64.powf(self.p.output / 20.);
            self.gain_output = self.p.output
        }
    }
    fn snap_initial_params(&mut self) {
        self.p = self.want;
        for tank in &mut self.tanks {
            tank.resize(self.p.size, self.sr, &self.next_prime)
        }
        self.active = 0;
        self.fade = 1.;
        self.size_wait = 0.;
        self.last_size = self.p.size;
        self.delay = self.p.predelay * self.sr / 1000.;
        self.controls(true);
    }
    pub fn prepare(&mut self, sr: f64) {
        self.prepared = false;
        self.sr = if sr.is_finite() && sr > 0. {
            sr.clamp(8000., 384000.)
        } else {
            48000.
        };
        self.controls_dt = 64. / self.sr;
        self.controls_smooth = 1. - (-self.controls_dt / 0.04).exp();
        self.fade_step = 1. / (self.sr * 0.35);
        self.make_prime_lookup();
        self.p = self.want;
        for k in 0..2 {
            for i in 0..8 {
                self.tanks[k].lines[i] = vec![0.; self.prime_samples(TIMES[i] * 2.15 * self.sr)]
            }
            self.tanks[k].resize(self.p.size, self.sr, &self.next_prime);
        }
        let diffusion = [0.0031, 0.0053, 0.0097];
        for channel in 0..2 {
            for i in 0..3 {
                self.diff[channel][i].line = vec![
                    0.;
                    self.prime_samples(
                        diffusion[i] * self.sr * if channel != 0 { 1.117 } else { 1. }
                    )
                ];
            }
        }
        for a in &mut self.pre {
            *a = vec![0.; (self.sr * 0.2).ceil() as usize + 4]
        }
        self.rotation_a = 1. - (-1. / (self.sr * 0.012)).exp();
        self.gain_a = 1. - (-1. / (self.sr * 0.006)).exp();
        self.dc_r = (-TAU * 7. / self.sr).exp();
        self.dc_g = (1. + self.dc_r) / 2.;
        self.low_a = 1. - (-TAU * 300. / self.sr).exp();
        self.high_a = 1. - (-TAU * 3000. / self.sr).exp();
        self.activity_a = 1. - (-1. / (self.sr * 0.05)).exp();
        self.delay = self.p.predelay * self.sr / 1000.;
        self.pre_at = 0;
        self.active = 0;
        self.fade = 1.;
        self.size_wait = 0.;
        self.last_size = self.p.size;
        self.wet_gate = 1.;
        self.clear_pending = false;
        self.has_processed = false;
        self.count = 0;
        self.faults = 0;
        self.gain_input = f64::NAN;
        self.gain_output = f64::NAN;
        self.mechanics.seed = 1;
        self.mechanics.reset();
        self.clear_audio();
        self.controls(true);
        self.prepared = true;
    }
    pub fn set_params(&mut self, n: TParams) {
        macro_rules! b {
            ($f:ident,$l:expr,$h:expr) => {
                bounded(&mut self.want.$f, n.$f, $l, $h)
            };
        }
        b!(size, 0., 1.);
        b!(decay, 0.25, 24.);
        b!(wet, 0., 1.);
        b!(speed, 0., 1.);
        b!(momentum, 0., 1.);
        b!(color, 0., 1.);
        b!(tension, 0., 1.);
        b!(curiosity, 0., 1.);
        b!(damping, 0., 1.);
        b!(width, 0., 1.);
        b!(predelay, 0., 180.);
        b!(motion, 0., 1.);
        b!(input, -24., 12.);
        b!(output, -36., 0.);
        b!(heat, 0., 1.);
        b!(cooling, 0.15, 20.);
        self.want.mode = n.mode.clamp(0, 3);
        self.want.freeze = n.freeze;
        if self.prepared && !self.has_processed {
            self.snap_initial_params();
        }
    }
    #[inline(always)]
    pub fn tick(&mut self, left: f64, right: f64) -> Stereo {
        self.tick_mode::<false>(left, right)
    }
    pub(crate) fn tick_silent(&mut self, left: f64, right: f64) -> Stereo {
        self.tick_mode::<true>(left, right)
    }
    fn tick_mode<const EMPTY: bool>(&mut self, left: f64, right: f64) -> Stereo {
        if !self.prepared {
            return Stereo::default();
        }
        self.has_processed = true;
        if self.count & 63 == 0 {
            self.controls(false)
        }
        let mut l = (finite(left).clamp(-16., 16.) * self.input_gain).clamp(-16., 16.);
        let mut r = (finite(right).clamp(-16., 16.) * self.input_gain).clamp(-16., 16.);
        self.sum += (l * l + r * r) * 0.5;
        for channel in 0..2 {
            let x = if channel != 0 { r } else { l };
            self.low[channel] += self.low_a * (x - self.low[channel]);
            self.high[channel] += self.high_a * (x - self.high[channel]);
            let lo = self.low[channel];
            let mid = self.high[channel] - lo;
            let hi = x - self.high[channel];
            let j = channel * 3;
            self.bands[j] += lo * lo;
            self.bands[j + 1] += mid * mid;
            self.bands[j + 2] += hi * hi;
        }
        let length = self.pre[0].len();
        self.pre[0][self.pre_at] = l;
        self.pre[1][self.pre_at] = r;
        self.delay += (self.delay_target - self.delay) * self.gain_a;
        let mut pos = self.pre_at as f64 - self.delay + length as f64;
        if pos >= length as f64 {
            pos -= length as f64
        }
        let j = pos as usize;
        let fraction = pos - j as f64;
        let next = if j + 1 == length { 0 } else { j + 1 };
        let mut dl = mix(self.pre[0][j], self.pre[0][next], fraction);
        let mut dr = mix(self.pre[1][j], self.pre[1][next], fraction);
        self.pre_at += 1;
        if self.pre_at == length {
            self.pre_at = 0
        }
        for i in 0..3 {
            dl = self.diff[0][i].tick(dl);
            dr = self.diff[1][i].tick(dr)
        }
        for i in 0..8 {
            self.cs[i] += (self.target_c[i] - self.cs[i]) * self.rotation_a;
            self.sn[i] += (self.target_s[i] - self.sn[i]) * self.rotation_a;
        }
        self.tanks[self.active].tick::<EMPTY>(dl, dr, self.p, self.cs, self.sn);
        let (mut wl, mut wr) = (self.tanks[self.active].out_l, self.tanks[self.active].out_r);
        if self.fade < 1. {
            let old = &mut self.tanks[1 - self.active];
            old.tick::<EMPTY>(dl, dr, self.p, self.cs, self.sn);
            wl = mix(old.out_l, wl, self.fade);
            wr = mix(old.out_r, wr, self.fade);
            self.fade = (self.fade + self.fade_step).min(1.);
        }
        self.wet_gate += ((if self.clear_pending { 0. } else { 1. }) - self.wet_gate) * self.gain_a;
        if self.clear_pending && self.wet_gate < 0.001 {
            self.clear_audio();
            self.clear_pending = false;
            wl = 0.;
            wr = 0.;
        }
        let mid = (wl + wr) * 0.5;
        let side = (wl - wr) * 0.5 * self.p.width;
        wl = mid + side;
        wr = mid - side;
        self.dc[0] = self.dc_g * (wl - self.previous[0]) + self.dc_r * self.dc[0];
        self.previous[0] = wl;
        self.dc[1] = self.dc_g * (wr - self.previous[1]) + self.dc_r * self.dc[1];
        self.previous[1] = wr;
        l = ((1. - self.p.wet) * l + self.p.wet * 2.2 * self.wet_gate * self.dc[0])
            * self.output_gain;
        r = ((1. - self.p.wet) * r + self.p.wet * 2.2 * self.wet_gate * self.dc[1])
            * self.output_gain;
        for i in 0..8 {
            let sample = self.tanks[self.active].a[i];
            self.activity[i] += self.activity_a * (sample * sample - self.activity[i]);
        }
        self.count = self.count.wrapping_add(1);
        if !l.is_finite() || !r.is_finite() {
            self.faults += 1;
            self.clear_audio();
            return Stereo::default();
        }
        Stereo {
            l: Self::safety_limit(l),
            r: Self::safety_limit(r),
        }
    }
    fn safety_limit(x: f64) -> f64 {
        let a = x.abs();
        if a <= 0.8 {
            x
        } else {
            (0.8 + 0.18 * ((a - 0.8) / 0.18).tanh()).copysign(x)
        }
    }
    pub fn clear(&mut self) {
        if self.prepared {
            self.clear_pending = true
        }
    }
    pub fn hard_reset(&mut self) {
        self.mechanics.reset();
        self.count = 0;
        self.pre_at = 0;
        self.clear_pending = false;
        self.has_processed = false;
        self.wet_gate = 1.;
        self.faults = 0;
        if !self.prepared {
            return;
        }
        self.clear_audio();
        self.snap_initial_params();
    }
    pub fn dump_heat(&mut self) {
        self.mechanics.reset()
    }
    pub fn new_pattern(&mut self) {
        self.mechanics.seed = self
            .mechanics
            .seed
            .wrapping_mul(1664525)
            .wrapping_add(1013904223)
    }
    pub fn seed(&self) -> u32 {
        self.mechanics.seed
    }
    pub fn set_seed(&mut self, v: u32) {
        self.mechanics.seed = v
    }
    pub fn telemetry(&self) -> Telemetry {
        let mut t = Telemetry::default();
        for i in 0..8 {
            t.activity[i] = self.activity[i] as f32;
            t.real[i] = self.tanks[self.active].a[i] as f32
        }
        for i in 0..6 {
            t.energy[i] = self.mechanics.energy[i] as f32;
            t.position[i] = self.mechanics.pos[i] as f32
        }
        t.heat_in = self.mechanics.heat_in as f32;
        t.heat_out = self.mechanics.heat_out as f32;
        t.faults = self.faults;
        t
    }
}
