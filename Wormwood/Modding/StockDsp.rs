//! Control/preparation-side owner of a Mirror stock DSP instance. The module
//! stays mapped until its DSP (including any render worker) has been destroyed.
use mirror_stock_api as abi;
use serde::Deserialize;
use std::{ffi::c_void, path::Path, ptr::NonNull};

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Parameter {
    pub id: u32,
    pub name: String,
    pub value: f64,
}

pub(crate) struct Engine {
    api: &'static abi::Api,
    instance: NonNull<c_void>,
    #[cfg(target_os = "macos")]
    _library: libloading::Library,
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(self.instance.as_ptr()) };
    }
}
impl Engine {
    pub(crate) fn new(id: &str, rate: u32) -> Result<Self, String> {
        let package = id.strip_suffix("-midi").unwrap_or(id);
        let root = crate::modding::active_package_root(package)
            .ok_or_else(|| format!("Enable the {package} mod in this instance first"))?;
        #[cfg(target_os = "macos")]
        let library = {
            crate::native_services::verify_mod_package(package, &root)?;
            let path = root
                .join("lib/stock.dylib")
                .canonicalize()
                .map_err(|e| format!("Missing {package} stock processor: {e}"))?;
            if !path.starts_with(&root) {
                return Err("Stock DSP escapes the installed package".into());
            }
            unsafe { libloading::Library::new(path) }.map_err(|e| format!("Load {package}: {e}"))?
        };
        #[cfg(target_os = "macos")]
        let pointer = unsafe {
            library
                .get::<unsafe extern "C" fn() -> *const abi::Api>(b"mirror_stock_v1\0")
                .map_err(|e| e.to_string())?()
        };
        #[cfg(target_os = "ios")]
        let pointer = {
            let _ = root;
            mirror_stock_effects::mirror_stock_v1()
        };
        let api = unsafe { pointer.as_ref() }
            .filter(|a| a.version == abi::VERSION)
            .ok_or("Unsupported Mirror stock DSP version")?;
        let instance = NonNull::new(unsafe { (api.create)(abi::Slice::new(id.as_bytes()), rate) })
            .ok_or_else(|| format!("Unable to create {id} at {rate} Hz"))?;
        Ok(Self {
            api,
            instance,
            #[cfg(target_os = "macos")]
            _library: library,
        })
    }
    pub(crate) fn control(&self, op: u32, input: &[u8]) -> Result<Vec<u8>, String> {
        let mut buffer = abi::Buffer::empty();
        let ok = unsafe {
            (self.api.control)(
                self.instance.as_ptr(),
                op,
                abi::Slice::new(input),
                &mut buffer,
            )
        };
        let bytes = (buffer.len <= buffer.capacity
            && buffer.len <= 16 * 1024 * 1024
            && (buffer.len == 0 || !buffer.data.is_null()))
        .then(|| {
            if buffer.len == 0 {
                vec![]
            } else {
                unsafe { std::slice::from_raw_parts(buffer.data, buffer.len) }.to_vec()
            }
        });
        unsafe {
            (self.api.free)(buffer);
        }
        let bytes = bytes.ok_or("Invalid stock DSP response")?;
        if ok {
            Ok(bytes)
        } else {
            Err(String::from_utf8_lossy(&bytes).into_owned())
        }
    }
    pub(crate) fn parameters(&self) -> Vec<Parameter> {
        self.control(abi::PARAMETERS, &[])
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub(crate) fn state(&self) -> Result<Vec<u8>, String> {
        self.control(abi::SAVE, &[])
    }
    pub(crate) fn restore(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.control(abi::RESTORE, bytes).map(drop)
    }
    pub(crate) fn load_sample(&mut self, deck: usize, path: &Path) -> Result<(), String> {
        let op = match deck {
            0 => abi::LOAD_DECK_A,
            1 => abi::LOAD_DECK_B,
            _ => return Err("Unknown Vinyl deck".into()),
        };
        self.control(
            op,
            path.to_str().ok_or("Invalid audio file path")?.as_bytes(),
        )
        .map(drop)
    }
    pub(crate) fn reset(&mut self) {
        unsafe { (self.api.reset)(self.instance.as_ptr()) }
    }
    pub(crate) fn latency(&self) -> usize {
        unsafe { (self.api.latency)(self.instance.as_ptr()) }
    }
    pub(crate) fn set(&mut self, id: u32, value: f64) -> Result<(), String> {
        if unsafe { (self.api.set)(self.instance.as_ptr(), id, value) } {
            Ok(())
        } else {
            Err("Invalid stock parameter".into())
        }
    }
    pub(crate) fn process(
        &mut self,
        pcm: &mut [[f32; 2]],
        held: &[f32; 128],
    ) -> Result<(), String> {
        if unsafe { (self.api.process)(self.instance.as_ptr(), pcm.as_mut_ptr(), pcm.len(), held) }
        {
            Ok(())
        } else {
            Err("Stock effect render failed".into())
        }
    }
}
