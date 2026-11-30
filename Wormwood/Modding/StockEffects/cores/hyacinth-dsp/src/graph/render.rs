use super::*;
use crate::engines::{Action, Rack, View, PARAMS};
use crate::{Material, Params};

type Stereo = [f32; 2];
const SILENCE: Stereo = [0.; 2];

#[derive(Clone)]
struct Signals {
    // A feedback cable reads the same frame index in the preceding quantum.
    frames: [Stereo; QUANTUM],
    taps: [f64; 9],
}
impl Default for Signals {
    fn default() -> Self {
        Self {
            frames: [SILENCE; QUANTUM],
            taps: [0.; 9],
        }
    }
}
struct Node {
    rack: Box<Rack>,
    base: Patch,
    applied: Option<Patch>,
    note_pitch: Option<(usize, f64)>,
    notes: [u16; 128],
    controls: [bool; PARAMS],
    envelope: f64,
    deferred_kick: bool,
}
impl Node {
    fn new(slot: &Slot, sr: f64, realtime: bool) -> Self {
        let mut rack = Box::new(Rack::new(sr));
        rack.set_omni_realtime(realtime);
        let mut node = Self {
            rack,
            base: slot.patch(),
            applied: None,
            note_pitch: None,
            notes: [0; 128],
            controls: [false; PARAMS],
            envelope: 0.,
            deferred_kick: false,
        };
        node.apply(slot.engine, node.base, false);
        node
    }
    fn apply(&mut self, engine: usize, p: Patch, running: bool) {
        if self.applied == Some(p) && self.rack.running == running {
            return;
        }
        if engine == 0 {
            let [sustain, rate, drive, yield_resistance, coupling, recovery, loss, level, ..] =
                p.values;
            self.rack.material.configure(Params {
                running,
                sustain: sustain >= 0.5,
                rate,
                drive,
                yield_resistance,
                coupling,
                recovery,
                loss,
                level,
            });
        }
        if self.deferred_kick && engine == Engine::Kick as usize {
            // Kick stores an immutable rendered hit in each sounding voice.
            // Updating its next blueprint is free until a new strike asks for it.
            self.rack.engine = Engine::Kick;
            self.rack.patches[engine] = p;
            self.rack.running = running;
        } else {
            self.rack.configure(Engine::from_index(engine), p, running);
        }
        self.applied = Some(p);
    }
    fn unmodulated(&self) -> Patch {
        let mut p = self.base;
        if let Some((index, pitch)) = self.note_pitch {
            p.values[index] = pitch;
        }
        p
    }
    fn set_value(&mut self, index: usize, value: f64) {
        // A played note owns a monophonic pitch until its front knob moves.
        // The host can resend unchanged values following a topology edit.
        if (self.base.values[index] - value).abs() > 1e-9 * value.abs().max(1.)
            && self
                .note_pitch
                .is_some_and(|(pitch_index, _)| index == pitch_index)
        {
            self.note_pitch = None;
        }
        self.base.values[index] = value;
    }
    fn action(&mut self, action: Action) {
        if let Action::Note(note, true, _) = action {
            if !self.rack.polyphonic() {
            let index = match self.rack.engine {
                Engine::Garden | Engine::Prism | Engine::Loom | Engine::Learning => Some(0),
                Engine::Ember => Some(15),
                _ => None,
            };
            if let Some(index) = index {
                let s = &specs(self.rack.engine as usize)[index];
                let value = if self.rack.engine == Engine::Ember {
                    f64::from(note)
                } else {
                    440. * 2f64.powf((f64::from(note) - 69.) / 12.)
                };
                // Ember accepts the full MIDI note byte on its note entry
                // point, including notes outside its on-screen selector.
                let pitch = if self.rack.engine == Engine::Ember {
                    value
                } else {
                    value.clamp(s.lo, s.hi)
                };
                self.note_pitch = Some((index, pitch));
            }
            }
        } else if matches!(action, Action::Reset) && self.rack.engine == Engine::Learning {
            self.note_pitch = None;
        }
        if let Action::Note(n, on, _) = action {
            if let Some(count) = self.notes.get_mut(n as usize) {
                *count = if on {
                    count.saturating_add(1)
                } else {
                    count.saturating_sub(1)
                };
            }
        }
        self.rack.action(action);
    }
    fn all_notes_off(&mut self) {
        self.rack.action(Action::MidiPedal(false));
        if self.rack.engine == Engine::Piano {
            self.rack.action(Action::Hold(false));
        }
        for (n, count) in self.notes.iter_mut().enumerate() {
            for _ in 0..*count {
                self.rack.action(Action::Note(n as u8, false, 0.));
            }
            *count = 0;
        }
    }
}

pub struct GraphRenderer {
    sr: f64,
    patch: GraphPatch,
    nodes: [Option<Node>; MAX_SLOTS],
    order: Vec<usize>,
    incoming: [Vec<Route>; MAX_SLOTS],
    current: [Signals; MAX_SLOTS],
    previous: [Signals; MAX_SLOTS],
    offset: usize,
    quantum_count: u64,
    snow_interval: u64,
    running: bool,
    realtime: bool,
    scope: [f32; 256],
    scope_at: usize,
    peaks: [f64; MAX_SLOTS],
    env_release: f64,
}
impl GraphRenderer {
    pub fn new(sr: f64) -> Self {
        let mut graph = Self {
            sr,
            patch: GraphPatch::default(),
            nodes: std::array::from_fn(|_| None),
            order: Vec::new(),
            incoming: std::array::from_fn(|_| Vec::new()),
            current: std::array::from_fn(|_| Signals::default()),
            previous: std::array::from_fn(|_| Signals::default()),
            offset: 0,
            quantum_count: 0,
            snow_interval: (sr * 0.045 / QUANTUM as f64).ceil().max(1.) as u64,
            running: false,
            realtime: false,
            scope: [0.; 256],
            scope_at: 0,
            peaks: [0.; MAX_SLOTS],
            env_release: (-1. / (sr * 0.04)).exp(),
        };
        graph
            .configure(&GraphPatch::default())
            .expect("valid initial graph");
        graph
    }
    /// Update topology off the audio thread. Moving a node, editing a cable
    /// or updating a knob retains every unchanged slot's model and delay state.
    pub fn configure(&mut self, patch: &GraphPatch) -> Result<(), String> {
        if !self.order.is_empty() && self.patch == *patch {
            return Ok(());
        }
        let order = patch.render_order()?; // reject the complete edit before mutating anything
        for id in 0..MAX_SLOTS {
            let s = patch.slots.iter().find(|s| s.id == id);
            let Some(s) = s else {
                self.nodes[id] = None;
                self.peaks[id] = 0.;
                continue;
            };
            if self.nodes[id]
                .as_ref()
                .is_none_or(|n| n.rack.engine as usize != s.engine)
            {
                self.nodes[id] = Some(Node::new(s, self.sr, self.realtime));
                self.current[id] = Signals::default();
                self.previous[id] = Signals::default();
                self.peaks[id] = 0.;
            }
            let node = self.nodes[id].as_mut().unwrap();
            let next = s.patch();
            if let Some((i, _)) = node.note_pitch {
                if self
                    .patch
                    .slots
                    .iter()
                    .find(|old| old.id == id && old.engine == s.engine)
                    .is_some_and(|old| old.patch().values[i] != next.values[i])
                {
                    node.note_pitch = None;
                }
            }
            node.base = next;
            if s.engine == Engine::Kick as usize
                && self
                    .patch
                    .slots
                    .iter()
                    .find(|old| old.id == id && old.engine == s.engine)
                    .is_none_or(|old| old.rhythm != s.rhythm)
            {
                node.rack.set_rhythm(s.rhythm);
            }
            node.controls.fill(false);
        }
        for incoming in &mut self.incoming {
            incoming.clear();
        }
        for node in self.nodes.iter_mut().flatten() {
            node.deferred_kick = false;
        }
        for route in &patch.routes {
            if route.kind == RouteKind::Mod
                && route.param < 19
                && self.nodes[route.to].as_ref().unwrap().rack.engine == Engine::Kick
            {
                self.nodes[route.to].as_mut().unwrap().deferred_kick = true;
            }
            self.incoming[route.to].push(*route);
        }
        self.patch = patch.clone();
        self.order = order;
        for f in &patch.faces {
            for t in &f.targets {
                self.nodes[t.slot].as_mut().unwrap().controls[t.param] = true;
            }
            self.set_face(f.index, f.value);
        }
        for id in &self.order {
            let node = self.nodes[*id].as_mut().unwrap();
            node.apply(node.rack.engine as usize, node.unmodulated(), self.running);
        }
        Ok(())
    }
    pub fn set_voice_limit(&mut self,limit:usize){for n in self.nodes.iter_mut().flatten(){if n.rack.voice_limit()!=limit{n.rack.set_voice_limit(limit);n.note_pitch=None;}}}
    pub fn set_midi_mode(&mut self,on:bool){for n in self.nodes.iter_mut().flatten(){n.rack.set_midi_mode(on);}}
    pub fn set_running(&mut self, running: bool) {
        if running == self.running {
            return;
        }
        self.running = running;
        if !running {
            self.all_notes_off();
            self.offset = 0;
            self.quantum_count = 0;
            for id in &self.order {
                self.current[*id] = Signals::default();
                self.previous[*id] = Signals::default();
                self.peaks[*id] = 0.;
                self.nodes[*id].as_mut().unwrap().envelope = 0.;
            }
            self.scope.fill(0.);
        }
        for id in &self.order {
            let n = self.nodes[*id].as_mut().unwrap();
            n.apply(n.rack.engine as usize, n.applied.unwrap_or(n.base), running);
        }
    }
    /// Move an already playing front instrument between the single-engine and
    /// graph workers without restarting its oscillators, voices or material.
    pub fn swap_front_rack(&mut self, rack: &mut Rack) -> bool {
        let Some(front) = self.nodes[0].as_mut() else {
            return false;
        };
        if front.rack.engine != rack.engine || front.rack.sr != rack.sr {
            return false;
        }
        // Preserve a note played before opening the board. When handing
        // the instrument back, drop pitch modulation while keeping the
        // live note independent of its original host knob.
        let imported_pitch = rack.played_graph_pitch();
        if let Some((index, played)) = front.note_pitch {
            front
                .rack
                .detach_graph_pitch(index, played, front.base.values[index]);
        }
        std::mem::swap(front.rack.as_mut(), rack);
        front.note_pitch = imported_pitch;
        front.rack.set_omni_realtime(self.realtime);
        front.applied = None;
        true
    }
    pub fn set_omni_realtime(&mut self, realtime: bool) {
        self.realtime = realtime;
        for node in self.nodes.iter_mut().flatten() {
            node.rack.set_omni_realtime(realtime);
        }
    }
    pub fn set_face(&mut self, index: usize, value: f64) {
        if !value.is_finite() {
            return;
        }
        if let Some(f) = self.patch.faces.iter().find(|f| f.index == index) {
            for t in &f.targets {
                let n = self.nodes[t.slot].as_mut().unwrap();
                let v = t.min + value.clamp(0., 1.) * (t.max - t.min);
                n.set_value(t.param, denormalize(n.rack.engine as usize, t.param, v));
            }
        } else if let Some(n) = self.nodes[0].as_mut() {
            if index < specs(n.rack.engine as usize).len() && !n.controls[index] {
                n.set_value(index, denormalize(n.rack.engine as usize, index, value));
            }
        }
    }
    pub fn action(&mut self, slot: usize, a: Action) {
        if let Some(Some(n)) = self.nodes.get_mut(slot) {
            n.action(a);
        }
    }
    pub fn broadcast(&mut self, a: Action) {
        for n in self.nodes.iter_mut().flatten() {
            n.action(a);
        }
    }
    pub fn all_notes_off(&mut self) {
        for n in self.nodes.iter_mut().flatten() {
            n.all_notes_off();
        }
    }
    pub fn midi_pedal(&mut self, down: bool) {
        for n in self.nodes.iter_mut().flatten() {
            n.action(Action::MidiPedal(down));
        }
    }

    pub fn view(&mut self, slot: usize) -> Option<View> {
        let node = self.nodes.get_mut(slot)?.as_mut()?;
        let mut v = node.rack.view();
        if node.rack.engine == Engine::Memory {
            let m = node.rack.memory_snapshot();
            let mut eq = Material::default();
            eq.rest = m.rest;
            eq.hard = m.hard;
            eq.equilibrium(m.coupling);
            v.a = m.x.to_vec();
            v.b = m.hard.to_vec();
            v.lines = (0..7)
                .map(|i| {
                    [
                        i as f64,
                        m.rest[i],
                        eq.shape.get(i).copied().unwrap_or(0.),
                        m.hard[i],
                    ]
                })
                .collect();
            v.info = format!("Six masses · energy {:.5}", m.energy);
            v.fault |= m.fault;
        }
        Some(v)
    }
    /// a contains the slot IDs, b their peak meters. scope is the chronological final mix.
    pub fn mix_view(&self) -> View {
        View {
            a: self.order.iter().map(|id| *id as f64).collect(),
            b: self.order.iter().map(|id| self.peaks[*id]).collect(),
            scope: (0..256)
                .map(|i| self.scope[(i + self.scope_at) & 255])
                .collect(),
            info: format!("{} · {} active slots", self.patch.name, self.order.len()),
            fault: self
                .nodes
                .iter()
                .flatten()
                .any(|n| n.rack.fault || n.rack.material.fault),
            ..View::default()
        }
    }

    pub fn render(&mut self, out: &mut [Stereo]) {
        if !self.running {
            out.fill(SILENCE);
            return;
        }
        let mut offset = 0;
        while offset < out.len() {
            // The first frame is separate because downstream controls sample
            // a source precisely here, independent of the caller's buffer size.
            let len = if self.offset == 0 {
                std::mem::swap(&mut self.current, &mut self.previous);
                1
            } else {
                (QUANTUM - self.offset).min(out.len() - offset)
            };
            self.segment(&mut out[offset..offset + len]);
            self.offset = (self.offset + len) % QUANTUM;
            if self.offset == 0 {
                self.quantum_count = self.quantum_count.wrapping_add(1);
            }
            offset += len;
        }
    }
    fn segment(&mut self, out: &mut [Stereo]) {
        out.fill(SILENCE);
        let pos = self.offset;
        let nframes = out.len();
        for &id in &self.order {
            let slot = self.patch.slots.iter().find(|s| s.id == id).unwrap();
            let node = self.nodes[id].as_mut().unwrap();
            let incoming = &self.incoming[id];
            if pos == 0 {
                let mut effective = node.unmodulated();
                let mut modulations = [0.; PARAMS];
                for r in incoming.iter().filter(|r| r.kind == RouteKind::Mod) {
                    let buffers = if r.feedback {
                        &self.previous
                    } else {
                        &self.current
                    };
                    modulations[r.param] += r.amount * buffers[r.from].taps[r.source as usize];
                }
                for (i, depth) in modulations.iter().enumerate() {
                    if *depth != 0. {
                        effective.values[i] = denormalize(
                            slot.engine,
                            i,
                            normalize(slot.engine, i, effective.values[i]) + depth,
                        );
                    }
                }
                // Rotation, projection and softening reconstruct a 512²
                // raster/Fourier bank. Snowflake crossfades a new bank for
                // 45ms. Sample continuous cables on that cadence, staggered
                // across slots; its pitch, gains and remaining knobs keep
                // the normal 64-frame control clock.
                if slot.engine == Engine::Snow as usize
                    && (self.quantum_count + self.snow_interval * id as u64 / MAX_SLOTS as u64)
                        % self.snow_interval
                        != 0
                {
                    if let Some(applied) = node.applied {
                        for r in incoming
                            .iter()
                            .filter(|r| r.kind == RouteKind::Mod && r.param < 3)
                        {
                            effective.values[r.param] = applied.values[r.param];
                        }
                    }
                }
                node.apply(slot.engine, effective, true);
            }
            let mut raw = [SILENCE; QUANTUM];
            if incoming.iter().any(|r| r.kind == RouteKind::Excite) {
                for (j, frame) in raw[..nframes].iter_mut().enumerate() {
                    for r in incoming.iter().filter(|r| r.kind == RouteKind::Excite) {
                        let buffers = if r.feedback {
                            &self.previous
                        } else {
                            &self.current
                        };
                        let x = channel(buffers[r.from].frames[pos + j], r.source);
                        node.rack
                            .graph_excite(r.param, x.map(|v| f64::from(v) * r.amount));
                    }
                    node.rack.render(std::slice::from_mut(frame));
                }
            } else {
                node.rack.render(&mut raw[..nframes]);
            }
            for r in incoming.iter().filter(|r| r.kind == RouteKind::Audio) {
                let buffers = if r.feedback {
                    &self.previous
                } else {
                    &self.current
                };
                let amount = r.amount as f32;
                for (j, dest) in raw[..nframes].iter_mut().enumerate() {
                    let src = channel(buffers[r.from].frames[pos + j], r.source);
                    dest[0] += amount * src[0];
                    dest[1] += amount * src[1];
                }
            }
            // Balance leaves a centered stereo source untouched, preserving its native image.
            let gain = [
                slot.gain * (1. - slot.pan.max(0.)),
                slot.gain * (1. + slot.pan.min(0.)),
            ]
            .map(|g| g as f32);
            let bus = &mut self.current[id];
            for j in 0..nframes {
                let x = [
                    (raw[j][0] * gain[0]).clamp(-1., 1.),
                    (raw[j][1] * gain[1]).clamp(-1., 1.),
                ];
                bus.frames[pos + j] = x;
                if slot.output {
                    out[j][0] += x[0];
                    out[j][1] += x[1];
                }
                let peak = x[0].abs().max(x[1].abs()) as f64;
                node.envelope = peak.max(node.envelope * self.env_release);
            }
            self.peaks[id] = node.envelope;
            if pos == 0 {
                let [l, r] = bus.frames[0].map(f64::from);
                bus.taps[Signal::Mix as usize] = (l + r) * 0.5;
                bus.taps[Signal::Left as usize] = l;
                bus.taps[Signal::Right as usize] = r;
                bus.taps[Signal::Envelope as usize] = node.envelope;
                for s in [
                    Signal::Displacement,
                    Signal::Strain,
                    Signal::Heat,
                    Signal::State,
                    Signal::Attention,
                ] {
                    if s.available(slot.engine) {
                        bus.taps[s as usize] = node.rack.graph_tap(s).clamp(-1., 1.);
                    }
                }
            }
        }
        for x in out {
            *x = x.map(|v| v.clamp(-1., 1.));
            self.scope[self.scope_at] = (x[0] + x[1]) * 0.5;
            self.scope_at = (self.scope_at + 1) & 255;
        }
    }
}
fn channel(x: Stereo, source: Signal) -> Stereo {
    match source {
        Signal::Left => [x[0]; 2],
        Signal::Right => [x[1]; 2],
        _ => x,
    }
}
