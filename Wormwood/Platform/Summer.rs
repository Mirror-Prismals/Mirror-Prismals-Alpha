//! Optional timeline DSP/editor package. Serialized by the document owner.
use serde_json::Value;
#[cfg(target_os = "macos")]
mod desktop {
    use mirror_stock_api as abi;
    use std::{ffi::c_void, ptr::NonNull};
    pub(super) struct Runtime {
        pub api: &'static abi::SummerApi,
        pub core: NonNull<c_void>,
        _lib: libloading::Library,
    }
    impl Drop for Runtime {
        fn drop(&mut self) {
            unsafe {
                (self.api.destroy)(self.core.as_ptr());
            }
        }
    }
    impl Runtime {
        pub fn open() -> Result<Self, String> {
            let (id, root) = ["real-summer", "in-the-box"]
                .into_iter()
                .find_map(|id| crate::modding::active_package_root(id).map(|root| (id, root)))
                .ok_or("Enable Real Summer or In the Box in Mirror Mods")?;
            crate::native_services::verify_mod_package(id, &root)?;
            let path = root
                .join("lib/stock.dylib")
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !path.starts_with(root) {
                return Err("Timeline summer library escapes its package".into());
            }
            unsafe {
                let lib = libloading::Library::new(path).map_err(|e| e.to_string())?;
                let entry = lib
                    .get::<unsafe extern "C" fn() -> *const abi::SummerApi>(
                        b"mirror_timeline_summer_v1\0",
                    )
                    .map_err(|e| e.to_string())?;
                let api = entry()
                    .as_ref()
                    .filter(|a| a.version == 1)
                    .ok_or("Unsupported timeline summer interface")?;
                Ok(Self {
                    api,
                    core: NonNull::new((api.create)()).ok_or("Unable to create timeline summer")?,
                    _lib: lib,
                })
            }
        }
    }
}
#[derive(Default)]
pub(crate) struct Summer {
    pending: Value,
    offline: bool,
    #[cfg(target_os = "macos")]
    runtime: Option<desktop::Runtime>,
    revision: Option<u64>,
    editor_snapshot: Option<(std::time::Instant, Value)>,
    last: Option<(u64, u64, u32)>,
}
impl Summer {
    pub fn keep_offline(&mut self) {
        self.offline = true;
    }
    pub fn copy_for_document(&self) -> Self {
        let mut copy = Self::from_state(self.snapshot());
        copy.offline = self.offline;
        copy
    }
    pub fn from_state(value: Value) -> Self {
        Self {
            pending: value,
            ..Default::default()
        }
    }
    pub fn snapshot(&self) -> Value {
        #[cfg(target_os = "macos")]
        if let Some(r) = &self.runtime {
            unsafe {
                let b = (r.api.save)(r.core.as_ptr());
                let v = serde_json::from_slice(std::slice::from_raw_parts(b.data, b.len))
                    .unwrap_or(Value::Null);
                (r.api.free)(b);
                return v;
            }
        }
        self.pending.clone()
    }
    #[cfg(target_os = "macos")]
    fn prepare(&mut self) -> Result<&desktop::Runtime, String> {
        if self.offline {
            return Err("Timeline Summer is offline. Reopen the project to enable plug-ins.".into());
        }
        if self.runtime.is_none() {
            let r = desktop::Runtime::open()?;
            if !self.pending.is_null() {
                let b = serde_json::to_vec(&self.pending).map_err(|e| e.to_string())?;
                if !unsafe { (r.api.restore)(r.core.as_ptr(), mirror_stock_api::Slice::new(&b)) } {
                    return Err("Invalid saved timeline summer".into());
                }
            }
            self.runtime = Some(r);
        }
        Ok(self.runtime.as_ref().unwrap())
    }
    pub fn enabled(&mut self) -> bool {
        if self.offline { return false; }
        #[cfg(target_os = "macos")]
        if self.runtime.is_some() || !self.pending.is_null() {
            if let Ok(r) = self.prepare() {
                return unsafe { (r.api.enabled)(r.core.as_ptr()) };
            }
        }
        false
    }
    pub fn editor(
        &mut self,
        toggle: bool,
        revision: u64,
        sources: impl FnOnce() -> Vec<(String, String)>,
    ) -> Result<bool, String> {
        #[cfg(target_os = "macos")]
        {
            if !toggle && self.runtime.is_none() {
                return Ok(false);
            }
            let update = self.revision != Some(revision) || toggle;
            let r = self.prepare()?;
            let data = if update {
                serde_json::to_vec(&sources()).map_err(|e| e.to_string())?
            } else {
                vec![]
            };
            let visible =
                unsafe { (r.api.sources)(r.core.as_ptr(), mirror_stock_api::Slice::new(&data)) };
            let visible = if toggle {
                unsafe { (r.api.toggle)(r.core.as_ptr()) }
            } else {
                visible
            };
            self.revision = Some(revision);
            return Ok(visible);
        }
        #[allow(unreachable_code)]
        Ok(false)
    }
    pub fn take_editor_change(&mut self, visible: bool) -> bool {
        let now = std::time::Instant::now();
        if let Some((at, _)) = &self.editor_snapshot {
            if visible && now.duration_since(*at) < std::time::Duration::from_millis(250) {
                return false;
            }
        } else if !visible {
            return false;
        }
        let current = self.snapshot();
        let changed = self.editor_snapshot.take().is_some_and(|(_, old)| old != current);
        if visible {
            self.editor_snapshot = Some((now, current));
        }
        changed
    }
    pub fn render(
        &mut self,
        feeds: &[(&str, &[[f32; 2]], i32, i32)],
        stems: &[[f32; 4]],
        out: &mut [[f32; 2]],
        rate: u32,
        generation: u64,
        start: u64,
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let reset = self.last != Some((generation, start, rate));
            let r = self.prepare()?;
            let inputs: Vec<_> = feeds
                .iter()
                .map(|(id, pcm, left, right)| mirror_stock_api::SummerInput {
                    id: mirror_stock_api::Slice::new(id.as_bytes()),
                    stereo: pcm.as_ptr(),
                    left: *left,
                    right: *right,
                })
                .collect();
            if !unsafe {
                (r.api.render)(
                    r.core.as_ptr(),
                    inputs.as_ptr(),
                    inputs.len(),
                    stems.as_ptr(),
                    out.as_mut_ptr(),
                    out.len(),
                    rate,
                    reset,
                )
            } {
                return Err("Timeline summer failed to render".into());
            }
            self.last = Some((generation, start.saturating_add(out.len() as u64), rate));
        }
        Ok(())
    }
}
