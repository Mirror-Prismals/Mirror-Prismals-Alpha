use crate::{bounded, Stereo, Telemetry, PI, TAU};
#[derive(Clone, Copy, Debug)]
pub struct QParams {
    pub space: f64,
    pub decay: f64,
    pub flux: f64,
    pub damping: f64,
    pub wet: f64,
    pub level: f64,
}
impl Default for QParams {
    fn default() -> Self {
        Self {
            space: 1.,
            decay: 3.6,
            flux: 0.38,
            damping: 6500.,
            wet: 0.75,
            level: 0.4,
        }
    }
}
#[derive(Default)]
struct Diffuser {
    lines: [Vec<f64>; 2],
    positions: [usize; 2],
}
impl Diffuser {
    fn prepare(&mut self, sr: f64, t: [f64; 2]) {
        for i in 0..2 {
            self.lines[i] = vec![0.; ((sr * t[i] + 0.5).floor() as usize).max(1)]
        }
        self.positions = [0; 2]
    }
    fn clear(&mut self) {
        self.positions = [0; 2];
        for l in &mut self.lines {
            l.fill(0.)
        }
    }
    fn tick(&mut self, mut v: f64) -> f64 {
        for i in 0..2 {
            let p = self.positions[i];
            let y = self.lines[i][p] - 0.55 * v;
            self.lines[i][p] = v + 0.55 * y;
            v = y;
            self.positions[i] = if p + 1 == self.lines[i].len() {
                0
            } else {
                p + 1
            }
        }
        v
    }
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Rebuild {
    #[default]
    None,
    Clear,
    Space,
}
pub struct QEngine {
    sr: f64,
    smooth: f64,
    coeff_smooth: f64,
    dc: f64,
    low: f64,
    wet_gate: f64,
    rebuild_step: f64,
    coefficient_damping: f64,
    coefficient_decay: f64,
    coefficient_flux: f64,
    old_l: f64,
    old_r: f64,
    hp_l: f64,
    hp_r: f64,
    p: QParams,
    s: QParams,
    seed: u32,
    faults: u32,
    clock: u64,
    prepared: bool,
    started: bool,
    coefficients_valid: bool,
    pending: Rebuild,
    diff_l: Diffuser,
    diff_r: Diffuser,
    ports: [[usize; 4]; 8],
    lines: [Vec<[f64; 2]>; 32],
    positions: [usize; 32],
    lengths: [usize; 32],
    phase: [f64; 16],
    activity: [f64; 16],
    field: [[f64; 2]; 32],
    lp: [[f64; 2]; 32],
    gain: [f64; 32],
    cos: [f64; 32],
    sin: [f64; 32],
    sign: [f64; 32],
    in_l: [f64; 32],
    in_r: [f64; 32],
    out_l: [f64; 32],
    out_r: [f64; 32],
}
const TIMES: [f64; 16] = [
    13.7, 17.9, 23.3, 29.9, 37.1, 43.7, 53.3, 61.1, 19.3, 31.3, 41.3, 47.9, 59.3, 67.7, 73.9, 83.9,
];
impl QEngine {
    pub fn new(sample_rate: f64) -> Self {
        let mut e = Self {
            seed: 731,
            ..Self::default()
        };
        e.prepare(sample_rate);
        e
    }
    pub fn prepare(&mut self, sr: f64) {
        self.sr = if sr.is_finite() && sr >= 8000. {
            sr
        } else {
            48000.
        };
        self.smooth = 1. - (-1. / (0.025 * self.sr)).exp();
        self.coeff_smooth = 1. - (-64. / (0.05 * self.sr)).exp();
        self.dc = (-TAU * 8. / self.sr).exp();
        self.rebuild_step = 1. / (self.sr * 0.015);
        let mut counts = [0; 8];
        let mut edge = 0;
        for offset in [1, 2] {
            for a in 0..8 {
                let b = (a + offset) % 8;
                self.ports[a][counts[a]] = edge * 2;
                counts[a] += 1;
                self.ports[b][counts[b]] = edge * 2 + 1;
                counts[b] += 1;
                edge += 1;
            }
        }
        for (e, time) in TIMES.iter().enumerate() {
            let cap = (self.sr * 1.8 * time * 1.04 / 1000.).ceil() as usize + 4;
            for d in 0..2 {
                self.lines[2 * e + d] = vec![[0.; 2]; cap]
            }
        }
        self.diff_l.prepare(self.sr, [0.0047, 0.0091]);
        self.diff_r.prepare(self.sr, [0.0061, 0.0107]);
        self.s = self.p;
        self.build_network();
        self.reset_state(false);
        self.started = false;
        self.prepared = true;
        self.faults = 0;
    }
    pub fn set_params(&mut self, v: QParams) {
        let old = self.p.space;
        bounded(&mut self.p.space, v.space, 0.65, 1.8);
        bounded(&mut self.p.decay, v.decay, 0.5, 12.);
        bounded(&mut self.p.flux, v.flux, 0., 1.);
        bounded(&mut self.p.damping, v.damping, 1000., 18000.);
        bounded(&mut self.p.wet, v.wet, 0., 1.);
        bounded(&mut self.p.level, v.level, 0., 0.8);
        if !self.prepared {
            return;
        }
        if !self.started {
            self.s = self.p;
            if old != self.p.space {
                self.build_network()
            }
            self.update_coefficients(self.s)
        } else if old != self.p.space {
            self.pending = Rebuild::Space
        }
    }
    #[inline(always)]
    pub fn tick(&mut self, l: f64, r: f64) -> Stereo {
        self.tick_mode::<false>(l, r)
    }
    pub(crate) fn tick_silent(&mut self, l: f64, r: f64) -> Stereo {
        self.tick_mode::<true>(l, r)
    }
    fn tick_mode<const EMPTY: bool>(&mut self, mut l: f64, mut r: f64) -> Stereo {
        if !self.prepared {
            return Stereo::default();
        }
        self.started = true;
        l = if l.is_finite() { l.clamp(-4., 4.) } else { 0. };
        r = if r.is_finite() { r.clamp(-4., 4.) } else { 0. };
        self.hp_l = l - self.old_l + self.dc * self.hp_l;
        self.old_l = l;
        self.hp_r = r - self.old_r + self.dc * self.hp_r;
        self.old_r = r;
        self.wet_gate = (self.wet_gate
            + if self.pending == Rebuild::None {
                self.rebuild_step
            } else {
                -self.rebuild_step
            })
        .clamp(0., 1.);
        if self.pending != Rebuild::None && self.wet_gate == 0. {
            if self.pending == Rebuild::Space {
                self.build_network()
            } else {
                self.clear_network()
            }
            self.diff_l.clear();
            self.diff_r.clear();
            self.pending = Rebuild::None;
        }
        if self.clock & 63 == 0 {
            self.s.decay += (self.p.decay - self.s.decay) * self.coeff_smooth;
            self.s.flux += (self.p.flux - self.s.flux) * self.coeff_smooth;
            self.s.damping += (self.p.damping - self.s.damping) * self.coeff_smooth;
            self.update_coefficients(self.s)
        }
        let dl = self.diff_l.tick(self.hp_l);
        let dr = self.diff_r.tick(self.hp_r);
        let field = self.walk::<EMPTY>(dl, dr);
        self.s.wet += (self.p.wet - self.s.wet) * self.smooth;
        self.s.level += (self.p.level - self.s.level) * self.smooth;
        let result = Stereo {
            l: ((1. - self.s.wet) * l + self.s.wet * 8. * field.l * self.wet_gate) * self.s.level,
            r: ((1. - self.s.wet) * r + self.s.wet * 8. * field.r * self.wet_gate) * self.s.level,
        };
        self.clock = self.clock.wrapping_add(1);
        if !(result.l + result.r).is_finite() {
            self.faults += 1;
            self.reset_state(true);
            Stereo::default()
        } else {
            result
        }
    }
    pub fn clear(&mut self) {
        if !self.prepared {
            return;
        }
        if !self.started {
            self.reset_state(true)
        } else if self.pending == Rebuild::None {
            self.pending = Rebuild::Clear
        }
    }
    pub fn new_pattern(&mut self) {
        self.set_seed(self.seed.wrapping_add(0x9e3779b9))
    }
    pub fn seed(&self) -> u32 {
        self.seed
    }
    pub fn set_seed(&mut self, v: u32) {
        if v == self.seed {
            return;
        }
        self.seed = v;
        if !self.prepared {
            return;
        }
        if !self.started {
            self.build_network();
            self.reset_state(false)
        } else {
            self.pending = Rebuild::Space
        }
    }
    pub fn hard_reset(&mut self) {
        if !self.prepared {
            return;
        }
        self.s = self.p;
        self.build_network();
        self.reset_state(false);
        self.started = false;
        self.faults = 0;
    }
    pub fn telemetry(&self) -> Telemetry {
        let mut o = Telemetry::default();
        for e in 0..16 {
            o.activity[e] = self.activity[e] as f32
        }
        for n in 0..8 {
            let (mut re, mut im) = (0., 0.);
            for k in self.ports[n] {
                re += self.field[k ^ 1][0];
                im += self.field[k ^ 1][1]
            }
            o.real[n] = (re * 0.5) as f32;
            o.imag[n] = (im * 0.5) as f32
        }
        o.faults = self.faults;
        o
    }
    fn random(s: &mut u32) -> f64 {
        *s ^= *s << 13;
        *s ^= *s >> 17;
        *s ^= *s << 5;
        *s as f64 / 4294967296.
    }
    fn parity(mut x: usize) -> f64 {
        x ^= x >> 4;
        x ^= x >> 2;
        x ^= x >> 1;
        if x & 1 != 0 {
            -1.
        } else {
            1.
        }
    }
    fn build_network(&mut self) {
        let mut state = if self.seed == 0 { 1 } else { self.seed };
        let norm = 1. / 32_f64.sqrt();
        for (e, time) in TIMES.iter().enumerate() {
            let mut len = (self.sr * self.p.space * time * (0.96 + 0.08 * Self::random(&mut state))
                / 1000.
                + 0.5)
                .floor() as usize;
            len = len.max(5);
            if len & 1 == 0 {
                len += 1
            }
            self.phase[e] = PI * (2. * Self::random(&mut state) - 1.);
            for d in 0..2 {
                let k = 2 * e + d;
                self.lengths[k] = len;
                self.sign[k] = if Self::random(&mut state) < 0.5 {
                    -1.
                } else {
                    1.
                };
                self.in_l[k] = norm * Self::parity(k & 13);
                self.in_r[k] = norm * Self::parity(k & 23);
                self.out_l[k] = norm * Self::parity(k & 19);
                self.out_r[k] = norm * Self::parity(k & 11)
            }
        }
        self.clear_network();
        self.coefficients_valid = false;
        self.update_coefficients(self.p)
    }
    fn clear_network(&mut self) {
        for line in &mut self.lines {
            line.fill([0.; 2])
        }
        self.positions.fill(0);
        self.field.fill([0.; 2]);
        self.lp.fill([0.; 2]);
        self.activity.fill(0.);
    }
    fn reset_state(&mut self, clear: bool) {
        if clear {
            self.clear_network()
        }
        self.diff_l.clear();
        self.diff_r.clear();
        self.old_l = 0.;
        self.old_r = 0.;
        self.hp_l = 0.;
        self.hp_r = 0.;
        self.clock = 0;
        self.wet_gate = 1.;
        self.pending = Rebuild::None;
    }
    fn update_coefficients(&mut self, p: QParams) {
        if !self.coefficients_valid || p.damping != self.coefficient_damping {
            self.low = 1. - (-TAU * p.damping.min(0.45 * self.sr) / self.sr).exp()
        }
        if !self.coefficients_valid || p.decay != self.coefficient_decay {
            for e in 0..16 {
                let k = e * 2;
                self.gain[k] = 10_f64.powf(-3. * self.lengths[k] as f64 / (self.sr * p.decay));
                self.gain[k + 1] = self.gain[k]
            }
        }
        if !self.coefficients_valid || p.flux != self.coefficient_flux {
            for e in 0..16 {
                let k = e * 2;
                let angle = p.flux * self.phase[e];
                self.cos[k] = angle.cos();
                self.cos[k + 1] = self.cos[k];
                self.sin[k] = angle.sin();
                self.sin[k + 1] = -self.sin[k]
            }
        }
        self.coefficient_damping = p.damping;
        self.coefficient_decay = p.decay;
        self.coefficient_flux = p.flux;
        self.coefficients_valid = true;
    }
    #[inline(always)]
    fn scatter_node<const A: usize, const B: usize, const C: usize, const D: usize>(
        &mut self,
        excitation: [f64; 4],
    ) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::*;
            let a = _mm_loadu_pd(self.field[A ^ 1].as_ptr());
            let b = _mm_loadu_pd(self.field[B ^ 1].as_ptr());
            let c = _mm_loadu_pd(self.field[C ^ 1].as_ptr());
            let d = _mm_loadu_pd(self.field[D ^ 1].as_ptr());
            let ab = _mm_add_pd(a, b);
            let ad = _mm_sub_pd(a, b);
            let cd = _mm_add_pd(c, d);
            let ce = _mm_sub_pd(c, d);
            let mixed = [
                _mm_add_pd(ab, cd),
                _mm_add_pd(ad, ce),
                _mm_sub_pd(ab, cd),
                _mm_sub_pd(ad, ce),
            ];
            macro_rules! write_port {
                ($k:ident,$i:literal) => {{
                    let y = _mm_mul_pd(
                        _mm_mul_pd(mixed[$i], _mm_set1_pd(0.5)),
                        _mm_set1_pd(self.sign[$k]),
                    );
                    let injection = excitation[((($k & 13).count_ones() as usize & 1) << 1)
                        | (($k & 23).count_ones() as usize & 1)];
                    let result = _mm_add_sd(y, _mm_set_sd(injection));
                    _mm_storeu_pd(self.lines[$k][self.positions[$k]].as_mut_ptr(), result);
                }};
            }
            write_port!(A, 0);
            write_port!(B, 1);
            write_port!(C, 2);
            write_port!(D, 3);
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            for part in 0..2 {
                let x = &self.field;
                let (a, b, c, d) = (
                    x[A ^ 1][part],
                    x[B ^ 1][part],
                    x[C ^ 1][part],
                    x[D ^ 1][part],
                );
                let (ab, ad, cd, ce) = (a + b, a - b, c + d, c - d);
                let mixed = [ab + cd, ad + ce, ab - cd, ad - ce];
                macro_rules! write_port {
                    ($k:ident, $j:literal) => {{
                        let mut y = mixed[$j] * 0.5 * self.sign[$k];
                        if part == 0 {
                            y += excitation[((($k & 13).count_ones() as usize & 1) << 1)
                                | (($k & 23).count_ones() as usize & 1)];
                        }
                        self.lines[$k][self.positions[$k]][part] = y;
                    }};
                }
                write_port!(A, 0);
                write_port!(B, 1);
                write_port!(C, 2);
                write_port!(D, 3);
            }
        }
    }
    fn walk<const EMPTY: bool>(&mut self, l: f64, r: f64) -> Stereo {
        if EMPTY {
            for k in 0..32 {
                self.positions[k] += 1;
                if self.positions[k] == self.lengths[k] {
                    self.positions[k] = 0;
                }
            }
            return Stereo::default();
        }
        let mut o = Stereo::default();
        let excitation = [
            0.45 * (self.in_l[0] * l + self.in_r[0] * r),
            0.45 * (self.in_l[2] * l + self.in_r[2] * r),
            0.45 * (self.in_l[3] * l + self.in_r[3] * r),
            0.45 * (self.in_l[1] * l + self.in_r[1] * r),
        ];
        for k in (0..32).step_by(2) {
            let mut re = [0.; 2];
            let mut im = [0.; 2];
            for d in 0..2 {
                let j = k + d;
                let at = self.positions[j];
                #[cfg(target_arch = "x86_64")]
                unsafe {
                    use std::arch::x86_64::*;
                    let old = _mm_loadu_pd(self.lp[j].as_ptr());
                    let input = _mm_loadu_pd(self.lines[j][at].as_ptr());
                    let filtered = _mm_add_pd(
                        old,
                        _mm_mul_pd(_mm_set1_pd(self.low), _mm_sub_pd(input, old)),
                    );
                    _mm_storeu_pd(self.lp[j].as_mut_ptr(), filtered);
                    let ab = _mm_mul_pd(filtered, _mm_set1_pd(self.gain[j]));
                    let direct = _mm_mul_pd(_mm_set1_pd(self.cos[j]), ab);
                    let cross = _mm_mul_pd(_mm_set1_pd(self.sin[j]), _mm_shuffle_pd(ab, ab, 1));
                    let rotated = _mm_add_pd(direct, _mm_xor_pd(cross, _mm_set_pd(0., -0.)));
                    _mm_storeu_pd(self.field[j].as_mut_ptr(), rotated);
                    re[d] = self.field[j][0];
                    im[d] = self.field[j][1];
                }
                #[cfg(not(target_arch = "x86_64"))]
                {
                    self.lp[j][0] += self.low * (self.lines[j][at][0] - self.lp[j][0]);
                    self.lp[j][1] += self.low * (self.lines[j][at][1] - self.lp[j][1]);
                    let a = self.lp[j][0] * self.gain[j];
                    let b = self.lp[j][1] * self.gain[j];
                    re[d] = self.cos[j] * a - self.sin[j] * b;
                    im[d] = self.sin[j] * a + self.cos[j] * b;
                    self.field[j][0] = re[d];
                    self.field[j][1] = im[d];
                }
                o.l += self.out_l[j] * (re[d] + 0.37 * im[d]);
                o.r += self.out_r[j] * (re[d] - 0.37 * im[d]);
            }
            self.activity[k >> 1] *= 0.997;
            for d in 0..2 {
                self.activity[k >> 1] += 0.0015 * (re[d] * re[d] + im[d] * im[d]);
            }
        }
        // The port topology is fixed at preparation; encode its indices in
        // each call so Rust can prove the array bounds without changing the
        // graph or the arithmetic order.
        self.scatter_node::<0, 15, 16, 29>(excitation);
        self.scatter_node::<1, 2, 18, 31>(excitation);
        self.scatter_node::<3, 4, 17, 20>(excitation);
        self.scatter_node::<5, 6, 19, 22>(excitation);
        self.scatter_node::<7, 8, 21, 24>(excitation);
        self.scatter_node::<9, 10, 23, 26>(excitation);
        self.scatter_node::<11, 12, 25, 28>(excitation);
        self.scatter_node::<13, 14, 27, 30>(excitation);
        for k in 0..32 {
            self.positions[k] += 1;
            if self.positions[k] == self.lengths[k] {
                self.positions[k] = 0
            }
        }
        o
    }
}

impl Default for QEngine {
    fn default() -> Self {
        Self {
            sr: Default::default(),
            smooth: Default::default(),
            coeff_smooth: Default::default(),
            dc: Default::default(),
            low: Default::default(),
            wet_gate: Default::default(),
            rebuild_step: Default::default(),
            coefficient_damping: Default::default(),
            coefficient_decay: Default::default(),
            coefficient_flux: Default::default(),
            old_l: Default::default(),
            old_r: Default::default(),
            hp_l: Default::default(),
            hp_r: Default::default(),
            p: Default::default(),
            s: Default::default(),
            seed: 731,
            faults: Default::default(),
            clock: Default::default(),
            prepared: Default::default(),
            started: Default::default(),
            coefficients_valid: Default::default(),
            pending: Default::default(),
            diff_l: Default::default(),
            diff_r: Default::default(),
            ports: Default::default(),
            lines: Default::default(),
            positions: Default::default(),
            lengths: Default::default(),
            phase: Default::default(),
            activity: Default::default(),
            field: Default::default(),
            lp: Default::default(),
            gain: Default::default(),
            cos: Default::default(),
            sin: Default::default(),
            sign: Default::default(),
            in_l: Default::default(),
            in_r: Default::default(),
            out_l: Default::default(),
            out_r: Default::default(),
        }
    }
}
