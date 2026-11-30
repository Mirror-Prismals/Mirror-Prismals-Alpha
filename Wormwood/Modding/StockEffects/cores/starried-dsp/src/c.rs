use crate::{bounded, finite, Stereo, Telemetry, PI, TAU};
#[derive(Clone, Copy, Debug)]
pub struct CParams {
    pub wet: f64,
    pub decay: f64,
    pub size: f64,
    pub damping: f64,
    pub motion: f64,
    pub character: f64,
    pub drive: f64,
    pub level: f64,
    pub cnot: bool,
}
impl Default for CParams {
    fn default() -> Self {
        Self {
            wet: 0.5,
            decay: 3.,
            size: 1.,
            damping: 6500.,
            motion: 0.7,
            character: 0.35,
            drive: 0.4,
            level: 0.45,
            cnot: true,
        }
    }
}
#[derive(Default)]
pub struct CEngine {
    p: CParams,
    lines: [Vec<f64>; 4],
    lengths: [usize; 4],
    pos: [usize; 4],
    q: [f64; 8],
    lp: [f64; 8],
    gain: [f64; 4],
    real: [f64; 4],
    imag: [f64; 4],
    activity: [f64; 4],
    sr: f64,
    smooth: f64,
    gate_smooth: f64,
    dc: f64,
    lowpass: f64,
    mod_target: f64,
    modulation: f64,
    activity_smooth: f64,
    phase: f64,
    wet: f64,
    level: f64,
    character: f64,
    drive: f64,
    lfo_sine: [f64; 4],
    lfo_cosine: [f64; 4],
    lfo_step_sine: [f64; 4],
    lfo_step_cosine: [f64; 4],
    lfo_phase: f64,
    lfo_step: f64,
    lfo_count: u32,
    phase_step: f64,
    fade_step: f64,
    rotation_angles: [f64; 5],
    rotation_coefficients: [[f64; 2]; 5],
    rotation_valid: [bool; 5],
    in_l: f64,
    in_r: f64,
    hp_l: f64,
    hp_r: f64,
    out_xl: f64,
    out_xr: f64,
    out_yl: f64,
    out_yr: f64,
    fade: f64,
    control_r: f64,
    control_g: f64,
    control_b: f64,
    cnot_mix: f64,
    rebuild_gate: f64,
    rebuild_step: f64,
    faults: u32,
    prepared: bool,
    rebuild_pending: bool,
    clear_pending: bool,
    has_processed: bool,
}
const TIMES: [f64; 4] = [0.0297, 0.0371, 0.0437, 0.0539];
impl CEngine {
    pub fn new(sr: f64) -> Self {
        let mut e = Self {
            lfo_step: -1.,
            ..Self::default()
        };
        e.prepare(sr);
        e
    }
    pub fn prepare(&mut self, sr: f64) {
        self.sr = if sr.is_finite() && sr > 0. {
            sr
        } else {
            48000.
        };
        self.smooth = 1. - (-1. / (0.025 * self.sr)).exp();
        self.gate_smooth = 1. - (-1. / (0.020 * self.sr)).exp();
        self.dc = (-TAU * 12. / self.sr).exp();
        self.rebuild_step = 1. / (0.015 * self.sr);
        self.phase_step = TAU * self.p.motion / self.sr;
        self.fade_step = 1. / (0.025 * self.sr);
        for k in 0..4 {
            self.lines[k] = vec![0.; Self::prime(TIMES[k] * 2. * self.sr) * 2]
        }
        self.prepared = true;
        self.set_lengths(self.p.size);
        self.update_coefficients();
        self.wet = self.p.wet;
        self.level = self.p.level;
        self.character = self.p.character;
        self.drive = self.p.drive;
        self.hard_reset();
    }
    pub fn set_params(&mut self, next: CParams) {
        let old_size = self.p.size;
        let old_motion = self.p.motion;
        let (old_decay, old_damping, old_drive) = (self.p.decay, self.p.damping, self.p.drive);
        bounded(&mut self.p.wet, next.wet, 0., 1.);
        bounded(&mut self.p.decay, next.decay, 0.3, 12.);
        bounded(&mut self.p.size, next.size, 0.35, 2.);
        bounded(&mut self.p.damping, next.damping, 800., 16000.);
        bounded(&mut self.p.motion, next.motion, 0.02, 30.);
        bounded(&mut self.p.character, next.character, 0., 1.);
        bounded(&mut self.p.drive, next.drive, 0., 1.);
        bounded(&mut self.p.level, next.level, 0., 1.);
        self.p.cnot = next.cnot;
        if self.prepared && self.p.motion != old_motion {
            self.phase_step = TAU * self.p.motion / self.sr;
        }
        if self.p.size != old_size {
            self.rebuild_pending = true
        }
        if self.prepared && !self.has_processed {
            self.set_lengths(self.p.size);
            self.reset_core();
            self.rebuild_pending = false;
            self.wet = self.p.wet;
            self.level = self.p.level;
            self.character = self.p.character;
            self.drive = self.p.drive;
        }
        if self.prepared
            && (!self.has_processed
                || self.p.decay != old_decay
                || self.p.damping != old_damping
                || self.p.drive != old_drive)
        {
            self.update_coefficients();
            if !self.has_processed {
                self.modulation = self.mod_target
            }
        }
    }
    pub fn hard_reset(&mut self) {
        if self.prepared {
            self.set_lengths(self.p.size);
            self.update_coefficients()
        }
        self.reset_core();
        self.faults = 0;
        self.rebuild_pending = false;
        self.clear_pending = false;
        self.rebuild_gate = 1.;
        self.wet = self.p.wet;
        self.level = self.p.level;
        self.character = self.p.character;
        self.drive = self.p.drive;
        self.has_processed = false;
    }
    pub fn clear(&mut self) {
        if !self.has_processed {
            self.hard_reset();
            return;
        }
        self.clear_pending = true;
        self.faults = 0;
    }
    #[inline(always)]
    pub fn tick(&mut self, l: f64, r: f64) -> Stereo {
        self.tick_mode::<false>(l, r)
    }
    pub(crate) fn tick_silent(&mut self, l: f64, r: f64) -> Stereo {
        self.tick_mode::<true>(l, r)
    }
    fn tick_mode<const EMPTY: bool>(&mut self, l: f64, r: f64) -> Stereo {
        if !self.prepared {
            return Stereo::default();
        }
        self.has_processed = true;
        let l = finite(l).clamp(-4., 4.);
        let r = finite(r).clamp(-4., 4.);
        if self.rebuild_pending || self.clear_pending {
            self.rebuild_gate = (self.rebuild_gate - self.rebuild_step).max(0.);
            if self.rebuild_gate == 0. {
                let faults = self.faults;
                let fade = self.fade;
                self.set_lengths(self.p.size);
                self.reset_core();
                self.faults = faults;
                self.fade = fade;
                self.update_coefficients();
                self.rebuild_pending = false;
                self.clear_pending = false;
            }
        } else {
            self.rebuild_gate = (self.rebuild_gate + self.rebuild_step).min(1.)
        }
        self.hp_l = l - self.in_l + self.dc * self.hp_l;
        self.in_l = l;
        self.hp_r = r - self.in_r + self.dc * self.hp_r;
        self.in_r = r;
        for k in 0..4 {
            let j = k * 2;
            let at = self.pos[k] * 2;
            self.lp[j] += self.lowpass * (self.lines[k][at] - self.lp[j]);
            self.lp[j + 1] += self.lowpass * (self.lines[k][at + 1] - self.lp[j + 1]);
            self.q[j] = self.lp[j] * self.gain[k];
            self.q[j + 1] = self.lp[j + 1] * self.gain[k];
            self.real[k] = self.q[j];
            self.imag[k] = self.q[j + 1];
            self.activity[k] += self.activity_smooth
                * (self.q[j] * self.q[j] + self.q[j + 1] * self.q[j + 1] - self.activity[k]);
        }
        self.drive += (self.p.drive - self.drive) * self.smooth;
        let sample = ((l + r) * 0.5).clamp(-1., 1.);
        let code = ((sample * 8388608. + 0.5).floor().clamp(-8388608., 8388607.) + 8388608.) as u32;
        self.modulation += (self.mod_target - self.modulation) * self.smooth;
        self.control_r += self.modulation * ((code >> 16 & 255) as f64 / 255. - self.control_r);
        self.control_g += self.modulation * ((code >> 8 & 255) as f64 / 255. - self.control_g);
        self.control_b += self.modulation * ((code & 255) as f64 / 255. - self.control_b);
        self.cnot_mix += ((if self.p.cnot { 1. } else { 0. }) - self.cnot_mix) * self.gate_smooth;
        if EMPTY {
            self.update_lfo();
        } else {
            self.scatter(
                0.5 + self.drive * (self.control_r - 0.5),
                0.5 + self.drive * (self.control_g - 0.5),
                0.5 + self.drive * (self.control_b - 0.5),
            );
        }
        self.phase += self.phase_step;
        if self.phase > TAU * 10000. {
            self.phase -= TAU * 10000.
        }
        let energy = self.q.iter().map(|x| x * x).sum::<f64>();
        if !energy.is_finite() || energy > 1e6 {
            let faults = self.faults + 1;
            self.reset_core();
            self.faults = faults;
            return Stereo::default();
        }
        let [a, ai, b, bi, c, ci, e, ei] = self.q;
        let linear_l = 0.5 * (a + bi + c - ei);
        let linear_r = 0.5 * (ai + b - ci + e);
        self.character += (self.p.character - self.character) * self.smooth;
        // At exactly zero character, interference contributes signed zero.
        // A positive unit factor preserves that sign without evaluating sqrt.
        // The finite-energy guard above bounds both interference numerators.
        let inv = if energy > 1e-24 {
            if self.character == 0. {
                1.
            } else {
                1. / energy.sqrt()
            }
        } else {
            0.
        };
        let inter_l = 2. * (a * c + ai * ci + b * e + bi * ei) * inv;
        let inter_r = 2. * (ai * e - a * ei + bi * c - b * ci) * inv;

        let wet_l = (1. - self.character) * linear_l + self.character * inter_l;
        let wet_r = (1. - self.character) * linear_r + self.character * inter_r;
        self.out_yl = wet_l - self.out_xl + self.dc * self.out_yl;
        self.out_xl = wet_l;
        self.out_yr = wet_r - self.out_xr + self.dc * self.out_yr;
        self.out_xr = wet_r;
        self.wet += (self.p.wet - self.wet) * self.smooth;
        self.level += (self.p.level - self.level) * self.smooth;
        self.fade = (self.fade + self.fade_step).min(1.);
        let out = Stereo {
            l: ((1. - self.wet) * l + self.wet * self.out_yl * 1.5 * self.rebuild_gate)
                * self.level
                * self.fade,
            r: ((1. - self.wet) * r + self.wet * self.out_yr * 1.5 * self.rebuild_gate)
                * self.level
                * self.fade,
        };
        self.q[0] += 0.32 * self.hp_l;
        self.q[2] += 0.32 * self.hp_r;
        self.q[5] += 0.32 * self.hp_l;
        self.q[7] -= 0.32 * self.hp_r;
        for k in 0..4 {
            let at = self.pos[k] * 2;
            let j = k * 2;
            self.lines[k][at] = if self.q[j].abs() < 1e-30 {
                0.
            } else {
                self.q[j]
            };
            self.lines[k][at + 1] = if self.q[j + 1].abs() < 1e-30 {
                0.
            } else {
                self.q[j + 1]
            };
            self.pos[k] += 1;
            if self.pos[k] == self.lengths[k] {
                self.pos[k] = 0
            }
        }
        out
    }
    pub fn telemetry(&self) -> Telemetry {
        let mut t = Telemetry::default();
        for k in 0..4 {
            t.activity[k] = self.activity[k] as f32;
            t.real[k] = self.real[k] as f32;
            t.imag[k] = self.imag[k] as f32
        }
        t.faults = self.faults;
        t
    }
    fn prime(x: f64) -> usize {
        let mut n = ((x + 0.5).floor() as usize).max(3) | 1;
        loop {
            let mut d = 3;
            let mut ok = true;
            while d <= n / d {
                if n % d == 0 {
                    ok = false;
                    break;
                }
                d += 2
            }
            if ok {
                return n;
            }
            n += 2
        }
    }
    fn set_lengths(&mut self, size: f64) {
        for k in 0..4 {
            self.lengths[k] = Self::prime(TIMES[k] * size * self.sr)
        }
    }
    fn update_coefficients(&mut self) {
        for k in 0..4 {
            self.gain[k] = 10_f64.powf(-3. * self.lengths[k] as f64 / (self.sr * self.p.decay))
        }
        self.lowpass = 1. - (-TAU * self.p.damping.min(self.sr * 0.45) / self.sr).exp();
        self.mod_target = 1. - (-TAU * (80. + 7920. * self.p.drive.powf(4.)) / self.sr).exp();
        self.activity_smooth = 1. - (-1. / (0.025 * self.sr)).exp();
    }
    fn reset_core(&mut self) {
        for line in &mut self.lines {
            line.fill(0.)
        }
        self.pos.fill(0);
        self.q.fill(0.);
        self.lp.fill(0.);
        self.real.fill(0.);
        self.imag.fill(0.);
        self.activity.fill(0.);
        self.phase = 0.;
        self.lfo_count = 0;
        self.in_l = 0.;
        self.in_r = 0.;
        self.hp_l = 0.;
        self.hp_r = 0.;
        self.out_xl = 0.;
        self.out_xr = 0.;
        self.out_yl = 0.;
        self.out_yr = 0.;
        self.fade = 0.;
        self.control_r = 0.5;
        self.control_g = 0.5;
        self.control_b = 0.5;
        self.cnot_mix = if self.p.cnot { 1. } else { 0. };
        self.modulation = self.mod_target;
    }
    fn pair(&mut self, i: usize, j: usize, axis: u8, c: f64, s: f64) {
        let (ar, ai, br, bi) = (self.q[i], self.q[i + 1], self.q[j], self.q[j + 1]);
        if axis == 0 {
            self.q[i] = c * ar + s * bi;
            self.q[i + 1] = c * ai - s * br;
            self.q[j] = c * br + s * ai;
            self.q[j + 1] = c * bi - s * ar;
        } else if axis == 1 {
            self.q[i] = c * ar - s * br;
            self.q[i + 1] = c * ai - s * bi;
            self.q[j] = s * ar + c * br;
            self.q[j + 1] = s * ai + c * bi;
        } else {
            self.q[i] = c * ar + s * ai;
            self.q[i + 1] = c * ai - s * ar;
            self.q[j] = c * br - s * bi;
            self.q[j + 1] = c * bi + s * br;
        }
    }
    fn rotate(&mut self, slot: usize, bit: u8, axis: u8, angle: f64) {
        // Repeat coefficients only when the full input angle has identical bits.
        // This preserves signed zero and the exact libm result; there is no
        // rate reduction or trigonometric approximation.
        let (s, c) = if slot == 2 || slot == 3 {
            if !self.rotation_valid[slot] || angle.to_bits() != self.rotation_angles[slot].to_bits()
            {
                let (s, c) = (angle * 0.5).sin_cos();
                self.rotation_angles[slot] = angle;
                self.rotation_coefficients[slot] = [s, c];
                self.rotation_valid[slot] = true;
            }
            let [s, c] = self.rotation_coefficients[slot];
            (s, c)
        } else {
            (angle * 0.5).sin_cos()
        };
        if bit == 0 {
            self.pair(0, 4, axis, c, s);
            self.pair(2, 6, axis, c, s)
        } else {
            self.pair(0, 2, axis, c, s);
            self.pair(4, 6, axis, c, s)
        }
    }
    fn cnot(&mut self, f: f64) {
        let (sr, si, dr, di) = (
            self.q[4] + self.q[6],
            self.q[5] + self.q[7],
            self.q[4] - self.q[6],
            self.q[5] - self.q[7],
        );
        let (s, c) = (PI * f).sin_cos();
        let rr = c * dr + s * di;
        let ri = c * di - s * dr;
        self.q[4] = (sr + rr) * 0.5;
        self.q[5] = (si + ri) * 0.5;
        self.q[6] = (sr - rr) * 0.5;
        self.q[7] = (si - ri) * 0.5;
    }
    fn scatter(&mut self, r: f64, g: f64, b: f64) {
        self.update_lfo();
        self.rotate(
            0,
            0,
            1,
            PI / 2. + TAU * (0.18 + 0.63 * r + 0.17 * b) * 0.34 + 0.12 * self.lfo_sine[0],
        );
        self.rotate(
            1,
            0,
            2,
            TAU * (0.07 + 0.53 * b + 0.19 * g) + 0.12 * self.lfo_sine[1],
        );
        self.rotate(2, 1, 1, PI / 2. + TAU * (0.11 + 0.57 * g + 0.21 * r) * 0.23);
        if self.cnot_mix > 1e-8 {
            self.cnot(self.cnot_mix * (0.65 + 0.25 * self.lfo_sine[2]))
        }
        self.rotate(3, 0, 0, TAU * (0.13 + 0.33 * b - 0.19 * g));
        self.rotate(
            4,
            1,
            2,
            TAU * (0.23 + 0.47 * r + 0.29 * b) + 0.12 * self.lfo_sine[3],
        );
    }
    fn update_lfo(&mut self) {
        let rates = [1., 0.731, 0.617, 0.479];
        let count = self.lfo_count;
        self.lfo_count = self.lfo_count.wrapping_add(1);
        if count & 255 == 0 || self.phase < self.lfo_phase {
            for i in 0..4 {
                (self.lfo_sine[i], self.lfo_cosine[i]) = (self.phase * rates[i]).sin_cos();
            }
        } else {
            let step = self.phase - self.lfo_phase;
            if step != self.lfo_step {
                self.lfo_step = step;
                for i in 0..4 {
                    (self.lfo_step_sine[i], self.lfo_step_cosine[i]) = (step * rates[i]).sin_cos();
                }
            }
            for i in 0..4 {
                let (s, c) = (self.lfo_sine[i], self.lfo_cosine[i]);
                self.lfo_sine[i] = s * self.lfo_step_cosine[i] + c * self.lfo_step_sine[i];
                self.lfo_cosine[i] = c * self.lfo_step_cosine[i] - s * self.lfo_step_sine[i];
            }
        }
        self.lfo_phase = self.phase;
    }
}
