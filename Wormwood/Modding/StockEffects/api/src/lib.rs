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
// Optional native editor commands. SIZE returns two little-endian u32s.
// ATTACH takes a native parent-view pointer, encoded as native-endian usize.
// The parent remains valid until DETACH. All three run on the UI thread.
pub const EDITOR_SIZE: u32 = 5;
pub const EDITOR_ATTACH: u32 = 6;
pub const EDITOR_DETACH: u32 = 7;
// Optional v1 control query from the UI thread. A little-endian u32 parameter
// ID returns one little-endian normalized f64. The host can still enumerate
// PARAMETERS on older modules. No new entry or layout change in Api.
pub const READ_PARAMETER: u32 = 8;
// Optional control-thread snapshot: input/output mean square, reduction dB,
// limiter latency ms and tape availability as five little-endian floats.
pub const SUMMER_METERS: u32 = 9;
pub const STARRIED_METERS: u32 = 10;

// Optional timeline mixer supplied by stock packages. All calls are serialized
// on Mirror's control/preparation side. UI toggles run on its main thread.
#[repr(C)]
pub struct SummerInput { pub id:Slice,pub stereo:*const [f32;2],pub left:i32,pub right:i32 }
#[repr(C)]
pub struct SummerApi {
 pub version:u32,
 pub create:extern "C" fn()->*mut c_void,
 pub destroy:unsafe extern "C" fn(*mut c_void),
 pub sources:unsafe extern "C" fn(*mut c_void,Slice)->bool,
 pub toggle:unsafe extern "C" fn(*mut c_void)->bool,
 pub enabled:unsafe extern "C" fn(*mut c_void)->bool,
 pub save:unsafe extern "C" fn(*mut c_void)->Buffer,
 pub restore:unsafe extern "C" fn(*mut c_void,Slice)->bool,
 pub render:unsafe extern "C" fn(*mut c_void,*const SummerInput,usize,*const [f32;4],*mut [f32;2],usize,u32,bool)->bool,
 pub free:unsafe extern "C" fn(Buffer),
}
pub const COLOR_METERS: u32 = 11;
pub const HYACINTH_METERS:u32=12;
