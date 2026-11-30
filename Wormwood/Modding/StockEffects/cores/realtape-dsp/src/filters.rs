use std::f64::consts::PI;
#[derive(Default)]
pub struct Fir {
    pub taps: Vec<f64>,
    pub history: Vec<f64>,
    pub pos: usize,
}
impl Fir {
    pub fn new(n: usize) -> Self {
        Self {
            taps: vec![0.; n],
            history: vec![0.; 2 * n],
            pos: 0,
        }
    }
    pub fn reset(&mut self) {
        self.history.fill(0.);
        self.pos = 0;
    }
    pub fn push(&mut self, x: f64) {
        self.pos = if self.pos > 0 {
            self.pos - 1
        } else {
            self.taps.len() - 1
        };
        self.history[self.pos] = x;
        self.history[self.pos + self.taps.len()] = x;
    }
    pub fn dot(&self, c: &[f64]) -> f64 {
        let h = &self.history[self.pos..];
        let n = self.taps.len();
        crate::simd::fir_dot(c, h, n)
    }

    pub fn process(&mut self, x: f64, emit: bool) -> f64 {
        self.push(x);
        if emit {
            self.dot(&self.taps)
        } else {
            0.
        }
    }
    pub fn lowpass(&mut self, cutoff: f64, gain: f64) {
        let n = self.taps.len();
        let mid = n / 2;
        let mut sum = 0.;
        for i in 0..n {
            let k = i as f64 - mid as f64;
            let w = 0.42 - 0.5 * (2. * PI * i as f64 / (n - 1) as f64).cos()
                + 0.08 * (4. * PI * i as f64 / (n - 1) as f64).cos();
            self.taps[i] = if k == 0. {
                2. * cutoff * w
            } else {
                (2. * PI * cutoff * k).sin() / (PI * k) * w
            };
            sum += self.taps[i];
        }
        for t in &mut self.taps {
            *t *= gain / sum;
        }
    }
}
fn bessel(x: f64) -> f64 {
    let (mut s, mut t) = (1., 1.);
    for k in 1..40 {
        t *= x * x / (4. * (k * k) as f64);
        s += t;
        if t < 1e-16 * s {
            break;
        }
    }
    s
}
#[derive(Default)]
pub struct Halfband {
    taps: Vec<f32>,
    odd: Vec<f32>,
    history: Vec<f32>,
    pos: usize,
    n: usize,
    mid: usize,
}
impl Halfband {
    pub fn new(n: usize, beta: f64) -> Self {
        let mid = (n - 1) / 2;
        let mut precise = vec![0.; n];
        let mut total = 0.;
        for (i, v) in precise.iter_mut().enumerate() {
            let k = i as i32 - mid as i32;
            *v = if k == 0 {
                0.5
            } else if k % 2 != 0 {
                let z = k as f64 / mid as f64;
                (PI * 0.5 * k as f64).sin() / (PI * k as f64)
                    * bessel(beta * (1. - z * z).max(0.).sqrt())
                    / bessel(beta)
            } else {
                0.
            };
            if k != 0 {
                total += *v;
            }
        }
        let taps: Vec<f32> = precise
            .iter()
            .enumerate()
            .map(|(i, v)| {
                if i == mid {
                    0.5
                } else {
                    (v * (0.5 / total)) as f32
                }
            })
            .collect();
        let odd = (0..mid / 2).map(|j| taps[1 + 2 * j]).collect();
        Self {
            taps,
            odd,
            history: vec![0.; 2 * n],
            pos: 0,
            n,
            mid,
        }
    }
    pub fn clear(&mut self) {
        self.history.fill(0.);
        self.pos = 0;
    }
    fn push(&mut self, x: f64) {
        self.pos = if self.pos > 0 {
            self.pos - 1
        } else {
            self.n - 1
        };
        self.history[self.pos] = x as f32;
        self.history[self.pos + self.n] = x as f32;
    }
    pub fn down(&mut self, even: f64, odd: f64) -> f64 {
        self.push(even);
        let h = &self.history[self.pos..];
        let y = crate::simd::halfband(&self.odd, h, self.n, self.mid);
        self.push(odd);
        y as f64
    }
}
#[derive(Default)]
pub struct Interpolate {
    taps: Vec<f32>,
    history: Vec<f32>,
    n: usize,
    pos: usize,
    mid: usize,
}
impl Interpolate {
    pub fn new(length: usize, beta: f64) -> Self {
        let h = Halfband::new(length, beta);
        let n = (length + 1) / 2;
        let taps = (0..n)
            .map(|i| {
                if i * 2 + 1 < length {
                    2. * h.taps[i * 2 + 1]
                } else {
                    0.
                }
            })
            .collect();
        Self {
            taps,
            history: vec![0.; 2 * n],
            n,
            pos: 0,
            mid: (length - 1) / 4,
        }
    }
    pub fn clear(&mut self) {
        self.history.fill(0.);
        self.pos = 0;
    }
    pub fn up(&mut self, x: f64) -> [f64; 2] {
        self.pos = if self.pos > 0 {
            self.pos - 1
        } else {
            self.n - 1
        };
        self.history[self.pos] = x as f32;
        self.history[self.pos + self.n] = x as f32;
        let h = &self.history[self.pos..];
        let y = crate::simd::dot4(&self.taps, h, self.n);
        [h[self.mid] as f64, y as f64]
    }
}
pub fn playback_kernels(fs: f64) -> [[f64; 65]; 5] {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
    };
    type Bank = [[f64; 65]; 5];
    static BANKS: OnceLock<Mutex<HashMap<u64, Bank>>> = OnceLock::new();
    let mut banks = BANKS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    *banks
        .entry(fs.to_bits())
        .or_insert_with(|| build_playback_kernels(fs))
}
fn build_playback_kernels(fs: f64) -> [[f64; 65]; 5] {
    let mut bank = [[0.; 65]; 5];
    for (index, kernel) in bank.iter_mut().enumerate() {
        let speed = [3.75, 7.5, 15., 30., 60.][index] * 0.0254;
        for (n, t) in kernel.iter_mut().enumerate() {
            let mut sum = 0.;
            for b in 0..=1024 {
                let f = fs * 0.5 * b as f64 / 1024.;
                let k = 2. * PI * f / speed;
                let z = k * 4e-6;
                let q = k * 1e-6;
                let response = (-k * 0.2e-6).exp()
                    * if z > 1e-10 { -(-z).exp_m1() / z } else { 1. }
                    * if q > 1e-10 { q.sin() / q } else { 1. };
                sum += if b == 0 || b == 1024 { 0.5 } else { 1. }
                    * response
                    * (PI * b as f64 * (n as f64 - 32.) / 1024.).cos();
            }
            let w = 0.42 - 0.5 * (2. * PI * n as f64 / 64.).cos()
                + 0.08 * (4. * PI * n as f64 / 64.).cos();
            *t = sum / 1024. * w;
        }
        let sum: f64 = kernel.iter().sum();
        for t in kernel {
            *t /= sum;
        }
    }
    bank
}
