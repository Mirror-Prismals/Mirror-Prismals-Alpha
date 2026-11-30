//! Direct port of the supplied BurnCycleSynth. A complete four-neighbour burn
//! is one period; the PRNG chooses occupation, never output samples.
use super::{Action, Patch, View};
use std::sync::Arc;
const ROWS: usize = 32;
const MASK: u32 = 0xffffff;
#[derive(Clone)]
struct Mt {
    state: [u32; 624],
    pos: usize,
}
impl Mt {
    fn new(seed: u32) -> Self {
        let mut state = [0; 624];
        state[0] = seed;
        for i in 1..624 {
            state[i] = 1812433253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, pos: 624 }
    }
    fn next(&mut self) -> u32 {
        if self.pos == 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x80000000) | (self.state[(i + 1) % 624] & 0x7fffffff);
                self.state[i] = self.state[(i + 397) % 624]
                    ^ (y >> 1)
                    ^ if y & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.pos = 0;
        }
        let mut y = self.state[self.pos];
        self.pos += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        y
    }
    // NumPy RandomState's legacy rk_double (53 random mantissa bits).
    fn uniform(&mut self) -> f64 {
        let a = self.next() >> 5;
        let b = self.next() >> 6;
        (a as f64 * 67108864. + b as f64) / 9007199254740992.
    }
}
#[derive(Clone)]
struct Cycle {
    occupied: [u32; ROWS],
    fronts: Vec<[u32; ROWS]>,
    burned: Vec<[u32; ROWS]>,
    rows: Vec<i32>,
    words: Vec<u32>,
    density: f64,
    gradient: f64,
}
impl Cycle {
    fn generate(rng: &mut Mt, density: f64, gradient: f64) -> Self {
        let mut occupied = [0u32; ROWS];
        for (r, bits) in occupied.iter_mut().enumerate() {
            let p = (density + gradient - 2. * gradient * r as f64 / 31.).clamp(0., 1.);
            for c in 0..24 {
                if rng.uniform() < p {
                    *bits |= 1 << (23 - c);
                }
            }
        }
        Self::burn(occupied, density, gradient)
    }
    fn burn(occupied: [u32; ROWS], density: f64, gradient: f64) -> Self {
        let mut result = Self {
            occupied,
            fronts: Vec::with_capacity(64),
            burned: Vec::with_capacity(64),
            rows: Vec::with_capacity(64),
            words: Vec::with_capacity(64),
            density,
            gradient,
        };
        let mut front = [0u32; ROWS];
        front[0] = occupied[0];
        let mut visited = front;
        while front.iter().any(|x| *x != 0) {
            let row = (0..ROWS).rfind(|r| front[*r] != 0).unwrap();
            result.fronts.push(front);
            result.burned.push(visited);
            result.rows.push(row as i32);
            result.words.push(front[row]);
            let mut next = [0u32; ROWS];
            for r in 0..ROWS {
                let neighbours = ((front[r] << 1) & MASK)
                    | (front[r] >> 1)
                    | if r > 0 { front[r - 1] } else { 0 }
                    | if r + 1 < ROWS { front[r + 1] } else { 0 };
                next[r] = neighbours & occupied[r] & !visited[r];
                visited[r] |= next[r];
            }
            front = next;
        }
        if result.words.is_empty() {
            result.fronts.push([0; ROWS]);
            result.burned.push([0; ROWS]);
            result.rows.push(-1);
            result.words.push(0);
        }
        result
    }
    fn value(&self, index: usize, channel: usize) -> f64 {
        let w = self.words[index];
        if channel == 0 {
            w as f64 * (2. / 16777215.) - 1.
        } else {
            ((w >> (24 - 8 * channel)) & 255) as f64 * (2. / 255.) - 1.
        }
    }
}
struct Voice {
    note: u8,
    velocity: f64,
    serial: u64,
    rng: Mt,
    cycle: Arc<Cycle>,
    phase: f64,
    completed: u64,
    level: f64,
    step: f64,
    held: bool,
    stolen: bool,
}
pub struct Instrument {
    sr: f64,
    p: Patch,
    seed: u32,
    serial: u64,
    voices: Vec<Voice>,
    fixed: Arc<Cycle>,
    fir: [f64; 47],
    history: [f64; 47],
    cursor: usize,
    dc: f64,
    volume: f64,
    peak: f64,
    limit: usize,
    attack: f64,
    release: f64,
    steal: f64,
    volume_decay: f64,
    dc_alpha: f64,
    pedal: bool,
    released: [bool; 128],
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(super::Engine::Percolation);
        let seed = p.seed[0];
        let fixed = Arc::new(Cycle::generate(
            &mut Mt::new(seed),
            p.values[1],
            p.values[2],
        ));
        let mut fir = [0.; 47];
        for (i, tap) in fir.iter_mut().enumerate() {
            let t = i as f64 - 23.;
            let x = 0.45 * t;
            let sinc = if x == 0. {
                1.
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
            };
            *tap = 0.45 * sinc * (0.54 - 0.46 * (std::f64::consts::TAU * i as f64 / 46.).cos());
        }
        let sum: f64 = fir.iter().sum();
        for v in &mut fir {
            *v /= sum;
        }
        Self {
            sr,
            p,
            seed,
            serial: 0,
            voices: Vec::with_capacity(6),
            fixed,
            fir,
            history: [0.; 47],
            cursor: 0,
            dc: 0.,
            volume: 0.65,
            peak: 0.,
            limit: 3,
            attack: (-1. / (sr * 2. * 0.004)).exp(),
            release: (-1. / (sr * 2. * 0.075)).exp(),
            steal: (-1. / (sr * 2. * 0.012)).exp(),
            volume_decay: (-1. / (sr * 0.015)).exp(),
            dc_alpha: (-std::f64::consts::TAU * 5. / sr).exp(),
            pedal: false,
            released: [false; 128],
        }
    }
    pub fn set_limit(&mut self, n: usize) {
        self.limit = if n == 0 { 3 } else { n.min(3) };
        while self.voices.iter().filter(|v| v.held).count() > self.limit {
            if let Some(v) = self
                .voices
                .iter_mut()
                .filter(|v| v.held)
                .min_by_key(|v| v.serial)
            {
                v.held = false;
                v.stolen = true;
            }
        }
    }
    pub fn configure(&mut self, p: Patch) {
        if p == self.p {
            return;
        }
        let dirty = p.values[1] != self.p.values[1] || p.values[2] != self.p.values[2];
        let seed_changed = p.seed[0] != self.p.seed[0];
        self.p = p;
        if dirty || seed_changed {
            self.fixed = Arc::new(Cycle::generate(
                &mut Mt::new(if seed_changed { p.seed[0] } else { self.seed }),
                p.values[1],
                p.values[2],
            ));
        }
        if seed_changed {
            self.restart(p.seed[0]);
        }
        let steps: Vec<_> = self.voices.iter().map(|v| self.rate_step(v.note)).collect();
        for (v, step) in self.voices.iter_mut().zip(steps) {
            v.step = step;
        }
    }
    fn restart(&mut self, seed: u32) {
        self.seed = seed;
        self.fixed = Arc::new(Cycle::generate(
            &mut Mt::new(seed),
            self.p.values[1],
            self.p.values[2],
        ));
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.rng = Mt::new(seed.wrapping_add(104729u32.wrapping_mul(i as u32)));
            v.cycle = if self.p.values[3] >= 0.5 {
                Arc::new(Cycle::generate(
                    &mut v.rng,
                    self.p.values[1],
                    self.p.values[2],
                ))
            } else {
                self.fixed.clone()
            };
            v.phase = 0.;
            v.completed = 0;
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Note(n, true, velocity) if velocity > 0. => {
                if self.voices.iter().any(|v| v.held && v.note == n) {
                    return;
                }
                self.released[n as usize] = false;
                if self.voices.iter().filter(|v| v.held).count() >= self.limit {
                    if let Some(v) = self
                        .voices
                        .iter_mut()
                        .filter(|v| v.held)
                        .min_by_key(|v| v.serial)
                    {
                        v.held = false;
                        v.stolen = true;
                    }
                }
                if self.voices.len() >= self.limit * 2 {
                    if let Some((i, _)) = self
                        .voices
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| !v.held)
                        .min_by(|(_, a), (_, b)| a.level.total_cmp(&b.level))
                    {
                        self.voices.remove(i);
                    }
                }
                self.serial += 1;
                let mut rng = Mt::new(
                    self.seed
                        .wrapping_add(104729u32.wrapping_mul((self.serial - 1) as u32)),
                );
                let cycle = if self.p.values[3] >= 0.5 {
                    Arc::new(Cycle::generate(
                        &mut rng,
                        self.p.values[1],
                        self.p.values[2],
                    ))
                } else {
                    self.fixed.clone()
                };
                self.voices.push(Voice {
                    note: n,
                    velocity: velocity.clamp(0., 1.),
                    serial: self.serial,
                    rng,
                    cycle,
                    phase: 0.,
                    completed: 0,
                    level: 0.,
                    step: self.rate_step(n),
                    held: true,
                    stolen: false,
                });
            }
            Action::Note(n, _, _) => {
                self.released[n as usize] = true;
                if !self.pedal {
                    for v in &mut self.voices {
                        if v.note == n {
                            v.held = false;
                        }
                    }
                }
            }
            Action::MidiPedal(on) | Action::Hold(on) => {
                self.pedal = on;
                if !on {
                    for v in &mut self.voices {
                        if self.released[v.note as usize] {
                            v.held = false;
                        }
                    }
                }
            }
            Action::Reset => self.restart(self.seed),
            Action::NewSeed => {
                self.restart(self.seed.wrapping_mul(1664525).wrapping_add(1013904223))
            }
            Action::TransportReset | Action::Quiet | Action::Clear => {
                self.voices.clear();
                self.history.fill(0.);
                self.dc = 0.;
                self.peak = 0.;
                self.pedal = false;
                self.released.fill(false);
            }
            _ => {}
        }
    }
    fn rate_step(&self, n: u8) -> f64 {
        self.requested(n).clamp(
            0.01,
            (0.45 * self.sr).min(if self.p.values[3] >= 0.5 {
                2000.
            } else {
                f64::INFINITY
            }),
        ) / (self.sr * 2.)
    }
    fn requested(&self, n: u8) -> f64 {
        self.p.values[0] * 2f64.powf((n as f64 - 48. + self.p.values[7]) / 12.)
    }
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        let count = out.len() * 2;
        let channel = self.p.values[4].round().clamp(0., 3.) as usize;
        let smooth = self.p.values[5];
        let fresh = self.p.values[3] >= 0.5;
        let mut high = vec![0.; count];
        for v in &mut self.voices {
            let target = if v.held { v.velocity } else { 0. };
            let decay = if v.held {
                self.attack
            } else if v.stolen {
                self.steal
            } else {
                self.release
            };
            let mut offset = 0;
            while offset < count {
                if !fresh && Arc::ptr_eq(&v.cycle, &self.fixed) {
                    let n = count - offset;
                    for j in 0..n {
                        let phase = (v.phase + v.step * j as f64) % 1.;
                        let loc = phase * v.cycle.words.len() as f64;
                        let i = (loc as usize).min(v.cycle.words.len() - 1);
                        let left = v.cycle.value(i, channel);
                        let right = v.cycle.value((i + 1).min(v.cycle.words.len() - 1), channel);
                        high[offset + j] +=
                            (left + (right - left) * (loc - i as f64) * smooth) * v.level;
                        v.level = target + (v.level - target) * decay;
                    }
                    let phase = v.phase + v.step * n as f64;
                    let completed = (phase + 1e-11).floor();
                    v.completed += completed as u64;
                    v.phase = (phase - completed).max(0.);
                    break;
                }
                let n =
                    (((1. - v.phase) / v.step - 1e-11).ceil().max(1.) as usize).min(count - offset);
                for j in 0..n {
                    let phase = (v.phase + v.step * j as f64).min(1. - 1e-14);
                    let loc = phase * v.cycle.words.len() as f64;
                    let i = (loc as usize).min(v.cycle.words.len() - 1);
                    let left = v.cycle.value(i, channel);
                    let right = v.cycle.value((i + 1).min(v.cycle.words.len() - 1), channel);
                    high[offset + j] +=
                        (left + (right - left) * (loc - i as f64) * smooth) * v.level;
                    v.level = target + (v.level - target) * decay;
                }
                v.phase += v.step * n as f64;
                offset += n;
                if v.phase >= 1. - 1e-11 {
                    v.phase = (v.phase - 1.).max(0.);
                    v.completed += 1;
                    v.cycle = if fresh {
                        Arc::new(Cycle::generate(
                            &mut v.rng,
                            self.p.values[1],
                            self.p.values[2],
                        ))
                    } else {
                        self.fixed.clone()
                    };
                }
            }
        }
        self.voices.retain(|v| v.held || v.level > 0.00001);
        self.peak = 0.;
        for (n, high) in high.into_iter().enumerate() {
            self.history[self.cursor] = high;
            if n % 2 == 0 {
                let value: f64 = self
                    .fir
                    .iter()
                    .enumerate()
                    .map(|(i, t)| t * self.history[(self.cursor + 47 - i) % 47])
                    .sum();
                self.dc = self.dc_alpha * self.dc + (1. - self.dc_alpha) * value;
                let value = ((value - self.dc) / 3.).clamp(-0.98, 0.98) * self.volume;
                self.volume =
                    self.p.values[6] + (self.volume - self.p.values[6]) * self.volume_decay;
                self.peak = self.peak.max(value.abs());
                out[n / 2] = [value as f32; 2];
            }
            self.cursor = (self.cursor + 1) % 47;
        }
    }
    pub fn sample(&mut self) -> [f64; 2] {
        let mut out = [[0.; 2]; 1];
        self.render(&mut out);
        [out[0][0] as f64, out[0][1] as f64]
    }
    pub fn view(&self) -> View {
        let v = self
            .voices
            .iter()
            .filter(|v| v.held)
            .max_by_key(|v| v.serial)
            .or_else(|| self.voices.iter().max_by_key(|v| v.serial));
        let cycle = v.map(|v| &v.cycle).unwrap_or(&self.fixed);
        let phase = v.map_or(0., |v| v.phase);
        let i = ((phase * cycle.words.len() as f64) as usize).min(cycle.words.len() - 1);
        let requested = self.requested(v.map_or(48, |v| v.note));
        let limit = (0.45 * self.sr).min(if self.p.values[3] >= 0.5 {
            2000.
        } else {
            f64::INFINITY
        });
        let rate = requested.clamp(0.01, limit);
        let word = cycle.words[i];
        // Exact integer bit masks survive f64 serialization. UI decodes these,
        // not thresholds of a separate approximation to the simulation.
        let mut a = vec![
            cycle.rows[i] as f64,
            i as f64,
            word as f64,
            phase,
            cycle.words.len() as f64,
            v.map_or(0., |v| v.completed as f64),
            rate,
            requested,
            self.seed as f64,
            cycle.density,
            cycle.gradient,
            self.peak,
        ];
        a.extend(cycle.occupied.iter().map(|x| *x as f64));
        a.extend(cycle.fronts[i].iter().map(|x| *x as f64));
        a.extend(cycle.burned[i].iter().map(|x| *x as f64));
        View {
            a,
            b: (0..cycle.words.len())
                .map(|i| cycle.value(i, self.p.values[4].round().clamp(0., 3.) as usize))
                .collect(),
            info: format!(
                "{rate:.2} burns/s · {} steps · #{word:06X}{}",
                cycle.words.len(),
                if rate < requested {
                    " · rate limited"
                } else {
                    ""
                }
            ),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numpy_rng_and_bit_rule() {
        let mut r = Mt::new(9);
        let expected = [0.010374153885699955, 0.5018745921487388, 0.4957732931341461];
        for x in expected {
            assert!((r.uniform() - x).abs() < 1e-15);
        }
        let mut rows = [0; 32];
        rows[0] = 0x800001;
        rows[1] = 0x800000;
        let c = Cycle::burn(rows, 0.6, 0.4);
        assert_eq!(c.words, vec![0x800001, 0x800000]);
        assert_eq!(c.rows, vec![0, 1]);
        assert_eq!(c.value(0, 1), 128. * 2. / 255. - 1.);
        assert_eq!(c.value(0, 2), -1.);
        assert_eq!(c.value(0, 3), 2. / 255. - 1.);
    }
    #[test]
    fn no_wrap_no_silent_dwell_and_empty_sentinel() {
        let mut rows = [0; 32];
        rows[0] = 1;
        rows[1] = 0x800000;
        let c = Cycle::burn(rows, 0., 0.);
        assert_eq!(c.words, vec![1]);
        let c = Cycle::burn([0; 32], 0., 0.);
        assert_eq!(c.words, vec![0]);
        assert_eq!(c.rows, vec![-1]);
    }
    #[test]
    fn cycle_time_limit_release_and_stereo() {
        let mut s = Instrument::new(48000.);
        let mut p = Patch::new(super::super::Engine::Percolation);
        p.values[0] = 2.;
        p.values[3] = 0.;
        s.configure(p);
        s.action(Action::Note(48, true, 0.8));
        for _ in 0..48000 {
            let x = s.sample();
            assert_eq!(x[0], x[1]);
            assert!(x[0].is_finite() && x[0].abs() <= 0.98);
        }
        assert_eq!(s.voices[0].completed, 2);
        s.action(Action::Note(48, false, 0.));
        for _ in 0..48000 {
            s.sample();
        }
        assert!(s.voices.is_empty());
        p.values[0] = 2000.;
        p.values[3] = 1.;
        s.configure(p);
        s.action(Action::Note(96, true, 0.8));
        assert_eq!(s.view().a[6], 2000.);
        assert_eq!(s.view().a[7], 32000.);
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    #[test]
    fn original_numpy_forests_and_all_fronts_match_exactly() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/reference/percolation.json")).unwrap();
        for case in fixture["cycles"].as_array().unwrap() {
            let cycle = Cycle::generate(
                &mut Mt::new(case["seed"].as_u64().unwrap() as u32),
                case["density"].as_f64().unwrap(),
                case["gradient"].as_f64().unwrap(),
            );
            let ints = |value: &serde_json::Value| {
                value
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_u64().unwrap() as u32)
                    .collect::<Vec<_>>()
            };
            assert_eq!(cycle.occupied.to_vec(), ints(&case["occupied"]));
            assert_eq!(cycle.words, ints(&case["words"]));
            assert_eq!(
                cycle.rows,
                case["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_i64().unwrap() as i32)
                    .collect::<Vec<_>>()
            );
            for (front, expected) in cycle.fronts.iter().zip(case["fronts"].as_array().unwrap()) {
                assert_eq!(front.to_vec(), ints(expected));
            }
        }
    }
    #[test]
    fn original_numpy_pcm_matches_fresh_fixed_channels_and_chords() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/reference/percolation.json")).unwrap();
        for (index, case) in fixture["audio"].as_array().unwrap().iter().enumerate() {
            let mut engine = Instrument::new(case["sr"].as_f64().unwrap());
            let mut patch = Patch::new(super::super::Engine::Percolation);
            for (i, v) in case["params"].as_array().unwrap().iter().enumerate() {
                patch.values[i] = v.as_f64().unwrap();
            }
            engine.configure(patch);
            for note in case["notes"].as_array().unwrap() {
                engine.action(Action::Note(note.as_u64().unwrap() as u8, true, 0.8));
            }
            let mut max_error = 0f64;
            let mut audio = Vec::new();
            for _ in 0..12 {
                let mut block = [[0.; 2]; 256];
                engine.render(&mut block);
                audio.extend(block.into_iter().map(|x| x[0] as f64));
            }
            for (sample, (got, want)) in audio
                .into_iter()
                .zip(case["samples"].as_array().unwrap())
                .enumerate()
            {
                let error = (got - want.as_f64().unwrap()).abs();
                max_error = max_error.max(error);
                assert!(
                    error < 2e-6,
                    "case {index} sample {sample}: {got} != {want}"
                );
            }
            eprintln!("Percolation NumPy PCM case {index}: max absolute error {max_error:.3e}");
        }
    }
    #[test]
    fn rack_uses_the_original_voice_mixer_without_a_second_envelope() {
        let mut rack = super::super::Rack::new(48000.);
        rack.set_midi_mode(true);
        rack.set_voice_limit(8);
        let e = super::super::Engine::Percolation;
        let p = Patch::new(e);
        rack.configure(e, p, true);
        let mut direct = Instrument::new(48000.);
        direct.configure(p);
        for note in [48, 55, 60] {
            let a = Action::Note(note, true, 0.8);
            rack.action(a);
            direct.action(a);
        }
        let mut block = [[0.; 2]; 512];
        let mut expected = block;
        rack.render(&mut block);
        direct.render(&mut expected);
        assert_eq!(block, expected);
        rack.action(Action::TransportReset);rack.render(&mut block);assert!(block.iter().flatten().all(|x|*x==0.));
    }
    #[test]
    fn native_voice_stealing_seed_restart_and_sustain() {
        let mut engine = Instrument::new(48000.);
        for n in [48, 52, 55, 60] {
            engine.action(Action::Note(n, true, 0.8));
        }
        assert_eq!(engine.voices.iter().filter(|v| v.held).count(), 3);
        assert!(engine.voices[0].stolen);
        for _ in 0..2048 {
            engine.sample();
        }
        engine.action(Action::Reset);
        assert!(engine
            .voices
            .iter()
            .all(|v| v.phase == 0. && v.completed == 0));
        engine.action(Action::MidiPedal(true));
        engine.action(Action::Note(60, false, 0.));
        assert!(engine.voices.iter().any(|v| v.note == 60 && v.held));
        engine.action(Action::MidiPedal(false));
        assert!(!engine.voices.iter().any(|v| v.note == 60 && v.held));
        engine.action(Action::NewSeed);
        let seed = engine.seed;
        engine.configure(engine.p);
        assert_eq!(
            engine.seed, seed,
            "routine parameter refresh must not undo New seed"
        );
        engine.action(Action::TransportReset);
        assert!(engine.voices.is_empty());
        assert_eq!(engine.sample(), [0.; 2]);
    }
}
