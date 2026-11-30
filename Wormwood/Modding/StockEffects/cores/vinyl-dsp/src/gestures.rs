//! UI-independent gesture helpers matching the prototype.
#[derive(Clone, Debug)]
pub struct FaderMotion {
    current: f64,
    start: f64,
    target: f64,
    full_travel: f64,
    elapsed: f64,
    duration: f64,
    return_target: f64,
    moving: bool,
    return_queued: bool,
}
impl Default for FaderMotion {
    fn default() -> Self {
        Self {
            current: 0.5,
            start: 0.5,
            target: 0.5,
            full_travel: 0.055,
            elapsed: 0.,
            duration: 0.,
            return_target: 0.,
            moving: false,
            return_queued: false,
        }
    }
}
impl FaderMotion {
    pub fn reset(&mut self, value: f64) {
        self.current = if value.is_finite() {
            value.clamp(0., 1.)
        } else {
            0.5
        };
        self.start = self.current;
        self.target = self.current;
        self.elapsed = 0.;
        self.duration = 0.;
        self.moving = false;
        self.return_queued = false;
    }
    pub fn request_side(&mut self, side: usize, travel: f64) {
        let endpoint = if side == 0 { 0. } else { 1. };
        let bounce = !self.moving && (self.current - endpoint).abs() <= 1e-5;
        self.return_queued = false;
        if !travel.is_finite() || travel <= 0. {
            self.reset(endpoint);
            return;
        }
        self.full_travel = travel;
        if bounce {
            self.current = endpoint;
            self.return_target = endpoint;
            self.return_queued = true;
            self.begin_leg(1. - endpoint);
        } else {
            self.begin_leg(endpoint);
        }
    }
    pub fn move_to(&mut self, value: f64, travel: f64) {
        if !value.is_finite() {
            return;
        }
        self.return_queued = false;
        let destination = value.clamp(0., 1.);
        if !travel.is_finite() || travel <= 0. {
            self.reset(destination);
            return;
        }
        self.full_travel = travel;
        self.begin_leg(destination);
    }
    pub fn advance(&mut self, mut dt: f64) -> f64 {
        if !dt.is_finite() || dt <= 0. {
            return self.current;
        }
        while self.moving {
            let remaining = self.duration - self.elapsed;
            let epsilon = 1e-12 * self.duration.max(1.);
            if dt + epsilon < remaining {
                self.elapsed += dt;
                self.current =
                    self.start + (self.target - self.start) * (self.elapsed / self.duration);
                break;
            }
            dt = (dt - remaining).max(0.);
            self.current = self.target;
            self.moving = false;
            if self.return_queued {
                self.return_queued = false;
                self.begin_leg(self.return_target);
            }
            if dt <= 0. {
                break;
            }
        }
        self.current
    }
    pub fn active(&self) -> bool {
        self.moving
    }
    pub fn position(&self) -> f64 {
        self.current
    }
    fn begin_leg(&mut self, destination: f64) {
        self.start = self.current;
        self.target = destination;
        self.elapsed = 0.;
        self.duration = (self.target - self.start).abs() * self.full_travel;
        self.moving = self.duration > 0.;
        if !self.moving {
            self.current = self.target;
        }
    }
}
#[derive(Default, Debug)]
pub struct AngularScratch {
    previous: f64,
    x: f64,
    y: f64,
    anchored: bool,
}
impl AngularScratch {
    pub fn reset(&mut self) {
        self.anchored = false;
    }
    pub fn begin(&mut self, x: f64, y: f64) {
        self.reset();
        self.move_to(x, y);
    }
    pub fn move_to(&mut self, x: f64, y: f64) -> f64 {
        if !x.is_finite() || !y.is_finite() || x.hypot(y) < 0.15 {
            self.reset();
            return 0.;
        }
        let angle = y.atan2(x);
        if self.anchored {
            let dx = x - self.x;
            let dy = y - self.y;
            let length = dx * dx + dy * dy;
            let t = if length > 0. {
                (-(self.x * dx + self.y * dy) / length).clamp(0., 1.)
            } else {
                0.
            };
            if (self.x + t * dx).hypot(self.y + t * dy) < 0.15 {
                self.anchored = false;
            }
        }
        let delta = if self.anchored {
            (angle - self.previous)
                .sin()
                .atan2((angle - self.previous).cos())
        } else {
            0.
        };
        self.previous = angle;
        self.x = x;
        self.y = y;
        self.anchored = true;
        delta
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_motion_and_bounce() {
        let mut m = FaderMotion::default();
        m.request_side(0, 0.1);
        assert!((m.advance(0.02) - 0.3).abs() < 1e-12);
        m.move_to(1., 0.1);
        assert!((m.advance(0.01) - 0.4).abs() < 1e-12);
        assert_eq!(m.advance(1.), 1.);
        m.request_side(1, 0.1);
        assert_eq!(m.advance(1.), 1.);
        assert!(!m.active());
    }
    #[test]
    fn angular_radial_and_center_crossing() {
        let mut a = AngularScratch::default();
        a.begin(1., 0.);
        assert_eq!(a.move_to(2., 0.), 0.);
        assert!((a.move_to(0., 2.) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(a.move_to(0., -2.), 0.);
    }
}

/// Keeps the UI gesture authoritative while the host returns delayed echoes of
/// its own parameter writes. Unknown values still interrupt as real automation.
#[derive(Clone, Debug)]
pub struct HostFaderMotion {
    motion: FaderMotion,
    echoes: [f32; 64],
    count: usize,
    next: usize,
    age: f64,
    carry: f64,
}
impl Default for HostFaderMotion {
    fn default() -> Self {
        let mut value=Self {motion:Default::default(),echoes:[0.;64],count:0,next:0,age:1.,carry:0.};
        value.reset(0.5); value
    }
}
impl HostFaderMotion {
    fn remember(&mut self,value:f64) {
        self.echoes[self.next]=value as f32;
        self.next=(self.next+1)%self.echoes.len();
        self.count=(self.count+1).min(self.echoes.len());
        self.age=0.;
    }
    pub fn reset(&mut self,value:f64) {
        self.carry=0.;self.motion.reset(value);self.count=0;self.next=0;self.remember(self.motion.position());
    }
    pub fn sync_host(&mut self,value:f32,dt:f64) {
        self.age+=if dt.is_finite(){dt.max(0.)}else{0.};
        if !value.is_finite() || (value as f64-self.position()).abs()<=1e-5 {return;}
        if self.age<=0.5 && self.echoes[..self.count].iter().any(|old|(*old-value).abs()<=1e-5) {return;}
        self.reset(value as f64);
    }
    pub fn cancel_motion(&mut self) {self.carry=0.;self.motion.reset(self.motion.position());}
    pub fn manual(&mut self,value:f64) {self.carry=0.;self.motion.reset(value);self.remember(self.motion.position());}
    pub fn request_side(&mut self,side:usize,travel:f64){self.motion.request_side(side,travel);}
    pub fn move_to(&mut self,value:f64,travel:f64){self.motion.move_to(value,travel);}
    pub fn active(&self)->bool{self.motion.active()}
    pub fn position(&self)->f64{self.motion.position()}
    pub fn advance(&mut self,dt:f64)->f64{
        let moving=self.motion.active();
        let mut step = dt + self.carry;
        self.carry = 0.;
        // Publish the exact turnaround endpoint once, retaining elapsed time
        // for the next UI tick instead of skipping the endpoint between frames.
        if self.motion.return_queued {
            let remaining = (self.motion.duration - self.motion.elapsed).max(0.);
            if step > remaining { self.carry = step - remaining; step = remaining; }
        }
        let v=self.motion.advance(step);
        if moving {self.remember(v);}v
    }
}
#[cfg(test)]
mod host_fader_tests {
    use super::*;
    #[test]
    fn delayed_echoes_do_not_cancel_full_travel_or_same_side_bounce() {
        let mut f=HostFaderMotion::default();f.reset(0.5);f.request_side(0,0.15);
        let mut echo=0.5f32;
        for _ in 0..40 { f.sync_host(echo,1./120.);echo=f.position() as f32;f.advance(1./120.); }
        assert_eq!(f.position(),0.);assert!(!f.active());
        f.cancel_motion();f.request_side(0,0.15);
        let mut reached_other=false;
        for _ in 0..50 {f.sync_host(echo,1./120.);echo=f.position() as f32;f.advance(1./120.);reached_other|=f.position()==1.;}
        assert!(reached_other);assert_eq!(f.position(),0.);assert!(!f.active());
    }
    #[test]
    fn bounce_publishes_exact_endpoint_between_irregular_frames() {
        let mut f = HostFaderMotion::default();
        f.reset(0.);
        f.request_side(0, 0.15);
        assert_eq!(f.advance(0.16), 1.);
        assert_eq!(f.advance(0.16), 0.);
    }
    #[test]
    fn new_automation_interrupts_and_interrupted_commands_finish() {
        let mut f=HostFaderMotion::default();f.request_side(1,0.15);f.advance(0.02);
        f.sync_host(0.137,0.01);assert!(!f.active());assert!((f.position()-0.137).abs()<1e-6);
        f.request_side(1,0.15);f.advance(0.03);f.cancel_motion();f.request_side(0,0.15);
        f.advance(1.);assert_eq!(f.position(),0.);
    }
}
