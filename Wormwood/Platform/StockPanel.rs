//! Native editor service for optional stock modules.
use std::ffi::c_void;
type New = unsafe extern "C" fn() -> *mut c_void;
type Free = unsafe extern "C" fn(*mut c_void);
type Frame = unsafe extern "C" fn(*mut c_void, *mut f32, usize, f32, f32, u32, *mut u8) -> bool;
type Frame2 = unsafe extern "C" fn(
    *mut c_void,
    *mut f32,
    usize,
    f32,
    f32,
    u32,
    *mut u8,
    *const [f32; 5],
) -> bool;
type Frame3 = unsafe extern "C" fn(
    *mut c_void,
    *mut f32,
    usize,
    f32,
    f32,
    u32,
    *mut u8,
    *const f32,
    usize,
    *const u32,
) -> bool;
pub(crate) struct Api {
    pub(crate) new: New,
    pub(crate) free: Free,
    pub(crate) frame2: Option<Frame2>,
    pub(crate) frame: Option<Frame>,
    pub(crate) frame3: Option<Frame3>,
}
#[cfg(target_os = "macos")]
pub(crate) fn api(id: &str) -> Option<&'static Api> {
    use std::sync::OnceLock;
    static API: OnceLock<Option<(Api, libloading::Library)>> = OnceLock::new();
    static STARRIED: OnceLock<Option<(Api, libloading::Library)>> = OnceLock::new();
    static COLOR: OnceLock<Option<(Api, libloading::Library)>> = OnceLock::new();
    let id = id.strip_suffix("-midi").unwrap_or(id);
    static HYACINTH: OnceLock<Option<(Api, libloading::Library)>> = OnceLock::new();
    let slot = match id {
        "hyacinth" => &HYACINTH,
        "color-distortion" => &COLOR,
        "starried" => &STARRIED,
        "real-summer" => &API,
        _ => return None,
    };
    let root = crate::modding::active_package_root(id)?;
    slot.get_or_init(|| unsafe {
        crate::native_services::verify_mod_package(id, &root).ok()?;
        let root = root.canonicalize().ok()?;
        let path = root
            .join(if matches!(id, "color-distortion" | "hyacinth") {
                "lib/stock.dylib"
            } else {
                "lib/panel.dylib"
            })
            .canonicalize()
            .ok()?;
        if !path.starts_with(&root) {
            return None;
        }
        let lib = libloading::Library::new(path).ok()?;
        let api = Api {
            new: *lib.get(b"mirror_panel_new_v1\0").ok()?,
            free: *lib.get(b"mirror_panel_free_v1\0").ok()?,
            frame2: lib.get(b"mirror_panel_frame_v2\0").ok().map(|f| *f),
            frame: lib.get(b"mirror_panel_frame_v1\0").ok().map(|f| *f),
            frame3: lib.get(b"mirror_panel_frame_v3\0").ok().map(|f| *f),
        };
        if id != "real-summer" {
            api.frame3?;
        } else {
            api.frame?;
        }
        Some((api, lib))
    })
    .as_ref()
    .map(|(api, _)| api)
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn api(_id: &str) -> Option<&'static Api> {
    None
}
