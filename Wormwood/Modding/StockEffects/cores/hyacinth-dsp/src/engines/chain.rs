use super::{Action, Echo, FourierOsc, Lowpass, Patch, Rng, View};
use std::f64::consts::TAU;
const H: usize = 48;
#[derive(Clone)]
struct Edge {
    a: usize,
    b: usize,
    w: f64,
    joint: Vec<f64>,
    corr: f64,
}
pub struct Model {
    pub re: Vec<f64>,
    pub im: Vec<f64>,
    d: usize,
    n: usize,
    digits: Vec<Vec<usize>>,
    stride: [usize; 6],
    rates: [f64; 6],
    edges: Vec<Edge>,
    local: Vec<f64>,
    interaction: Vec<f64>,
    bin: Vec<usize>,
    pc: Vec<f64>,
    ps: Vec<f64>,
    count: [f64; 49],
    phase: [f64; 49],
    pub pop: Vec<Vec<f64>>,
    steps: usize,
}
impl Model {
    pub fn new(seed: u32, d: usize, topology: usize) -> Self {
        let n = d.pow(6);
        let mut rng = Rng(seed);
        let mut rates = [0.; 6];
        let stride = std::array::from_fn(|j| d.pow(j as u32));
        let digits = (0..6)
            .map(|j| {
                rates[j] = 0.35 + 1.25 * rng.next();
                (0..n).map(|i| i / stride[j] % d).collect()
            })
            .collect::<Vec<Vec<usize>>>();
        let mut pairs = vec![(0, 1), (2, 3), (4, 5)];
        pairs.extend(match topology {
            2 => vec![
                (1, 2),
                (3, 4),
                (5, 0),
                (0, 3),
                (1, 4),
                (2, 5),
                (0, 4),
                (1, 3),
            ],
            1 => vec![(1, 2), (1, 4), (1, 5)],
            _ => vec![(1, 2), (3, 4), (5, 0)],
        });
        let edges = pairs
            .into_iter()
            .map(|(a, b)| Edge {
                a,
                b,
                w: 0.4 + rng.next(),
                joint: vec![0.; d * d],
                corr: 0.,
            })
            .collect::<Vec<_>>();
        let mut freq = [0.; 6];
        let mut bias = [0.; 6];
        let mut weights = [0; 6];
        for j in 0..6 {
            freq[j] = (rng.next() - 0.5) * 2.4;
            bias[j] = rng.next() * TAU;
            weights[j] = 1 + (rng.next() * 97.).floor() as usize;
        }
        let mut phase = [0.; 49];
        for k in 1..=H {
            phase[k] = rng.next() * TAU;
        }
        let mut m = Self {
            re: vec![0.; n],
            im: vec![0.; n],
            d,
            n,
            digits,
            stride,
            rates,
            edges,
            local: vec![0.; n],
            interaction: vec![0.; n],
            bin: vec![0; n],
            pc: vec![0.; n],
            ps: vec![0.; n],
            count: [0.; 49],
            phase,
            pop: vec![vec![0.; d]; 6],
            steps: 0,
        };
        for i in 0..n {
            let (mut e, mut bond, mut hash, mut phase) = (0., 0., 0usize, 0.);
            for j in 0..6 {
                let a = m.digits[j][i];
                let x = (a as f64 - (d - 1) as f64 / 2.) / (d - 1).max(1) as f64;
                e += freq[j] * x + 0.13 * x * x;
                hash += weights[j] * a;
                phase += bias[j] * a as f64;
            }
            for (j, edge) in m.edges.iter().enumerate() {
                let a = m.digits[edge.a][i];
                let b = m.digits[edge.b][i];
                bond +=
                    edge.w * (a as f64 - (d - 1) as f64 / 2.) * (b as f64 - (d - 1) as f64 / 2.)
                        / ((d - 1) * (d - 1)) as f64;
                hash += (j + 3) * a * b;
            }
            m.local[i] = e;
            m.interaction[i] = bond;
            m.bin[i] = 1 + hash % H;
            m.count[m.bin[i]] += 1.;
            m.pc[i] = phase.cos();
            m.ps[i] = phase.sin();
        }
        let amp = 1. / ((d * d * d) as f64).sqrt();
        for a in 0..d {
            for b in 0..d {
                for c in 0..d {
                    let i = a * (stride[0] + stride[1])
                        + b * (stride[2] + stride[3])
                        + c * (stride[4] + stride[5]);
                    m.re[i] = amp;
                }
            }
        }
        for j in 0..6 {
            for k in 0..d - 1 {
                m.rotate(j, k, rng.next() * 2.6);
            }
        }
        m.stats();
        m
    }
    fn rotate(&mut self, site: usize, level: usize, theta: f64) {
        let stride = self.stride[site];
        let block = stride * self.d;
        let (c, s) = (theta.cos(), theta.sin());
        for base in (0..self.n).step_by(block) {
            for offset in 0..stride {
                let a = base + level * stride + offset;
                let b = a + stride;
                let (ar, ai, br, bi) = (self.re[a], self.im[a], self.re[b], self.im[b]);
                self.re[a] = c * ar + s * bi;
                self.im[a] = c * ai - s * br;
                self.re[b] = c * br + s * ai;
                self.im[b] = c * bi - s * ar;
            }
        }
    }
    pub fn step(&mut self, dt: f64, coupling: f64, mixing: f64) {
        if dt <= 0. {
            return;
        }
        for i in 0..self.n {
            let phase = -dt * (self.local[i] + 4. * coupling * self.interaction[i]);
            let (c, s) = (phase.cos(), phase.sin());
            let (r, im) = (self.re[i], self.im[i]);
            self.re[i] = c * r - s * im;
            self.im[i] = s * r + c * im;
        }
        for j in 0..6 {
            for k in 0..self.d - 1 {
                self.rotate(j, k, dt * mixing * self.rates[j] * (1. + k as f64 * 0.21));
            }
        }
        self.steps += 1;
        if self.steps % 256 == 0 {
            self.normalize();
        }
    }
    fn normalize(&mut self) {
        let sum = (0..self.n)
            .map(|i| self.re[i] * self.re[i] + self.im[i] * self.im[i])
            .sum::<f64>();
        let scale = 1. / sum.sqrt();
        for i in 0..self.n {
            self.re[i] *= scale;
            self.im[i] *= scale;
        }
    }
    fn stats(&mut self) {
        for p in &mut self.pop {
            p.fill(0.);
        }
        for e in &mut self.edges {
            e.joint.fill(0.);
        }
        for i in 0..self.n {
            let p = self.re[i] * self.re[i] + self.im[i] * self.im[i];
            for j in 0..6 {
                self.pop[j][self.digits[j][i]] += p;
            }
            for e in &mut self.edges {
                e.joint[self.digits[e.a][i] * self.d + self.digits[e.b][i]] += p;
            }
        }
        for e in &mut self.edges {
            let sum = (0..self.d * self.d)
                .map(|k| (e.joint[k] - self.pop[e.a][k / self.d] * self.pop[e.b][k % self.d]).abs())
                .sum::<f64>();
            e.corr = (0.5 * sum).clamp(0., 1.);
        }
    }
    pub fn measure(&mut self, site: usize, u: f64) -> usize {
        self.stats();
        let mut level = self.d - 1;
        let mut total = 0.;
        for k in 0..self.d {
            total += self.pop[site][k];
            if u < total {
                level = k;
                break;
            }
        }
        for i in 0..self.n {
            if self.digits[site][i] != level {
                self.re[i] = 0.;
                self.im[i] = 0.;
            }
        }
        self.normalize();
        self.stats();
        level
    }
    pub fn spectrum(
        &mut self,
        mode: usize,
        brightness: f64,
        hz: f64,
        sr: f64,
        width: f64,
    ) -> Vec<[[f64; 2]; 2]> {
        let mut r = [0.; 49];
        let mut im = [0.; 49];
        let mut p = [0.; 49];
        for i in 0..self.n {
            let h = self.bin[i];
            p[h] += self.re[i] * self.re[i] + self.im[i] * self.im[i];
            r[h] += self.re[i] * self.pc[i] - self.im[i] * self.ps[i];
            im[h] += self.re[i] * self.ps[i] + self.im[i] * self.pc[i];
        }
        if mode == 2 {
            self.stats();
            r.fill(0.);
            im.fill(0.);
            for (j, e) in self.edges.iter().enumerate() {
                for a in 0..self.d {
                    for b in 0..self.d {
                        let h = 1 + (j * self.d * self.d + a * self.d + b) % 48;
                        let corr = e.joint[a * self.d + b] - self.pop[e.a][a] * self.pop[e.b][b];
                        r[h] += corr * self.phase[h].cos();
                        im[h] += corr * self.phase[h].sin();
                    }
                }
            }
        }
        let max_h = ((0.44 * sr / hz).floor() as usize).clamp(1, H);
        let mut raw = [[0.; 2]; 49];
        let mut peak = 1e-12f64;
        for h in 1..=max_h {
            let (amplitude, phase) = if mode == 1 {
                (p[h], 0.)
            } else if mode == 2 {
                (r[h].hypot(im[h]), im[h].atan2(r[h]))
            } else {
                let prev = if h == 1 { max_h } else { h - 1 };
                let cr = r[h] * r[prev] + im[h] * im[prev];
                let ci = im[h] * r[prev] - r[h] * im[prev];
                let phase = if cr * cr + ci * ci > 1e-22 {
                    ci.atan2(cr)
                } else {
                    0.
                };
                (
                    r[h].hypot(im[h]) / self.count[h].max(1.).sqrt(),
                    phase + self.phase[h] * 0.18,
                )
            };
            raw[h] = [amplitude, phase];
            peak = peak.max(amplitude);
        }
        let mut out = vec![[[0.; 2]; 2]; 49];
        let mut sum = 0.;
        for h in 1..=max_h {
            let mut v = raw[h][0] / peak / (h as f64).powf(2.15 - 1.8 * brightness);
            if h == 1 {
                v += 0.32;
            }
            let phi = raw[h][1];
            let side = width * self.phase[h].sin() * 0.85;
            out[h] = [
                [(v * phi.sin()) as f32 as f64, (v * phi.cos()) as f32 as f64],
                [
                    (v * (phi + side).sin()) as f32 as f64,
                    (v * (phi + side).cos()) as f32 as f64,
                ],
            ];
            sum += v;
        }
        let scale = 0.82 / sum.max(1e-12);
        for z in &mut out {
            for c in z {
                for x in c {
                    *x = (*x * scale) as f32 as f64;
                }
            }
        }
        out
    }
}
pub struct Chain {
    sr: f64,
    pub model: Model,
    patch: Patch,
    rng: Rng,
    clock: u64,
    table_clock: usize,
    midi: u8,
    hz: f64,
    gate: bool,
    hold: bool,
    env: f64,
    vol: f64,
    wet: f64,
    hp: [Lowpass; 2],
    banks: [Vec<[[f64; 2]; 2]>; 2],
    osc: [[FourierOsc; 2]; 2],
    active: usize,
    fade: usize,
    echo: Echo,
    notes: Vec<u8>,
    last_measure: Option<usize>,
}
impl Chain {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(super::Engine::Chain);
        let mut m = Model::new(p.seed[0], 3, 0);
        let b = m.spectrum(0, 0.62, 130.81278265, sr, 0.65);
        Self {
            sr,
            model: m,
            patch: p,
            rng: Rng(0x592890ab),
            clock: 0,
            table_clock: 0,
            midi: 48,
            hz: 130.81278265,
            gate: true,
            hold: true,
            env: 0.,
            vol: 0.45,
            wet: 0.18,
            hp: std::array::from_fn(|_| Lowpass::highpass(18., 0.5, sr)),
            banks: [b.clone(), b],
            osc: std::array::from_fn(|_| {
                std::array::from_fn(|_| FourierOsc::new(48, 130.81278265))
            }),
            active: 0,
            fade: 0,
            echo: Echo::new(sr, 0.227, 3600., 0.5, 0.28),
            notes: vec![],
            last_measure: None,
        }
    }
    pub fn configure(&mut self, p: Patch) {
        if p.values[0] != self.patch.values[0]
            || p.values[1] != self.patch.values[1]
            || p.seed != self.patch.seed
        {
            self.model = Model::new(
                p.seed[0],
                p.values[0].round() as usize,
                p.values[1].round() as usize,
            );
        }
        self.patch = p;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Reset => {
                self.model = Model::new(
                    p.seed[0],
                    p.values[0].round() as usize,
                    p.values[1].round() as usize,
                );
            }
            Action::Measure(site) => {
                let u = self.rng.next();
                self.last_measure = Some(self.model.measure(site.min(5), u));
            }
            Action::Hold(h) => {
                self.hold = h;
                self.gate = h || !self.notes.is_empty();
            }
            Action::Note(n, on, _) => {
                self.notes.retain(|x| *x != n);
                if on {
                    self.notes.push(n);
                    self.midi = n;
                } else if let Some(n) = self.notes.last() {
                    self.midi = *n;
                }
                self.gate = self.hold || !self.notes.is_empty();
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        let q = p.values;
        self.clock += 1;
        let interval = (self.sr * 0.04).round() as u64;
        if self.clock % interval == 0 {
            if q[12] < 0.5 {
                self.model.step(0.04 * q[3], q[4], q[5]);
            }
            self.table_clock += 1;
            if self.table_clock >= 2 {
                self.table_clock = 0;
                self.model.stats();
                let next = 1 - self.active;
                self.banks[next] = self.model.spectrum(
                    q[2].round() as usize,
                    q[6],
                    440. * 2f64.powf((self.midi as f64 - 69.) / 12.),
                    self.sr,
                    q[7],
                );
                self.active = next;
                self.fade = (0.055 * self.sr) as usize;
            }
        }
        let target = 440. * 2f64.powf((self.midi as f64 - 69.) / 12.);
        self.hz += (target - self.hz) * (1. - (-1. / (0.008 * self.sr)).exp());
        let duration = if self.gate { q[8] } else { q[9] };
        self.env += ((if self.gate { 1. } else { 0. }) - self.env)
            * (1. - (-1. / ((duration / 4.).max(0.003) * self.sr)).exp());
        self.vol += (q[11] - self.vol) * (1. - (-1. / (0.025 * self.sr)).exp());
        self.wet += (q[10] - self.wet) * (1. - (-1. / (0.025 * self.sr)).exp());
        let mix = if self.fade > 0 {
            1. - self.fade as f64 / (0.055 * self.sr)
        } else {
            1.
        };
        let mut x = [0.; 2];
        for ch in 0..2 {
            let mut y = [0.; 2];
            for b in 0..2 {
                let coeff: [[f64; 2]; 49] = std::array::from_fn(|i| self.banks[b][i][ch]);
                y[b] = self.osc[b][ch].sample(&coeff, self.hz, self.sr);
            }
            x[ch] = (y[self.active] * mix + y[1 - self.active] * (1. - mix)) * self.env;
            x[ch] = self.hp[ch].sample(x[ch]) * self.vol;
        }
        if self.fade > 0 {
            self.fade -= 1;
        }
        let delayed = self.echo.sample(x, true);
        [
            x[0] * (1. - 0.5 * self.wet) + delayed[0] * self.wet,
            x[1] * (1. - 0.5 * self.wet) + delayed[1] * self.wet,
        ]
    }
    pub fn view(&mut self) -> View {
        self.model.stats();
        View {
            a: self
                .model
                .pop
                .iter()
                .flat_map(|v| v.iter().copied())
                .collect(),
            b: self.model.edges.iter().map(|e| e.corr).collect(),
            lines: self
                .model
                .edges
                .iter()
                .map(|e| [e.a as f64, e.b as f64, e.corr, 0.])
                .collect(),
            info: format!(
                "{} basis states · {} links{}",
                self.model.n,
                self.model.edges.len(),
                self.last_measure
                    .map(|n| format!(" · measured level {}", n))
                    .unwrap_or_default()
            ),
            ..View::default()
        }
    }
}
