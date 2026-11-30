use crate::tables::{CORRECTION_TAPS, ORBIT_VALUES};
use std::sync::OnceLock;
const C: [f64; 3] = [0.17, 0.171, 0.20];
const H: f64 = 4. / 1024.;
struct Prefix {
    first: Vec<f64>,
    second: Vec<f64>,
}
static PREFIX: OnceLock<Prefix> = OnceLock::new();
fn derivative(v: &[f64; 1025], n: usize) -> f64 {
    if n == 0 {
        (8. * v[1] - v[2]) / 6.
    } else if n == 1024 {
        (3. * v[n] - 4. * v[n - 1] + v[n - 2]) * 0.5
    } else {
        (v[n + 1] - v[n - 1]) * 0.5
    }
}
fn prefix() -> &'static Prefix {
    PREFIX.get_or_init(|| {
        let mut p = Prefix {
            first: vec![0.; 3 * 33 * 1025],
            second: vec![0.; 3 * 33 * 1025],
        };
        for k in 0..3 {
            for j in 0..33 {
                let row = &ORBIT_VALUES[k][j];
                let off = (k * 33 + j) * 1025;
                for i in 0..1024 {
                    let a = row[i];
                    let b = derivative(row, i);
                    let dnext = derivative(row, i + 1);
                    let c = 3. * (row[i + 1] - row[i]) - 2. * b - dnext;
                    let d = 2. * (row[i] - row[i + 1]) + b + dnext;
                    p.first[off + i + 1] = p.first[off + i] + H * (a + b * 0.5 + c / 3. + d * 0.25);
                    p.second[off + i + 1] = p.second[off + i]
                        + H * p.first[off + i]
                        + H * H * (a * 0.5 + b / 6. + c / 12. + d / 20.);
                }
            }
        }
        p
    })
}
#[derive(Clone, Copy, Default)]
struct Cell {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    i1: f64,
    i2: f64,
    generation: u32,
}
pub struct OrbitCache {
    cells: Vec<Cell>,
    generation: u32,
    bj: usize,
    ck: usize,
    bf: f64,
    cf: f64,
    last_bias: f64,
    last_c: f64,
    prefix: &'static Prefix,
}
impl Default for OrbitCache {
    fn default() -> Self {
        Self {
            cells: vec![Cell::default(); 1024],
            generation: 1,
            bj: 0,
            ck: 0,
            bf: 0.,
            cf: 0.,
            last_bias: -1.,
            last_c: -1.,
            prefix: prefix(),
        }
    }
}
impl OrbitCache {
    pub fn reset(&mut self) {
        self.last_bias = -1.;
        self.last_c = -1.;
    }
    pub fn revision(&self) -> u32 {
        self.generation
    }
    pub fn update(&mut self, bias: f64, c: f64) {
        if (bias - self.last_bias).abs() <= 1e-6 && (c - self.last_c).abs() <= 1e-6 {
            return;
        }
        self.last_bias = bias;
        self.last_c = c;
        let q = ((bias / 0.3 - 0.5) * 32. / 0.92).clamp(0., 32.);
        self.bj = (q as usize).min(31);
        self.bf = q - self.bj as f64;
        self.ck = if c <= C[1] { 0 } else { 1 };
        self.cf = ((c - C[self.ck]) / (C[self.ck + 1] - C[self.ck])).clamp(0., 1.);
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            for p in &mut self.cells {
                p.generation = 0;
            }
            self.generation = 1;
        }
    }
    fn point(&self, x: usize) -> f64 {
        let lo = ORBIT_VALUES[self.ck][self.bj][x]
            + self.bf * (ORBIT_VALUES[self.ck][self.bj + 1][x] - ORBIT_VALUES[self.ck][self.bj][x]);
        let hi = ORBIT_VALUES[self.ck + 1][self.bj][x]
            + self.bf
                * (ORBIT_VALUES[self.ck + 1][self.bj + 1][x]
                    - ORBIT_VALUES[self.ck + 1][self.bj][x]);
        lo + self.cf * (hi - lo)
    }
    fn blend(&self, v: &[f64], x: usize) -> f64 {
        let lo = v[(self.ck * 33 + self.bj) * 1025 + x]
            + self.bf
                * (v[(self.ck * 33 + self.bj + 1) * 1025 + x]
                    - v[(self.ck * 33 + self.bj) * 1025 + x]);
        let hi = v[((self.ck + 1) * 33 + self.bj) * 1025 + x]
            + self.bf
                * (v[((self.ck + 1) * 33 + self.bj + 1) * 1025 + x]
                    - v[((self.ck + 1) * 33 + self.bj) * 1025 + x]);
        lo + self.cf * (hi - lo)
    }
    fn cell(&mut self, i: usize) -> Cell {
        if self.cells[i].generation != self.generation {
            let y0 = self.point(i);
            let y1 = self.point(i + 1);
            let dm = if i == 0 {
                (8. * y1 - self.point(2)) / 6.
            } else {
                (y1 - self.point(i - 1)) * 0.5
            };
            let dp = if i + 1 == 1024 {
                (3. * y1 - 4. * y0 + self.point(i - 1)) * 0.5
            } else {
                (self.point(i + 2) - y0) * 0.5
            };
            self.cells[i] = Cell {
                a: y0,
                b: dm,
                c: 3. * (y1 - y0) - 2. * dm - dp,
                d: 2. * (y0 - y1) + dm + dp,
                i1: self.blend(&self.prefix.first, i),
                i2: self.blend(&self.prefix.second, i),
                generation: self.generation,
            };
        }
        self.cells[i]
    }
    fn tail(&self, order: u32, x: f64) -> f64 {
        let mut y = [0.; 2];
        for layer in 0..2 {
            let mut yb = [0.; 2];
            for row in 0..2 {
                let v = &ORBIT_VALUES[self.ck + layer][self.bj + row];
                let p = ((self.ck + layer) * 33 + self.bj + row) * 1025 + 1024;
                let end = v[1024];
                let slope = (3. * v[1024] - 4. * v[1023] + v[1022]) / (2. * H);
                let q = (1. - end) / slope;
                let u = x - 4.;
                yb[row] = if order == 1 {
                    self.prefix.first[p] + u - (1. - end) * q * (u / q).ln_1p()
                } else {
                    self.prefix.second[p] + self.prefix.first[p] * u + 0.5 * u * u
                        - (1. - end) * q * ((u + q) * (u / q).ln_1p() - u)
                };
            }
            y[layer] = yb[0] + self.bf * (yb[1] - yb[0]);
        }
        y[0] + self.cf * (y[1] - y[0])
    }
    pub fn get(&mut self, field: f64, bias: f64, c: f64) -> f64 {
        self.update(bias, c);
        let x = field.abs();
        if x >= 4. {
            return lookup(field, self.last_bias, self.last_c);
        }
        let q = x * (1024. / 4.);
        let i = (q as usize).min(1023);
        let t = q - i as f64;
        let p = self.cell(i);
        let y = ((p.d * t + p.c) * t + p.b) * t + p.a;
        if field < 0. {
            -y
        } else {
            y
        }
    }
    pub fn first(&mut self, field: f64) -> f64 {
        let x = field.abs();
        if x >= 4. {
            return self.tail(1, x);
        }
        let q = x / H;
        let i = (q as usize).min(1023);
        let t = q - i as f64;
        let p = self.cell(i);
        p.i1 + H * t * (p.a + t * (p.b * 0.5 + t * (p.c / 3. + t * p.d * 0.25)))
    }
    pub fn second(&mut self, field: f64) -> f64 {
        let x = field.abs();
        let out = if x >= 4. {
            self.tail(2, x)
        } else {
            let q = x / H;
            let i = (q as usize).min(1023);
            let t = q - i as f64;
            let p = self.cell(i);
            p.i2 + H * t * p.i1
                + H * H * t * t * (p.a * 0.5 + t * (p.b / 6. + t * (p.c / 12. + t * p.d / 20.)))
        };
        if field < 0. {
            -out
        } else {
            out
        }
    }
}
fn row(k: usize, j: usize, x: f64) -> f64 {
    let v = &ORBIT_VALUES[k][j];
    if x >= 4. {
        let y = v[1024];
        let d = (3. * v[1024] - 4. * v[1023] + v[1022]) / (2. * H);
        let q = (1. - y) / d;
        return 1. - (1. - y) * q / (x - 4. + q);
    }
    let q = x / H;
    let i = (q as usize).min(1023);
    let t = q - i as f64;
    let t2 = t * t;
    let t3 = t2 * t;
    (2. * t3 - 3. * t2 + 1.) * v[i]
        + (t3 - 2. * t2 + t) * derivative(v, i)
        + (-2. * t3 + 3. * t2) * v[i + 1]
        + (t3 - t2) * derivative(v, i + 1)
}
fn slice(k: usize, field: f64, bias: f64) -> f64 {
    let q = ((bias / 0.3 - 0.5) * 32. / 0.92).clamp(0., 32.);
    let j = (q as usize).min(31);
    let t = q - j as f64;
    let y = row(k, j, field.abs()) * (1. - t) + row(k, j + 1, field.abs()) * t;
    if field < 0. {
        -y
    } else {
        y
    }
}
fn lookup(field: f64, bias: f64, c: f64) -> f64 {
    let k = if c <= C[1] { 0 } else { 1 };
    let t = ((c - C[k]) / (C[k + 1] - C[k])).clamp(0., 1.);
    slice(k, field, bias) * (1. - t) + slice(k + 1, field, bias) * t
}
pub fn correction_coefficients(fs: f64, bias: f64) -> [f64; 21] {
    let rates = [32000., 44100., 48000., 88200., 96000., 176400., 192000.];
    let fs = fs.clamp(rates[0], rates[6]);
    let mut r = 0;
    while r < 5 && fs > rates[r + 1] {
        r += 1;
    }
    let fr = (fs - rates[r]) / (rates[r + 1] - rates[r]);
    let q = ((bias / 0.3 - 0.5) * 32. / 0.92).clamp(0., 32.);
    let b = (q as usize).min(31);
    let fb = q - b as f64;
    let mut out = [0.; 21];
    for k in 0..21 {
        let lo = CORRECTION_TAPS[r][b][k]
            + fb * (CORRECTION_TAPS[r][b + 1][k] - CORRECTION_TAPS[r][b][k]);
        let hi = CORRECTION_TAPS[r + 1][b][k]
            + fb * (CORRECTION_TAPS[r + 1][b + 1][k] - CORRECTION_TAPS[r + 1][b][k]);
        out[k] = lo + fr * (hi - lo);
    }
    out
}
pub struct Adaa {
    cache: OrbitCache,
    p1: f64,
    p2: f64,
    f21: f64,
    f22: f64,
    generation: u32,
}
impl Default for Adaa {
    fn default() -> Self {
        Self {
            cache: OrbitCache::default(),
            p1: 0.,
            p2: 0.,
            f21: 0.,
            f22: 0.,
            generation: 0,
        }
    }
}
impl Adaa {
    pub fn reset(&mut self) {
        self.cache.reset();
        self.p1 = 0.;
        self.p2 = 0.;
        self.f21 = 0.;
        self.f22 = 0.;
        self.generation = 0;
    }
    pub fn process(&mut self, x: f64, bias: f64, c: f64) -> f64 {
        self.cache.update(bias, c);
        let f20 = self.cache.second(x);
        if self.cache.revision() != self.generation {
            self.f21 = self.cache.second(self.p1);
            self.f22 = self.cache.second(self.p2);
            self.generation = self.cache.revision();
        }
        let d1 = x - self.p1;
        let d2 = self.p1 - self.p2;
        let d0 = x - self.p2;
        let e = 1e-4 * (1. + x.abs().max(self.p1.abs()).max(self.p2.abs()));
        let y = if d0.abs() > e {
            let a = if d1.abs() > e {
                (f20 - self.f21) / d1
            } else {
                self.cache.first((x + self.p1) * 0.5)
            };
            let b = if d2.abs() > e {
                (self.f21 - self.f22) / d2
            } else {
                self.cache.first((self.p1 + self.p2) * 0.5)
            };
            2. * (a - b) / d0
        } else if d1.abs() > e {
            2. * (self.cache.first(x) * d1 - f20 + self.f21) / (d1 * d1)
        } else {
            self.cache.get((x + self.p1 + self.p2) / 3., bias, c)
        };
        self.p2 = self.p1;
        self.p1 = x;
        self.f22 = self.f21;
        self.f21 = f20;
        y
    }
}
