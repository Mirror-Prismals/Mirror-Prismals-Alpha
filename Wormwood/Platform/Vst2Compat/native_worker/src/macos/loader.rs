//! Darwin dynamic lookup scoped to one emulated plug-in. Handles are opaque
//! guest values. Symbol resolution never loads a native library or binds a
//! native process address.

use std::{collections::BTreeMap, ops::Range};

use super::{
    guest::{Guest, PAGE_SIZE},
    macho::Architecture,
};

const LIBSYSTEM: &str = "/usr/lib/libSystem.B.dylib";
const MAX_STRING: usize = 4096;
const MAX_ACTIVE_HANDLES: usize = 128;
const HANDLE_STRIDE: u64 = 16;

#[derive(Clone, Copy)]
enum Routine {
    Open,
    Symbol,
    Close,
}

impl Routine {
    fn by_name(name: &str) -> Option<Self> {
        Some(match name {
            "_dlopen" => Self::Open,
            "_dlsym" => Self::Symbol,
            "_dlclose" => Self::Close,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Library,
    CurrentGuest,
}

pub(super) struct Loader {
    arch: Architecture,
    handles: BTreeMap<u64, Scope>,
    next_handle: u64,
    handle_end: u64,
}

impl Loader {
    /// The caller reserves this range as unmapped guest addresses.
    pub(super) fn new(arch: Architecture, handles: Range<u64>) -> Result<Self, String> {
        if handles.start == 0
            || handles.is_empty()
            || !handles.start.is_multiple_of(HANDLE_STRIDE)
            || !handles.end.is_multiple_of(HANDLE_STRIDE)
            || (arch == Architecture::I386 && handles.end > u64::from(u32::MAX) + 1)
        {
            return Err("Invalid Darwin guest loader handle range".into());
        }
        Ok(Self {
            arch,
            handles: BTreeMap::new(),
            next_handle: handles.start,
            handle_end: handles.end,
        })
    }

    pub(super) fn supports(name: &str) -> bool {
        Routine::by_name(name).is_some()
    }

    /// `gates` and `exports` contain only addresses in this guest. Unsupported
    /// import guards and native-process addresses are excluded by the caller.
    pub(super) fn invoke(
        &mut self,
        guest: &Guest,
        name: &str,
        args: [u64; 6],
        gates: &BTreeMap<String, u64>,
        exports: &BTreeMap<String, u64>,
    ) -> Result<u64, String> {
        let [handle_or_path, symbol, ..] = args;
        match Routine::by_name(name).ok_or("Unknown Darwin guest loader operation")? {
            Routine::Open => self.open(guest, handle_or_path),
            Routine::Close => {
                self.handles
                    .remove(&handle_or_path)
                    .ok_or("Unknown Darwin guest loader handle")?;
                Ok(0)
            }
            Routine::Symbol => self.symbol(guest, handle_or_path, symbol, gates, exports),
        }
    }

    fn open(&mut self, guest: &Guest, pointer: u64) -> Result<u64, String> {
        let scope = if pointer == 0 {
            Scope::CurrentGuest
        } else {
            let library = guest_string(guest, pointer)?;
            if library != LIBSYSTEM {
                return Err(format!("Unsupported Darwin guest library {library:?}"));
            }
            Scope::Library
        };
        if self.handles.len() >= MAX_ACTIVE_HANDLES || self.next_handle >= self.handle_end {
            return Err("Darwin guest loader handle limit exceeded".into());
        }
        let handle = self.next_handle;
        self.next_handle += HANDLE_STRIDE;
        self.handles.insert(handle, scope);
        Ok(handle)
    }

    fn symbol(
        &self,
        guest: &Guest,
        handle: u64,
        pointer: u64,
        gates: &BTreeMap<String, u64>,
        exports: &BTreeMap<String, u64>,
    ) -> Result<u64, String> {
        let scope = self
            .handles
            .get(&handle)
            .ok_or("Unknown Darwin guest loader handle")?;
        // dlsym names omit the leading underscore used by the Mach-O table.
        let name = format!("_{}", guest_string(guest, pointer)?);
        let target = gates.get(&name).or_else(|| {
            if *scope == Scope::CurrentGuest {
                exports.get(&name)
            } else {
                None
            }
        });
        let target = target
            .copied()
            .ok_or_else(|| format!("Unimplemented Darwin guest dynamic symbol {name:?}"))?;
        if target == 0 || (self.arch == Architecture::I386 && target > u64::from(u32::MAX)) {
            return Err(format!(
                "Invalid Darwin guest dynamic symbol address for {name:?}"
            ));
        }
        Ok(target)
    }
}

fn guest_string(guest: &Guest, pointer: u64) -> Result<String, String> {
    if pointer == 0 {
        return Err("Missing Darwin guest loader string".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 128];
    while bytes.len() < MAX_STRING {
        let address = pointer
            .checked_add(bytes.len() as u64)
            .ok_or("Darwin guest loader string address overflow")?;
        // Read only the current mapped page. A string can terminate just
        // before the boundary without requiring its next page to be mapped.
        let page_remaining = PAGE_SIZE - address as usize % PAGE_SIZE;
        let count = chunk
            .len()
            .min(page_remaining)
            .min(MAX_STRING - bytes.len());
        guest.read(address, &mut chunk[..count])?;
        if let Some(end) = chunk[..count].iter().position(|&byte| byte == 0) {
            bytes.extend_from_slice(&chunk[..end]);
            return String::from_utf8(bytes)
                .map_err(|_| "Invalid UTF-8 in Darwin guest loader string".into());
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    Err("Unterminated Darwin guest loader string".into())
}
