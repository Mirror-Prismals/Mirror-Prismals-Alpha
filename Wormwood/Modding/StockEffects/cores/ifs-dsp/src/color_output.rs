//! Ordered DYN -> LAB output stages. Nested braids consume upstream frames
//! only at their own sequence boundaries; device-rate filtering stays outside.
use crate::{dyn_output::DynOutput, lab_output::LabOutput};

#[derive(Clone, Debug, Default)]
pub struct ColorOutput {
    dyn_output: DynOutput,
    lab_output: LabOutput,
    upstream_colors: [f64; 6],
    upstream_audio: [f64; 2],
}

impl ColorOutput {
    pub fn set_dyn_mode(&mut self, mode: u8) { self.dyn_output.set_mode(mode); }
    pub fn set_lab_mode(&mut self, mode: u8) { self.lab_output.set_mode(mode); }
    pub fn needs_source_frame(&self) -> bool {
        self.lab_output.needs_source_frame() && self.dyn_output.needs_source_frame()
    }
    pub fn reset(&mut self) {
        self.dyn_output.reset(); self.lab_output.reset();
        self.upstream_colors = [0.0; 6]; self.upstream_audio = [0.0; 2];
    }
    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        self.lab_output.colors(self.dyn_output.colors(ordinary))
    }
    pub fn process(&mut self, colors: [f64; 6], ordinary: [f64; 2], sr: f64) -> [f64; 2] {
        if self.lab_output.needs_source_frame() {
            self.upstream_audio = self.dyn_output.process(colors, ordinary,
                sr / f64::from(self.lab_output.source_divisor()));
            self.upstream_colors = self.dyn_output.colors(colors);
        }
        self.lab_output.process(self.upstream_colors,self.upstream_audio,sr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_lab_preserves_dyn_and_nested_braids_multiply() {
        let mut chain = ColorOutput::default();
        let input = [0.123456789,-0.7654321];
        assert_eq!(chain.process([0.0;6],input,48000.0),input);
        chain.set_dyn_mode(3); chain.set_lab_mode(11); chain.reset();
        for i in 0..12 {
            assert_eq!(chain.needs_source_frame(), i%6 == 0);
            let out=chain.process([0.5;6],input,48000.0);
            assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        }
    }
}
