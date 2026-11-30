use crate::{
    filters::{playback_kernels, Fir, Halfband, Interpolate},
    orbit::{correction_coefficients, Adaa, OrbitCache},
};
use std::f64::consts::PI;
pub struct AudioCore {
    point: OrbitCache,
    magnet: Adaa,
    up_half: [Interpolate; 2],
    down_half: [Halfband; 2],
    half_smooth: f64,
    use_half: bool,
    fs: f64,
    smoothing: f64,
    dc_coefficient: f64,
    drive: f64,
    bias: f64,
    dc_x: f64,
    dc_y: f64,
    factor: usize,
    delay_samples: usize,
    down_half_samples: usize,
    input_pos: usize,
    delay_pos: usize,
    material_c: f64,
    target_c: f64,
    correction_bias: f64,
    correction_pos: usize,
    correction_history: [f64; 42],
    correction: [f64; 21],
    current_speed: f64,
    target_speed: f64,
    color: f64,
    target_color: f64,
    color_smoothing: f64,
    input: [f64; 130],
    delay: Vec<f64>,
    transposed: Vec<f64>,
    interpolated: Vec<f64>,
    down: Fir,
    play: Fir,
    playback: [[f64; 65]; 5],
}
impl AudioCore {
    pub fn new(fs: f64) -> Self {
        let use_half = fs <= 48000.;
        let factor = 4 * ((352800. / (fs * 4.)).ceil() as usize).max(1);
        let internal = fs * factor as f64;
        let delay_samples =
            ((fs * 0.0002).ceil() as i32 - 10 + if use_half { 4 } else { 0 }) as usize;
        let down_half_samples = (32. * (fs / 48000.).max(1.)).ceil() as usize;
        let mut up = Fir::new(64 * factor + 1);
        up.lowpass(0.49 / factor as f64, factor as f64);
        let mut transposed = vec![0.; factor * 65];
        for s in 0..factor {
            for k in (s..up.taps.len()).step_by(factor) {
                transposed[(k / factor) * factor + s] = up.taps[k];
            }
        }
        let mut down = Fir::new(2 * down_half_samples * factor + 1);
        down.lowpass((0.49 * fs).min(24000.) / internal, 1.);
        Self {
            point: OrbitCache::default(),
            magnet: Adaa::default(),
            up_half: [Interpolate::new(193, 10.), Interpolate::new(49, 10.)],
            down_half: [Halfband::new(97, 10.), Halfband::new(49, 10.)],
            half_smooth: 1. - (-1. / (fs * 4. * 0.01)).exp(),
            use_half,
            fs,
            smoothing: 1. - (-1. / (internal * 0.01)).exp(),
            dc_coefficient: (-2. * PI * 2. / fs).exp(),
            drive: 0.47,
            bias: 0.3,
            dc_x: 0.,
            dc_y: 0.,
            factor,
            delay_samples,
            down_half_samples,
            input_pos: 0,
            delay_pos: 0,
            material_c: 0.17,
            target_c: 0.17,
            correction_bias: -1.,
            correction_pos: 0,
            correction_history: [0.; 42],
            correction: [0.; 21],
            current_speed: 3.,
            target_speed: 3.,
            color: 1.,
            target_color: 1.,
            color_smoothing: 1. - (-1. / (fs * 0.02)).exp(),
            input: [0.; 130],
            delay: vec![0.; delay_samples],
            transposed,
            interpolated: vec![0.; factor],
            down,
            play: Fir::new(65),
            playback: playback_kernels(fs),
        }
    }
    pub fn latency(&self) -> usize {
        64 + self.down_half_samples + self.delay_samples + 10 - if self.use_half { 4 } else { 0 }
            + if self.use_half { 24 } else { 0 }
    }
    pub fn configure(&mut self, speed: usize) {
        self.target_speed = speed.min(4) as f64;
    }
    pub fn set_color(&mut self, v: f64) {
        self.target_color = v.clamp(0., 1.);
    }
    pub fn set_material(&mut self, c: f64) {
        self.target_c = c.clamp(0.17, 0.20);
    }
    pub fn prime(&mut self, d: f64, b: f64) {
        self.drive = d;
        self.bias = b;
        self.color = self.target_color;
        self.current_speed = self.target_speed;
        let lo = (self.current_speed as usize).min(3);
        let f = self.current_speed - lo as f64;
        let mut colored = self.play.dot(&self.playback[lo]);
        if f > 0. {
            colored += f * (self.play.dot(&self.playback[lo + 1]) - colored);
        }
        let neutral = self.play.history[self.play.pos + 32];
        self.dc_x = 3. * (neutral + self.color * (colored - neutral));
    }
    pub fn reset(&mut self) {
        self.point.reset();
        for h in &mut self.up_half {
            h.clear();
        }
        for h in &mut self.down_half {
            h.clear();
        }
        self.magnet.reset();
        self.correction_history.fill(0.);
        self.correction_pos = 0;
        self.correction_bias = -1.;
        self.material_c = self.target_c;
        self.input.fill(0.);
        self.input_pos = 0;
        self.delay_pos = 0;
        self.dc_x = 0.;
        self.dc_y = 0.;
        self.delay.fill(0.);
        self.down.reset();
        self.play.reset();
        self.drive = 0.47;
        self.bias = 0.3;
        self.current_speed = self.target_speed;
        self.color = self.target_color;
    }
    pub fn clear_dc_transient(&mut self) {
        self.dc_x = 0.;
        self.dc_y = 0.;
    }
    pub fn process(&mut self, x: f64, drive_target: f64, bias_target: f64) -> f64 {
        let x = if x.is_finite() { x.clamp(-8., 8.) } else { 0. };
        let mut out = 0.;
        if self.use_half {
            let a = self.up_half[0].up(x);
            let b0 = self.up_half[1].up(a[0]);
            let b1 = self.up_half[1].up(a[1]);
            let mut b = [b0[0], b0[1], b1[0], b1[1]];
            for v in &mut b {
                self.drive += self.half_smooth * (drive_target - self.drive);
                self.bias += self.half_smooth * (bias_target - self.bias);
                self.material_c += self.half_smooth * (self.target_c - self.material_c);
                *v = self
                    .magnet
                    .process(*v * self.drive, self.bias, self.material_c);
            }
            let a0 = self.down_half[1].down(b[0], b[1]);
            let a1 = self.down_half[1].down(b[2], b[3]);
            out = self.down_half[0].down(a0, a1);
        } else {
            self.input[self.input_pos] = x;
            self.input[self.input_pos + 65] = x;
            crate::simd::interpolate(
                &self.transposed,
                &self.input[self.input_pos..],
                &mut self.interpolated,
                self.factor,
            );
            for s in 0..self.factor {
                self.drive += self.smoothing * (drive_target - self.drive);
                self.bias += self.smoothing * (bias_target - self.bias);
                self.material_c += self.smoothing * (self.target_c - self.material_c);
                let m = self.point.get(
                    self.interpolated[s] * self.drive,
                    self.bias,
                    self.material_c,
                );
                let y = self.down.process(m, s == 0);
                if s == 0 {
                    out = y;
                }
            }
        }
        self.input_pos = if self.input_pos > 0 {
            self.input_pos - 1
        } else {
            64
        };
        if self.bias != self.correction_bias {
            self.correction = correction_coefficients(self.fs, self.bias);
            self.correction_bias = self.bias;
        }
        self.correction_pos = if self.correction_pos > 0 {
            self.correction_pos - 1
        } else {
            20
        };
        self.correction_history[self.correction_pos] = out;
        self.correction_history[self.correction_pos + 21] = out;
        out = 0.;
        for k in 0..21 {
            out += self.correction[k] * self.correction_history[self.correction_pos + k];
        }
        let delayed = self.delay[self.delay_pos];
        self.delay[self.delay_pos] = out;
        self.delay_pos = (self.delay_pos + 1) % self.delay_samples;
        self.current_speed += (self.target_speed - self.current_speed)
            .clamp(-1. / (self.fs * 0.05), 1. / (self.fs * 0.05));
        self.color += self.color_smoothing * (self.target_color - self.color);
        let lo = (self.current_speed as usize).min(3);
        let f = self.current_speed - lo as f64;
        self.play.push(delayed);
        let mut colored = self.play.dot(&self.playback[lo]);
        if f > 0. {
            colored += f * (self.play.dot(&self.playback[lo + 1]) - colored);
        }
        let neutral = self.play.history[self.play.pos + 32];
        out = (neutral + self.color * (colored - neutral)) * 3.;
        let y = out - self.dc_x + self.dc_coefficient * self.dc_y;
        self.dc_x = out;
        self.dc_y = y;
        if y.is_finite() {
            y
        } else {
            0.
        }
    }
}
