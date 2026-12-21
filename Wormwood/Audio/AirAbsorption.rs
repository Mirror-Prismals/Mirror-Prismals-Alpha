//! Atmospheric absorption on a single PA propagation path. Use ISO 9613-1:1993
//! clauses 6–7 at a fixed 20 °C, 50% RH, 101.325 kPa. This is consistent
//! with the rig's fixed 343 m/s. The world supplies no local humidity or
//! pressure. Above 10 kHz we continue the analytic curve as an estimate.
//! https://www.iso.org/standard/17426.html
//!
//! This is a magnitude approximation, independent of spreading, wall
//! transmission, speaker radiation and reflection coefficients. All physical
//! calculations and filter design happen during mixer construction.

use std::f64::consts::{LN_10, PI};

const TEMPERATURE: f64 = 293.15;
const RH_PERCENT: f64 = 50.0;

struct Air {
    oxygen_hz: f64,
    nitrogen_hz: f64,
}
impl Air {
    fn reference() -> Self {
        // h is a molar percentage, not a 0..1 humidity fraction. Pressure
        // and temperature ratios are both one at the reference conditions.
        let h = RH_PERCENT * 10f64.powf(-6.8346 * (273.16 / TEMPERATURE).powf(1.261) + 4.6151);
        Self {
            oxygen_hz: 24.0 + 40400.0 * h * (0.02 + h) / (0.391 + h),
            nitrogen_hz: 9.0 + 280.0 * h,
        }
    }

    // Classical absorption plus oxygen relaxation, in dB per metre.
    fn upper_loss(&self, hz: f64) -> f64 {
        let f2 = hz * hz;
        let oxygen =
            0.01275 * (-2239.1 / TEMPERATURE).exp() / (self.oxygen_hz + f2 / self.oxygen_hz);
        8.686 * f2 * (1.84e-11 + oxygen)
    }

    // Nitrogen's contribution is a gentle shelf around its relaxation
    // frequency. This is its high-frequency asymptote, in dB per metre.
    fn nitrogen_limit(&self) -> f64 {
        8.686 * 0.1068 * (-3352.0 / TEMPERATURE).exp() * self.nitrogen_hz
    }

    #[cfg(test)]
    fn loss_db_per_m(&self, hz: f64) -> f64 {
        self.upper_loss(hz)
            + self.nitrogen_limit() * hz * hz / (hz * hz + self.nitrogen_hz * self.nitrogen_hz)
    }
}

// A short path needs only one biquad. Extend it in identical 48 m
// sections with one residual section, so adding a stage starts at unity.
// On long paths divide the whole distance equally over the fixed budget.
const SECTION_M: f64 = 48.0;
const STAGES: usize = 6;

#[derive(Clone, Copy)]
struct Section {
    gain: f32,
    a1: f32,
    a2: f32,
}

impl Section {
    fn new(air: &Air, rate: f64, metres: f64) -> Self {
        if metres == 0.0 {
            return Self {
                gain: 1.0,
                a1: 0.0,
                a2: 0.0,
            };
        }
        // Fit inverse squared magnitude 1 + a*s + b*s², s = sin²(pi*f/fs).
        // Place the two anchors in the useful part of the passband, moving
        // them down as the air path gets longer or Nyquist gets lower.
        let high = (0.308 * rate)
            .min(13500.0)
            .min((6.4 / (1.73e-9 * metres)).sqrt());
        let anchor = |hz: f64| {
            let s = (PI * hz / rate).sin().powi(2);
            let loss = air.upper_loss(hz) * metres;
            (s, (loss * LN_10 / 10.0).exp_m1() / s)
        };
        let (x, y) = anchor(high * 0.46);
        let (u, v) = anchor(high);
        let b = (v - y) / (u - x);
        let a = y - b * x;
        // Stable spectral factor via the bilinear transform, unity at DC.
        let d = (1.0 + a + b).sqrt();
        let c = (2.0 + a + 2.0 * d).sqrt();
        let norm = 1.0 / (1.0 + c + d);
        Self {
            gain: (4.0 * norm) as f32,
            a1: (2.0 * (d - 1.0) * norm) as f32,
            a2: ((c - 1.0 - d) * norm) as f32,
        }
    }

    #[inline]
    fn tick(self, sample: f32, z: &mut [f32; 2]) -> f32 {
        let y = (self.a1 * z[0] + self.a2 * z[1]) + self.gain * sample;
        z[1] = z[0];
        z[0] = if y.abs() >= 1e-25 && y.is_finite() {
            y
        } else {
            0.0
        };
        z[0]
    }
}

struct Profile {
    shelf_gain: f32,
    shelf_weight: f32,
    repeat: Section,
    last: Section,
    count: usize,
}

// Quadratic spacing gives fine resolution indoors and bounded memory for
// distant sources. Only the spectrum saturates past the last row (65 km).
// Neither the pressure law nor the flight time comes from this table.
const SCALE: f32 = 32.0;
const LAST: usize = 8192;
pub(crate) struct Bank(Box<[Profile]>);
impl Bank {
    pub fn new(rate: f32) -> Self {
        let air = Air::reference();
        let rate = f64::from(rate);
        let full = Section::new(&air, rate, SECTION_M);
        let corner = (PI * air.nitrogen_hz / rate).tan();
        let rows = (0..=LAST)
            .map(|i| {
                let distance = (i as f64 / f64::from(SCALE)).powi(2);
                let gain = 10f64.powf(-air.nitrogen_limit() * distance / 20.0);
                let k = corner * gain.sqrt();
                let count = ((distance / SECTION_M).ceil() as usize).clamp(1, STAGES);
                let (repeat, last) = if distance > STAGES as f64 * SECTION_M {
                    let section = Section::new(&air, rate, distance / STAGES as f64);
                    (section, section)
                } else {
                    (
                        full,
                        Section::new(&air, rate, distance - (count - 1) as f64 * SECTION_M),
                    )
                };
                Profile {
                    shelf_gain: gain as f32,
                    shelf_weight: (k / (1.0 + k)) as f32,
                    repeat,
                    last,
                    count,
                }
            })
            .collect();
        Self(rows)
    }
}

/// State belongs to one arrival for one receiver, never the shared bus.
/// Filter after reading the delayed sample, so each path through the room
/// loses treble according to its own length, with no extra delay line.
#[derive(Clone, Copy, Default)]
pub(crate) struct Filter {
    low: f32,
    history: [[f32; 2]; STAGES],
    active: usize,
}

impl Filter {
    #[inline]
    pub fn apply(&mut self, bank: &Bank, metres: f32, sample: f32) -> f32 {
        let index = (metres.sqrt() * SCALE + 0.5) as usize;
        let p = &bank.0[index.min(LAST)];
        // A new section starts at unity. It must inherit the last two
        // samples that went through that point in the chain. Starting
        // from silence would click as the listener crosses a boundary.
        // Never replay stale state when a path shortens and grows again.
        if p.count > self.active {
            let previous = self.history[self.active.saturating_sub(1)];
            self.history[self.active..p.count].fill(previous);
        }
        self.active = p.count;
        let step = (sample - self.low) * p.shelf_weight;
        let low = self.low + step;
        let next = low + step;
        self.low = if next.abs() >= 1e-25 && next.is_finite() {
            next
        } else {
            0.0
        };
        let mut x = sample + (1.0 - p.shelf_gain) * (low - sample);
        for z in &mut self.history[..p.count - 1] {
            x = p.repeat.tick(x, z);
        }
        p.last.tick(x, &mut self.history[p.count - 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_air_matches_absorption_in_db_per_km() {
        let air = Air::reference();
        for (hz, expected) in [
            (125., 0.43979),
            (500., 2.72813),
            (1000., 4.66473),
            (2000., 9.88702),
            (4000., 29.66553),
            (8000., 105.29093),
            (10000., 158.83856),
        ] {
            assert!(
                (1000.0 * air.loss_db_per_m(hz) - expected).abs() < 0.0001,
                "{hz} Hz"
            );
        }
    }

    #[test]
    fn rendered_air_tracks_reference_at_multiple_rates_and_distances() {
        let air = Air::reference();
        for rate in [44100, 48000, 96000, 192000] {
            let bank = Bank::new(rate as f32);
            for metres in [0., 1., 20., 48., 100., 171.5, 343., 686.] {
                let mut state = Filter::default();
                let impulse: Vec<_> = (0..rate / 16)
                    .map(|i| state.apply(&bank, metres, if i == 0 { 1. } else { 0. }) as f64)
                    .collect();
                for hz in [125., 375., 1000., 2000., 4000., 6000., 8000., 10000.] {
                    let expected = air.loss_db_per_m(hz) * f64::from(metres);
                    let mut re = 0.;
                    let mut im = 0.;
                    for (i, &v) in impulse.iter().enumerate() {
                        let (s, c) = (2. * PI * hz * i as f64 / rate as f64).sin_cos();
                        re += c * v;
                        im += s * v;
                    }
                    let loss = -20. * re.hypot(im).log10();
                    let tolerance = if expected < 5. { 0.35 } else { 1.6 };
                    // At very high absorption the limited-order fit needs to
                    // keep rejecting the band, down into the float noise floor.
                    assert!(
                        (loss.min(35.) - expected.min(35.)).abs() < tolerance,
                        "{rate} Hz rate, {metres} m, {hz} Hz: {loss} dB vs {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn growing_the_path_does_not_click_at_filter_boundaries() {
        for rate in [44100., 48000., 96000., 192000.] {
            let bank = Bank::new(rate);
            let mut filter = Filter::default();
            for _ in 0..4096 {
                filter.apply(&bank, 0., 1.);
            }
            for i in 0..64000 {
                let distance = (32000 - i as i32).abs() as f32 * 0.01;
                let sample = filter.apply(&bank, 320. - distance, 1.);
                assert!((sample - 1.).abs() < 0.001, "{rate} Hz: {sample}");
            }
        }
    }

    #[test]
    fn every_profile_is_stable_and_a_vanished_stage_cannot_replay() {
        for rate in [8000., 16000., 44100., 48000., 96000., 192000.] {
            let bank = Bank::new(rate);
            for p in &bank.0 {
                assert!((0.0..=1.0).contains(&p.shelf_gain));
                assert!((0.0..0.5).contains(&p.shelf_weight));
                for s in [p.repeat, p.last] {
                    assert!(s.gain.is_finite() && s.gain > 0.);
                    assert!(s.a2.abs() < 1. && s.a1.abs() < 1. - s.a2);
                }
            }
            let mut filter = Filter::default();
            filter.apply(&bank, 343., 1.);
            assert_eq!(filter.apply(&bank, 0., 0.), 0.);
            filter.apply(&bank, 0., 0.);
            // The shelf still has a legitimate tail. Poison the unused
            // stages and check that reactivation ignores those samples.
            let mut clean = filter;
            filter.history[1..].fill([9., 9.]);
            assert_eq!(filter.apply(&bank, 343., 0.), clean.apply(&bank, 343., 0.));
        }
    }
}
