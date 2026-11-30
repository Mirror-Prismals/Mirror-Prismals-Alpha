//! Bridge legacy macOS framework calls through opaque guest handles.
use super::{guest::Guest, macho::Architecture};
use std::{collections::BTreeMap, ffi::c_void, ptr::NonNull};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external_representation: u8,
    ) -> *mut c_void;
    fn CFBundleGetBundleWithIdentifier(identifier: *const c_void) -> *mut c_void;
    fn CFRetain(object: *const c_void) -> *mut c_void;
    fn CFRelease(object: *const c_void);
}

struct ColorSpace(NonNull<c_void>);

impl Drop for ColorSpace {
    fn drop(&mut self) {
        // The host object belongs to this table and never enters guest memory.
        unsafe { CGColorSpaceRelease(self.0.as_ptr()) };
    }
}

struct CfReference(NonNull<c_void>);

impl Drop for CfReference {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0.as_ptr()) };
    }
}

#[derive(Clone, Copy)]
pub(super) enum FrameworkCall {
    OpenProfile,
    CreateDeviceRgb,
    ReleaseColorSpace,
    FindBundle,
    FindFunction,
}

impl FrameworkCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        Some(match name {
            "_CMOpenProfile" if arch == Architecture::I386 => Self::OpenProfile,
            "_CGColorSpaceCreateDeviceRGB" => Self::CreateDeviceRgb,
            "_CGColorSpaceRelease" => Self::ReleaseColorSpace,
            "_CFBundleGetBundleWithIdentifier" if arch == Architecture::I386 => Self::FindBundle,
            "_CFBundleGetFunctionPointerForName" if arch == Architecture::I386 => {
                Self::FindFunction
            }
            _ => return None,
        })
    }
}

pub(super) struct Frameworks {
    color_spaces: BTreeMap<u64, ColorSpace>,
    bundles: BTreeMap<u64, CfReference>,
    constant_string_class: Option<u64>,
    next_handle: u64,
    limit: u64,
}

impl Frameworks {
    pub(super) fn new(handles: std::ops::Range<u64>, constant_string_class: Option<u64>) -> Self {
        Self {
            color_spaces: BTreeMap::new(),
            bundles: BTreeMap::new(),
            constant_string_class,
            next_handle: handles.start,
            limit: handles.end,
        }
    }

    fn handle(&mut self) -> Result<u64, String> {
        if self.next_handle >= self.limit {
            return Err("Guest framework handle limit exceeded".into());
        }
        let handle = self.next_handle;
        self.next_handle += 16;
        Ok(handle)
    }

    fn constant_string(&self, guest: &Guest, address: u64) -> Result<String, String> {
        let mut layout = [0; 16];
        guest.read(address, &mut layout)?;
        let word = |offset| u32::from_le_bytes(layout[offset..offset + 4].try_into().unwrap());
        if Some(u64::from(word(0))) != self.constant_string_class || word(12) > 65536 {
            return Err("Unsupported i386 CF constant string".into());
        }
        let (data, length) = (u64::from(word(8)), word(12) as usize);
        match word(4) {
            0x7c8 => {
                let mut bytes = vec![0; length];
                guest.read(data, &mut bytes)?;
                if !bytes.is_ascii() {
                    return Err("Invalid i386 CF constant ASCII string".into());
                }
                String::from_utf8(bytes).map_err(|e| e.to_string())
            }
            0x7d0 => {
                let mut bytes = vec![0; length * 2];
                guest.read(data, &mut bytes)?;
                let words: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect();
                String::from_utf16(&words).map_err(|e| e.to_string())
            }
            _ => Err("Unsupported i386 CF string flags".into()),
        }
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: FrameworkCall,
        args: [u64; 6],
        implemented: &BTreeMap<String, u64>,
    ) -> Result<u64, String> {
        let [first_arg, second_arg, ..] = args;
        match routine {
            FrameworkCall::OpenProfile => {
                // Match the legacy worker's cmProfileNotFound when this
                // offline guest asks for access to macOS ColorSync profiles.
                guest.write(first_arg, &[0; 4])?;
                Ok((-176i32) as u32 as u64)
            }
            FrameworkCall::CreateDeviceRgb => {
                if self.color_spaces.len() >= 256 {
                    return Err("Guest color-space handle limit exceeded".into());
                }
                // This fixed host API takes no guest pointers or settings.
                let Some(space) = NonNull::new(unsafe { CGColorSpaceCreateDeviceRGB() }) else {
                    return Ok(0);
                };
                let space = ColorSpace(space);
                let handle = self.handle()?;
                self.color_spaces.insert(handle, space);
                Ok(handle)
            }
            FrameworkCall::ReleaseColorSpace => {
                if first_arg != 0 {
                    self.color_spaces
                        .remove(&first_arg)
                        .ok_or("Unknown guest color-space handle")?;
                }
                Ok(0)
            }
            FrameworkCall::FindBundle => {
                let id = self.constant_string(guest, first_arg)?;
                let Some(id) = NonNull::new(unsafe {
                    CFStringCreateWithBytes(
                        std::ptr::null(),
                        id.as_ptr(),
                        id.len() as isize,
                        0x0800_0100,
                        0,
                    )
                }) else {
                    return Ok(0);
                };
                let id = CfReference(id);
                let Some(bundle) =
                    NonNull::new(unsafe { CFBundleGetBundleWithIdentifier(id.0.as_ptr()) })
                else {
                    return Ok(0);
                };
                if let Some((&handle, _)) = self.bundles.iter().find(|(_, item)| item.0 == bundle) {
                    return Ok(handle);
                }
                if self.bundles.len() >= 128 {
                    return Err("Guest framework bundle limit exceeded".into());
                }
                let handle = self.handle()?;
                // The Get rule is unowned. Retain while the guest token exists.
                unsafe { CFRetain(bundle.as_ptr()) };
                self.bundles.insert(handle, CfReference(bundle));
                Ok(handle)
            }
            FrameworkCall::FindFunction => {
                if !self.bundles.contains_key(&first_arg) {
                    return Err("Unknown guest framework bundle handle".into());
                }
                let symbol = format!("_{}", self.constant_string(guest, second_arg)?);
                // Guest code can receive only gates whose Intel ABI is implemented.
                Ok(implemented.get(&symbol).copied().unwrap_or(0))
            }
        }
    }
}
