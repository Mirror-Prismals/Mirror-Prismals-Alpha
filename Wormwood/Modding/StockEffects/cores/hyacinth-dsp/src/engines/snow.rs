use super::{Action, Compressor, Echo, FourierOsc, Lowpass, Patch, View};
use std::f64::consts::{PI, TAU};
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub x: f64,
    pub y: f64,
    pub u: f64,
    pub v: f64,
    pub w: f64,
}
struct Sfc([u32; 4]);
impl Sfc {
    fn next(&mut self) -> f64 {
        let [a, b, c, d] = self.0;
        let t = a.wrapping_add(b).wrapping_add(d);
        let cc = c.rotate_left(21);
        self.0 = [
            b ^ (b >> 9),
            c.wrapping_add(c << 3),
            cc.wrapping_add(t),
            d.wrapping_add(1),
        ];
        t as f64 / 4294967296.
    }
}
fn add(arm: &mut Vec<Segment>, x: f64, y: f64, mut u: f64, mut v: f64, w: f64) {
    let wedge = (PI / 6.).tan();
    let mut t = 1f64;
    for sign in [-1., 1.] {
        let p = sign * y - wedge * x;
        let q = sign * v - wedge * u;
        if p > 1e-7 {
            return;
        }
        if q > 0. && q > p {
            t = t.min(-p / (q - p));
        }
    }
    u = x + (u - x) * t;
    v = y + (v - y) * t;
    if (u - x).hypot(v - y) > 0.004 {
        arm.push(Segment { x, y, u, v, w });
    }
}
pub fn geometry(seed: [u32; 4]) -> Vec<Segment> {
    let mut r = Sfc(seed);
    for _ in 0..20 {
        r.next();
    }
    let root = 0.065 + r.next() * 0.11;
    let width = 0.012 + r.next() * 0.017;
    let count = 4 + (r.next() * 7.).floor() as usize;
    let spread = 0.22 + r.next() * 0.43;
    let exponent = 0.55 + r.next() * 1.8;
    let twiggy = r.next();
    let rim = r.next();
    let tilt = PI / 3.;
    let mut arm = vec![];
    add(&mut arm, root * 0.65, 0., 1., 0., width);
    for j in 0..count {
        let x = root + 0.06 + (0.87 - root) * (j as f64 + 0.25 + r.next() * 0.5) / count as f64;
        let len = (x * 0.91).min(spread * (PI * x).sin().powf(exponent) * (0.45 + r.next() * 0.95));
        let twigs = (1. + twiggy * 4. + r.next() * 2.).floor() as usize;
        let bw = width * (0.38 + r.next() * 0.25);
        let twig_data: Vec<_> = (0..twigs)
            .map(|n| {
                (
                    (n as f64 + 0.4 + r.next() * 0.35) / (twigs as f64 + 0.5),
                    0.06 + r.next() * 0.29,
                )
            })
            .collect();
        for sign in [-1., 1.] {
            let u = x + len * 0.5;
            let v = sign * len * tilt.sin();
            add(&mut arm, x, 0., u, v, bw);
            for &(at, length) in &twig_data {
                let tx = x + len * 0.5 * at;
                let ty = v * at;
                let tl = len * length * (1. - 0.55 * at);
                add(&mut arm, tx, ty, tx + tl, ty, bw * 0.58);
                if twiggy > 0.45 {
                    add(
                        &mut arm,
                        tx,
                        ty,
                        tx - tl * 0.42,
                        ty + sign * tl * 0.727,
                        bw * 0.48,
                    );
                }
            }
            if rim > 0.64 {
                let tx = x + len * 0.34;
                let ty = v * 0.68;
                add(&mut arm, tx, ty, u, v * 0.4, bw * 0.5);
            }
        }
    }
    let mut all = vec![];
    for a in 0..6 {
        let theta = a as f64 * PI / 3. - PI / 2.;
        let (c, s) = (theta.cos(), theta.sin());
        for q in &arm {
            all.push(Segment {
                x: q.x * c - q.y * s,
                y: q.x * s + q.y * c,
                u: q.u * c - q.v * s,
                v: q.u * s + q.v * c,
                w: q.w,
            });
        }
        let t = theta + PI / 3.;
        all.push(Segment {
            x: root * c,
            y: root * s,
            u: root * t.cos(),
            v: root * t.sin(),
            w: width * 0.7,
        });
    }
    let radius = all
        .iter()
        .map(|q| (q.x.hypot(q.y) + q.w / 2.).max(q.u.hypot(q.v) + q.w / 2.))
        .fold(0., f64::max);
    for q in &mut all {
        q.x /= radius;
        q.y /= radius;
        q.u /= radius;
        q.v /= radius;
        q.w /= radius;
    }
    all
}
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn raster(segments: &[Segment], angle: f64) -> Vec<u8> {
    use std::ffi::c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(s: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: *mut c_void,
            info: u32,
        ) -> *mut c_void;
        fn CGContextRelease(c: *mut c_void);
        fn CGContextSetRGBStrokeColor(c: *mut c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextSetLineCap(c: *mut c_void, cap: i32);
        fn CGContextSetLineWidth(c: *mut c_void, w: f64);
        fn CGContextBeginPath(c: *mut c_void);
        fn CGContextMoveToPoint(c: *mut c_void, x: f64, y: f64);
        fn CGContextAddLineToPoint(c: *mut c_void, x: f64, y: f64);
        fn CGContextStrokePath(c: *mut c_void);
    }
    let mut data = vec![0u8; 512 * 512 * 4];
    unsafe {
        let space = CGColorSpaceCreateDeviceRGB();
        let c = CGBitmapContextCreate(data.as_mut_ptr().cast(), 512, 512, 8, 512 * 4, space, 1);
        assert!(!c.is_null());
        CGContextSetRGBStrokeColor(c, 1., 1., 1., 1.);
        CGContextSetLineCap(c, 1);
        let (co, si) = ((angle * PI / 180.).cos(), (angle * PI / 180.).sin());
        for q in segments {
            let point = |x, y| {
                (
                    256. + (x * co - y * si) * 512. * 0.44,
                    256. + (x * si + y * co) * 512. * 0.44,
                )
            };
            let (x, y) = point(q.x, q.y);
            let (u, v) = point(q.u, q.v);
            CGContextSetLineWidth(c, q.w * 512. * 0.44);
            CGContextBeginPath(c);
            CGContextMoveToPoint(c, x, y);
            CGContextAddLineToPoint(c, u, v);
            CGContextStrokePath(c);
        }
        CGContextRelease(c);
        CGColorSpaceRelease(space);
    }
    data.chunks_exact(4).map(|p| p[3]).collect()
}
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn raster(_: &[Segment], _: f64) -> Vec<u8> {
    panic!("Snowflake rasterization requires macOS CoreGraphics")
}
pub fn projection(segments: &[Segment], angle: f64, mode: usize) -> Vec<f64> {
    let px = raster(segments, angle);
    let mut out = vec![0.; 512];
    for x in 0..512 {
        let (mut mass, mut lo, mut hi) = (0., 512i32, -1i32);
        for y in 0..512 {
            let a = px[y * 512 + x] as f64 / 255.;
            mass += a;
            if a > 0.06 {
                lo = lo.min(y as i32);
                hi = y as i32;
            }
        }
        out[x] = if mode == 1 {
            (hi - lo + 1).max(0) as f64
        } else {
            mass
        };
    }
    let mut sm: Vec<f64> = (0..512)
        .map(|i| {
            (out[(i + 510) % 512]
                + 4. * out[(i + 511) % 512]
                + 6. * out[i]
                + 4. * out[(i + 1) % 512]
                + out[(i + 2) % 512])
                / 16.
        })
        .collect();
    if mode == 2 {
        sm = (0..512)
            .map(|i| (sm[(i + 1) % 512] - sm[(i + 511) % 512]) * 0.5)
            .collect();
    }
    let mean = sm.iter().sum::<f64>() / 512.;
    let mut peak = 0f64;
    for x in &mut sm {
        *x -= mean;
        peak = peak.max(x.abs());
    }
    for x in &mut sm {
        *x /= peak.max(1e-9);
    }
    sm
}
pub fn fourier(samples: &[f64]) -> Vec<[f64; 2]> {
    let mut out = vec![[0.; 2]; 97];
    for k in 1..=96 {
        for j in 0..512 {
            let a = TAU * k as f64 * j as f64 / 512.;
            out[k][0] += samples[j] * (a.cos() as f32 as f64);
            out[k][1] += samples[j] * (a.sin() as f32 as f64);
        }
        for v in &mut out[k] {
            *v = (*v * 2. / 512.) as f32 as f64;
        }
    }
    out
}
fn soften(base: &[[f64; 2]], melt: f64) -> (Vec<[f64; 2]>, Vec<f64>) {
    let cutoff = 2.2 + 94. * (1. - melt / 100.).powi(2);
    let mut coeff = vec![[0.; 2]; 97];
    let mut display = vec![0f32; 512];
    for k in 1..=96 {
        let gain = (-0.5 * (k as f64 / cutoff).powi(2)).exp();
        coeff[k] = [
            (base[k][0] * gain) as f32 as f64,
            (base[k][1] * gain) as f32 as f64,
        ];
        for j in 0..512 {
            let a = TAU * k as f64 * j as f64 / 512.;
            display[j] = (display[j] as f64
                + coeff[k][0] * (a.cos() as f32 as f64)
                + coeff[k][1] * (a.sin() as f32 as f64)) as f32;
        }
    }
    let peak = display
        .iter()
        .map(|x| x.abs() as f64)
        .fold(0., f64::max)
        .max(1e-9);
    let scale = 0.95 / peak;
    for c in &mut coeff {
        for x in c {
            *x = (*x * scale) as f32 as f64;
        }
    }
    (
        coeff,
        display
            .iter()
            .map(|x| (*x as f64 * scale) as f32 as f64)
            .collect(),
    )
}
struct Voice {
    midi: u8,
    hz: f64,
    osc: FourierOsc,
    old: Vec<[f64; 2]>,
    coeff: Vec<[f64; 2]>,
    fade: usize,
    env: f64,
    age: f64,
    release: Option<(f64, f64, f64)>,
    preview: bool,
    stolen: bool,
}
pub struct Snow {
    sr: f64,
    patch: Patch,
    pub segments: Vec<Segment>,
    base: Vec<[f64; 2]>,
    coeff: Vec<[f64; 2]>,
    wave: Vec<f64>,
    voices: Vec<Voice>,
    hold: bool,
    last: u8,
    echo: Echo,
    hp: Lowpass,
    volume: f64,
    wet: f64,
    compressor: Compressor,
}
impl Snow {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(super::Engine::Snow);
        let segments = geometry(p.seed);
        let base = fourier(&projection(&segments, p.values[1], p.values[0] as usize));
        let (coeff, wave) = soften(&base, p.values[2]);
        Self {
            sr,
            patch: p,
            segments,
            base,
            coeff,
            wave,
            voices: vec![],
            hold: false,
            last: 48,
            echo: Echo::new(sr, 0.271, 3400., 1., 0.32),
            hp: Lowpass::highpass(20., 0.707, sr),
            volume: 0.32,
            wet: 0.0324,
            compressor: Compressor::new(sr, -3., 12., 3., 0.002, 0.12),
        }
    }
    pub fn configure(&mut self, p: Patch) {
        if p.seed != self.patch.seed {
            self.segments = geometry(p.seed);
        }
        if p.seed != self.patch.seed || p.values[..2] != self.patch.values[..2] {
            self.base = fourier(&projection(
                &self.segments,
                p.values[1],
                p.values[0] as usize,
            ));
        }
        if p.seed != self.patch.seed || p.values[..3] != self.patch.values[..3] {
            let (c, w) = soften(&self.base, p.values[2]);
            self.coeff = c;
            self.wave = w;
            for v in &mut self.voices {
                if v.release.is_none() {
                    v.old = v.coeff.clone();
                    v.coeff = self.coeff.clone();
                    v.fade = (0.045 * self.sr) as usize;
                }
            }
        }
        self.patch = p;
    }
    fn note(&mut self, n: u8, preview: bool) {
        if self.voices.iter().filter(|v| !v.stolen).count() >= 6 {
            if let Some(v) = self.voices.iter_mut().find(|v| !v.stolen) {
                v.stolen = true;
                v.release = Some((v.age, 0.02, v.env));
            }
        }
        let hz = 440. * 2f64.powf((n as f64 - 69.) / 12.);
        self.voices.push(Voice {
            midi: n,
            hz,
            osc: FourierOsc::new(96, hz),
            old: self.coeff.clone(),
            coeff: self.coeff.clone(),
            fade: 0,
            env: 0.,
            age: 0.,
            release: None,
            preview,
            stolen: false,
        });
        self.last = n;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Note(n, true, _) => {
                if self.hold {
                    if let Some(v) = self.voices.iter_mut().find(|v| v.release.is_none()) {
                        v.midi = n;
                    } else {
                        self.note(n, false);
                    }
                } else {
                    self.note(n, false);
                }
                self.last = n;
            }
            Action::Note(n, false, _) => {
                if !self.hold {
                    for v in &mut self.voices {
                        if v.midi == n && v.release.is_none() {
                            v.release = Some((v.age, p.values[4], v.env));
                        }
                    }
                }
            }
            Action::Hold(h) => {
                self.hold = h;
                if h {
                    self.note(self.last, false);
                } else {
                    for v in &mut self.voices {
                        if v.release.is_none() {
                            v.release = Some((v.age, p.values[4], v.env));
                        }
                    }
                }
            }
            Action::Trigger(_) => self.note(self.last, true),
            Action::Reset => {
                self.voices.clear();
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        let q = p.values;
        let mut mono = 0.;
        for v in &mut self.voices {
            v.age += 1. / self.sr;
            if v.preview && v.age >= 0.85f64.max(q[3] + 0.15) && v.release.is_none() {
                v.release = Some((v.age, q[4], v.env));
            }
            v.env = if let Some((start, duration, from)) = v.release {
                from * (1. - (v.age - start) / duration).clamp(0., 1.)
            } else {
                0.24 * (v.age / q[3]).min(1.)
            };
            let hz = 440. * 2f64.powf((v.midi as f64 - 69.) / 12.);
            v.hz += (hz - v.hz) * (1. - (-1. / (0.008 * self.sr)).exp());
            let mut mixed = [[0.; 2]; 97];
            let blend = if v.fade > 0 {
                1. - v.fade as f64 / (0.045 * self.sr)
            } else {
                1.
            };
            for k in 0..97 {
                for c in 0..2 {
                    mixed[k][c] = v.old[k][c] * (1. - blend) + v.coeff[k][c] * blend;
                }
            }
            mono += v.osc.sample(&mixed, v.hz, self.sr) * v.env;
            if v.fade > 0 {
                v.fade -= 1;
            }
        }
        self.voices.retain(|v| {
            v.release
                .map(|(s, d, _)| v.age < s + d + 0.02)
                .unwrap_or(true)
        });
        let dry = self.hp.sample(mono);
        let echo = self.echo.sample([dry; 2], false)[0];
        self.volume += (q[6] / 100. * 0.5 - self.volume) * (1. - (-1. / (0.025 * self.sr)).exp());
        self.wet += (q[5] / 100. * 0.18 - self.wet) * (1. - (-1. / (0.025 * self.sr)).exp());
        let x = (dry + echo * self.wet) * self.volume;
        let x = self.compressor.sample(x);
        [x, x]
    }
    pub fn view(&self) -> View {
        View {
            a: self.wave.clone(),
            lines: self.segments.iter().map(|q| [q.x, q.y, q.u, q.v]).collect(),
            info: format!(
                "{} crystal segments · {} voices · shape {:08x}{:08x}{:08x}{:08x}",
                self.segments.len(),
                self.voices.len(),
                self.patch.seed[0],
                self.patch.seed[1],
                self.patch.seed[2],
                self.patch.seed[3]
            ),
            ..View::default()
        }
    }
}
