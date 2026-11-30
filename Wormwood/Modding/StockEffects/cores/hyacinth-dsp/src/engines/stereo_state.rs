//! Operations shared by the two oversampled RGB state instruments.
use super::Lowpass;
use std::f64::consts::TAU;

pub(super) fn soft(x: f64) -> f64 {
    x / (1.0 + x * x).sqrt()
}
pub(super) fn fold(x: f64) -> f64 {
    let a = (x + 1.0).rem_euclid(4.0);
    if a <= 2.0 {
        a - 1.0
    } else {
        3.0 - a
    }
}
pub(super) fn word(x: f64) -> u32 {
    ((x * 8388608.0 + 0.5).floor().clamp(-8388608.0, 8388607.0) + 8388608.0) as u32
}
pub(super) fn unpack(w: u32) -> f64 {
    (w as f64 - 8388608.0) / 8388608.0
}
pub(super) fn rgb(r: f64, g: f64, b: f64) -> f64 {
    let byte = |x: f64| ((x + 1.0) * 127.5 + 0.5).floor().clamp(0.0, 255.0) as u32;
    unpack(byte(r) << 16 | byte(g) << 8 | byte(b))
}
pub(super) fn hz(note: u8) -> f64 {
    440.0 * 2.0f64.powf((f64::from(note) - 69.0) / 12.0)
}
pub(super) struct Stereo {
    lp: [[Lowpass; 3]; 2],
    prev: [f64; 2],
    dc: [f64; 2],
    pole: f64,
    samples: [[f64; 2]; 256],
    index: usize,
    pub words: [u32; 2],
}
impl Stereo {
    pub fn new(sr: f64, cut: f64) -> Self {
        Self {
            lp: std::array::from_fn(|_| {
                [0.517638, 0.707107, 1.931852]
                    .map(|q| Lowpass::new((sr * cut).min(18000.0), q, 2.0 * sr))
            }),
            prev: [0.; 2],
            dc: [0.; 2],
            pole: (-TAU * 8.0 / sr).exp(),
            samples: [[0.; 2]; 256],
            index: 0,
            words: [8388608; 2],
        }
    }
    pub fn filter(&mut self, input: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|ch| self.lp[ch].iter_mut().fold(input[ch], |x, f| f.sample(x)))
    }
    pub fn output(
        &mut self,
        read: [f64; 2],
        width: f64,
        drive: f64,
        gain: f64,
        env: f64,
    ) -> [f64; 2] {
        for ch in 0..2 {
            self.dc[ch] = read[ch] - self.prev[ch] + self.pole * self.dc[ch];
            self.prev[ch] = read[ch];
        }
        let mid = (self.dc[0] + self.dc[1]) * 0.5;
        let side = (self.dc[0] - self.dc[1]) * 0.5 * width;
        self.words = [mid + side, mid - side].map(|x| word(0.88 * soft(x * drive) * gain * env));
        let x = self.words.map(unpack);
        self.samples[self.index] = x;
        self.index = (self.index + 1) & 255;
        x
    }
    pub fn lines(&self) -> Vec<[f64; 4]> {
        (0..256)
            .map(|i| {
                let x = self.samples[(i + self.index) & 255];
                let t = i as f64 / 255.0;
                [t, x[0], t, x[1]]
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "continuous_parity.rs"]
mod parity;
