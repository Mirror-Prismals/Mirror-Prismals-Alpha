#![allow(non_upper_case_globals)]
pub const LegacyEngine: usize = 0;
pub const Bypass: usize = 1;
pub const SevenEngine: usize = 2;
pub const Engine: usize = 3;
pub const QSpace: usize = 10;
pub const QDecay: usize = 11;
pub const QFlux: usize = 12;
pub const QDamping: usize = 13;
pub const QWet: usize = 14;
pub const QLevel: usize = 15;
pub const CSize: usize = 30;
pub const CDecay: usize = 31;
pub const CDamping: usize = 32;
pub const CMotion: usize = 33;
pub const CDrive: usize = 34;
pub const CCharacter: usize = 35;
pub const CWet: usize = 36;
pub const CLevel: usize = 37;
pub const CCnot: usize = 38;
pub const TSize: usize = 60;
pub const TDecay: usize = 61;
pub const THeat: usize = 62;
pub const TCooling: usize = 63;
pub const TMotion: usize = 64;
pub const TColor: usize = 65;
pub const TWet: usize = 66;
pub const TOutput: usize = 67;
pub const TSpeed: usize = 68;
pub const TMomentum: usize = 69;
pub const TTension: usize = 70;
pub const TCuriosity: usize = 71;
pub const TDamping: usize = 72;
pub const TWidth: usize = 73;
pub const TPredelay: usize = 74;
pub const TInput: usize = 75;
pub const TMode: usize = 76;
pub const THold: usize = 77;
pub const ClearTail: usize = 90;
pub const NewPattern: usize = 91;
pub const DumpHeat: usize = 92;
pub const TestBurst: usize = 93;
pub const QPattern: usize = 94;
pub const TPattern: usize = 95;
pub const SpringDwell: usize = 100;
pub const SpringTone: usize = 101;
pub const SpringDecay: usize = 102;
pub const SpringPredelay: usize = 103;
pub const SpringMix: usize = 104;
pub const SpringOutput: usize = 105;
pub const PlateRT60: usize = 110;
pub const PlateMix: usize = 111;
pub const ReverbFeedback: usize = 120;
pub const ReverbMix: usize = 121;
pub const ShimmerSize: usize = 130;
pub const ShimmerDecay: usize = 131;
pub const ShimmerPitch: usize = 132;
pub const ShimmerMix: usize = 133;
pub const ShimmerTone: usize = 134;
pub const ShimmerOutput: usize = 135;
pub const BranchEnabled0: usize = 140;
pub const BranchEnabled1: usize = 141;
pub const BranchEnabled2: usize = 142;
pub const BranchEnabled3: usize = 143;
pub const BranchEnabled4: usize = 144;
pub const BranchEnabled5: usize = 145;
pub const BranchEnabled6: usize = 146;
pub const LegacyOrderSlot0: usize = 150;
pub const LegacyOrderSlot1: usize = 151;
pub const LegacyOrderSlot2: usize = 152;
pub const LegacyOrderSlot3: usize = 153;
pub const LegacyOrderSlot4: usize = 154;
pub const LegacyOrderSlot5: usize = 155;
pub const LegacyOrderSlot6: usize = 156;
pub const ParallelMode: usize = 158;
pub const OrderSlot0: usize = 160;
pub const OrderSlot1: usize = 161;
pub const OrderSlot2: usize = 162;
pub const ParamCapacity: usize = 192;
pub type Values = [f64; ParamCapacity];
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Linear,
    Log,
    Choice,
    Boolean,
    Action,
    Metadata,
}
#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    pub id: usize,
    pub name: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub lo: f64,
    pub hi: f64,
    pub initial: f64,
    pub scale: Scale,
}
impl ParamDef {
    pub fn plain(self, v: f64) -> f64 {
        let v = if v.is_finite() { v.clamp(0., 1.) } else { 0. };
        if self.scale == Scale::Log {
            return self.lo * (self.hi / self.lo).powf(v);
        }
        let p = self.lo + (self.hi - self.lo) * v;
        match self.scale {
            Scale::Choice | Scale::Boolean | Scale::Action | Scale::Metadata => p.round(),
            _ => p,
        }
    }
    pub fn normalized(self, p: f64) -> f64 {
        let p = p.clamp(self.lo, self.hi);
        if self.scale == Scale::Log {
            (p / self.lo).ln() / (self.hi / self.lo).ln()
        } else {
            (p - self.lo) / (self.hi - self.lo)
        }
    }
}
pub const DEFINITIONS: &[ParamDef] = &[
    ParamDef {
        id: LegacyEngine,
        name: "Legacy Q/R/T selection",
        label: "LEGACY ENGINE",
        unit: "",
        lo: 0.0,
        hi: 2.0,
        initial: 0.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: SevenEngine,
        name: "Previous seven-engine selection",
        label: "PREVIOUS ENGINE",
        unit: "",
        lo: 0.0,
        hi: 6.0,
        initial: 0.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: Engine,
        name: "Engine",
        label: "ENGINE",
        unit: "",
        lo: 0.0,
        hi: 2.0,
        initial: 0.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: Bypass,
        name: "Bypass",
        label: "BYPASS",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: QSpace,
        name: "Q: Space",
        label: "SPACE",
        unit: "%",
        lo: 0.65,
        hi: 1.8,
        initial: 1.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: QDecay,
        name: "Q: Decay",
        label: "DECAY",
        unit: "s",
        lo: 0.5,
        hi: 12.0,
        initial: 3.6,
        scale: Scale::Log,
    },
    ParamDef {
        id: QFlux,
        name: "Q: Interference",
        label: "INTERFERENCE",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.38,
        scale: Scale::Linear,
    },
    ParamDef {
        id: QDamping,
        name: "Q: Damping",
        label: "DAMPING",
        unit: "Hz",
        lo: 1000.0,
        hi: 18000.0,
        initial: 6500.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: QWet,
        name: "Q: Wet",
        label: "WET",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.75,
        scale: Scale::Linear,
    },
    ParamDef {
        id: QLevel,
        name: "Q: Output",
        label: "OUTPUT",
        unit: "%",
        lo: 0.0,
        hi: 0.8,
        initial: 0.4,
        scale: Scale::Linear,
    },
    ParamDef {
        id: CSize,
        name: "R: Size",
        label: "SIZE",
        unit: "%",
        lo: 0.35,
        hi: 2.0,
        initial: 1.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: CDecay,
        name: "R: Decay",
        label: "DECAY",
        unit: "s",
        lo: 0.3,
        hi: 12.0,
        initial: 3.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: CDamping,
        name: "R: Damping",
        label: "DAMPING",
        unit: "Hz",
        lo: 800.0,
        hi: 16000.0,
        initial: 6500.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: CMotion,
        name: "R: Motion",
        label: "MOTION",
        unit: "Hz",
        lo: 0.02,
        hi: 30.0,
        initial: 0.7,
        scale: Scale::Log,
    },
    ParamDef {
        id: CDrive,
        name: "R: Drive",
        label: "DRIVE",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.4,
        scale: Scale::Linear,
    },
    ParamDef {
        id: CCharacter,
        name: "R: Character",
        label: "CHARACTER",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.35,
        scale: Scale::Linear,
    },
    ParamDef {
        id: CWet,
        name: "R: Wet",
        label: "WET",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.5,
        scale: Scale::Linear,
    },
    ParamDef {
        id: CLevel,
        name: "R: Output",
        label: "OUTPUT",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.45,
        scale: Scale::Linear,
    },
    ParamDef {
        id: CCnot,
        name: "R: CNOT",
        label: "CNOT",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 1.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: TSize,
        name: "T: Size",
        label: "SIZE",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.48,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TDecay,
        name: "T: Decay",
        label: "DECAY",
        unit: "s",
        lo: 0.25,
        hi: 24.0,
        initial: 5.5,
        scale: Scale::Log,
    },
    ParamDef {
        id: THeat,
        name: "T: Heat",
        label: "HEAT",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.65,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TCooling,
        name: "T: Cooling",
        label: "COOLING",
        unit: "s",
        lo: 0.15,
        hi: 20.0,
        initial: 3.0,
        scale: Scale::Log,
    },
    ParamDef {
        id: TMotion,
        name: "T: Motion depth",
        label: "MOTION DEPTH",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.6,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TColor,
        name: "T: Color",
        label: "COLOR",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.35,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TWet,
        name: "T: Wet",
        label: "WET",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.42,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TOutput,
        name: "T: Output",
        label: "OUTPUT",
        unit: "dB",
        lo: -36.0,
        hi: 0.0,
        initial: -9.0,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TSpeed,
        name: "T: Motion speed",
        label: "SPEED",
        unit: "x",
        lo: 0.0,
        hi: 1.0,
        initial: 0.5,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TMomentum,
        name: "T: Momentum",
        label: "MOMENTUM",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.7,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TTension,
        name: "T: Tension",
        label: "TENSION",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.42,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TCuriosity,
        name: "T: Curiosity",
        label: "CURIOSITY",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.35,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TDamping,
        name: "T: Damping",
        label: "DAMPING",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.45,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TWidth,
        name: "T: Stereo",
        label: "STEREO",
        unit: "%",
        lo: 0.0,
        hi: 1.0,
        initial: 0.9,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TPredelay,
        name: "T: Predelay",
        label: "PREDELAY",
        unit: "ms",
        lo: 0.0,
        hi: 180.0,
        initial: 18.0,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TInput,
        name: "T: Input",
        label: "INPUT",
        unit: "dB",
        lo: -24.0,
        hi: 12.0,
        initial: 0.0,
        scale: Scale::Linear,
    },
    ParamDef {
        id: TMode,
        name: "T: Color mode",
        label: "MODE",
        unit: "",
        lo: 0.0,
        hi: 3.0,
        initial: 0.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: THold,
        name: "T: Hold routing",
        label: "HOLD ROUTING",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: ClearTail,
        name: "Clear tail",
        label: "CLEAR TAIL",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Action,
    },
    ParamDef {
        id: NewPattern,
        name: "New pattern",
        label: "NEW PATTERN",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Action,
    },
    ParamDef {
        id: DumpHeat,
        name: "T: Dump heat",
        label: "DUMP HEAT",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Action,
    },
    ParamDef {
        id: TestBurst,
        name: "Test burst",
        label: "TEST BURST",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 0.0,
        scale: Scale::Action,
    },
    ParamDef {
        id: QPattern,
        name: "Q pattern seed",
        label: "",
        unit: "",
        lo: 0.0,
        hi: 4294967295.,
        initial: 731.0,
        scale: Scale::Metadata,
    },
    ParamDef {
        id: TPattern,
        name: "T pattern seed",
        label: "",
        unit: "",
        lo: 0.0,
        hi: 4294967295.,
        initial: 1.0,
        scale: Scale::Metadata,
    },
    ParamDef {
        id: BranchEnabled0,
        name: "Q: Enabled",
        label: "Q ENABLED",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 1.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: BranchEnabled1,
        name: "R: Enabled",
        label: "R ENABLED",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 1.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: BranchEnabled2,
        name: "T: Enabled",
        label: "T ENABLED",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 1.0,
        scale: Scale::Boolean,
    },
    ParamDef {
        id: OrderSlot0,
        name: "Engine position 1",
        label: "POSITION 1",
        unit: "",
        lo: 0.0,
        hi: 2.0,
        initial: 0.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: OrderSlot1,
        name: "Engine position 2",
        label: "POSITION 2",
        unit: "",
        lo: 0.0,
        hi: 2.0,
        initial: 1.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: OrderSlot2,
        name: "Engine position 3",
        label: "POSITION 3",
        unit: "",
        lo: 0.0,
        hi: 2.0,
        initial: 2.0,
        scale: Scale::Choice,
    },
    ParamDef {
        id: ParallelMode,
        name: "Independent stage bypass mode",
        label: "",
        unit: "",
        lo: 0.0,
        hi: 1.0,
        initial: 1.0,
        scale: Scale::Metadata,
    },
];
// Original numeric IDs are sparse. Resolve them directly on the audio thread,
// including sample-accurate automation, without scanning the whole registry.
const DEFINITION_INDICES: [usize; ParamCapacity] = {
    let mut indices = [usize::MAX; ParamCapacity];
    let mut i = 0;
    while i < DEFINITIONS.len() {
        let id = DEFINITIONS[i].id;
        if id < ParamCapacity && indices[id] == usize::MAX {
            indices[id] = i;
        }
        i += 1;
    }
    indices
};
pub fn definition(id: usize) -> Option<&'static ParamDef> {
    DEFINITION_INDICES.get(id).and_then(|&i| DEFINITIONS.get(i))
}
pub fn plain(v: &Values, id: usize) -> f64 {
    definition(id).map_or(0., |d| d.plain(v[id]))
}
pub fn original_values() -> Values {
    let mut v = [0.; ParamCapacity];
    for d in DEFINITIONS {
        v[d.id] = d.normalized(d.initial)
    }
    v
}
pub fn default_values() -> Values {
    let mut v = original_values();
    v[Engine] = definition(Engine).unwrap().normalized(0.0);
    v[QSpace] = definition(QSpace).unwrap().normalized(0.65);
    v[QDecay] = definition(QDecay).unwrap().normalized(12.0);
    v[QFlux] = definition(QFlux).unwrap().normalized(0.0);
    v[QDamping] = definition(QDamping).unwrap().normalized(18000.0);
    v[QWet] = definition(QWet).unwrap().normalized(0.52);
    v[QLevel] = definition(QLevel).unwrap().normalized(0.8);
    v[CSize] = definition(CSize).unwrap().normalized(0.57);
    v[CDecay] = definition(CDecay).unwrap().normalized(12.0);
    v[CDamping] = definition(CDamping).unwrap().normalized(16000.0);
    v[CMotion] = definition(CMotion).unwrap().normalized(0.02);
    v[CDrive] = definition(CDrive).unwrap().normalized(0.0);
    v[CCharacter] = definition(CCharacter).unwrap().normalized(0.0);
    v[CWet] = definition(CWet).unwrap().normalized(0.4);
    v[CLevel] = definition(CLevel).unwrap().normalized(1.0);
    v[CCnot] = definition(CCnot).unwrap().normalized(1.0);
    v[TSize] = definition(TSize).unwrap().normalized(1.0);
    v[TDecay] = definition(TDecay).unwrap().normalized(24.0);
    v[THeat] = definition(THeat).unwrap().normalized(0.0);
    v[TCooling] = definition(TCooling).unwrap().normalized(0.15);
    v[TMotion] = definition(TMotion).unwrap().normalized(1.0);
    v[TColor] = definition(TColor).unwrap().normalized(1.0);
    v[TWet] = definition(TWet).unwrap().normalized(0.42);
    v[TOutput] = definition(TOutput).unwrap().normalized(0.0);
    v[TMode] = definition(TMode).unwrap().normalized(2.0);
    v[THold] = definition(THold).unwrap().normalized(0.0);
    for e in 0..3 {
        v[BranchEnabled0 + e] = 1.;
        v[OrderSlot0 + e] = e as f64 / 2.;
    }
    v
}
pub fn valid_values(v: &Values) -> bool {
    if DEFINITIONS
        .iter()
        .any(|p| !v[p.id].is_finite() || !(0.0..=1.0).contains(&v[p.id]))
    {
        return false;
    }
    let mut used = [false; 3];
    for i in 0..3 {
        let e = plain(v, OrderSlot0 + i) as usize;
        if e >= 3 || used[e] {
            return false;
        }
        used[e] = true;
    }
    true
}
/// Original version-4 binary state, little endian and keyed by stable parameter ID.
pub fn encode_state(v: &Values) -> Vec<u8> {
    let mut b = Vec::with_capacity(12 + DEFINITIONS.len() * 12);
    for x in [0x53545244u32, 4, DEFINITIONS.len() as u32] {
        b.extend(x.to_le_bytes())
    }
    for d in DEFINITIONS {
        b.extend((d.id as u32).to_le_bytes());
        b.extend(
            (if d.scale == Scale::Action {
                0.
            } else {
                v[d.id]
            })
            .to_le_bytes(),
        )
    }
    b
}
/// Imports versions 1–4, including seven-engine session migration.
pub fn decode_state(b: &[u8]) -> Result<Values, &'static str> {
    if b.len() < 12 {
        return Err("truncated state");
    }
    let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let magic = u(0);
    let version = u(4);
    let count = u(8) as usize;
    if magic != 0x53545244 || !(1..=4).contains(&version) || count > ParamCapacity {
        return Err("unsupported state");
    }
    if b.len() < 12 + count * 12 {
        return Err("truncated state");
    }
    let mut temp = original_values();
    let mut previous = temp;
    for i in 0..7 {
        previous[BranchEnabled0 + i] = 1.;
        previous[LegacyOrderSlot0 + i] = i as f64 / 6.;
    }
    previous[SevenEngine] = 0.;
    for i in 0..count {
        let at = 12 + i * 12;
        let id = u(at) as usize;
        let value = f64::from_le_bytes(b[at + 4..at + 12].try_into().unwrap());
        if !value.is_finite() {
            return Err("nonfinite state");
        };
        let value = value.clamp(0., 1.);
        if version < 4 && id < ParamCapacity {
            previous[id] = value
        }
        if let Some(d) = definition(id) {
            if version < 4 && id == Engine {
                continue;
            }
            temp[id] = if d.scale == Scale::Action { 0. } else { value };
        }
    }
    if version < 4 {
        let old_selected = if version == 1 {
            (previous[LegacyEngine] * 2.).round() as usize
        } else {
            (previous[SevenEngine] * 6.).round() as usize
        };
        let mut order = [0, 1, 2];
        if version == 3 {
            let mut seen = [false; 7];
            let mut retained = 0;
            for slot in 0..7 {
                let e = (previous[LegacyOrderSlot0 + slot] * 6.).round() as usize;
                if e >= 7 || seen[e] {
                    return Err("invalid legacy order");
                }
                seen[e] = true;
                if e < 3 {
                    order[retained] = e;
                    retained += 1;
                }
            }
        }
        for slot in 0..3 {
            temp[OrderSlot0 + slot] = order[slot] as f64 / 2.;
        }
        let selected = if old_selected < 3 {
            old_selected
        } else {
            order[0]
        };
        temp[Engine] = selected as f64 / 2.;
        temp[LegacyEngine] = selected as f64 / 2.;
        temp[SevenEngine] = old_selected as f64 / 6.;
        if version < 3 {
            for e in 0..3 {
                temp[BranchEnabled0 + e] = if e == old_selected { 1. } else { 0. };
            }
            temp[ParallelMode] = 0.;
        } else {
            for e in 0..3 {
                temp[BranchEnabled0 + e] = if previous[BranchEnabled0 + e] > 0.5 {
                    1.
                } else {
                    0.
                };
            }
        }
    }
    if !valid_values(&temp) {
        return Err("invalid parameter state");
    }
    Ok(temp)
}
