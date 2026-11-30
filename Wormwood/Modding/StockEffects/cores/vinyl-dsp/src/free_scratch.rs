//! Exact source-time freehand circle/ellipse calibration used by Vinyl Sim's native UI.
use std::ops::{Add, Mul, Sub};
const TURN: f64 = std::f64::consts::TAU;
fn remainder(x: f64) -> f64 {
    x - (x / TURN).round_ties_even() * TURN
}
#[derive(Clone, Copy, Default, Debug)]
struct Point {
    x: f64,
    y: f64,
}
impl Point {
    fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
    fn dot(self, p: Self) -> f64 {
        self.x * p.x + self.y * p.y
    }
}
impl Add for Point {
    type Output = Self;
    fn add(self, p: Self) -> Self {
        Self::new(self.x + p.x, self.y + p.y)
    }
}
impl Sub for Point {
    type Output = Self;
    fn sub(self, p: Self) -> Self {
        Self::new(self.x - p.x, self.y - p.y)
    }
}
impl Mul<f64> for Point {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}
#[derive(Clone, Copy, Default)]
struct Contact {
    p: Point,
    phase: f64,
    time: f64,
}
#[derive(Clone, Copy)]
struct Rim {
    center: Point,
    drift: Point,
    rx: f64,
    ry: f64,
    skew: f64,
    time: f64,
}
impl Default for Rim {
    fn default() -> Self {
        Self {
            center: Point::default(),
            drift: Point::default(),
            rx: 1.,
            ry: 1.,
            skew: 0.,
            time: 0.,
        }
    }
}
impl Rim {
    fn normalized(&self, p: Point, t: f64) -> Point {
        let arm = p - (self.center + self.drift * (t - self.time));
        let x = arm.x / self.rx;
        Point::new(x, (arm.y - self.skew * x) / self.ry)
    }
}
struct LoopRim {
    trail: [Contact; 256],
    write: usize,
    count: usize,
    phase: f64,
    time: f64,
    last_fit: f64,
    last_motion: f64,
    calibrated: bool,
    rim: Rim,
}
impl Default for LoopRim {
    fn default() -> Self {
        Self {
            trail: [Contact::default(); 256],
            write: 0,
            count: 0,
            phase: 0.,
            time: 0.,
            last_fit: 0.,
            last_motion: 0.,
            calibrated: false,
            rim: Rim::default(),
        }
    }
}
impl LoopRim {
    fn recent(&self, i: usize) -> Contact {
        self.trail[(self.write + 256 - 1 - i) % 256]
    }
    fn remember(&mut self, p: Point) {
        self.trail[self.write] = Contact {
            p,
            phase: self.phase,
            time: self.time,
        };
        self.write = (self.write + 1) % 256;
        self.count = (self.count + 1).min(256);
    }
    fn calibrate(&mut self, current: Point, radius: f64) {
        if self.count < 18 || (self.phase - self.last_fit).abs() < 1.2 {
            return;
        }
        self.last_fit = self.phase;
        let mut used = 1;
        while used < self.count && (self.phase - self.recent(used).phase).abs() < TURN {
            used += 1;
        }
        if used == self.count {
            return;
        }
        let a = self.recent(used);
        let b = self.recent(used - 1);
        let target = self.phase - TURN.copysign(self.phase - a.phase);
        let w = (target - a.phase) / (b.phase - a.phase);
        let old = a.p + (b.p - a.p) * w;
        let lap = self.time - (a.time + (b.time - a.time) * w);
        if lap <= 0.05 || (current - old).length() > 0.65 * radius {
            self.calibrated = false;
            return;
        }
        let (mut low, mut high) = (current, current);
        for i in 0..used {
            let p = self.recent(i).p;
            low = Point::new(low.x.min(p.x), low.y.min(p.y));
            high = Point::new(high.x.max(p.x), high.y.max(p.y));
        }
        let center = (low + high) * 0.5;
        let (mut lr, mut hr) = (1e12f64, 0.0f64);
        for i in 0..used {
            let r = (self.recent(i).p - center).length();
            lr = lr.min(r);
            hr = hr.max(r);
        }
        if hr - lr < 0.052 * radius {
            self.calibrated = false;
            return;
        }
        let drift = (current - old) * (1. / lap);
        let (mut lo, mut hi) = ([0.; 4], [0.; 4]);
        for i in 0..used {
            let c = self.recent(i);
            let p = c.p + drift * (self.time - c.time) - current;
            let proj = [
                p.x,
                p.y,
                (p.x + p.y) * 0.7071067811865475,
                (p.x - p.y) * 0.7071067811865475,
            ];
            if i == 0 {
                lo = proj;
                hi = proj;
            }
            for j in 0..4 {
                lo[j] = lo[j].min(proj[j]);
                hi[j] = hi[j].max(proj[j]);
            }
        }
        let rx = (hi[0] - lo[0]) * 0.5;
        let height = (hi[1] - lo[1]) * 0.5;
        if rx.min(height) < 0.4 * radius || rx.max(height) > 1.7 * radius {
            self.calibrated = false;
            return;
        }
        let plus = 0.5 * (hi[2] - lo[2]);
        let minus = 0.5 * (hi[3] - lo[3]);
        let skew = (plus * plus - minus * minus) / (2. * rx);
        if skew.abs() > 0.75 * height {
            self.calibrated = false;
            return;
        }
        let candidate = Rim {
            center: current + Point::new((hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5),
            drift,
            rx,
            ry: (height * height - skew * skew).sqrt(),
            skew,
            time: self.time,
        };
        let (mut min_r, mut max_r) = (2.0f64, 0.0f64);
        for i in 0..used {
            let c = self.recent(i);
            let r = candidate.normalized(c.p, c.time).length();
            min_r = min_r.min(r);
            max_r = max_r.max(r);
        }
        if min_r < 0.69 || max_r > 1.33 {
            self.calibrated = false;
            return;
        }
        let shaped = (rx - height).abs() > 0.025 * radius
            || skew.abs() > 0.025 * radius
            || max_r - min_r > 0.055;
        self.calibrated = shaped;
        if shaped {
            self.rim = candidate;
        }
    }
    fn track(&mut self, p: Point, previous: Point, dt: f64, delta: f64, radius: f64) -> f64 {
        self.phase += delta;
        self.time += dt;
        let distance = (p - previous).length();
        if self.time - self.last_motion > 0.3 {
            self.calibrated = false;
            self.count = 0;
            self.last_fit = self.phase;
        }
        if distance == 0. {
            return 0.;
        }
        self.last_motion = self.time;
        if self.count == 0 || (p - self.recent(0).p).length() > 1f64.max(radius / 26.) {
            self.remember(p);
            self.calibrate(p, radius);
        }
        if !self.calibrated {
            return delta;
        }
        let a = self.rim.normalized(previous, self.time - dt);
        let b = self.rim.normalized(p, self.time);
        if (b.length() - 1.).abs() > 0.34
            || (a.length() - 1.).abs() > 0.34
            || self.rim.drift.length() * dt > 0.5 * distance
        {
            self.calibrated = false;
            return delta;
        }
        (a.x * b.y - a.y * b.x).atan2(a.x * b.x + a.y * b.y)
    }
}
#[derive(Clone, Copy, Default)]
struct Circle {
    center: Point,
    radius: f64,
}
/// Port of FreeScratch.h. The caller supplies unscaled view coordinates and event intervals.
pub struct FreeScratch {
    trail: [Point; 96],
    times: [f64; 96],
    clock: f64,
    speed_average: f64,
    fast_arc: bool,
    loop_rim: LoopRim,
    count: usize,
    write: usize,
    previous: Point,
    first: Point,
    center: Point,
    center_goal: Point,
    radius: f64,
    radius_goal: f64,
    stroke: f64,
    calibration_error: f64,
    active: bool,
    have_orbit: bool,
}
impl Default for FreeScratch {
    fn default() -> Self {
        Self {
            trail: [Point::default(); 96],
            times: [0.; 96],
            clock: 0.,
            speed_average: 0.,
            fast_arc: false,
            loop_rim: LoopRim::default(),
            count: 0,
            write: 0,
            previous: Point::default(),
            first: Point::default(),
            center: Point::default(),
            center_goal: Point::default(),
            radius: 80.,
            radius_goal: 80.,
            stroke: 0.,
            calibration_error: 0.,
            active: false,
            have_orbit: false,
        }
    }
}
impl FreeScratch {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn begin(&mut self, x: f64, y: f64) {
        self.reset();
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.previous = Point::new(x, y);
        self.remember(self.previous);
        self.loop_rim.remember(self.previous);
        self.active = true;
    }
    pub fn move_to(&mut self, x: f64, y: f64, elapsed: f64) -> f64 {
        if !x.is_finite() || !y.is_finite() {
            self.reset();
            return 0.;
        }
        if !self.active {
            self.begin(x, y);
            return 0.;
        }
        let dt = if elapsed.is_finite() {
            elapsed.clamp(0.0001, 10.)
        } else {
            1. / 120.
        };
        self.clock += dt;
        let p = Point::new(x, y);
        let distance = (p - self.previous).length();
        let hand_rate = distance / (dt * self.radius.max(20.));
        if self.speed_average == 0. && distance > 0. {
            self.speed_average = hand_rate;
        }
        self.speed_average += (hand_rate - self.speed_average) * -(-dt / 0.18).exp_m1();
        if self.speed_average > 2.75 {
            self.fast_arc = true;
        } else if self.speed_average < 1.65 {
            self.fast_arc = false;
        }
        if distance == 0. {
            return self.loop_rim.track(p, self.previous, dt, 0., self.radius);
        }
        let near = self.have_orbit
            && ((p - self.center).length() - self.radius).abs() < 0.25 * self.radius;
        let spacing = if near {
            (self.radius / 14.).clamp(2., 16.)
        } else {
            1.5
        };
        let new = (p - self.recent(0)).length() >= spacing;
        if new {
            self.remember(p);
        }
        let used = if self.have_orbit {
            self.count.min(if self.fast_arc { 24 } else { 76 })
        } else {
            self.count
        };
        let short = if self.fast_arc { 12 } else { 24 };
        let mut fit = Circle::default();
        if self.have_orbit && new && self.straight() {
            self.center_goal = self.center;
            self.radius_goal = self.radius;
        } else if new && (self.fit(used, &mut fit) || (used > short && self.fit(short, &mut fit))) {
            if !self.have_orbit {
                self.center = fit.center;
                self.radius = fit.radius;
                self.have_orbit = true;
            }
            self.center_goal = fit.center;
            self.radius_goal = fit.radius;
        }
        let travel = if self.have_orbit {
            let weight = -(-distance / 8f64.max(0.24 * self.radius)).exp_m1();
            let offset = self.center_goal - self.center;
            let step = weight.min(distance / distance.max(offset.length()));
            let next = self.center + offset * step;
            self.radius += (self.radius_goal - self.radius) * weight;
            let from = self.previous - self.center;
            let to = p - next;
            let inner = 0.45 * self.radius;
            let geometric = Self::swept(from, to, inner);
            let t = if self.fast_arc {
                self.calibration_error = 0.;
                geometric
            } else {
                let direct = Self::swept(from, p - self.center, inner);
                self.calibration_error += remainder(geometric - direct);
                let length = self.radius * if self.count > 50 { 0.5 } else { 1.75 };
                let correction = self.calibration_error * -(-distance / length).exp_m1();
                self.calibration_error -= correction;
                direct + correction
            };
            self.center = next;
            t
        } else {
            let next = ((p.y - self.first.y) / 80.).atan();
            let t = next - self.stroke;
            self.stroke = next;
            t
        };
        let t = self
            .loop_rim
            .track(p, self.previous, dt, travel, self.radius);
        self.previous = p;
        t
    }
    fn swept(a: Point, b: Point, inner: f64) -> f64 {
        let mut dot = a.dot(b);
        if a.length().min(b.length()) < inner {
            dot = dot.max(inner * inner);
        }
        (a.x * b.y - a.y * b.x).atan2(dot)
    }
    fn recent(&self, i: usize) -> Point {
        self.trail[(self.write + 96 - 1 - i) % 96]
    }
    fn straight(&self) -> bool {
        if self.count < 3 {
            return false;
        }
        let a = self.recent(1) - self.recent(2);
        let b = self.recent(0) - self.recent(1);
        (a.x * b.y - a.y * b.x).abs() < 0.045 * a.length()
    }
    fn remember(&mut self, p: Point) {
        if self.count == 0 {
            self.first = p;
        }
        self.trail[self.write] = p;
        self.times[self.write] = self.clock;
        self.write = (self.write + 1) % 96;
        self.count = (self.count + 1).min(96);
    }
    fn sample(&self, used: usize, i: usize) -> Point {
        self.trail[(self.write + 96 - used + i) % 96]
    }
    fn refine(&self, used: usize, circle: &mut Circle) {
        #[derive(Clone, Copy, Default)]
        struct O {
            time: f64,
            phase: f64,
            radius: f64,
            pg: Point,
            rg: Point,
        }
        let index = |i| (self.write + 96 - used + i) % 96;
        let mut mean_time = 0.;
        for i in 0..used {
            mean_time += self.times[index(i)] / used as f64;
        }
        let mut center = circle.center;
        for _ in 0..6 {
            let mut samples = [O::default(); 96];
            let (mut prev, mut phase, mut mp, mut mr, mut slope, mut variance) =
                (0., 0., 0., 0., 0., 0.);
            let (mut mpg, mut gs, mut mrg) = (Point::default(), Point::default(), Point::default());
            for i in 0..used {
                let arm = self.trail[index(i)] - center;
                let length = arm.length();
                if length < 4. {
                    return;
                }
                let angle = arm.y.atan2(arm.x);
                phase += if i > 0 {
                    remainder(angle - prev)
                } else {
                    angle
                };
                prev = angle;
                let time = self.times[index(i)] - mean_time;
                let pg = Point::new(arm.y / (length * length), -arm.x / (length * length));
                let rg = arm * (-1. / length);
                samples[i] = O {
                    time,
                    phase,
                    radius: length,
                    pg,
                    rg,
                };
                mp += phase / used as f64;
                mr += length / used as f64;
                mpg = mpg + pg * (1. / used as f64);
                mrg = mrg + rg * (1. / used as f64);
                slope += phase * time;
                gs = gs + pg * time;
                variance += time * time;
            }
            if variance < 1e-6 {
                return;
            }
            slope /= variance;
            gs = gs * (1. / variance);
            let (mut xx, mut xy, mut yy, mut mse) = (0.001, 0., 0.001, 0.);
            let mut gradient = Point::default();
            for s in samples.iter().take(used) {
                let tangent = (s.pg - mpg - gs * s.time) * mr;
                let error = (s.phase - mp - slope * s.time) * mr;
                let radial = s.rg - mrg;
                mse += error * error / used as f64;
                gradient = gradient + tangent * error + radial * (0.018 * (s.radius - mr));
                xx += tangent.x * tangent.x + 0.018 * radial.x * radial.x;
                xy += tangent.x * tangent.y + 0.018 * radial.x * radial.y;
                yy += tangent.y * tangent.y + 0.018 * radial.y * radial.y;
            }
            if mse > 1.8f64.max(0.08 * mr).powi(2) {
                return;
            }
            let prior = if self.have_orbit { self.radius } else { 80. };
            let weight = 0.0002 * used as f64;
            gradient = gradient + mrg * (weight * (mr - prior));
            xx += weight * mrg.x * mrg.x;
            xy += weight * mrg.x * mrg.y;
            yy += weight * mrg.y * mrg.y;
            let determinant = xx * yy - xy * xy;
            if determinant < 1e-10 {
                return;
            }
            let step = Point::new(
                (xy * gradient.y - yy * gradient.x) / determinant,
                (xy * gradient.x - xx * gradient.y) / determinant,
            );
            center = center + step * (0.22 * mr / step.length().max(0.001)).min(1.);
            if step.length() < 0.04 {
                break;
            }
        }
        let mut radius = 0.;
        for i in 0..used {
            radius += (self.recent(i) - center).length() / used as f64;
        }
        if (8.0..=1200.).contains(&radius) {
            *circle = Circle { center, radius };
        }
    }
    fn fit(&self, used: usize, result: &mut Circle) -> bool {
        let mut pixel = true;
        for i in 1..used {
            let d = self.sample(used, i) - self.sample(used, 0);
            if (2. * d.x - (2. * d.x).round()).abs() > 1e-5
                || (2. * d.y - (2. * d.y).round()).abs() > 1e-5
            {
                pixel = false;
                break;
            }
        }
        if used < if pixel && !self.fast_arc { 9 } else { 4 } {
            return false;
        }
        let mut mean = Point::default();
        for i in 0..used {
            mean = mean + self.sample(used, i);
        }
        mean = mean * (1. / used as f64);
        let (mut xx, mut xy, mut yy, mut xq, mut yq) = (0., 0., 0., 0., 0.);
        for i in 0..used {
            let p = self.sample(used, i) - mean;
            let q = p.dot(p);
            xx += p.x * p.x;
            xy += p.x * p.y;
            yy += p.y * p.y;
            xq += p.x * q;
            yq += p.y * q;
        }
        let determinant = xx * yy - xy * xy;
        let variance = xx + yy;
        if determinant <= 1e-6 * variance * variance {
            return false;
        }
        let offset = Point::new(
            (yy * xq - xy * yq) / (2. * determinant),
            (xx * yq - xy * xq) / (2. * determinant),
        );
        *result = Circle {
            center: mean + offset,
            radius: (offset.dot(offset) + variance / used as f64).sqrt(),
        };
        if result.radius < 6. || result.radius > 1500. {
            return false;
        }
        let mut error = 0.;
        for i in 0..used {
            let e = (self.sample(used, i) - result.center).length() - result.radius;
            error += e * e;
        }
        let radial_error = (error / used as f64).sqrt();
        let narrow = (determinant / (variance * used as f64)).sqrt();
        if radial_error > 1f64.max(0.16 * result.radius)
            || narrow <= 0.018f64.max(2.8 * radial_error)
        {
            return false;
        }
        if self.fast_arc || (!pixel && radial_error < 1e-10 * result.radius) {
            return true;
        }
        if used < 9 {
            return false;
        }
        let spread = (variance / used as f64).sqrt();
        if !self.have_orbit && result.radius < 45. && spread < 22. {
            if offset.length() < 1. {
                return false;
            }
            let arm = (80. * 80. - spread * spread).sqrt();
            *result = Circle {
                center: mean + offset * (arm / offset.length()),
                radius: 80.,
            };
        }
        let clean =
            radial_error < 0.36 && result.radius >= 45. && result.radius < 190. && narrow > 0.6;
        if !clean && spread > 16. {
            self.refine(used, result);
        }
        if spread < 35. && narrow < 3. {
            let mut weight = ((narrow - 0.70) / 2.).clamp(0., 1.);
            if radial_error < 0.36 && result.radius > 50. && result.radius < 150. && narrow > 0.65 {
                weight = weight.max(0.92);
            }
            let mut arm = result.center - mean;
            if arm.length() > 1. {
                let nominal = (96. * 96. - spread * spread).sqrt();
                arm = arm * (weight + (1. - weight) * nominal / arm.length());
                *result = Circle {
                    center: mean + arm,
                    radius: (arm.dot(arm) + spread * spread).sqrt(),
                };
            }
        }
        true
    }
}
