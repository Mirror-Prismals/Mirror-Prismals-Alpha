//! Streaming DYN routing; all state is fixed-size and owned by the audio voice.
use crate::dyn_color::{pair, transform};

#[derive(Clone, Debug)]
pub struct DynOutput {
    mode: u8,
    previous_mode: u8,
    second: bool,
    previous_second: bool,
    fade: f64,
    quartet: [[u8; 3]; 4],
    colors: [f64; 6],
}

impl Default for DynOutput {
    fn default() -> Self {
        Self { mode: 0, previous_mode: 0, second: false, previous_second: false,
            fade: 1.0, quartet: [[0; 3]; 4], colors: [0.0; 6] }
    }
}

fn samples(bytes: [u8; 6]) -> [f64; 2] {
    std::array::from_fn(|i| {
        let k = i * 3;
        let code = (u32::from(bytes[k]) << 16)
            | (u32::from(bytes[k + 1]) << 8) | u32::from(bytes[k + 2]);
        (f64::from(code) - 8_388_608.0) / 8_388_608.0
    })
}

impl DynOutput {
    pub fn set_mode(&mut self, mode: u8) {
        let mode = mode.min(7);
        if mode == self.mode { return; }
        self.previous_mode = self.mode;
        self.previous_second = self.second;
        self.mode = mode;
        self.second = false;
        self.fade = 0.0;
    }

    pub fn reset(&mut self) {
        let mode = self.mode;
        *self = Self::default();
        self.mode = mode;
        self.previous_mode = mode;
    }

    /// In braid mode each generated state supplies two stereo output frames.
    /// The device sample rate, DC filters, dry path and gain keep running.
    pub fn needs_source_frame(&self) -> bool { self.mode != 3 || !self.second }

    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        if self.mode == 0 { ordinary } else { self.colors }
    }

    pub fn process(&mut self, colors: [f64; 6], ordinary: [f64; 2], sr: f64) -> [f64; 2] {
        if self.mode == 0 && self.fade == 1.0 { return ordinary; }
        if self.needs_source_frame() {
            let bytes = colors.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            self.quartet = transform(bytes);
        }
        let next = if self.mode == 0 {
            ordinary
        } else {
            let bytes = pair(self.quartet, self.mode, self.second);
            self.colors = bytes.map(|v| f64::from(v) / 255.0);
            samples(bytes)
        };
        let old = if self.previous_mode == 0 {
            ordinary
        } else {
            samples(pair(self.quartet, self.previous_mode, self.previous_second))
        };
        self.second = self.mode == 3 && !self.second;
        self.previous_second = self.previous_mode == 3 && !self.previous_second;
        self.fade = (self.fade + 1.0 / (0.02 * sr)).min(1.0);
        if self.fade == 1.0 { next }
        else { std::array::from_fn(|i| old[i] * (1.0 - self.fade) + next[i] * self.fade) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braid_emits_both_pairs_from_one_source_frame() {
        let mut dyn_out = DynOutput::default();
        dyn_out.set_mode(3);
        dyn_out.reset();
        let source = [0x12, 0x34, 0x56, 0x78, 0x90, 0xab].map(|v| f64::from(v) / 255.0);
        let q = transform([0x12, 0x34, 0x56, 0x78, 0x90, 0xab]);
        assert!(dyn_out.needs_source_frame());
        assert_eq!(dyn_out.process(source, [0.0; 2], 48000.0), samples(pair(q, 1, false)));
        assert!(!dyn_out.needs_source_frame());
        // A new input must not overwrite the second half of the cached quartet.
        assert_eq!(dyn_out.process([1.0; 6], [0.0; 2], 48000.0), samples(pair(q, 2, false)));
        assert!(dyn_out.needs_source_frame());
    }

    #[test]
    fn disabled_output_is_exact_and_reset_keeps_selected_mode() {
        let mut dyn_out = DynOutput::default();
        let input = [0.123456789, -0.87654321];
        assert_eq!(dyn_out.process([0.0; 6], input, 48000.0), input);
        dyn_out.set_mode(7);
        dyn_out.reset();
        assert_eq!(dyn_out.mode, 7);
        assert_eq!(dyn_out.fade, 1.0);
    }
}
