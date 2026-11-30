//! A modular patch owns independent instances of the original instruments.
//! Modulators read on the 64-frame control clock. For continuous modulation,
//! Kick builds a hit from the latest body settings on each strike. Snowflake
//! samples its projection, rotation and softening cables once per original
//! 45 ms wavetable crossfade (rounded up to whole control quanta).
//! All construction, configuration, rendering and inspection belong on the DSP worker.
mod factory;
mod render;
pub use factory::factory_graphs;
pub use render::GraphRenderer;

use crate::engines::{Engine, Patch, Spec, ENGINE_COUNT, SPECS};
use serde::{Deserialize, Serialize};
pub const MAX_SLOTS: usize = 8;
pub const QUANTUM: usize = 64;
const fn one() -> f64 {
    1.
}
const fn yes() -> bool {
    true
}
const fn version() -> u32 {
    1
}
const fn one_layer() -> usize {
    1
}
fn seed() -> [u32; 4] {
    Patch::new(Engine::Memory).seed
}
fn rhythm() -> [u8; 16] {
    [2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: usize,
    pub engine: usize,
    #[serde(default)]
    pub params: Vec<f64>,
    #[serde(default = "seed")]
    pub seed: [u32; 4],
    #[serde(default = "rhythm")]
    pub rhythm: [u8; 16],
    #[serde(default = "one")]
    pub gain: f64,
    #[serde(default)]
    pub pan: f64,
    #[serde(default = "yes")]
    pub output: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}
impl Slot {
    pub fn new(id: usize, engine: usize) -> Self {
        Self {
            id,
            engine,
            params: specs(engine).iter().map(|p| p.default).collect(),
            seed: Patch::new(Engine::from_index(engine)).seed,
            rhythm: rhythm(),
            gain: 1.,
            pan: 0.,
            output: true,
            x: None,
            y: None,
        }
    }
    fn patch(&self) -> Patch {
        let mut p = Patch::new(Engine::from_index(self.engine));
        for (index, spec) in specs(self.engine).iter().enumerate() {
            p.values[index] = self.params.get(index).copied().unwrap_or(spec.default);
        }
        p.seed = self.seed;
        p
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteKind {
    Audio,
    Mod,
    Excite,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Signal {
    #[default]
    Mix,
    Left,
    Right,
    Envelope,
    Displacement,
    Strain,
    Heat,
    State,
    Attention,
}
impl Signal {
    pub fn available(self, engine: usize) -> bool {
        match self {
            Self::Mix | Self::Left | Self::Right | Self::Envelope => true,
            Self::Displacement | Self::Strain => engine == Engine::Memory as usize,
            Self::Heat => engine == Engine::Ember as usize,
            Self::State => engine == Engine::Garden as usize,
            Self::Attention => engine == Engine::Prism as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub from: usize,
    pub to: usize,
    pub kind: RouteKind,
    #[serde(default)]
    pub param: usize,
    #[serde(default = "one")]
    pub amount: f64,
    #[serde(default)]
    pub source: Signal,
    #[serde(default)]
    pub feedback: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    pub slot: usize,
    pub param: usize,
    #[serde(default)]
    pub min: f64,
    #[serde(default = "one")]
    pub max: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub index: usize,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub targets: Vec<Mapping>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphPatch {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default = "one_layer")]
    pub layers: usize,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub faces: Vec<Face>,
}
impl Default for GraphPatch {
    fn default() -> Self {
        Self {
            name: "Memory Material".into(),
            version: 1,
            layers: 1,
            slots: vec![Slot::new(0, 0)],
            routes: Vec::new(),
            faces: Vec::new(),
        }
    }
}
impl GraphPatch {
    pub fn from_json(text: &str) -> Result<Self, String> {
        let p: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        p.validate()?;
        Ok(p)
    }
    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|e| e.to_string())
    }
    pub fn validate(&self) -> Result<(), String> {
        self.render_order().map(|_| ())
    }
    fn render_order(&self) -> Result<Vec<usize>, String> {
        if self.version != 1 {
            return Err(format!("Unknown graph version {}", self.version));
        }
        if !(1..=4).contains(&self.layers)
            || self.slots.is_empty()
            || self.slots.len() > 2 * self.layers
        {
            return Err("Use one to four layers with a front slot in layer one.".into());
        }
        let mut engines = [None; MAX_SLOTS];
        for s in &self.slots {
            if s.id >= 2 * self.layers || engines[s.id].is_some() || s.engine >= ENGINE_COUNT {
                return Err("Invalid or duplicated slot, or unknown engine.".into());
            }
            engines[s.id] = Some(s.engine);
            if !in_range(s.gain, 0., 2.)
                || !in_range(s.pan, -1., 1.)
                || s.rhythm.iter().any(|n| *n > 2)
                || [s.x, s.y]
                    .into_iter()
                    .flatten()
                    .any(|v| !in_range(v, 0., 1.))
            {
                return Err(format!(
                    "Invalid mixer, position or rhythm in slot {}.",
                    s.id
                ));
            }
            let ps = specs(s.engine);
            if s.params.len() > ps.len()
                || s.params.iter().zip(ps).any(|(&v, p)| {
                    !in_range(v, p.lo, p.hi) || (!p.choices.is_empty() && v != v.round())
                })
            {
                return Err(format!("Invalid parameter value in slot {}.", s.id));
            }
        }
        let front = engines[0].ok_or("The front-panel slot (0) must exist.")?;
        let mut mapped = std::collections::BTreeSet::new();
        let mut seen_faces = std::collections::BTreeSet::new();
        for face in &self.faces {
            if face.index >= specs(front).len()
                || !in_range(face.value, 0., 1.)
                || !seen_faces.insert(face.index)
            {
                return Err("Invalid or duplicated front-panel control.".into());
            }
            for t in &face.targets {
                let engine = engines
                    .get(t.slot)
                    .copied()
                    .flatten()
                    .ok_or("Mapping refers to an empty slot.")?;
                if t.param >= specs(engine).len()
                    || !in_range(t.min, 0., 1.)
                    || !in_range(t.max, 0., 1.)
                    || !mapped.insert((t.slot, t.param))
                {
                    return Err("Invalid or duplicated mapping destination.".into());
                }
            }
        }
        let mut outgoing = [[false; MAX_SLOTS]; MAX_SLOTS];
        for r in &self.routes {
            let from = engines
                .get(r.from)
                .copied()
                .flatten()
                .ok_or("Cable starts at an empty slot.")?;
            let to = engines
                .get(r.to)
                .copied()
                .flatten()
                .ok_or("Cable ends at an empty slot.")?;
            if !r.source.available(from) || !in_range(r.amount, -1., 1.) {
                return Err("Unsupported source jack or cable amount.".into());
            }
            if r.kind != RouteKind::Mod
                && !matches!(r.source, Signal::Mix | Signal::Left | Signal::Right)
            {
                return Err("An audio cable requires an audio output.".into());
            }
            if r.kind == RouteKind::Mod && r.param >= specs(to).len() {
                return Err("Modulation destination is not a parameter.".into());
            }
            if r.kind == RouteKind::Excite
                && (!(to == 0 || to == Engine::Garden as usize) || r.param >= 6)
            {
                return Err(
                    "Excitation needs a Memory mass or State Garden resonator (0–5).".into(),
                );
            }
            if !r.feedback {
                outgoing[r.from][r.to] = true;
            }
        }
        // Kahn's algorithm, using slot order to resolve independent branches.
        let mut order = Vec::with_capacity(self.slots.len());
        while order.len() < self.slots.len() {
            let next = (0..MAX_SLOTS).find(|&id| {
                engines[id].is_some() && !order.contains(&id) && !outgoing.iter().any(|row| row[id])
            });
            let id = next.ok_or("A cycle requires a feedback cable (one 64-frame delay).")?;
            outgoing[id] = [false; MAX_SLOTS];
            order.push(id);
        }
        Ok(order)
    }
}
fn in_range(v: f64, lo: f64, hi: f64) -> bool {
    (lo..=hi).contains(&v)
}

const fn memory_spec(
    key: &'static str,
    label: &'static str,
    default: f64,
    lo: f64,
    hi: f64,
    log: bool,
) -> Spec {
    Spec {
        key,
        label,
        lo,
        hi,
        default,
        log,
        choices: &[],
    }
}
static MEMORY: [Spec; 8] = [
    Spec {
        key: "sustain",
        label: "Sustain",
        lo: 0.,
        hi: 1.,
        default: 1.,
        log: false,
        choices: &["Off", "On"],
    },
    memory_spec("rate", "Rate", 180., 20., 1200., true),
    memory_spec("drive", "Drive", 0.46, 0., 1., false),
    memory_spec("yield", "Yield", 0.42, 0., 1., false),
    memory_spec("coupling", "Coupling", 0.58, 0., 1., false),
    memory_spec("recovery", "Recovery", 0., 0., 1., false),
    memory_spec("loss", "Loss", 0.018, 0.004, 0.12, true),
    memory_spec("level", "Level", 0.18, 0., 0.4, false),
];
pub fn specs(engine: usize) -> &'static [Spec] {
    if engine == 0 {
        &MEMORY
    } else {
        SPECS.get(engine).copied().unwrap_or(&[])
    }
}
pub fn normalize(engine: usize, param: usize, value: f64) -> f64 {
    let Some(s) = specs(engine).get(param) else {
        return 0.;
    };
    let v = if value.is_finite() {
        value.clamp(s.lo, s.hi)
    } else {
        s.default
    };
    if s.log && s.lo > 0. {
        (v / s.lo).ln() / (s.hi / s.lo).ln()
    } else {
        (v - s.lo) / (s.hi - s.lo)
    }
}
pub fn denormalize(engine: usize, param: usize, value: f64) -> f64 {
    let Some(s) = specs(engine).get(param) else {
        return 0.;
    };
    if !value.is_finite() {
        return s.default;
    }
    let v = value.clamp(0., 1.);
    let x = if s.log && s.lo > 0. {
        s.lo * (s.hi / s.lo).powf(v)
    } else {
        s.lo + (s.hi - s.lo) * v
    };
    if s.choices.is_empty() {
        x.clamp(s.lo, s.hi)
    } else {
        x.round().clamp(s.lo, s.hi)
    }
}
