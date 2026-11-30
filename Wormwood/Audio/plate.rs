//! Linear bending-wave plate, excited by a force and sampled at two surface patches.
//!
//! This is a truncated physical model, separate from propagation through air. For a
//! simply supported rectangle, phi_mn = sin(m*pi*x/Lx) sin(n*pi*y/Ly), and
//! omega_mn^2 = D/(rho*h) * k_mn^4 + T/(rho*h) * k_mn^2,
//! where D = E*h^3/(12*(1-nu^2)). Each mode solves
//! q'' + 2*sigma*q' + omega^2*q = phi(driver)*force/modal_mass.
//! The exact zero-order-hold velocity recurrence is precomputed at construction.
//! No allocation, trigonometry, locks, or geometry queries occur in `frame`.
//!
//! References: Bilbao, Arcas & Chaigne, "A Physical Model for Plate Reverberation"
//! (ICASSP 2006), https://dihana.cps.unizar.es/proceedings/ICASSP/2006/pdfs/0500165.pdf;
//! Michon et al., "Evaluating CPU, GPU, and FPGA performance in the context of
//! modal reverberation" (2025), https://doi.org/10.3389/frsip.2025.1522604.
//!
//! Limits: a linear, uniform steel sheet with ideal simply supported edges, not
//! a calibrated EMT or a nonlinear suspension/driver simulation. Only the lowest
//! `mode_budget` modes below `maximum_hz` are retained. The two patch velocities
//! are approximate acoustic radiators; the existing world tracer must supply
//! air-path delay, obstruction, directivity and microphone capture. No direct
//! electrical pickup is mixed into the microphone here.

use std::f64::consts::{PI, TAU};

pub(crate) const MODE_BUDGET: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub width_m: f64,
    pub height_m: f64,
    pub thickness_m: f64,
    pub density_kg_m3: f64,
    pub young_modulus_pa: f64,
    pub poisson_ratio: f64,
    pub tension_n_m: f64,
    /// Low-frequency amplitude decay by 60 dB, in seconds.
    pub decay_seconds: f64,
    /// Amplitude decay by 60 dB at `loss_reference_hz`.
    pub high_decay_seconds: f64,
    pub loss_reference_hz: f64,
    /// Positions are fractions of plate width and height, measured from an edge.
    pub driver: [f64; 2],
    pub radiators: [[f64; 2]; 2],
    /// Width and height of the rectangular surface-velocity sampling patches.
    pub patch_m: [f64; 2],
    /// Physical force represented by a full-scale input sample.
    pub drive_newtons: f64,
    /// Fixed conversion from patch velocity (m/s) to normalized source audio.
    pub radiation_gain: f64,
    pub maximum_hz: f64,
    pub mode_budget: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            width_m: 2.,
            height_m: 1.,
            thickness_m: 0.0005,
            density_kg_m3: 7850.,
            young_modulus_pa: 200e9,
            poisson_ratio: 0.30,
            tension_n_m: 800.,
            decay_seconds: 4.5,
            high_decay_seconds: 1.2,
            loss_reference_hz: 6000.,
            driver: [0.417, 0.381],
            radiators: [[0.31, 0.43], [0.73, 0.57]],
            patch_m: [0.06, 0.06],
            drive_newtons: 1.,
            radiation_gain: 80.,
            maximum_hz: 12_000.,
            mode_budget: MODE_BUDGET,
        }
    }
}

impl Config {
    fn validate(&self) -> Result<(), String> {
        let positive = [
            self.width_m,
            self.height_m,
            self.thickness_m,
            self.density_kg_m3,
            self.young_modulus_pa,
            self.decay_seconds,
            self.high_decay_seconds,
            self.loss_reference_hz,
            self.maximum_hz,
        ];
        if positive.iter().any(|v| !v.is_finite() || *v <= 0.)
            || !(0.25..=8.).contains(&self.width_m)
            || !(0.25..=8.).contains(&self.height_m)
            || !(0.0001..=0.01).contains(&self.thickness_m)
            || !(500. ..=25_000.).contains(&self.density_kg_m3)
            || !(1e7..=4e11).contains(&self.young_modulus_pa)
            || !(-0.9..0.49).contains(&self.poisson_ratio)
            || !self.tension_n_m.is_finite()
            || !(0. ..=1e6).contains(&self.tension_n_m)
            || !(0.1..=30.).contains(&self.decay_seconds)
            || self.high_decay_seconds > self.decay_seconds
            || self.high_decay_seconds < 0.05
            || !(20. ..=20_000.).contains(&self.loss_reference_hz)
            || !(20. ..=30_000.).contains(&self.maximum_hz)
            || !(1..=16_384).contains(&self.mode_budget)
            || self
                .driver
                .iter()
                .chain(self.radiators.iter().flatten())
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || self
                .patch_m
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=0.2).contains(v))
            || !self.drive_newtons.is_finite()
            || !(0. ..=100.).contains(&self.drive_newtons)
            || !self.radiation_gain.is_finite()
            || !(0. ..=1000.).contains(&self.radiation_gain)
        {
            return Err("invalid physical plate configuration".into());
        }
        Ok(())
    }

    fn stiffness(&self) -> f64 {
        self.young_modulus_pa * self.thickness_m.powi(3) / (12. * (1. - self.poisson_ratio.powi(2)))
    }

    fn angular_frequency(&self, k_squared: f64) -> f64 {
        ((self.stiffness() * k_squared * k_squared + self.tension_n_m * k_squared)
            / (self.density_kg_m3 * self.thickness_m))
            .sqrt()
    }
}

struct Mode {
    a1: f64,
    a2: f64,
    input: f64,
    output: [f64; 2],
    velocity: [f64; 2],
}

pub(crate) struct Plate {
    modes: Box<[Mode]>,
    rate: u32,
    highest_hz: f64,
    previous_force: f64,
    tail_frames: u64,
    silence_frames: u64,
    active: bool,
}

impl Plate {
    pub fn new(rate: u32) -> Result<Self, String> {
        Self::with_config(rate, Config::default())
    }

    /// Construct only on the preparation/control thread.
    pub fn with_config(rate: u32, config: Config) -> Result<Self, String> {
        if !(8000..=192000).contains(&rate) {
            return Err("unsupported physical plate sample rate".into());
        }
        config.validate()?;
        let dt = 1. / rate as f64;
        let cutoff = config.maximum_hz.min(rate as f64 * 0.45);
        // This rectangle contains more than N low modes and extends beyond the
        // ellipse containing the N lowest (monotonic in each wave number).
        let m_limit = (2. * (config.mode_budget as f64 * config.width_m / config.height_m).sqrt())
            .ceil() as usize
            + 2;
        let n_limit = (2. * (config.mode_budget as f64 * config.height_m / config.width_m).sqrt())
            .ceil() as usize
            + 2;
        let mut candidates = Vec::with_capacity(m_limit * n_limit);
        for m in 1..=m_limit {
            for n in 1..=n_limit {
                let kx = PI * m as f64 / config.width_m;
                let ky = PI * n as f64 / config.height_m;
                let k_squared = kx * kx + ky * ky;
                let omega = config.angular_frequency(k_squared);
                if omega / TAU <= cutoff {
                    candidates.push((omega, k_squared, m, n));
                }
            }
        }
        candidates
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
        candidates.truncate(config.mode_budget);
        if candidates.is_empty() {
            return Err("physical plate has no modes below the sample-rate cutoff".into());
        }
        let highest_hz = candidates.last().unwrap().0 / TAU;
        let sigma0 = 1000f64.ln() / config.decay_seconds;
        let kappa_squared = config.stiffness() / (config.density_kg_m3 * config.thickness_m);
        let tension = config.tension_n_m / (config.density_kg_m3 * config.thickness_m);
        let reference_omega_squared = (TAU * config.loss_reference_hz).powi(2);
        let reference_k_squared = 2. * reference_omega_squared
            / (tension + (tension * tension + 4. * kappa_squared * reference_omega_squared).sqrt());
        let sigma1 = (1000f64.ln() / config.high_decay_seconds - sigma0) / reference_k_squared;
        let modal_mass =
            config.density_kg_m3 * config.thickness_m * config.width_m * config.height_m / 4.;
        let modes = candidates
            .into_iter()
            .map(|(omega, k_squared, m, n)| {
                let sigma = sigma0 + sigma1 * k_squared;
                let damped_squared = omega * omega - sigma * sigma;
                // Overdamped modes have real poles; handle them without an unstable
                // sqrt or a different public contract. Near critical use its limit.
                let (a1, a2, input) = if damped_squared > 1e-12 {
                    let damped = damped_squared.sqrt();
                    let r = (-sigma * dt).exp();
                    (
                        2. * r * (damped * dt).cos(),
                        -r * r,
                        r * (damped * dt).sin() / damped,
                    )
                } else if damped_squared < -1e-12 {
                    let real = (-damped_squared).sqrt();
                    let p1 = ((-sigma + real) * dt).exp();
                    let p2 = ((-sigma - real) * dt).exp();
                    (p1 + p2, -p1 * p2, (p1 - p2) / (2. * real))
                } else {
                    let r = (-sigma * dt).exp();
                    (2. * r, -r * r, r * dt)
                };
                let shape = |position: [f64; 2]| {
                    if position.iter().any(|p| *p == 0. || *p == 1.) {
                        0.
                    } else {
                        (PI * m as f64 * position[0]).sin() * (PI * n as f64 * position[1]).sin()
                    }
                };
                let sinc = |x: f64| if x.abs() < 1e-12 { 1. } else { x.sin() / x };
                let patch = sinc(PI * m as f64 * config.patch_m[0] / (2. * config.width_m))
                    * sinc(PI * n as f64 * config.patch_m[1] / (2. * config.height_m));
                Mode {
                    a1,
                    a2,
                    input: input * shape(config.driver) * config.drive_newtons / modal_mass,
                    output: config
                        .radiators
                        .map(|p| shape(p) * patch * config.radiation_gain),
                    velocity: [0.; 2],
                }
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Ok(Self {
            modes,
            rate,
            highest_hz,
            previous_force: 0.,
            tail_frames: (config.decay_seconds * 2. * rate as f64).ceil() as u64,
            silence_frames: 0,
            active: false,
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn mode_count(&self) -> usize {
        self.modes.len()
    }
    pub fn highest_mode_hz(&self) -> f64 {
        self.highest_hz
    }
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Invalidates a previous transport generation; call outside native callbacks.
    pub fn reset(&mut self) {
        for mode in self.modes.iter_mut() {
            mode.velocity = [0.; 2];
        }
        self.previous_force = 0.;
        self.silence_frames = 0;
        self.active = false;
    }

    /// Input is normalized driver audio. Output is the two patch velocities after
    /// a fixed units conversion, with no dry signal, limiter, or spatial mix.
    pub fn frame(&mut self, force: f32) -> [f32; 2] {
        let force = if force.is_finite() { force as f64 } else { 0. };
        if force != 0. {
            self.active = true;
            self.silence_frames = 0;
        } else if !self.active {
            return [0.; 2];
        } else {
            self.silence_frames += 1;
            if self.silence_frames >= self.tail_frames {
                // The slowest pole has decayed 120 dB. This bounded clear runs
                // on the producer, never as an occasional native callback cost.
                self.reset();
                return [0.; 2];
            }
        }
        let difference = force - self.previous_force;
        self.previous_force = force;
        let mut output = [0.; 2];
        for mode in self.modes.iter_mut() {
            let velocity =
                mode.a1 * mode.velocity[0] + mode.a2 * mode.velocity[1] + mode.input * difference;
            mode.velocity[1] = mode.velocity[0];
            mode.velocity[0] = velocity;
            output[0] += velocity * mode.output[0];
            output[1] += velocity * mode.output[1];
        }
        output.map(|x| {
            let sample = x as f32;
            if sample.is_finite() && sample.abs() >= 1e-20 {
                sample
            } else {
                0.
            }
        })
    }

    /// Same streaming state and timing as individual calls, without allocation.
    pub fn process_block(
        &mut self,
        input: &[f32],
        output: &mut [[f32; 2]],
    ) -> Result<(), &'static str> {
        if input.len() != output.len() {
            return Err("plate block length mismatch");
        }
        for (sample, destination) in input.iter().zip(output.iter_mut()) {
            *destination = self.frame(*sample);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Config {
        Config {
            mode_budget: 96,
            ..Config::default()
        }
    }
    fn impulse(config: Config, rate: u32, seconds: f64) -> Vec<[f32; 2]> {
        let mut plate = Plate::with_config(rate, config).unwrap();
        (0..(rate as f64 * seconds) as usize)
            .map(|i| plate.frame(if i == 0 { 1. } else { 0. }))
            .collect()
    }
    fn energy(samples: &[[f32; 2]]) -> f64 {
        samples.iter().flatten().map(|s| (*s as f64).powi(2)).sum()
    }

    #[test]
    fn plate_material_dimensions_and_tension_control_physical_frequencies() {
        let c = Config {
            tension_n_m: 0.,
            ..small()
        };
        let k = (PI / c.width_m).powi(2) + (PI / c.height_m).powi(2);
        let f = c.angular_frequency(k);
        assert!(
            (Config {
                thickness_m: c.thickness_m * 2.,
                ..c
            }
            .angular_frequency(k)
                / f
                - 2.)
                .abs()
                < 1e-12
        );
        let wider = Config {
            width_m: c.width_m * 2.,
            height_m: c.height_m * 2.,
            ..c
        };
        assert!((wider.angular_frequency(k / 4.) / f - 0.25).abs() < 1e-12);
        assert!(
            Config {
                tension_n_m: 1000.,
                ..c
            }
            .angular_frequency(k)
                > f
        );
    }

    #[test]
    fn plate_first_mode_matches_continuous_step_force_velocity() {
        let config = Config {
            mode_budget: 1,
            high_decay_seconds: 4.5,
            ..Config::default()
        };
        let k = (PI / config.width_m).powi(2) + (PI / config.height_m).powi(2);
        let omega = config.angular_frequency(k);
        let sigma = 1000f64.ln() / config.decay_seconds;
        let damped = (omega * omega - sigma * sigma).sqrt();
        let modal_mass =
            config.density_kg_m3 * config.thickness_m * config.width_m * config.height_m / 4.;
        let shape = |p: [f64; 2]| (PI * p[0]).sin() * (PI * p[1]).sin();
        let sinc = |x: f64| x.sin() / x;
        let patch = sinc(PI * config.patch_m[0] / (2. * config.width_m))
            * sinc(PI * config.patch_m[1] / (2. * config.height_m));
        for rate in [8000, 48000, 96000] {
            let mut plate = Plate::with_config(rate, config).unwrap();
            for frame in 0..4096 {
                let actual = plate.frame(1.);
                let time = (frame + 1) as f64 / rate as f64;
                let velocity = config.drive_newtons * shape(config.driver) / modal_mass
                    * (-sigma * time).exp()
                    * (damped * time).sin()
                    / damped;
                for channel in 0..2 {
                    let expected =
                        velocity * shape(config.radiators[channel]) * patch * config.radiation_gain;
                    assert!(
                        (actual[channel] as f64 - expected).abs() < 1e-7,
                        "continuous-time velocity mismatch at {rate}Hz frame {frame}"
                    );
                }
            }
        }
    }

    #[test]
    fn plate_impulse_has_distinct_position_dependent_radiators_and_decays() {
        let data = impulse(small(), 8000, 3.);
        assert!(energy(&data[..8000]) > 1e-8);
        assert!(energy(&data[16000..]) < energy(&data[..8000]) * 0.02);
        assert!(data.iter().any(|s| (s[0] - s[1]).abs() > 1e-6));
        for driver in [[0., 0.5], [1., 0.5], [0.5, 0.], [0.5, 1.]] {
            let edge = impulse(Config { driver, ..small() }, 8000, 0.1);
            assert_eq!(energy(&edge), 0.);
        }
        let shifted = impulse(
            Config {
                driver: [0.63, 0.27],
                ..small()
            },
            8000,
            0.1,
        );
        assert_ne!(shifted, data[..800]);
    }

    #[test]
    fn plate_zero_order_hold_rejects_dc_after_settling_and_reset_is_silent() {
        let mut p = Plate::with_config(
            8000,
            Config {
                decay_seconds: 0.15,
                high_decay_seconds: 0.1,
                ..small()
            },
        )
        .unwrap();
        let first = p.frame(1.);
        assert_ne!(first, [0.; 2]);
        let mut last = [0.; 2];
        for _ in 0..8000 {
            last = p.frame(1.);
        }
        assert!(last.into_iter().all(|s| s.abs() < 1e-12));
        p.reset();
        assert!(!p.is_active());
        assert_eq!(p.frame(0.), [0.; 2]);
        assert_eq!(p.frame(f32::NAN), [0.; 2]);
        assert_eq!(p.frame(1.), first);
    }

    #[test]
    fn plate_block_boundaries_preserve_stream_and_invalid_sizes_do_not_advance() {
        let input: Vec<_> = (0..4096).map(|i| ((i as f32) * 0.17).sin() * 0.1).collect();
        let mut a = Plate::with_config(44100, small()).unwrap();
        let expected: Vec<_> = input.iter().map(|s| a.frame(*s)).collect();
        let mut b = Plate::with_config(44100, small()).unwrap();
        let mut actual = vec![[0.; 2]; input.len()];
        assert!(b.process_block(&input, &mut actual[..3]).is_err());
        for (src, dst) in input.chunks(137).zip(actual.chunks_mut(137)) {
            b.process_block(src, dst).unwrap();
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn plate_configuration_and_sample_rate_are_checked_and_band_limited() {
        assert!(Plate::new(0).is_err());
        assert!(
            Plate::with_config(
                48000,
                Config {
                    density_kg_m3: f64::NAN,
                    ..small()
                }
            )
            .is_err()
        );
        assert!(
            Plate::with_config(
                48000,
                Config {
                    driver: [1.1, 0.5],
                    ..small()
                }
            )
            .is_err()
        );
        assert!(
            Plate::with_config(
                48000,
                Config {
                    poisson_ratio: 1.,
                    ..small()
                }
            )
            .is_err()
        );
        for rate in [8000, 44100, 48000, 96000, 192000] {
            let mut p = Plate::with_config(rate, small()).unwrap();
            assert_eq!(p.rate(), rate);
            assert_eq!(p.mode_count(), 96);
            assert!(p.highest_mode_hz() < rate as f64 * 0.45);
            for i in 0..2048 {
                assert!(
                    p.frame(if i == 0 { 1. } else { 0. })
                        .iter()
                        .all(|s| s.is_finite())
                );
            }
        }
    }

    #[test]
    fn plate_tail_stops_after_documented_decay_without_stale_energy() {
        let mut p = Plate::with_config(
            8000,
            Config {
                decay_seconds: 0.1,
                high_decay_seconds: 0.1,
                ..small()
            },
        )
        .unwrap();
        p.frame(1.);
        assert!(p.is_active());
        for _ in 0..1600 {
            p.frame(0.);
        }
        assert!(!p.is_active());
        assert_eq!(p.frame(0.), [0.; 2]);
        assert_ne!(p.frame(1.), [0.; 2]);
    }

    #[test]
    fn plate_overrange_and_nonfinite_driver_values_cannot_poison_output() {
        let mut p = Plate::with_config(8000, small()).unwrap();
        for input in [
            f32::MAX,
            -f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.,
        ] {
            assert!(p.frame(input).iter().all(|v| v.is_finite()));
        }
        p.reset();
        assert_eq!(p.frame(0.), [0.; 2]);
    }
}
