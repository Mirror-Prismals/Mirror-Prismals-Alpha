//! Streaming selection and braiding of the supplied Lab color variations.
use crate::lab_color::variant;

#[derive(Clone, Debug)]
pub struct LabOutput {
    mode: u8,
    previous_mode: u8,
    phase: u8,
    previous_phase: u8,
    fade: f64,
    source: [[u8; 3]; 2],
    cache: [[Option<[u8; 3]>; 4]; 2],
    colors: [f64; 6],
}

impl Default for LabOutput {
    fn default() -> Self {
        Self { mode: 0, previous_mode: 0, phase: 0, previous_phase: 0,
            fade: 1.0, source: [[0; 3]; 2], cache: [[None; 4]; 2], colors: [0.0; 6] }
    }
}

fn period(mode: u8) -> u8 {
    match mode { 11 => 3, 7..=10 => 2, _ => 1 }
}

fn kinds(mode: u8, phase: u8) -> [u8; 2] {
    let kind = match mode {
        1 => 0,
        2 => 1,
        3 => 2,
        4 => 3,
        5 => return [1, 0],
        6 => return [0, 1],
        7 => [2, 3][usize::from(phase % 2)],
        8 => [1, 0][usize::from(phase % 2)],
        9 => [1, 2][usize::from(phase % 2)],
        10 => [1, 3][usize::from(phase % 2)],
        11 => [2, 3, 1][usize::from(phase % 3)],
        _ => 0,
    };
    [kind, kind]
}

fn samples(bytes: [u8; 6]) -> [f64; 2] {
    std::array::from_fn(|i| {
        let k = i * 3;
        let code = (u32::from(bytes[k]) << 16)
            | (u32::from(bytes[k + 1]) << 8) | u32::from(bytes[k + 2]);
        (f64::from(code) - 8_388_608.0) / 8_388_608.0
    })
}

impl LabOutput {
    pub fn set_mode(&mut self, mode: u8) {
        let mode = mode.min(11);
        if mode == self.mode { return; }
        self.previous_mode = self.mode;
        self.previous_phase = self.phase;
        self.mode = mode;
        self.phase = 0;
        self.fade = 0.0;
    }

    pub fn reset(&mut self) {
        let mode = self.mode;
        *self = Self::default();
        self.mode = mode;
        self.previous_mode = mode;
    }

    pub fn source_divisor(&self) -> u8 { period(self.mode) }
    pub fn needs_source_frame(&self) -> bool { self.phase == 0 }

    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        if self.mode == 0 { ordinary } else { self.colors }
    }

    fn selected(&mut self, mode: u8, phase: u8) -> [u8; 6] {
        let kinds = kinds(mode, phase);
        let rgb: [[u8; 3]; 2] = std::array::from_fn(|head| {
            let kind = usize::from(kinds[head]);
            if let Some(value) = self.cache[head][kind] { return value; }
            let value = variant(self.source[head], kind as u8);
            self.cache[head][kind] = Some(value);
            value
        });
        [rgb[0][0], rgb[0][1], rgb[0][2], rgb[1][0], rgb[1][1], rgb[1][2]]
    }

    pub fn process(&mut self, colors: [f64; 6], ordinary: [f64; 2], sr: f64) -> [f64; 2] {
        if self.mode == 0 && self.fade == 1.0 { return ordinary; }
        if self.needs_source_frame() {
            let bytes = colors.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            self.source = [[bytes[0], bytes[1], bytes[2]], [bytes[3], bytes[4], bytes[5]]];
            self.cache = [[None; 4]; 2];
        }
        let next = if self.mode == 0 { ordinary } else {
            let bytes = self.selected(self.mode, self.phase);
            self.colors = bytes.map(|v| f64::from(v) / 255.0);
            samples(bytes)
        };
        let old = if self.fade == 1.0 || self.previous_mode == 0 { ordinary }
            else { samples(self.selected(self.previous_mode, self.previous_phase)) };
        self.phase = (self.phase + 1) % period(self.mode);
        self.previous_phase = (self.previous_phase + 1) % period(self.previous_mode);
        self.fade = (self.fade + 1.0 / (0.02 * sr)).min(1.0);
        if self.fade == 1.0 { next }
        else { std::array::from_fn(|i| old[i] * (1.0 - self.fade) + next[i] * self.fade) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_matches_every_requested_mode() {
        let expected = [[0,0], [1,1], [2,2], [3,3], [1,0], [0,1]];
        for mode in 1..=6 { assert_eq!(kinds(mode,0), expected[usize::from(mode-1)]); }
        for (mode, sequence) in [(7, vec![2,3]), (8, vec![1,0]), (9, vec![1,2]),
                                  (10, vec![1,3]), (11, vec![2,3,1])] {
            assert_eq!(period(mode) as usize, sequence.len());
            for (phase, kind) in sequence.into_iter().enumerate() {
                assert_eq!(kinds(mode,phase as u8), [kind,kind]);
            }
        }
    }

    #[test]
    fn triple_braid_holds_one_source_for_all_three_pairs() {
        let mut lab = LabOutput::default();
        lab.set_mode(11); lab.reset();
        let rgb = [0,168,0];
        let source = [0.0,168.0/255.0,0.0,0.0,168.0/255.0,0.0];
        for (phase,kind) in [2,3,1].into_iter().enumerate() {
            assert_eq!(lab.needs_source_frame(), phase == 0);
            let input = if phase==0 {source} else {[1.0;6]};
            let c = variant(rgb,kind);
            assert_eq!(lab.process(input,[0.0;2],48000.0),samples([c[0],c[1],c[2],c[0],c[1],c[2]]));
        }
        assert!(lab.needs_source_frame());
    }
}
