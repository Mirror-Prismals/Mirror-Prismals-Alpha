//! Headless Objective-C support. Intel metadata and selectors live in guest
//! memory. Only known system class queries and autorelease pools use native
//! Objective-C; no guest object or implementation enters the native runtime.

use super::{
    guest::{Guest, PAGE_SIZE},
    macho::Architecture,
};
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString, c_char, c_void},
    ops::Range,
    ptr::NonNull,
};

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *const c_void;
    fn class_getName(class: *const c_void) -> *const c_char;
    fn class_getSuperclass(class: *const c_void) -> *const c_void;
    fn class_getInstanceSize(class: *const c_void) -> usize;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

pub(super) const OBJC_ARENA_BYTES: usize = 2 * 1024 * 1024;
const CLASS_PREFIX: &str = "_OBJC_CLASS_$_";
const POOL_CLASS: &str = "NSAutoreleasePool";
const STRING_CLASS: &str = "NSString";
const MUTABLE_STRING_CLASS: &str = "NSMutableString";
const CONSTANT_STRING: &str = "___CFConstantStringClassReference";
const CLASS_SLOT_BYTES: u64 = 16;
const MAX_TEXT_BYTES: usize = 1024;
const MAX_CLASSES: usize = 512; // Includes metaclasses.
const MAX_CLASS_DEPTH: usize = 32;
const MAX_SELECTORS: usize = 1024;
const MAX_IVARS: usize = 4096;
const MAX_METHODS: usize = 4096;
const MAX_INSTANCE_BYTES: usize = 1024 * 1024;
const MAX_POOLS: usize = 512;
const MAX_STRINGS: usize = 512;
const MAX_STRING_UNITS: usize = 65_536;
const MAX_STRING_BYTES: usize = 4 * MAX_STRING_UNITS;
const STRING_BUFFER_BYTES: u64 = 1024 * 1024;
const MAX_AUTORELEASES: usize = 4096;

// The same headless data imports as the Python worker. Additional intermediate
// native classes are discovered only as ancestors of one of these classes.
const SYSTEM_CLASSES: &[&str] = &[
    POOL_CLASS,
    "NSObject",
    STRING_CLASS,
    MUTABLE_STRING_CLASS,
    "NSResponder",
    "NSView",
    "NSMenu",
    "NSMenuItem",
    "NSTextField",
    "NSWindow",
    "NSColor",
    "NSCursor",
    "NSFont",
    "NSImage",
    "NSGraphicsContext",
    "NSPopUpButtonCell",
    "NSTrackingArea",
    "NSOpenPanel",
    "NSSavePanel",
    "NSArray",
    "NSMutableArray",
    "NSEvent",
];

#[derive(Clone, Copy)]
pub(super) enum ObjcCall {
    Message,
    MessageFixup,
    LookupClass,
    AllocateClass,
    RegisterClass,
    DisposeClass,
    AddMethod,
    AddIvar,
    GetIvar,
    IvarOffset,
    GetSuperclass,
    GetInstanceSize,
    GetObjectClass,
    InternSelector,
}

impl ObjcCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::X86_64 {
            return None;
        }
        Some(match name {
            "_objc_msgSend" => Self::Message,
            "_objc_msgSend_fixup" => Self::MessageFixup,
            "_objc_lookUpClass" | "_objc_getClass" => Self::LookupClass,
            "_objc_allocateClassPair" => Self::AllocateClass,
            "_objc_registerClassPair" => Self::RegisterClass,
            "_objc_disposeClassPair" => Self::DisposeClass,
            "_class_addMethod" => Self::AddMethod,
            "_class_addIvar" => Self::AddIvar,
            "_class_getInstanceVariable" => Self::GetIvar,
            "_ivar_getOffset" => Self::IvarOffset,
            "_class_getSuperclass" => Self::GetSuperclass,
            "_class_getInstanceSize" => Self::GetInstanceSize,
            "_object_getClass" => Self::GetObjectClass,
            "_sel_registerName" | "_sel_getUid" | "_sel_getName" => Self::InternSelector,
            _ => return None,
        })
    }
}

#[derive(Default)]
struct Class {
    name: String,
    parent: u64,
    meta: u64,
    size: usize,
    registered: bool,
    builtin: bool,
    is_meta: bool,
    methods: BTreeMap<String, (u64, String)>,
    ivars: BTreeMap<String, u64>,
}

#[derive(Default)]
struct Pool {
    native: Option<NonNull<c_void>>,
    strings: Vec<u64>,
}

struct GuestString {
    class: u64,
    text: Option<String>,
    references: usize,
    pending_releases: usize,
    utf8: Option<(u64, u64)>,
}

pub(super) struct Objc {
    arena: Range<u64>,
    next: u64,
    executable: Vec<Range<u64>>,
    classes: BTreeMap<u64, Class>,
    names: BTreeMap<String, u64>,
    selectors: BTreeMap<String, u64>,
    ivar_offsets: BTreeMap<u64, usize>,
    methods: usize,
    pools: BTreeMap<u64, Pool>,
    active_pools: Vec<u64>,
    free_object_slots: Vec<u64>,
    strings: BTreeMap<u64, GuestString>,
    string_bytes: usize,
    free_buffers: BTreeMap<u64, u64>,
    autoreleases: usize,
}

impl Objc {
    pub(super) fn data_exports(arena_base: u64) -> BTreeMap<String, u64> {
        SYSTEM_CLASSES
            .iter()
            .enumerate()
            .map(|(index, name)| {
                (
                    format!("{CLASS_PREFIX}{name}"),
                    arena_base + index as u64 * CLASS_SLOT_BYTES,
                )
            })
            .chain(std::iter::once((
                CONSTANT_STRING.to_owned(),
                Self::constant_string_slot(arena_base),
            )))
            .collect()
    }

    pub(super) fn new(arena: Range<u64>, executable: Vec<Range<u64>>) -> Result<Self, String> {
        if arena.start == 0
            || !arena.start.is_multiple_of(CLASS_SLOT_BYTES)
            || arena.end.checked_sub(arena.start) != Some(OBJC_ARENA_BYTES as u64)
        {
            return Err("Invalid Objective-C guest metadata arena".into());
        }
        let next = Self::constant_string_slot(arena.start) + CLASS_SLOT_BYTES;
        let free_buffers = BTreeMap::from([(arena.end - STRING_BUFFER_BYTES, STRING_BUFFER_BYTES)]);
        Ok(Self {
            arena,
            next,
            executable,
            classes: BTreeMap::new(),
            names: BTreeMap::new(),
            selectors: BTreeMap::new(),
            ivar_offsets: BTreeMap::new(),
            methods: 0,
            pools: BTreeMap::new(),
            active_pools: Vec::new(),
            free_object_slots: Vec::new(),
            strings: BTreeMap::new(),
            string_bytes: 0,
            free_buffers,
            autoreleases: 0,
        })
    }

    fn constant_string_slot(base: u64) -> u64 {
        base + SYSTEM_CLASSES.len() as u64 * CLASS_SLOT_BYTES
    }

    fn reserve(&mut self, bytes: usize) -> Result<u64, String> {
        let pointer = self.next;
        self.next = pointer
            .checked_add(bytes.next_multiple_of(16) as u64)
            .filter(|&next| next <= self.arena.end - STRING_BUFFER_BYTES)
            .ok_or("Objective-C guest metadata arena is full")?;
        Ok(pointer)
    }

    fn static_class(&self, name: &str) -> Option<u64> {
        SYSTEM_CLASSES
            .iter()
            .position(|&item| item == name)
            .map(|index| self.arena.start + index as u64 * CLASS_SLOT_BYTES)
    }

    fn class_name_at(&self, address: u64) -> Option<&'static str> {
        let offset = address.checked_sub(self.arena.start)?;
        if !offset.is_multiple_of(CLASS_SLOT_BYTES) {
            return None;
        }
        SYSTEM_CLASSES
            .get(usize::try_from(offset / CLASS_SLOT_BYTES).ok()?)
            .copied()
    }

    fn class(&self, address: u64) -> Result<&Class, String> {
        self.classes
            .get(&address)
            .ok_or_else(|| format!("Unknown guest Objective-C class at {address:#x}"))
    }

    fn lookup(&mut self, guest: &mut Guest, name: &str) -> Result<u64, String> {
        if let Some(&pointer) = self.names.get(name) {
            return Ok(if self.class(pointer)?.registered {
                pointer
            } else {
                0
            });
        }
        if self.static_class(name).is_none() {
            return Ok(0);
        }
        let name = CString::new(name).map_err(|_| "Invalid system Objective-C class name")?;
        // Only the platform's fixed class allowlist can enter this lookup.
        let class = unsafe { objc_getClass(name.as_ptr()) };
        if class.is_null() {
            return Ok(0);
        }
        self.install_system_class(guest, class, 0)
    }

    fn install_system_class(
        &mut self,
        guest: &mut Guest,
        native: *const c_void,
        depth: usize,
    ) -> Result<u64, String> {
        if depth >= MAX_CLASS_DEPTH {
            return Err("System Objective-C hierarchy exceeds its depth limit".into());
        }
        // Runtime-owned metadata is used here only as a source of names,
        // sizes and ancestry. The native pointers are not stored in the arena.
        let name = unsafe { CStr::from_ptr(class_getName(native)) }
            .to_str()
            .map_err(|_| "Invalid system Objective-C class name")?;
        if let Some(&pointer) = self.names.get(name) {
            if self.class(pointer)?.builtin {
                return Ok(pointer);
            }
            return Err("Guest class conflicts with system Objective-C ancestry".into());
        }
        let native_parent = unsafe { class_getSuperclass(native) };
        let parent = if native_parent.is_null() {
            0
        } else {
            self.install_system_class(guest, native_parent, depth + 1)?
        };
        let size = unsafe { class_getInstanceSize(native) };
        if !(8..=MAX_INSTANCE_BYTES).contains(&size) {
            return Err("Unsupported system Objective-C instance size".into());
        }
        self.install_pair(guest, name.to_owned(), parent, size, true)
    }

    fn require_class(&mut self, guest: &mut Guest, address: u64) -> Result<(), String> {
        if !self.classes.contains_key(&address)
            && let Some(name) = self.class_name_at(address)
        {
            self.lookup(guest, name)?;
        }
        self.class(address).map(|_| ())
    }

    fn install_pair(
        &mut self,
        guest: &mut Guest,
        name: String,
        parent: u64,
        size: usize,
        builtin: bool,
    ) -> Result<u64, String> {
        if self.classes.len() + 2 > MAX_CLASSES {
            return Err("Objective-C class table exceeds its limit".into());
        }
        let pointer = match self.static_class(&name) {
            Some(pointer) if builtin => pointer,
            _ => self.reserve(CLASS_SLOT_BYTES as usize)?,
        };
        let meta = self.reserve(CLASS_SLOT_BYTES as usize)?;
        let (meta_parent, root_meta) = if parent == 0 {
            (pointer, meta)
        } else {
            let meta_parent = self.class(parent)?.meta;
            (meta_parent, self.class(meta_parent)?.meta)
        };
        write_class_header(guest, pointer, meta, parent)?;
        write_class_header(guest, meta, root_meta, meta_parent)?;
        self.names.insert(name.clone(), pointer);
        self.classes.insert(
            pointer,
            Class {
                name,
                parent,
                meta,
                size,
                registered: builtin,
                builtin,
                ..Class::default()
            },
        );
        self.classes.insert(
            meta,
            Class {
                parent: meta_parent,
                meta: root_meta,
                size: CLASS_SLOT_BYTES as usize,
                registered: builtin,
                builtin,
                is_meta: true,
                ..Class::default()
            },
        );
        Ok(pointer)
    }

    fn intern(&mut self, guest: &mut Guest, name: String) -> Result<u64, String> {
        if let Some(&pointer) = self.selectors.get(&name) {
            return Ok(pointer);
        }
        if self.selectors.len() >= MAX_SELECTORS {
            return Err("Objective-C guest string table exceeds its limit".into());
        }
        let pointer = self.reserve(name.len() + 1)?;
        let mut text = name.clone().into_bytes();
        text.push(0);
        guest.write(pointer, &text)?;
        self.selectors.insert(name, pointer);
        Ok(pointer)
    }

    fn alloc_object(&mut self, guest: &mut Guest, class: u64) -> Result<u64, String> {
        let object = match self.free_object_slots.pop() {
            Some(pointer) => pointer,
            None => self.reserve(CLASS_SLOT_BYTES as usize)?,
        };
        write_class_header(guest, object, class, 0)?;
        Ok(object)
    }

    fn free_object(&mut self, guest: &mut Guest, object: u64) -> Result<(), String> {
        guest.write(object, &[0; CLASS_SLOT_BYTES as usize])?;
        self.free_object_slots.push(object);
        Ok(())
    }

    fn pool_allocate(&mut self, guest: &mut Guest, class: u64) -> Result<u64, String> {
        if self.pools.len() >= MAX_POOLS {
            return Err("Objective-C guest pool limit exceeded".into());
        }
        let object = self.alloc_object(guest, class)?;
        self.pools.insert(object, Pool::default());
        Ok(object)
    }

    fn pool_init(&mut self, receiver: u64) -> Result<u64, String> {
        let pool = self
            .pools
            .get_mut(&receiver)
            .ok_or("Unknown guest Objective-C pool")?;
        if pool.native.is_some() {
            return Err("Guest Objective-C pool initialized more than once".into());
        }
        // The isolated emulator owner thread creates and drains its own pool.
        // None of the native references are returned to or read by the guest.
        let native = NonNull::new(unsafe { objc_autoreleasePoolPush() })
            .ok_or("Cannot create native autorelease pool")?;
        pool.native = Some(native);
        self.active_pools.push(receiver);
        Ok(receiver)
    }

    fn pool_release(&mut self, guest: &mut Guest, receiver: u64) -> Result<u64, String> {
        let pool = self
            .pools
            .get(&receiver)
            .ok_or("Unknown guest Objective-C pool")?;
        if pool.native.is_some() && self.active_pools.last() != Some(&receiver) {
            return Err("Objective-C pools must drain in reverse initialization order".into());
        }
        let pool = self.pools.remove(&receiver).expect("existing pool");
        let remaining = pool
            .strings
            .into_iter()
            .rev()
            .try_for_each(|string| self.release_string(guest, string, true).map(|_| ()));
        if let Some(native) = pool.native {
            // SAFETY: This handle was pushed by the same worker on this thread
            // and is the last pool which the bridge initialized.
            unsafe { objc_autoreleasePoolPop(native.as_ptr()) };
            self.active_pools.pop();
        }
        remaining?;
        self.free_object(guest, receiver)?;
        Ok(0)
    }

    fn message(
        &mut self,
        guest: &mut Guest,
        receiver: u64,
        selector: &str,
        option: u64,
    ) -> Result<u64, String> {
        let pool_class = self.arena.start; // The first static class slot.
        if receiver == pool_class {
            self.require_class(guest, pool_class)?;
            return match selector {
                "alloc" => self.pool_allocate(guest, pool_class),
                "allocWithZone:" if option == 0 => self.pool_allocate(guest, pool_class),
                "new" => {
                    let object = self.pool_allocate(guest, pool_class)?;
                    self.pool_init(object)
                }
                "self" | "class" => Ok(pool_class),
                _ => Err(format!("Unsupported +[NSAutoreleasePool {selector}]")),
            };
        }
        if self.pools.contains_key(&receiver) {
            return match selector {
                "init" => self.pool_init(receiver),
                "drain" | "release" => self.pool_release(guest, receiver),
                "self" => Ok(receiver),
                "class" => Ok(pool_class),
                _ => Err(format!("Unsupported -[NSAutoreleasePool {selector}]")),
            };
        }
        if let Some(STRING_CLASS | MUTABLE_STRING_CLASS) = self.class_name_at(receiver) {
            self.require_class(guest, receiver)?;
            return self.string_class_message(guest, receiver, selector, option);
        }
        if self.strings.contains_key(&receiver) {
            return self.string_message(guest, receiver, selector, option);
        }
        self.require_class(guest, receiver).map_err(|_| {
            format!("Unsupported Objective-C receiver {receiver:#x} for {selector}")
        })?;
        let class = self.class(receiver)?;
        if !class.registered {
            return Err("Message sent to an unregistered guest Objective-C class".into());
        }
        match selector {
            "self" | "class" if !class.is_meta => Ok(receiver),
            _ => Err(format!(
                "Unsupported guest Objective-C message {} {selector}",
                class.name
            )),
        }
    }

    fn alloc_string(&mut self, guest: &mut Guest, class: u64) -> Result<u64, String> {
        if self.strings.len() >= MAX_STRINGS {
            return Err("Objective-C guest string limit exceeded".into());
        }
        let receiver = self.alloc_object(guest, class)?;
        self.strings.insert(
            receiver,
            GuestString {
                class,
                text: None,
                references: 1,
                pending_releases: 0,
                utf8: None,
            },
        );
        Ok(receiver)
    }

    fn string_class_message(
        &mut self,
        guest: &mut Guest,
        class: u64,
        selector: &str,
        option: u64,
    ) -> Result<u64, String> {
        let (initializer, autorelease) = match selector {
            "alloc" => return self.alloc_string(guest, class),
            "allocWithZone:" if option == 0 => return self.alloc_string(guest, class),
            "self" | "class" => return Ok(class),
            "new" => ("init", false),
            "string" => ("init", true),
            "stringWithString:" => ("initWithString:", true),
            "stringWithUTF8String:" => ("initWithUTF8String:", true),
            "stringWithCapacity:" => ("initWithCapacity:", true),
            _ => {
                return Err(format!(
                    "Unsupported guest Objective-C string class message {selector}"
                ));
            }
        };
        let receiver = self.alloc_string(guest, class)?;
        let result = self.string_message(guest, receiver, initializer, option)?;
        if autorelease && result != 0 {
            self.autorelease_string(receiver)?;
        }
        Ok(result)
    }

    fn initialized_text(&self, address: u64) -> Result<&str, String> {
        self.strings
            .get(&address)
            .and_then(|record| record.text.as_deref())
            .ok_or_else(|| "Guest Objective-C string is not initialized".into())
    }

    fn string_argument(&self, guest: &Guest, address: u64) -> Result<String, String> {
        if self.strings.contains_key(&address) {
            return Ok(self.initialized_text(address)?.to_owned());
        }
        if address == 0 {
            return Err("Missing guest Objective-C string argument".into());
        }
        let mut record = [0; 32];
        guest.read(address, &mut record)?;
        // Darwin's Intel CFString literal is isa, flags, bytes, length.
        let word = |offset| u64::from_le_bytes(record[offset..offset + 8].try_into().unwrap());
        let units = word(24);
        if word(0) != Self::constant_string_slot(self.arena.start)
            || units > MAX_STRING_UNITS as u64
        {
            return Err("Unsupported guest Objective-C string argument".into());
        }
        let units = units as usize;
        let flags = u32::from_le_bytes(record[8..12].try_into().unwrap());
        match flags {
            0x7c8 => {
                let mut ascii = vec![0; units];
                guest.read(word(16), &mut ascii)?;
                if !ascii.is_ascii() {
                    return Err("Invalid guest constant ASCII string".into());
                }
                String::from_utf8(ascii).map_err(|e| e.to_string())
            }
            0x7d0 => {
                let mut utf16 = vec![0; 2 * units];
                guest.read(word(16), &mut utf16)?;
                let words: Vec<_> = utf16
                    .chunks_exact(2)
                    .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
                    .collect();
                String::from_utf16(&words).map_err(|_| "Invalid guest constant UTF-16".into())
            }
            _ => Err("Unsupported guest Objective-C string literal flags".into()),
        }
    }

    fn autorelease_string(&mut self, receiver: u64) -> Result<u64, String> {
        let pool = self
            .active_pools
            .last()
            .ok_or("Guest string autorelease requires an active pool")?;
        let record = self.strings.get_mut(&receiver).expect("existing string");
        if self.autoreleases == MAX_AUTORELEASES || record.pending_releases == record.references {
            return Err("Guest Objective-C autorelease limit exceeded".into());
        }
        self.pools
            .get_mut(pool)
            .expect("active pool")
            .strings
            .push(receiver);
        self.autoreleases += 1;
        record.pending_releases += 1;
        Ok(receiver)
    }

    fn release_string(
        &mut self,
        guest: &mut Guest,
        receiver: u64,
        from_pool: bool,
    ) -> Result<u64, String> {
        let record = self
            .strings
            .get_mut(&receiver)
            .ok_or("Unknown guest Objective-C string")?;
        if from_pool {
            if record.pending_releases == 0 {
                return Err("Guest string has no pending autorelease".into());
            }
            self.autoreleases -= 1;
            record.pending_releases -= 1;
        } else if record.references == record.pending_releases {
            return Err("Guest string release would invalidate a pending autorelease".into());
        }
        record.references -= 1;
        if record.references == 0 {
            let released = self.strings.remove(&receiver).expect("existing string");
            self.string_bytes -= released.text.as_ref().map_or(0, String::len);
            if let Some((address, bytes)) = released.utf8 {
                self.reclaim_buffer(guest, address, bytes)?;
            }
            self.free_object(guest, receiver)?;
        }
        Ok(0)
    }

    fn reclaim_buffer(
        &mut self,
        guest: &mut Guest,
        address: u64,
        length: u64,
    ) -> Result<(), String> {
        guest.write(address, &[0])?;
        let mut begin = address;
        let mut length = length;
        if let Some((&previous, &size)) = self.free_buffers.range(..address).next_back()
            && previous + size == address
        {
            self.free_buffers.remove(&previous);
            begin = previous;
            length += size;
        }
        if let Some(size) = self.free_buffers.remove(&(begin + length)) {
            length += size;
        }
        self.free_buffers.insert(begin, length);
        Ok(())
    }

    fn utf8_buffer(&mut self, guest: &mut Guest, receiver: u64) -> Result<u64, String> {
        if let Some((address, _)) = self.strings[&receiver].utf8 {
            return Ok(address);
        }
        let text = self.initialized_text(receiver)?;
        let length = (text.len() + 1) as u64;
        let (&address, &available) = self
            .free_buffers
            .iter()
            .find(|&(_, size)| *size >= length)
            .ok_or("Guest Objective-C UTF-8 buffer arena is full")?;
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(0);
        guest.write(address, &bytes)?;
        self.free_buffers.remove(&address);
        if available > length {
            self.free_buffers
                .insert(address + length, available - length);
        }
        self.strings
            .get_mut(&receiver)
            .expect("existing string")
            .utf8 = Some((address, length));
        Ok(address)
    }

    fn replace_text(
        &mut self,
        guest: &mut Guest,
        receiver: u64,
        text: String,
    ) -> Result<(), String> {
        let record = self.strings.get_mut(&receiver).expect("existing string");
        let total = self.string_bytes - record.text.as_ref().map_or(0, String::len) + text.len();
        if total > 4 * MAX_STRING_BYTES || text.encode_utf16().count() > MAX_STRING_UNITS {
            return Err("Guest Objective-C string storage exceeds its limit".into());
        }
        self.string_bytes = total;
        record.text = Some(text);
        if let Some((address, length)) = record.utf8.take() {
            self.reclaim_buffer(guest, address, length)?;
        }
        Ok(())
    }

    fn string_message(
        &mut self,
        guest: &mut Guest,
        receiver: u64,
        selector: &str,
        argument: u64,
    ) -> Result<u64, String> {
        let class = self.strings[&receiver].class;
        let mutable = self.class_name_at(class) == Some(MUTABLE_STRING_CLASS);
        match selector {
            "init" | "initWithCapacity:" | "initWithUTF8String:" | "initWithString:" => {
                if self.strings[&receiver].text.is_some() {
                    return Err("Guest Objective-C string initialized more than once".into());
                }
                let text = match selector {
                    "initWithString:" => self.string_argument(guest, argument)?,
                    "initWithUTF8String:" => {
                        let bytes = guest_c_bytes(guest, argument, MAX_STRING_BYTES + 1)?;
                        match String::from_utf8(bytes) {
                            Ok(text) => text,
                            Err(_) => return self.release_string(guest, receiver, false),
                        }
                    }
                    "initWithCapacity:" if !mutable || argument > MAX_STRING_UNITS as u64 => {
                        return Err("Invalid guest NSMutableString capacity".into());
                    }
                    _ => String::new(),
                };
                self.replace_text(guest, receiver, text)?;
                Ok(receiver)
            }
            "autorelease" => self.autorelease_string(receiver),
            "retain" => {
                let record = self.strings.get_mut(&receiver).expect("existing string");
                if record.references >= MAX_AUTORELEASES {
                    return Err("Guest Objective-C string reference limit exceeded".into());
                }
                record.references += 1;
                Ok(receiver)
            }
            "release" => self.release_string(guest, receiver, false),
            "self" => Ok(receiver),
            "class" => Ok(class),
            "length" => Ok(self.initialized_text(receiver)?.encode_utf16().count() as u64),
            "UTF8String" => self.utf8_buffer(guest, receiver),
            "appendString:" | "setString:" if mutable => {
                let source = self.string_argument(guest, argument)?;
                let previous = self.initialized_text(receiver)?;
                let text = if selector == "appendString:" {
                    let mut result = previous.to_owned();
                    result.push_str(&source);
                    result
                } else {
                    source
                };
                self.replace_text(guest, receiver, text)?;
                Ok(0)
            }
            _ => Err(format!(
                "Unsupported guest Objective-C string message {selector}"
            )),
        }
    }

    fn add_ivar(&mut self, guest: &mut Guest, args: [u64; 6]) -> Result<u64, String> {
        let [owner, name, size, alignment, encoding, _] = args;
        let name = guest_text(guest, name)?;
        let encoding = guest_text(guest, encoding)?;
        let class = self.class(owner)?;
        if class.registered || class.is_meta || name.is_empty() || class.ivars.contains_key(&name) {
            return Ok(0);
        }
        let alignment = alignment as u8; // The Darwin caller passes a uint8_t.
        if self.ivar_offsets.len() >= MAX_IVARS
            || !(1..=MAX_INSTANCE_BYTES as u64).contains(&size)
            || alignment > 16
        {
            return Err("Unsupported guest Objective-C ivar size, alignment or count".into());
        }
        let offset = class.size.next_multiple_of(1usize << alignment);
        let end = offset + size as usize;
        if end > MAX_INSTANCE_BYTES {
            return Err("Guest Objective-C instance exceeds its size limit".into());
        }
        let name_address = self.intern(guest, name.clone())?;
        let type_address = self.intern(guest, encoding)?;
        let offset_storage = self.reserve(8)?;
        guest.write(offset_storage, &(offset as u32).to_le_bytes())?;
        let ivar = self.reserve(32)?;
        let mut layout = [0; 32];
        layout[..8].copy_from_slice(&offset_storage.to_le_bytes());
        layout[8..16].copy_from_slice(&name_address.to_le_bytes());
        layout[16..24].copy_from_slice(&type_address.to_le_bytes());
        layout[24..28].copy_from_slice(&u32::from(alignment).to_le_bytes());
        layout[28..32].copy_from_slice(&(size as u32).to_le_bytes());
        guest.write(ivar, &layout)?;
        let class = self.classes.get_mut(&owner).expect("existing guest class");
        class.size = end;
        class.ivars.insert(name, ivar);
        self.ivar_offsets.insert(ivar, offset);
        Ok(1)
    }

    fn inherited_ivar(&self, mut class: u64, name: &str) -> Result<u64, String> {
        for _ in 0..MAX_CLASSES {
            if class == 0 {
                return Ok(0);
            }
            let record = self.class(class)?;
            if let Some(&ivar) = record.ivars.get(name) {
                return Ok(ivar);
            }
            class = record.parent;
        }
        Err("Invalid Objective-C guest class hierarchy".into())
    }

    fn dispose_class(&mut self, guest: &mut Guest, pointer: u64) -> Result<u64, String> {
        let class = self.class(pointer)?;
        if class.is_meta
            || self
                .classes
                .values()
                .any(|candidate| candidate.parent == pointer)
        {
            return Err("Cannot dispose a metaclass or class with subclasses".into());
        }
        let meta_pointer = class.meta;
        guest.write(pointer, &[0; CLASS_SLOT_BYTES as usize])?;
        guest.write(meta_pointer, &[0; CLASS_SLOT_BYTES as usize])?;
        let class = self.classes.remove(&pointer).expect("existing guest class");
        let meta = self
            .classes
            .remove(&meta_pointer)
            .expect("existing guest metaclass");
        self.methods -= class.methods.len() + meta.methods.len();
        self.names.remove(&class.name);
        for ivar in class.ivars.into_values() {
            self.ivar_offsets.remove(&ivar);
            guest.write(ivar, &[0; 32])?;
        }
        Ok(0)
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: ObjcCall,
        args: [u64; 6],
    ) -> Result<u64, String> {
        let [a, b, c, d, _, _] = args;
        match routine {
            ObjcCall::Message | ObjcCall::MessageFixup => {
                if a == 0 {
                    return Ok(0); // Messaging nil returns zero in this integer ABI.
                }
                let selector = if matches!(routine, ObjcCall::MessageFixup) {
                    let field = b
                        .checked_add(8)
                        .ok_or("Invalid Objective-C message reference")?;
                    let mut pointer = [0; 8];
                    guest.read(field, &mut pointer)?;
                    u64::from_le_bytes(pointer)
                } else {
                    b
                };
                self.message(guest, a, &guest_text(guest, selector)?, c)
            }
            ObjcCall::LookupClass => self.lookup(guest, &guest_text(guest, a)?),
            ObjcCall::InternSelector => self.intern(guest, guest_text(guest, a)?),
            ObjcCall::IvarOffset => self
                .ivar_offsets
                .get(&a)
                .map(|offset| *offset as u64)
                .ok_or_else(|| "Unknown guest Objective-C ivar".into()),
            ObjcCall::GetObjectClass if a == 0 => Ok(0),
            ObjcCall::GetObjectClass if self.pools.contains_key(&a) => Ok(self.arena.start),
            ObjcCall::GetObjectClass if self.strings.contains_key(&a) => Ok(self.strings[&a].class),
            _ => {
                self.require_class(guest, a)?;
                match routine {
                    ObjcCall::AllocateClass => {
                        let parent = self.class(a)?;
                        let name = guest_text(guest, b)?;
                        if name.is_empty()
                            || self.names.contains_key(&name)
                            || self.static_class(&name).is_some()
                            || !parent.registered
                            || parent.is_meta
                        {
                            return Ok(0);
                        }
                        if c != 0 {
                            return Err(
                                "Extra guest Objective-C class storage is unsupported".into()
                            );
                        }
                        self.install_pair(guest, name, a, parent.size, false)
                    }
                    ObjcCall::GetObjectClass => Ok(self.class(a)?.meta),
                    ObjcCall::GetSuperclass => Ok(self.class(a)?.parent),
                    ObjcCall::GetInstanceSize => Ok(self.class(a)?.size.next_multiple_of(8) as u64),
                    ObjcCall::GetIvar => self.inherited_ivar(a, &guest_text(guest, b)?),
                    _ if self.class(a)?.builtin => {
                        Err("Mutating system Objective-C classes is unsupported".into())
                    }
                    ObjcCall::RegisterClass => {
                        let class = self.class(a)?;
                        if class.is_meta || class.registered {
                            return Err("Cannot register this guest Objective-C class pair".into());
                        }
                        let meta = class.meta;
                        self.classes.get_mut(&a).expect("existing class").registered = true;
                        self.classes
                            .get_mut(&meta)
                            .expect("existing metaclass")
                            .registered = true;
                        Ok(0)
                    }
                    ObjcCall::DisposeClass => self.dispose_class(guest, a),
                    ObjcCall::AddIvar => self.add_ivar(guest, args),
                    ObjcCall::AddMethod => {
                        let selector = guest_text(guest, b)?;
                        let encoding = guest_text(guest, d)?;
                        if selector.is_empty() || self.class(a)?.methods.contains_key(&selector) {
                            return Ok(0);
                        }
                        if self.methods >= MAX_METHODS
                            || !self.executable.iter().any(|range| range.contains(&c))
                        {
                            return Err(
                                "Objective-C method must use bounded executable guest code".into(),
                            );
                        }
                        self.intern(guest, selector.clone())?;
                        self.classes
                            .get_mut(&a)
                            .expect("existing class")
                            .methods
                            .insert(selector, (c, encoding));
                        self.methods += 1;
                        Ok(1)
                    }
                    _ => Err("Unsupported guest Objective-C call".into()),
                }
            }
        }
    }
}

impl Drop for Objc {
    fn drop(&mut self) {
        while let Some(pointer) = self.active_pools.pop() {
            if let Some(native) = self.pools.remove(&pointer).and_then(|pool| pool.native) {
                // NonNull handles keep Objc on the emulator's owner thread.
                // Reverse-initialization order also covers aborted guest calls.
                unsafe { objc_autoreleasePoolPop(native.as_ptr()) };
            }
        }
    }
}

fn write_class_header(
    guest: &mut Guest,
    address: u64,
    meta: u64,
    parent: u64,
) -> Result<(), String> {
    let mut header = [0; CLASS_SLOT_BYTES as usize];
    header[..8].copy_from_slice(&meta.to_le_bytes());
    header[8..].copy_from_slice(&parent.to_le_bytes());
    guest.write(address, &header)
}

fn guest_text(guest: &Guest, pointer: u64) -> Result<String, String> {
    String::from_utf8(guest_c_bytes(guest, pointer, MAX_TEXT_BYTES)?)
        .map_err(|_| "Invalid guest Objective-C UTF-8".into())
}

fn guest_c_bytes(guest: &Guest, pointer: u64, limit: usize) -> Result<Vec<u8>, String> {
    if pointer == 0 {
        return Err("Missing guest Objective-C name".into());
    }
    let mut text = Vec::new();
    let mut bytes = [0; 128];
    while text.len() < limit {
        let address = pointer
            .checked_add(text.len() as u64)
            .ok_or("Guest Objective-C string address overflow")?;
        let count = bytes
            .len()
            .min(PAGE_SIZE - address as usize % PAGE_SIZE)
            .min(limit - text.len());
        guest.read(address, &mut bytes[..count])?;
        if let Some(end) = bytes[..count].iter().position(|&byte| byte == 0) {
            text.extend_from_slice(&bytes[..end]);
            return Ok(text);
        }
        text.extend_from_slice(&bytes[..count]);
    }
    Err("Unterminated guest Objective-C string".into())
}
