//! Cardinal theatre cabinet propagation. Geometry/route preparation runs off callback;
//! only the preallocated Mixer and complete route snapshots enter native audio.
use super::{V, air, cross, dot, length, sub, unit};

pub(crate) const MAX_CABINETS: usize = 48;
const HISTORY: usize = 262144;

#[derive(Clone, Debug)]
pub(crate) struct Cabinet {
    pub id: u64,
    pub bus: usize,
    /// World-space acoustic mouth, outside the cabinet enclosure.
    pub position: V,
    pub forward: V,
    pub up: V,
    pub horizontal: [f32; 3],
    pub vertical: [f32; 3],
    /// Broad off-axis pressure at 90 degrees, relative to the on-axis level.
    /// Zero retains an ideal beam. This is source radiation, never wall leakage.
    pub off_axis_pressure: [f32; 3],
    pub band_gain: [f32; 3],
    pub gain: f32,
}
impl Cabinet {
    pub fn validate(&self) -> Result<(), String> {
        if self.bus >= 4
            || self.off_axis_pressure.iter().any(|p| !(0.0..0.5).contains(p))
            || !self.gain.is_finite()
            || !(0.0..=16.).contains(&self.gain)
            || self
                .position
                .iter()
                .chain(self.forward.iter())
                .chain(self.up.iter())
                .any(|v| !v.is_finite())
            || length(self.forward) < 0.5
            || length(self.up) < 0.5
            || length(cross(unit(self.up), unit(self.forward))) < 0.5
            || self
                .horizontal
                .iter()
                .chain(self.vertical.iter())
                .any(|v| !v.is_finite() || !(1.0..=360.).contains(v))
            || self
                .band_gain
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=16.).contains(v))
        {
            return Err("invalid theatre cabinet".into());
        }
        Ok(())
    }
    pub fn polar(&self, listener: V, band: usize) -> f32 {
        let delta = sub(listener, self.position);
        if length(delta) < 0.001 {
            return self.band_gain[band];
        }
        let forward = unit(self.forward);
        let right = unit(cross(self.up, forward));
        let up = unit(cross(forward, right));
        let x = dot(delta, right);
        let y = dot(delta, up);
        let z = dot(delta, forward);
        let h = x.atan2(z).to_degrees() as f32;
        let v = y.atan2((x * x + z * z).sqrt()).to_degrees() as f32;
        let lobe = |angle: f32, width: f32| {
            if width >= 359. {
                1.
            } else {
                (-std::f32::consts::LN_2 * (2. * angle / width.max(1.)).powi(2)).exp()
            }
        };
        let beam = lobe(h, self.horizontal[band]) * lobe(v, self.vertical[band]);
        // Keep the authored coverage (including both -6 dB edges) exact.
        // Outside it, smoothly approach a broader, darker cabinet response.
        // The exponent matches the original slope at half pressure.
        let spill = self.off_axis_pressure[band] * (1. + 0.35 * (z / length(delta)).min(0.) as f32);
        let pressure = if beam >= 0.5 || spill == 0. {
            beam
        } else {
            spill + (0.5 - spill) * (2. * beam).powf(0.5 / (0.5 - spill))
        };
        self.band_gain[band] * pressure
    }
    /// The listener batch owns obstruction. The cabinet owns radiation,
    /// flight time and distance. Applying a visibility test here would mute
    /// indirect sound a second time whenever the centre ray is blocked.
    pub fn route(&self, listener: V, listener_right: V, transmission: [f32; 3]) -> Voice {
        let delta = sub(self.position, listener);
        let distance = length(delta);
        let pan = if distance > 0.001 {
            dot(unit(delta), unit(listener_right)).clamp(-1., 1.) as f32
        } else {
            0.
        };
        let pressure = self.gain * 4. / (distance as f32).max(4.);
        Voice {
            bus: self.bus,
            delay: (distance / 343.) as f32,
            left: (0.5 * (1. - pan)).sqrt(),
            right: (0.5 * (1. + pan)).sqrt(),
            bands: std::array::from_fn(|i| pressure * self.polar(listener, i) * transmission[i]),
            ..Voice::default()
        }
    }

    pub fn microphone(&self, listener: V, forward: V, transmission: [f32; 3]) -> Voice {
        let delta = sub(self.position, listener);
        let pickup = if length(delta) < 1e-4 {
            1.
        } else {
            (0.5 * (1. + dot(unit(delta), forward))).clamp(0., 1.) as f32
        };
        let mut voice = self.route(listener, [0.; 3], transmission.map(|p| p * pickup));
        voice.left = 0.5;
        voice.right = 0.5;
        voice
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Voice {
    pub bus: usize,
    pub delay: f32,
    pub left: f32,
    pub right: f32,
    pub bands: [f32; 3],
    previous_delay: f32,
    delay_fade: f32,
}
#[derive(Clone, Copy)]
pub(crate) struct Routes {
    pub count: usize,
    pub voices: [Voice; MAX_CABINETS],
}
impl Default for Routes {
    fn default() -> Self {
        Self {
            count: 0,
            voices: [Voice::default(); MAX_CABINETS],
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
fn clean(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= 1e-20 {
        x
    } else {
        0.
    }
}
impl Biquad {
    fn new(rate: f32, hz: f32, kind: u8, gain: f32, q: f32) -> Self {
        if hz <= 0. {
            return Self {
                b: [1., 0., 0.],
                ..Self::default()
            };
        }
        let w = std::f32::consts::TAU * hz.clamp(1., rate * 0.45) / rate;
        let c = w.cos();
        let alpha = w.sin() / (2. * q);
        let a = 10f32.powf(gain / 40.);
        let (b, den, a1, a2) = match kind {
            0 => (
                [(1. + c) * 0.5, -(1. + c), (1. + c) * 0.5],
                1. + alpha,
                -2. * c,
                1. - alpha,
            ),
            1 => (
                [(1. - c) * 0.5, 1. - c, (1. - c) * 0.5],
                1. + alpha,
                -2. * c,
                1. - alpha,
            ),
            _ => (
                [1. + alpha * a, -2. * c, 1. - alpha * a],
                1. + alpha / a,
                -2. * c,
                1. - alpha / a,
            ),
        };
        Self {
            b: b.map(|x| x / den),
            a: [a1 / den, a2 / den],
            z: [0.; 2],
        }
    }
    fn process(&mut self, x: f32) -> f32 {
        if !x.is_finite() {
            self.z = [0.; 2];
            return 0.;
        }
        let y = self.b[0] * x + self.z[0];
        self.z = [
            clean(self.b[1] * x - self.a[0] * y + self.z[1]),
            clean(self.b[2] * x - self.a[1] * y),
        ];
        clean(y)
    }
}
pub(crate) struct Mixer {
    rate: f32,
    equalize: bool,
    history: Box<[[f32; 3]]>,
    filters: [[Biquad; 5]; 4],
    low: [f32; 4],
    upper: [f32; 4],
    voices: [Voice; MAX_CABINETS],
    targets: Routes,
    write: usize,
    filled: usize,
    alpha_low: f32,
    alpha_upper: f32,
    peaks: [f32; 4],
    air_bank: Option<air::Bank>,
    air: Box<[air::Filter; MAX_CABINETS]>,
}
impl Mixer {
    pub fn new(rate: u32) -> Result<Self, String> {
        Self::prepare(rate, true)
    }
    fn prepare(rate: u32, cabinet: bool) -> Result<Self, String> {
        if !(8000..=192000).contains(&rate) {
            return Err("invalid cabinet sample rate".into());
        }
        let rate = rate as f32;
        let filters = std::array::from_fn(|bus| {
            let (hp, lp, hz, db, q) = match bus {
                1 => (30., 100., 55., 2., 0.707),
                2 => (120., 18000., 250., -2., 0.8),
                _ => (100., 18000., 2500., -1.5, 1.),
            };
            [
                Biquad::new(rate, hp, 0, 0., std::f32::consts::FRAC_1_SQRT_2),
                Biquad::new(rate, hp, 0, 0., std::f32::consts::FRAC_1_SQRT_2),
                Biquad::new(rate, lp, 1, 0., std::f32::consts::FRAC_1_SQRT_2),
                Biquad::new(rate, lp, 1, 0., std::f32::consts::FRAC_1_SQRT_2),
                Biquad::new(rate, hz, 2, db, q),
            ]
        });
        Ok(Self {
            rate,
            equalize: cabinet,
            air_bank: cabinet.then(|| air::Bank::new(rate)),
            air: Box::new([air::Filter::default(); MAX_CABINETS]),
            history: vec![[0.; 3]; 4 * HISTORY].into_boxed_slice(),
            filters,
            low: [0.; 4],
            upper: [0.; 4],
            voices: [Voice::default(); MAX_CABINETS],
            targets: Routes::default(),
            write: 0,
            filled: 0,
            alpha_low: 1. - (-std::f32::consts::TAU * 120. / rate).exp(),
            alpha_upper: 1. - (-std::f32::consts::TAU * 1600. / rate).exp(),
            peaks: [0.; 4],
        })
    }
    /// Plate radiation uses the same bounded propagation mixer without PA cabinet EQ.
    pub fn uncolored(rate: u32) -> Result<Self, String> {
        // The plate already owns its air response in PlateRoom.
        Self::prepare(rate, false)
    }
    /// Invalidate history by sample count, never clear large buffers in callback.
    pub fn reset(&mut self) {
        self.write = 0;
        self.filled = 0;
        self.low = [0.; 4];
        self.upper = [0.; 4];
        self.peaks = [0.; 4];
        for bank in &mut self.filters {
            for f in bank {
                f.z = [0.; 2];
            }
        }
        self.voices = [Voice::default(); MAX_CABINETS];
        self.air.fill(air::Filter::default());
    }
    pub fn set_routes(&mut self, routes: Routes) {
        if routes.count < self.targets.count {
            self.air[routes.count.min(MAX_CABINETS)..self.targets.count.min(MAX_CABINETS)]
                .fill(air::Filter::default());
        }
        self.targets = routes;
    }
    pub fn begin_block(&mut self) {
        self.peaks = [0.; 4];
    }
    pub fn peaks(&self) -> [f32; 4] {
        self.peaks
    }
    pub fn frame(&mut self, input: [f32; 4]) -> [f32; 2] {
        for bus in 0..4 {
            let mut shaped = clean(input[bus]);
            if self.equalize {
                for f in &mut self.filters[bus] {
                    shaped = f.process(shaped);
                }
            }
            self.low[bus] = clean(self.low[bus] + self.alpha_low * (shaped - self.low[bus]));
            self.upper[bus] =
                clean(self.upper[bus] + self.alpha_upper * (shaped - self.upper[bus]));
            self.peaks[bus] = self.peaks[bus].max(shaped.abs());
            self.history[bus * HISTORY + self.write] = [
                self.low[bus],
                self.upper[bus] - self.low[bus],
                shaped - self.upper[bus],
            ];
        }
        let mut out = [0.; 2];
        for i in 0..self.targets.count.min(MAX_CABINETS) {
            let target = self.targets.voices[i];
            let v = &mut self.voices[i];
            if self.filled == 0 || v.bus != target.bus {
                self.air[i] = air::Filter::default();
                *v = Voice {
                    bus: target.bus,
                    delay: target.delay,
                    previous_delay: target.delay,
                    delay_fade: 1.,
                    ..Voice::default()
                };
            }
            if v.delay_fade >= 1. && (target.delay - v.delay).abs() * self.rate >= 1. {
                v.previous_delay = v.delay;
                v.delay = target.delay;
                v.delay_fade = 0.;
            }
            v.left = clean(v.left + (target.left - v.left) * 0.002);
            v.right = clean(v.right + (target.right - v.right) * 0.002);
            for band in 0..3 {
                v.bands[band] = clean(v.bands[band] + (target.bands[band] - v.bands[band]) * 0.002);
            }
            let read = |seconds: f32| {
                if !seconds.is_finite() || seconds < 0. || v.bus >= 4 { return 0.; }
                // Beyond the ring's time horizon use its oldest interpolable
                // sample. Continue actual distance loss without another mute
                // boundary or any allocation on the device thread.
                let delay = (seconds * self.rate).min((HISTORY - 2) as f32);
                let whole = delay as usize;
                if whole > self.filled {
                    return 0.;
                }
                // The first delayed sample is already present. Only its
                // older interpolation neighbour can predate the last reset.
                let fraction = delay - whole as f32;
                let older_weight = if whole < self.filled { fraction } else { 0. };
                let a = (self.write + HISTORY - whole) % HISTORY;
                let b = (a + HISTORY - 1) % HISTORY;
                (0..3)
                    .map(|band| {
                        (self.history[v.bus * HISTORY + a][band] * (1. - fraction)
                            + self.history[v.bus * HISTORY + b][band] * older_weight)
                            * v.bands[band]
                    })
                    .sum::<f32>()
            };
            let mut flight = v.delay;
            let mut sample = read(v.delay);
            if v.delay_fade < 1. {
                let old = read(v.previous_delay);
                sample = old + (sample - old) * v.delay_fade;
                flight = v.previous_delay + (v.delay - v.previous_delay) * v.delay_fade;
                v.delay_fade = (v.delay_fade + 1. / (0.02 * self.rate)).min(1.);
            }
            if let Some(bank) = &self.air_bank {
                // Use the unsaturated flight time. A clipped history read must
                // never stop the spectral loss or turn a far path bright.
                sample = self.air[i].apply(bank, 343.0 * flight, sample);
            }
            out[0] += sample * v.left;
            out[1] += sample * v.right;
        }
        self.write = (self.write + 1) % HISTORY;
        self.filled = (self.filled + 1).min(HISTORY);
        out.map(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cabinet() -> Cabinet {
        Cabinet {
            id: 1,
            bus: 0,
            position: [0.; 3],
            forward: [0., 0., 1.],
            up: [0., 1., 0.],
            horizontal: [90.; 3],
            vertical: [30.; 3],
            off_axis_pressure: [0.; 3],
            band_gain: [1.; 3],
            gain: 1.,
        }
    }
    #[test]
    fn off_axis_spill_preserves_coverage_and_rolls_off_treble_first() {
        let mut c = cabinet();
        c.off_axis_pressure = [0.38, 0.17, 0.065];
        c.validate().unwrap();
        for i in 0..3 {
            assert_eq!(c.polar([0., 0., 1.], i), 1.);
            assert!((c.polar([1., 0., 1.], i) - 0.5).abs() < 1e-6);
            let above = c.polar([0., 1., 0.], i);
            let rear = c.polar([0., 0., -1.], i);
            assert!(rear > 0. && rear < above);
            assert!((above - c.off_axis_pressure[i]).abs() < 1e-6);
        }
        c.off_axis_pressure[2] = 0.5;
        assert!(c.validate().is_err());
    }
    #[test]
    fn cabinet_polar_and_distance_follow_authored_axes() {
        let c = cabinet();
        c.validate().unwrap();
        assert!((c.polar([0., 0., 10.], 1) - 1.).abs() < 1e-6);
        assert!((c.polar([10., 0., 10.], 1) - 0.5).abs() < 1e-6);
        let route = c.route([0., 0., 8.], [1., 0., 0.], [1.;3]);
        assert!((route.bands[1] - 0.5).abs() < 1e-6);
        assert_eq!(c.route([0., 0., 8.], [1., 0., 0.], [0.;3]).bands, [0.; 3]);
    }
    #[test]
    fn theatre_camera_pan_reverses_ears_without_changing_distance_or_spectrum() {
        let c=cabinet();let position=[4.,0.,10.];
        let facing=c.route(position,[1.,0.,0.],[1.;3]);
        let reverse=c.route(position,[-1.,0.,0.],[1.;3]);
        assert!(facing.left>facing.right);
        assert_eq!(facing.left,reverse.right);assert_eq!(facing.right,reverse.left);
        assert_eq!(facing.bands,reverse.bands);assert_eq!(facing.delay,reverse.delay);
        let outside=c.route([0.,0.,1000.],[1.,0.,0.],[1.;3]);
        assert_eq!(outside.bands,[0.004;3]);
    }
    #[test]
    fn listener_transmission_survives_obstruction_and_reaches_audio_once() {
        use crate::audio::{acoustic::{Listener, Source, State}, geometry::{Geometry, Snapshot}};
        let room = Snapshot::parse(&serde_json::json!({
            "revision":1, "origin":[0,0,0], "triangles":[],
            "solids":[{"min":[-1.,-2.,3.9],"max":[1.,2.,4.1]},
                      {"min":[-10.,-3.,-2.],"max":[-9.9,3.,10.]},
                      {"min":[9.9,-3.,-2.],"max":[10.,3.,10.]}]
        })).unwrap();
        let c = cabinet();
        let listener = Listener {position:[0.,0.,8.],forward:[0.,0.,-1.],up:[0.,1.,0.]};
        assert!(!room.visible(listener.position, c.position, 64.));
        // Same ID and position on purpose. PA observations must never consume
        // ChucK slots, and both estimates should agree down to f32 rounding.
        let source = Source {id:c.id, position:c.position, channel:0};
        let mut state = State::default();
        for _ in 0..7 {
            state.advance_with_cabinets(&room, listener, &[source], std::slice::from_ref(&c),
                0., 1., 20).unwrap();
            if !state.batch_active() { break; }
        }
        assert!(!state.batch_active());
        let level = state.responses[&c.id].pre_falloff as f32;
        assert!(level > 0. && level < 1.);
        assert_eq!(state.rig[0].pre_falloff[1], level);
        let routes = settled_routes(&room, listener, std::slice::from_ref(&c), false);
        let voice = routes.voices[0];
        assert_eq!(voice.bands, state.rig[0].pre_falloff.map(|p| 0.5*p));
        assert_eq!(voice.delay, (8. / 343.) as f32);
        assert_eq!(voice.left, voice.right);
        let mic = settled_routes(&room, listener, std::slice::from_ref(&c), true);
        assert_eq!(mic.voices[0].bands, voice.bands);
        assert_eq!(c.microphone(listener.position,[0.,0.,1.],[level;3]).bands,[0.;3]);
        // No secondary echo mixer here. The cabinet signal itself must arrive.
        let mut mixer = Mixer::new(48000).unwrap();
        mixer.set_routes(routes);
        let mut energy = 0.;
        for n in 0..4096 {
            let y = mixer.frame([if n == 0 { 1. } else { 0. }, 0., 0., 0.]);
            energy += y[0] * y[0];
        }
        assert!(energy.is_finite() && energy > 0.);
    }

    #[test]
    fn full_rig_reuses_one_listener_batch_without_stealing_ambient_channels() {
        use crate::audio::{acoustic::{Listener, Source, State, RAYS}, geometry::{Geometry, Hit}};
        use std::cell::Cell;
        // Controlled room. The direct line is always blocked. Only the
        // visibility of the source from the bounce points changes.
        struct Room { launches: Cell<usize>, connected: bool }
        impl Geometry for Room {
            fn revision(&self) -> u64 { 1 }
            fn trace(&self, origin:V, dir:V, limit:f64) -> Option<Hit> {
                if limit == 64. && origin == [0.;3] {
                    self.launches.set(self.launches.get()+1);
                }
                Some(Hit {position:crate::audio::add(origin,dir),normal:crate::audio::mul(dir,-1.),distance:1.})
            }
            fn visible(&self, start:V, _:V, _:f64) -> bool { self.connected && length(start)>0.5 }
            fn wall_distance(&self, _:V, _:V, _:f64) -> f64 { 0. }
        }
        let listener = Listener {position:[0.;3],forward:[0.,0.,1.],up:[0.,1.,0.]};
        let sources:Vec<_> = (0..17).map(|channel| Source {
            id:channel as u64+1,channel, position:[0.,0.,10.]
        }).collect();
        let mut cabinets:Vec<_> = (0..24).map(|i| Cabinet {
            id:i+1, bus:i as usize%4, position:[i as f64*0.1,0.,10.], ..cabinet()
        }).collect();
        let mut gains = Vec::new();
        for connected in [false,true] {
            let room = Room {launches: Cell::new(0), connected};
            let mut state = State::default();
            for _ in 0..7 {
                state.advance_with_cabinets(&room,listener,&sources,&cabinets,0.,1.,RAYS).unwrap();
            }
            assert_eq!(room.launches.get(),RAYS);
            assert_eq!(state.responses.len(),17);
            assert_eq!(state.rig.len(),24);
            assert!(state.rig.iter().all(|c| c.pre_falloff[1] == state.responses[&1].pre_falloff as f32));
            gains.push(state.rig[0].pre_falloff[1]);
            cabinets.swap(0,1);
            state.advance_with_cabinets(&room,listener,&[],&cabinets,0.01,1.,2).unwrap();
            assert!(state.rig[0].matches(&cabinets[0]));
            assert!(state.responses.is_empty());
            state.advance_with_cabinets(&room,listener,&[],&[],0.02,1.,2).unwrap();
            assert!(state.rig.is_empty());
        }
        // Three of the six bounces return near the origin. With the
        // initial centre observation that gives 3 open and 4 blocked checks.
        assert_eq!(gains[0], 0.004);
        assert!((gains[1] - (3. + 4. * gains[0]) / 7.).abs() < 1e-6);
    }

    #[test]
    fn sealed_wall_has_no_outdoor_floor_and_a_real_opening_carries_sound() {
        use crate::audio::{acoustic::Listener, geometry::Snapshot};
        // Clear sky in all but a handful of directions. Neither the centre
        // line nor the six offset probes point through the off-axis doorway.
        let c = cabinet();
        let ear = Listener {position:[0.,0.,8.],forward:[0.,0.,-1.],up:[0.,1.,0.]};
        let gain = |close:bool, material:&str, thickness:f64| {
            let mut solids = vec![];
            for (left,right) in [(-8., 1.),(3.,8.),(1.,3.)] {
                if !close && left == 1. { continue; }
                solids.push(serde_json::json!({"min":[left,-4.,4.-thickness/2.],
                    "max":[right,4.,4.+thickness/2.],"material":material}));
            }
            let room=Snapshot::parse(&serde_json::json!({
                "revision":1,"origin":[0,0,0],"triangles":[], "solids":solids,
                "acoustic_openings":[[2.,0.,4.]]
            })).unwrap();
            settled_routes(&room, ear, std::slice::from_ref(&c), false).voices[0].bands
        };
        let shut = gain(true,"stone",0.55);
        let open = gain(false,"stone",0.55);
        assert!(shut[0] < 0.02 && shut[0] > shut[1] && shut[1] > shut[2], "{shut:?}");
        assert!(open[1] > shut[1]*10., "open {open:?}, sealed {shut:?}");
        assert!(gain(true,"wood",0.55)[1] > shut[1]);
        assert!(gain(true,"stone",0.1)[1] > shut[1]);
    }

    #[test]
    fn offsets_and_bounces_cannot_step_through_a_thin_face() {
        use crate::audio::{acoustic::Listener, geometry::Snapshot};
        let c = cabinet();
        let ear = Listener {position:[0.,0.,8.],forward:[0.,0.,-1.],up:[0.,1.,0.]};
        // The forward probe would sit behind this wall. A connection
        // starting exactly on the hit could also miss the wall itself.
        let scene = Snapshot::parse(&serde_json::json!({
            "revision":1, "origin":[0,0,0], "solids":[],
            "triangles":[[[-100.,-100.,7.9],[100.,-100.,7.9],[100.,100.,7.9]],
                         [[-100.,-100.,7.9],[-100.,100.,7.9],[100.,100.,7.9]]],
            "triangle_materials":["stone","stone"]
        })).unwrap();
        let bands = settled_routes(&scene, ear, &[c], false).voices[0].bands;
        assert!((bands[1] - 0.001).abs() < 1e-6, "{bands:?}");
    }

    #[test]
    fn far_cabinets_keep_falloff_and_pcm_beyond_the_previous_boundaries() {
        let c=cabinet();
        for metres in [179.,180.,181.,512.,700.,1000.,2000.] {
            let v=c.route([0.,0.,metres],[1.,0.,0.],[1.;3]);
            assert_eq!(v.bands,[4./metres as f32;3]);
            assert_eq!(v.delay,(metres/343.) as f32);
        }
        // At the highest supported rate a kilometre exceeds the delay
        // ring. It must remain audible without wrapping to a recent sample.
        let mut mixer=Mixer::uncolored(192000).unwrap();
        let mut routes=Routes::default();
        routes.count=1;
        routes.voices[0]=c.route([0.,0.,1000.],[1.,0.,0.],[1.;3]);
        mixer.set_routes(routes);
        for i in 0..HISTORY-2 {
            let out=mixer.frame([if i==0 {1.} else {0.},0.,0.,0.]);
            assert_eq!(out,[0.;2]);
        }
        assert!(mixer.frame([0.;4])[0]>0.);
    }

    #[test]
    fn four_buses_do_not_feed_another_cabinet_group() {
        let mut m = Mixer::new(8000).unwrap();
        let mut r = Routes::default();
        r.count = 1;
        r.voices[0] = Voice {
            bus: 3,
            left: 1.,
            right: 0.,
            bands: [1.; 3],
            ..Voice::default()
        };
        m.set_routes(r);
        for _ in 0..200 {
            assert_eq!(m.frame([1., 0., 0., 0.]), [0.; 2]);
        }
        assert!(m.peaks()[0] > 0.);
        assert_eq!(m.peaks()[3], 0.);
        let mut energy = 0.;
        for _ in 0..200 {
            energy += m.frame([0., 0., 0., 1.])[0].abs();
        }
        assert!(energy > 0.01);
    }
    #[test]
    fn reset_suppresses_old_propagation_history() {
        let mut m = Mixer::new(8000).unwrap();
        let mut r = Routes::default();
        r.count = 1;
        r.voices[0] = Voice {
            bus: 0,
            left: 1.,
            right: 1.,
            bands: [1.; 3],
            delay: 0.01,
            ..Voice::default()
        };
        m.set_routes(r);
        for _ in 0..100 {
            m.frame([1., 0., 0., 0.]);
        }
        m.reset();
        for _ in 0..200 {
            assert_eq!(m.frame([0.; 4]), [0.; 2]);
        }
    }
}

#[cfg(test)]
pub(crate) fn settled_routes<G: super::geometry::Geometry>(
    geometry: &G,
    listener: super::acoustic::Listener,
    cabinets: &[Cabinet],
    microphone: bool,
) -> Routes {
    let mut state = super::acoustic::State::default();
    for _ in 0..7 {
        state.advance_with_cabinets(geometry, listener, &[], cabinets, 0., 1., super::acoustic::RAYS).unwrap();
        if !state.batch_active() { break; }
    }
    assert!(!state.batch_active() && state.version > 0);
    let right = cross(listener.forward, listener.up);
    let mut routes = Routes::default();
    for (c, r) in cabinets.iter().zip(&state.rig) {
        assert!(r.matches(c));
        routes.voices[routes.count] = if microphone {
            c.microphone(listener.position, listener.forward, r.pre_falloff)
        } else {
            c.route(listener.position, right, r.pre_falloff)
        };
        routes.count += 1;
    }
    assert_eq!(routes.count, cabinets.len());
    routes
}
