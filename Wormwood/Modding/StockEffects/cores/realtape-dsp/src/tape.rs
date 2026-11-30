use crate::{
    core::AudioCore,
    material::{Mesh, Random, Spins},
    tables::GAIN_CORRECTION,
};
/// Optimized Real Tape 0.14 engine. Construction and reset settle the filters and
/// are intentionally non-realtime operations. Processing does not allocate.
pub struct Tape {
    core: AudioCore,
    mesh: Mesh,
    spins: Spins,
    random: Random,
    dry: Vec<f64>,
    sample_rate: f64,
    envelope: f64,
    envelope_coefficient: f64,
    mix_value: f64,
    compensation: f64,
    first: bool,
    position: usize,
    counter: u64,
    seed: u64,
    iterations: usize,
    sleep_enabled: bool,
    sleeping: bool,
    last_comp: bool,
    last_quality: bool,
    quiet_samples: u64,
    last_speed: usize,
    last_drive: f64,
    last_bias: f64,
    last_temperature: f64,
    last_mix: f64,
    last_color: f64,
    cached_drive: f64,
    cached_bias: f64,
    cached_compensation: f64,
}
impl Tape {
    pub fn new(sample_rate: f64) -> Self {
        assert!(sample_rate.is_finite() && (32000.0..=192000.0).contains(&sample_rate));
        let core = AudioCore::new(sample_rate);
        let mesh = Mesh::new();
        let dry = vec![0.; core.latency()];
        let spins = mesh.erased();
        let mut t = Self {
            core,
            mesh,
            spins,
            random: Random::default(),
            dry,
            sample_rate,
            envelope: 0.,
            envelope_coefficient: 1. - (-1. / (sample_rate * 0.01)).exp(),
            mix_value: 1.,
            compensation: 1.,
            first: true,
            position: 0,
            counter: 0,
            seed: 0x123456789,
            iterations: 2,
            sleep_enabled: false,
            sleeping: false,
            last_comp: true,
            last_quality: false,
            quiet_samples: 0,
            last_speed: 3,
            last_drive: -1.,
            last_bias: -1.,
            last_temperature: -1.,
            last_mix: -1.,
            last_color: 1.,
            cached_drive: -1.,
            cached_bias: -1.,
            cached_compensation: 1.,
        };
        t.reset(0.47, 1., 293.15, 1., true);
        t
    }
    pub fn latency(&self) -> usize {
        self.core.latency()
    }
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
    pub fn reset(&mut self, drive: f64, bias: f64, temperature: f64, mix: f64, auto_gain: bool) {
        self.wake();
        self.core.set_material(0.17);
        self.core.reset();
        self.spins = self.mesh.erased();
        self.position = 0;
        self.counter = 0;
        self.envelope = 0.;
        self.dry.fill(0.);
        self.random.state = self.seed;
        self.first = true;
        self.mix_value = 1.;
        self.compensation = 0.1521 / 0.47;
        let settling = 4096usize.max((self.sample_rate * 0.05 / 64.).ceil() as usize * 64);
        for _ in 0..settling {
            self.process(0., drive, bias, temperature, mix, auto_gain, -1.);
        }
        self.core.clear_dc_transient();
        self.dry.fill(0.);
        self.position = 0;
        self.first = true;
    }
    pub fn configure(&mut self, speed: usize) {
        let speed = speed.min(4);
        if speed != self.last_speed {
            self.wake();
            self.last_speed = speed;
        }
        self.core.configure(speed);
    }
    pub fn set_quality(&mut self, high: bool) {
        if high != self.last_quality {
            self.wake();
            self.last_quality = high;
        }
        self.iterations = if high { 6 } else { 2 };
    }
    pub fn set_color(&mut self, value: f64) {
        let value = if value.is_finite() {
            value.clamp(0., 1.)
        } else {
            1.
        };
        if value != self.last_color {
            self.wake();
            self.last_color = value;
        }
        self.core.set_color(value);
    }
    pub fn enable_silence_sleep(&mut self, enabled: bool) {
        self.sleep_enabled = enabled;
        self.wake();
    }
    pub fn is_sleeping(&self) -> bool {
        self.sleeping
    }
    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.random.state = seed;
    }
    fn wake(&mut self) {
        self.sleeping = false;
        self.quiet_samples = 0;
    }
    pub fn process(
        &mut self,
        input: f64,
        drive: f64,
        bias: f64,
        temperature: f64,
        mix: f64,
        auto_gain: bool,
        linked_detector: f64,
    ) -> f64 {
        let drive = if drive.is_finite() {
            drive.clamp(0.05, 1.25)
        } else {
            0.47
        };
        let bias = if bias.is_finite() {
            bias.clamp(0.5, 1.42)
        } else {
            1.
        };
        let temperature = if temperature.is_finite() {
            temperature.clamp(0., 400.)
        } else {
            293.15
        };
        let mix = if mix.is_finite() {
            mix.clamp(0., 1.)
        } else {
            1.
        };
        let input = if input.is_finite() {
            input.clamp(-8., 8.)
        } else {
            0.
        };
        let mut detector = if linked_detector.is_finite() {
            linked_detector
        } else {
            input.abs()
        };
        if detector >= 0. {
            detector = detector.clamp(0., 8.);
        }
        let parameters_same = drive == self.last_drive
            && bias == self.last_bias
            && temperature == self.last_temperature
            && mix == self.last_mix
            && auto_gain == self.last_comp;
        let quiet = input == 0. && detector <= 0.;
        if !quiet || !parameters_same {
            self.wake();
        }
        self.last_drive = drive;
        self.last_bias = bias;
        self.last_temperature = temperature;
        self.last_mix = mix;
        self.last_comp = auto_gain;
        if self.sleep_enabled && self.sleeping && quiet {
            return 0.;
        }
        if self.first {
            self.core.prime(drive, 0.3 * bias);
            self.mix_value = mix;
            self.compensation = if auto_gain {
                self.compensation_for(drive, bias)
            } else {
                1.
            };
            self.first = false;
        }
        self.envelope += self.envelope_coefficient
            * (if detector >= 0. {
                detector
            } else {
                input.abs()
            } - self.envelope);
        let count = self.counter;
        self.counter = self.counter.wrapping_add(1);
        if count & 63 == 0 {
            let external = self
                .mesh
                .excitation((self.envelope * drive * 350000.).min(120000.));
            self.mesh.thermal_step(
                &mut self.spins,
                &external,
                temperature,
                64. / self.sample_rate,
                &mut self.random,
            );
            self.mesh.relax(&mut self.spins, &external, self.iterations);
            self.core
                .set_material(0.17 + 0.03 * self.mesh.transverse(&self.spins));
        }
        let wet = self.core.process(input, drive, 0.3 * bias);
        let desired = if auto_gain {
            self.compensation_for(drive, bias)
        } else {
            1.
        };
        self.compensation += self.envelope_coefficient * (desired - self.compensation);
        self.mix_value += self.envelope_coefficient * (mix - self.mix_value);
        let delayed = self.dry[self.position];
        self.dry[self.position] = input;
        self.position = (self.position + 1) % self.dry.len();
        let result = delayed * (1. - self.mix_value) + wet * self.compensation * self.mix_value;
        if self.sleep_enabled && quiet {
            self.quiet_samples += 1;
            if self.quiet_samples >= (self.sample_rate * 3.) as u64 {
                self.sleeping = true;
                return 0.;
            }
        }
        result
    }
    fn compensation_for(&mut self, drive: f64, bias: f64) -> f64 {
        if drive != self.cached_drive || bias != self.cached_bias {
            self.cached_drive = drive;
            self.cached_bias = bias;
            self.cached_compensation = auto_gain(drive, bias).clamp(0.05, 8.);
        }
        self.cached_compensation
    }
}
fn auto_gain(drive: f64, bias: f64) -> f64 {
    let x = ((drive - 0.05) / 1.2 * 16.).clamp(0., 16.);
    let y = ((bias - 0.5) / 0.92 * 8.).clamp(0., 8.);
    let i = (x as usize).min(15);
    let j = (y as usize).min(7);
    let fx = x - i as f64;
    let fy = y - j as f64;
    let a = GAIN_CORRECTION[j][i] + fx * (GAIN_CORRECTION[j][i + 1] - GAIN_CORRECTION[j][i]);
    let b = GAIN_CORRECTION[j + 1][i]
        + fx * (GAIN_CORRECTION[j + 1][i + 1] - GAIN_CORRECTION[j + 1][i]);
    (calibration(bias) / drive.max(0.05) * (a + fy * (b - a))).clamp(0.05, 8.)
}
fn calibration(bias: f64) -> f64 {
    let gain = [
        0.1027570949,
        0.1074852783,
        0.1126728041,
        0.1182940357,
        0.1243908078,
        0.1309236042,
        0.1378277597,
        0.1450932124,
        0.1527072476,
        0.1606629211,
        0.1689116261,
        0.1774271836,
        0.1861089467,
        0.1949777488,
        0.2041238849,
        0.2134503718,
        0.2229641683,
    ];
    let index = ((bias - 0.5) * 16.).clamp(0., 16.);
    let i = (index as usize).min(15);
    gain[i] + (index - i as f64) * (gain[i + 1] - gain[i])
}
