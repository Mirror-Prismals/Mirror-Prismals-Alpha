use std::ops::{Add, AddAssign, Div, Mul, Sub};
const MU0: f64 = 1.2566370614359173e-6;
#[derive(Clone, Copy, Default, Debug)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
impl Vec3 {
    fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    fn dot(self, b: Self) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }
    fn norm(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn unit(self) -> Self {
        let n = self.norm();
        if n > 1e-30 {
            self / n
        } else {
            Self::new(1., 0., 0.)
        }
    }
}
impl Add for Vec3 {
    type Output = Self;
    fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}
impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, k: f64) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}
impl Div<f64> for Vec3 {
    type Output = Self;
    fn div(self, k: f64) -> Self {
        self * (1. / k)
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, b: Self) {
        self.x += b.x;
        self.y += b.y;
        self.z += b.z;
    }
}
pub struct Random {
    pub state: u64,
}
impl Default for Random {
    fn default() -> Self {
        Self {
            state: 0x921daba193,
        }
    }
}
impl Random {
    pub fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        (z >> 11) as f64 * (1. / 9007199254740992.)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Grain {
    position: Vec3,
    pub axis: Vec3,
    ms: f64,
    volume: f64,
    k: f64,
    n_long: f64,
    n_trans: f64,
}
impl Grain {
    pub fn moment(&self) -> f64 {
        self.ms * self.volume
    }
    fn barrier(&self) -> f64 {
        (self.k + 0.5 * MU0 * self.ms * self.ms * (self.n_trans - self.n_long)) * self.volume
    }
    pub fn switching_field(&self) -> f64 {
        2. * self.barrier() / (MU0 * self.moment())
    }
}
#[derive(Clone, Copy, Default)]
struct Tensor {
    xx: f64,
    yy: f64,
    zz: f64,
    xy: f64,
    xz: f64,
    yz: f64,
}
impl Tensor {
    fn apply(self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.xx * v.x + self.xy * v.y + self.xz * v.z,
            self.xy * v.x + self.yy * v.y + self.yz * v.z,
            self.xz * v.x + self.yz * v.y + self.zz * v.z,
        )
    }
}
pub type Spins = [Vec3; 32];
pub struct Mesh {
    pub grains: Vec<Grain>,
    dipole: Vec<Tensor>,
    exchange: Vec<f64>,
}
impl Mesh {
    pub fn new() -> Self {
        let mut this = Self {
            grains: Vec::with_capacity(8),
            dipole: vec![Tensor::default(); 1024],
            exchange: vec![0.; 1024],
        };
        let mut r = Random::default();
        let pitch = 70e-9;
        for layer in 0..2 {
            for iz in 0..2 {
                for ix in 0..2 {
                    let mut g = Grain {
                        position: Vec3::new(
                            (ix as f64 - 0.5) * pitch,
                            if layer == 1 { 2.5e-6 } else { 0.4e-6 },
                            (iz as f64 - 0.5) * pitch,
                        ),
                        axis: Vec3::new(1., 0.38 * (r.uniform() - 0.5), 0.38 * (r.uniform() - 0.5))
                            .unit(),
                        ms: 350000.,
                        n_long: 0.30,
                        n_trans: 0.35,
                        ..Grain::default()
                    };
                    let radius = 24e-9 * (0.85 + 0.30 * r.uniform());
                    g.volume = 4.188790204786391 * radius * radius * radius;
                    g.k = 2400. * (0.75 + 0.50 * r.uniform());
                    this.grains.push(g);
                }
            }
        }
        for i in 0..8 {
            for j in 0..8 {
                if i != j {
                    let v = this.grains[i].position - this.grains[j].position;
                    let distance = v.norm();
                    let n = v / distance;
                    let c = this.grains[j].moment()
                        / (12.566370614359172 * distance * distance * distance);
                    this.dipole[i * 32 + j] = Tensor {
                        xx: c * (3. * n.x * n.x - 1.),
                        yy: c * (3. * n.y * n.y - 1.),
                        zz: c * (3. * n.z * n.z - 1.),
                        xy: 3. * c * n.x * n.y,
                        xz: 3. * c * n.x * n.z,
                        yz: 3. * c * n.y * n.z,
                    };
                    if distance < pitch * 1.01 {
                        this.exchange[i * 32 + j] = 8e-21;
                    }
                }
            }
        }
        this
    }
    pub fn erased(&self) -> Spins {
        let mut s = [Vec3::default(); 32];
        for i in 0..self.grains.len() {
            s[i] = self.grains[i].axis * if i % 2 == 1 { -1. } else { 1. };
        }
        s
    }
    fn interaction(&self, s: &Spins, i: usize) -> Vec3 {
        let mut h = Vec3::default();
        for j in 0..self.grains.len() {
            if j != i {
                h += self.dipole[i * 32 + j].apply(s[j]);
                h += s[j] * (self.exchange[i * 32 + j] / (MU0 * self.grains[i].moment()));
            }
        }
        h
    }
    fn field(&self, s: &Spins, external: &Spins, i: usize) -> Vec3 {
        let g = self.grains[i];
        let projection = s[i].dot(g.axis);
        let anisotropy = g.axis * (2. * g.k * projection / (MU0 * g.ms));
        let own = (s[i] * g.n_trans + g.axis * ((g.n_long - g.n_trans) * projection)) * (-g.ms);
        external[i] + self.interaction(s, i) + anisotropy + own
    }
    fn energy(&self, s: &Spins, external: &Spins) -> f64 {
        let mut e = 0.;
        for i in 0..self.grains.len() {
            let g = self.grains[i];
            let a = s[i].dot(g.axis);
            e -= MU0 * g.moment() * s[i].dot(external[i]);
            e -= g.k * g.volume * a * a;
            e += 0.5
                * MU0
                * g.ms
                * g.moment()
                * (g.n_trans * s[i].dot(s[i]) + (g.n_long - g.n_trans) * a * a);
            e -= 0.5 * MU0 * g.moment() * s[i].dot(self.interaction(s, i));
        }
        e
    }
    pub fn relax(&self, s: &mut Spins, external: &Spins, iterations: usize) {
        let mut before = self.energy(s, external);
        for _ in 0..iterations {
            let mut tangent = [Vec3::default(); 32];
            let (mut scale, mut residual) = (1f64, 0f64);
            for i in 0..self.grains.len() {
                let h = self.field(s, external, i);
                tangent[i] = h - s[i] * s[i].dot(h);
                scale = scale.max(h.norm() + self.grains[i].switching_field());
                residual = residual.max(
                    tangent[i].norm()
                        / (self.grains[i].switching_field() + external[i].norm()).max(1.),
                );
            }
            if residual < 1e-4 {
                break;
            }
            let mut step = 0.8 / scale;
            let mut accepted = false;
            for _ in 0..10 {
                let mut candidate = *s;
                for i in 0..self.grains.len() {
                    candidate[i] = (s[i] + tangent[i] * step).unit();
                }
                let after = self.energy(&candidate, external);
                if after <= before + 1e-32 {
                    *s = candidate;
                    before = after;
                    accepted = true;
                    break;
                }
                step *= 0.5;
            }
            if !accepted {
                break;
            }
        }
    }
    pub fn thermal_step(
        &self,
        s: &mut Spins,
        external: &Spins,
        temperature: f64,
        dt: f64,
        r: &mut Random,
    ) {
        if temperature <= 0. {
            return;
        }
        for i in 0..self.grains.len() {
            let g = self.grains[i];
            let h = external[i] + self.interaction(s, i);
            let along = h.dot(g.axis);
            let orientation = s[i].dot(g.axis);
            if along * orientation >= 0. {
                continue;
            }
            let reduced = (1. - along.abs() / g.switching_field()).max(0.);
            let rate = 1e9
                * (-(g.barrier() * reduced * reduced).max(0.) / (1.380649e-23 * temperature)).exp();
            let probability = -(-rate * dt).exp_m1();
            if r.uniform() < probability {
                s[i] = s[i] * -1.;
            }
        }
    }
    pub fn excitation(&self, h: f64) -> Spins {
        let mut s = [Vec3::default(); 32];
        for v in s.iter_mut().take(self.grains.len()) {
            *v = Vec3::new(h, 0., 0.);
        }
        s
    }
    pub fn transverse(&self, s: &Spins) -> f64 {
        let mut v = 0.;
        for i in 0..self.grains.len() {
            let a = s[i].dot(self.grains[i].axis);
            v += 1. - a * a;
        }
        v / self.grains.len() as f64
    }
}
