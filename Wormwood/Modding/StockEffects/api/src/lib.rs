//! Versioned Mirror stock DSP entry point. Control buffers are freed by their producer.
pub use mirror_mod_api::{free_buffer, Buffer, Slice};
use std::ffi::c_void;
pub const VERSION: u32 = 1;
#[repr(C)]
pub struct Api {
    pub version: u32,
    pub create: unsafe extern "C" fn(Slice, u32) -> *mut c_void,
    pub destroy: unsafe extern "C" fn(*mut c_void),
    pub reset: unsafe extern "C" fn(*mut c_void),
    pub latency: unsafe extern "C" fn(*mut c_void) -> usize,
    pub set: unsafe extern "C" fn(*mut c_void, u32, f64) -> bool,
    pub process: unsafe extern "C" fn(*mut c_void, *mut [f32; 2], usize, *const [f32; 128]) -> bool,
    pub control: unsafe extern "C" fn(*mut c_void, u32, Slice, *mut Buffer) -> bool,
    pub free: unsafe extern "C" fn(Buffer),
}
pub const PARAMETERS: u32 = 0;
pub const SAVE: u32 = 1;
pub const RESTORE: u32 = 2;
pub const LOAD_DECK_A: u32 = 3;
pub const LOAD_DECK_B: u32 = 4;
