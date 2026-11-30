use std::f64::consts::PI;
use std::sync::OnceLock;
const TAPS: usize = 48;
const PHASES: usize = 256;
const BANKS: usize = 49;
static KERNELS: OnceLock<Vec<f32>> = OnceLock::new();
pub fn kernels() -> &'static [f32] {
    KERNELS.get_or_init(|| {
        let mut w = vec![0.0; BANKS * (PHASES + 1) * TAPS];
        for bank in 0..BANKS {
            let cutoff = 0.94 / (bank as f64 / 8.0).exp2();
            for phase in 0..=PHASES {
                let offset = (bank * (PHASES + 1) + phase) * TAPS;
                let mut sum = 0.0;
                for tap in 0..TAPS {
                    let x = tap as f64 - 23.0 - phase as f64 / PHASES as f64;
                    let window = if x.abs() <= 24.0 {
                        0.42 + 0.5 * (2.0 * PI * x / 48.0).cos()
                            + 0.08 * (4.0 * PI * x / 48.0).cos()
                    } else {
                        0.0
                    };
                    let value = if x.abs() < 1e-12 {
                        cutoff
                    } else {
                        (PI * cutoff * x).sin() / (PI * x)
                    };
                    w[offset + tap] = (value * window) as f32;
                    sum += w[offset + tap] as f64;
                }
                for tap in 0..TAPS {
                    w[offset + tap] = (w[offset + tap] as f64 / sum) as f32;
                }
            }
        }
        w
    })
}
pub fn read(w: &[f32], l: &[f32], r: &[f32], position: f64, increment: f64) -> (f64, f64) {
    let center = position as i64;
    let phase = (position - center as f64) * PHASES as f64;
    let phase_index = (phase as usize).min(PHASES - 1);
    let fraction = phase - phase_index as f64;
    let bank_position = (increment.abs().max(1.0).log2() * 8.0).clamp(0.0, (BANKS - 1) as f64);
    let bank = (bank_position as usize).min(BANKS - 2);
    let mix = bank_position - bank as f64;
    let a = (bank * (PHASES + 1) + phase_index) * TAPS;
    let b = a + (PHASES + 1) * TAPS;
    let mut index = (center - 23).rem_euclid(l.len() as i64) as usize;
    let (mut ol, mut or) = (0.0, 0.0);
    for tap in 0..TAPS {
        // C++ subtracts table values in float precision before promotion.
        let low = w[a + tap] as f64 + fraction * (w[a + tap + TAPS] - w[a + tap]) as f64;
        let high = w[b + tap] as f64 + fraction * (w[b + tap + TAPS] - w[b + tap]) as f64;
        let weight = low + mix * (high - low);
        ol += l[index] as f64 * weight;
        or += r[index] as f64 * weight;
        index += 1;
        if index == l.len() {
            index = 0;
        }
    }
    (ol, or)
}
