//! 512-sample Fourier banks shared by the two original periodic instruments.
use std::f64::consts::{PI, TAU};

pub(super) const N: usize = 512;
pub(super) const LIMITS: [usize; 7] = [127, 63, 31, 15, 7, 3, 1];
pub(super) type Bank = Vec<Vec<f32>>;

pub(super) fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
pub(super) fn sine() -> Vec<f32> {
    (0..N)
        .map(|i| (0.82 * (TAU * i as f64 / N as f64).sin()) as f32)
        .collect()
}
pub(super) fn read(table: &[f32], phase: f64) -> f64 {
    let at = ((phase % 1.0 + 1.0) % 1.0) * N as f64;
    let i = at as usize;
    mix(table[i] as f64, table[(i + 1) % N] as f64, at - i as f64)
}
pub(super) fn fold(x: f64) -> f64 {
    let a = ((x + 1.0) % 4.0 + 4.0) % 4.0;
    if a <= 2.0 {
        a - 1.0
    } else {
        3.0 - a
    }
}
pub(super) fn pack(x: f64) -> u32 {
    // Math.round rounds ties toward +infinity, including negative inputs.
    ((x * 8388608.0 + 0.5).floor().clamp(-8388608., 8388607.) + 8388608.) as u32
}
pub(super) fn unpack(w: u32) -> f64 {
    (w as f64 - 8388608.) / 8388608.
}
pub(super) fn byte(x: f64) -> u32 {
    ((x + 1.) * 127.5 + 0.5).floor().clamp(0., 255.) as u32
}
pub(super) fn rgb(r: f64, g: f64, b: f64) -> u32 {
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = if inverse { TAU } else { -TAU } / len as f64;
        let (ci, cr) = angle.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1., 0.);
            for j in 0..len / 2 {
                let u = start + j;
                let v = u + len / 2;
                let vr = re[v] * wr - im[v] * wi;
                let vi = re[v] * wi + im[v] * wr;
                re[v] = re[u] - vr;
                im[v] = im[u] - vi;
                re[u] += vr;
                im[u] += vi;
                (wr, wi) = (wr * cr - wi * ci, wi * cr + wr * ci);
            }
        }
        len *= 2;
    }
    if inverse {
        for x in re.iter_mut().chain(im) {
            *x /= n as f64;
        }
    }
}
pub(super) fn make_bank(table: &[f32]) -> Bank {
    let mut re: Vec<_> = table.iter().map(|&x| x as f64).collect();
    let mut im = vec![0.; N];
    fft(&mut re, &mut im, false);
    LIMITS
        .into_iter()
        .map(|limit| {
            let mut r = vec![0.; N];
            let mut z = vec![0.; N];
            for h in 1..=limit {
                let (hf, lf) = (h as f64, limit as f64);
                let taper = if limit > 3 && hf > lf * 0.82 {
                    0.5 + 0.5 * (PI * (hf - lf * 0.82) / (lf * 0.18)).cos()
                } else {
                    1.
                };
                for at in [h, N - h] {
                    r[at] = re[at] * taper;
                    z[at] = im[at] * taper;
                }
            }
            fft(&mut r, &mut z, true);
            let peak = r.iter().fold(0.0f64, |a, &b| a.max(b.abs()));
            let gain = if peak > 0.9 { 0.9 / peak } else { 1. };
            r.into_iter().map(|x| (x * gain) as f32).collect()
        })
        .collect()
}
pub(super) fn band(sr: f64, highest_hz: f64) -> (usize, usize, f64) {
    let allowed = sr * 0.43 / highest_hz;
    let level = ((127. / allowed).log2() + 1.).clamp(0., 6.);
    (level as usize, (level as usize + 1).min(6), level.fract())
}
pub(super) struct Player {
    old: [Bank; 2],
    current: [Bank; 2],
    fade: f64,
    increment: f64,
}
impl Player {
    pub fn new(banks: [Bank; 2]) -> Self {
        Self {
            old: banks.clone(),
            current: banks,
            fade: 1.,
            increment: 0.,
        }
    }
    pub fn replace(&mut self, banks: [Bank; 2], frames: f64) {
        let mut previous = std::mem::replace(&mut self.current, banks);
        if self.fade < 1. {
            for ch in 0..2 {
                for (i, table) in previous[ch].iter_mut().enumerate() {
                    for (j, x) in table.iter_mut().enumerate() {
                        *x = mix(self.old[ch][i][j] as f64, *x as f64, self.fade) as f32;
                    }
                }
            }
        }
        self.old = previous;
        self.fade = 0.;
        self.increment = 1. / frames;
    }
    pub fn sample(&self, ch: usize, ph: f64, (j, k, f): (usize, usize, f64)) -> f64 {
        let val = |bank: &Bank| mix(read(&bank[j], ph), read(&bank[k], ph), f);
        mix(val(&self.old[ch]), val(&self.current[ch]), self.fade)
    }
    pub fn advance(&mut self) {
        self.fade = (self.fade + self.increment).min(1.);
    }
}
