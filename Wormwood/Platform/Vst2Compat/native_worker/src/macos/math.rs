//! Scalar Darwin libm imports used by Intel audio plug-ins.

use super::guest::{GateCall, GateValue};

#[derive(Clone, Copy)]
pub(super) enum MathCall {
    PowF32,
    SinF32,
    CosF32,
    TanF32,
    LogF32,
    PowF64,
    SinF64,
    CosF64,
    FloorF64,
    AtanF64,
    Atan2F64,
    Log10F64,
    Log2F64,
    ExpF64,
    TanhF64,
    FmodF64,
}

pub(super) enum MathValue {
    Single(f32),
    Double(f64),
}

impl MathValue {
    pub(super) fn xmm_bits(self) -> u64 {
        match self {
            Self::Single(value) => u64::from(value.to_bits()),
            Self::Double(value) => value.to_bits(),
        }
    }

    pub(super) fn x87_input(self) -> [u8; 8] {
        match self {
            Self::Single(value) => f64::from(value).to_le_bytes(),
            Self::Double(value) => value.to_le_bytes(),
        }
    }
}

impl MathCall {
    pub(super) fn from_symbol(name: &str) -> Option<Self> {
        Some(match name {
            "_powf" => Self::PowF32,
            "_sinf" => Self::SinF32,
            "_cosf" => Self::CosF32,
            "_tanf" => Self::TanF32,
            "_logf" => Self::LogF32,
            "_pow" => Self::PowF64,
            "_sin" => Self::SinF64,
            "_cos" => Self::CosF64,
            "_floor" => Self::FloorF64,
            "_atan" => Self::AtanF64,
            "_atan2" => Self::Atan2F64,
            "_log10" => Self::Log10F64,
            "_log2" => Self::Log2F64,
            "_exp" => Self::ExpF64,
            "_tanh" => Self::TanhF64,
            "_fmod" => Self::FmodF64,
            _ => return None,
        })
    }

    pub(super) fn signature(self) -> (usize, usize) {
        match self {
            Self::PowF32 => (2, 4),
            Self::PowF64 | Self::Atan2F64 | Self::FmodF64 => (2, 8),
            Self::SinF32 | Self::CosF32 | Self::TanF32 | Self::LogF32 => (1, 4),
            _ => (1, 8),
        }
    }

    pub(super) fn dispatch(self, call: GateCall) -> Result<GateValue, String> {
        let (arity, bytes) = self.signature();
        let mut words = [0; 2];
        for (index, word) in words[..arity].iter_mut().enumerate() {
            *word = if bytes == 4 {
                u64::from(call.float32(index)?.to_bits())
            } else {
                call.float64(index)?.to_bits()
            };
        }
        Ok(match self.evaluate(words) {
            MathValue::Single(value) => GateValue::F32(value),
            MathValue::Double(value) => GateValue::F64(value),
        })
    }

    pub(super) fn evaluate(self, [first, second]: [u64; 2]) -> MathValue {
        let single = || f32::from_bits(first as u32);
        let double = || f64::from_bits(first);
        match self {
            Self::PowF32 => MathValue::Single(single().powf(f32::from_bits(second as u32))),
            Self::SinF32 => MathValue::Single(single().sin()),
            Self::CosF32 => MathValue::Single(single().cos()),
            Self::TanF32 => MathValue::Single(single().tan()),
            Self::LogF32 => MathValue::Single(single().ln()),
            Self::PowF64 => MathValue::Double(double().powf(f64::from_bits(second))),
            Self::SinF64 => MathValue::Double(double().sin()),
            Self::CosF64 => MathValue::Double(double().cos()),
            Self::FloorF64 => MathValue::Double(double().floor()),
            Self::AtanF64 => MathValue::Double(double().atan()),
            Self::Atan2F64 => MathValue::Double(double().atan2(f64::from_bits(second))),
            Self::Log10F64 => MathValue::Double(double().log10()),
            Self::Log2F64 => MathValue::Double(double().log2()),
            Self::ExpF64 => MathValue::Double(double().exp()),
            Self::TanhF64 => MathValue::Double(double().tanh()),
            Self::FmodF64 => MathValue::Double(double() % f64::from_bits(second)),
        }
    }
}
