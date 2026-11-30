//! Sample-by-sample native Rust port of Starried 1.5.0. No plugin API dependency.
mod c;
pub mod params;
mod processor;
mod q;
mod t;
pub use c::{CEngine, CParams};
pub use processor::{ActiveBlock, ParameterLane, ParameterPoint, Processor};
pub use q::{QEngine, QParams};
pub use t::{TEngine, TParams};
pub const PI: f64 = std::f64::consts::PI;
pub const TAU: f64 = std::f64::consts::TAU;
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Stereo {
    pub l: f64,
    pub r: f64,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Telemetry {
    pub activity: [f32; 16],
    pub real: [f32; 8],
    pub imag: [f32; 8],
    pub energy: [f32; 6],
    pub position: [f32; 6],
    pub heat_in: f32,
    pub heat_out: f32,
    pub faults: u32,
}
pub(crate) fn finite(x: f64) -> f64 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}
pub(crate) fn bounded(old: &mut f64, x: f64, lo: f64, hi: f64) {
    if x.is_finite() {
        *old = x.clamp(lo, hi)
    }
}
