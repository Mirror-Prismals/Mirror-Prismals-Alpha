use mirror_mod_api::{ABI_VERSION, Api, Buffer, HostApi, Slice};
use std::ffi::c_void;
unsafe extern "C" fn create(_: Slice, _: *mut Buffer) -> *mut c_void {
    Box::into_raw(Box::new(())) as *mut c_void
}
unsafe extern "C" fn destroy(state: *mut c_void) {
    if !state.is_null() {
        unsafe {
            drop(Box::from_raw(state as *mut ()));
        }
    }
}
unsafe extern "C" fn call(
    _: *mut c_void,
    _: *const HostApi,
    _: *mut c_void,
    hook: Slice,
    _: Slice,
    out: *mut Buffer,
) -> i32 {
    let reply = if unsafe { hook.bytes() } == b"ColorDistortion.Describe" {
        br#"{"name":"Color Distortion","version":"0.6.0","provides":"workstation-plugins","description":"Color Distortion Audio and MIDI instruments with editable firmware and inline presets."}"#.to_vec()
    } else {
        b"Unknown Color Distortion mod hook".to_vec()
    };
    if !out.is_null() {
        unsafe {
            *out = Buffer::new(reply);
        }
    }
    0
}
static API: Api = Api {
    abi: ABI_VERSION,
    query: None,
    create,
    call,
    destroy,
    free_buffer: mirror_mod_api::free_buffer,
};
#[unsafe(no_mangle)]
pub extern "C" fn mirror_mod_v1() -> *const Api {
    &API
}
