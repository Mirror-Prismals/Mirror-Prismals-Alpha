use super::{Engine, Patch, ENGINE_COUNT};
pub struct MidiGate {
    pub enabled: bool,
    counts: [[u16; 128]; ENGINE_COUNT],
    pedal: [bool; ENGINE_COUNT],
    started: [bool; ENGINE_COUNT],
    pub note: [u8; ENGINE_COUNT],
    level: [f64; ENGINE_COUNT],
    velocity: [f64; ENGINE_COUNT],
}
impl Default for MidiGate {
    fn default() -> Self {
        Self {
            enabled: false,
            counts: [[0; 128]; ENGINE_COUNT],
            pedal: [false; ENGINE_COUNT],
            started: [false; ENGINE_COUNT],
            note: [60; ENGINE_COUNT],
            level: [0.; ENGINE_COUNT],
            velocity: [1.; ENGINE_COUNT],
        }
    }
}
impl MidiGate {
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            *self = Self::default();
            self.enabled = on;
        }
    }
    pub fn counts(&self) -> [[u16; 128]; ENGINE_COUNT] {
        self.counts
    }
    pub fn clear(&mut self) {
        let on = self.enabled;
        *self = Self::default();
        self.enabled = on;
    }
    pub fn note(&mut self, e: Engine, n: u8, on: bool, v: f64) {
        let i = e as usize;
        let c = &mut self.counts[i][n as usize];
        *c = if on {
            if e == Engine::Piano {
                c.saturating_add(1)
            } else {
                1
            }
        } else {
            if e == Engine::Piano {
                c.saturating_sub(1)
            } else {
                0
            }
        };
        if on {
            self.started[i] = true;
            self.note[i] = n;
            self.velocity[i] = v.clamp(0., 1.);
        }
    }
    pub fn pedal(&mut self, e: Engine, on: bool) {
        self.pedal[e as usize] = on;
    }
    pub fn pitch_hz(&self,e:Engine)->Option<f64> {
        (self.enabled && self.started[e as usize]).then(||440.*2f64.powf((self.note[e as usize] as f64-69.)/12.))
    }
    pub fn patch(&self, e: Engine, mut p: Patch) -> Patch {
        if !self.enabled
            || !(self.counts[e as usize].iter().any(|c| *c > 0)
                || (self.pedal[e as usize] && self.started[e as usize]))
        {
            return p;
        }
        let n = self.note[e as usize] as f64;
        match e {
            Engine::Kick => p.values[3] = (n - 48.).clamp(-12., 12.),
            Engine::Egress => p.values[4] = n,
            _ => {}
        }
        p
    }
    pub fn material_rate(&self) -> Option<f64> {
        (self.enabled
            && (self.counts[0].iter().any(|c| *c > 0) || (self.pedal[0] && self.started[0])))
            .then(|| (440. * 2f64.powf((self.note[0] as f64 - 69.) / 12.)).clamp(20., 1200.))
    }
    pub fn silent(&self,e:Engine)->bool {self.level[e as usize]==0. && !self.counts[e as usize].iter().any(|c|*c>0) && !(self.pedal[e as usize]&&self.started[e as usize])}
    pub fn gain(&mut self, e: Engine, sr: f64) -> f64 {
        if !self.enabled {
            return 1.;
        }
        let i = e as usize;
        let held = self.counts[i].iter().any(|c| *c > 0) || (self.pedal[i] && self.started[i]);
        self.level[i] = if held {
            (self.level[i] + 1. / (0.005 * sr)).min(1.)
        } else {
            (self.level[i] - 1. / (0.025 * sr)).max(0.)
        };
        self.level[i]
            * if matches!(
                e,
                Engine::Memory
                    | Engine::Airtrace
                    | Engine::Egress
                    | Engine::Tube
                    | Engine::Excitable
                    | Engine::Soliton
            ) {
                self.velocity[i]
            } else {
                1.
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pedal_does_not_start_an_idle_engine_and_duplicate_notes_release() {
        let mut gate = MidiGate::default();
        gate.set_enabled(true);
        gate.pedal(Engine::Memory, true);
        assert_eq!(gate.gain(Engine::Memory, 48000.), 0.);
        gate.pedal(Engine::Memory, false);
        gate.note(Engine::Memory, 60, true, 1.);
        gate.note(Engine::Memory, 60, true, 1.);
        for _ in 0..1000 {
            gate.gain(Engine::Memory, 48000.);
        }
        gate.note(Engine::Memory, 60, false, 0.);
        for _ in 0..2000 {
            gate.gain(Engine::Memory, 48000.);
        }
        assert_eq!(gate.gain(Engine::Memory, 48000.), 0.);
    }
}
