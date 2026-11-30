//! Pure Rust port of Real Tape 0.14's optimized audio engine.
mod core;
mod filters;
mod material;
mod orbit;
mod tables;
mod tape;
pub use tape::Tape;
mod processor;
pub use processor::{
    decode_parameter_state, encode_parameter_state, linked_trims, normalize, parameter_info, plain,
    AutomationLane, AutomationPoint, Error, Meters, ParameterInfo, Processor, DEFAULTS, MAXIMUM,
    MINIMUM, NAMES, PARAMETER_COUNT, WRITABLE_IDS,
};

mod simd;
