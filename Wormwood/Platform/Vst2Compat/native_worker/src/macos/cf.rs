//! Darwin x86-64 CoreFoundation strings, local paths, and read-only images.
use super::{guest::Guest, macho::Architecture, resources::Resources};
use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr, c_char, c_void},
    fs::OpenOptions,
    io::Read,
    ops::Range,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    ptr::{self, NonNull},
};

const ASCII: u32 = 0x0600;
const UTF16_LE: u32 = 0x1400_0100;
const STRING_LIMIT: usize = 65_536;
const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
const PATH_LIMIT: usize = 65_536;
const LIVE_LIMIT: usize = 4_096;
const IMAGE_LIMIT: usize = 32 * 1024 * 1024;
const ALL_IMAGES_LIMIT: usize = 64 * 1024 * 1024;
const IMAGE_DIMENSION_LIMIT: usize = 8192;
const IMAGE_BYTES_PER_PIXEL_LIMIT: usize = 16;
const DICTIONARY_LIMIT: usize = 1024;
const DICTIONARY_PINS_LIMIT: usize = 8192;
const HANDLE_STRIDE: u64 = 16;
const CF_NUMBER_SINT64: isize = 4;
const KEY_CALLBACKS_OFFSET: u64 = 64;
const VALUE_CALLBACKS_OFFSET: u64 = 72;
const DATA_BYTES: usize = 80;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorSystemDefault: *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFBooleanFalse: *const c_void;
    // Only these symbol addresses are used, never their in-memory bytes.
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;

    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external_representation: u8,
    ) -> *mut c_void;
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *mut c_void;
    fn CFStringCreateWithCharacters(
        allocator: *const c_void,
        chars: *const u16,
        count: isize,
    ) -> *mut c_void;
    fn CFStringGetSystemEncoding() -> u32;
    fn CFStringGetCString(
        string: *const c_void,
        buffer: *mut c_char,
        size: isize,
        encoding: u32,
    ) -> u8;
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        path: *const u8,
        length: isize,
        directory: u8,
    ) -> *mut c_void;
    fn CFURLCreateWithFileSystemPath(
        allocator: *const c_void,
        string: *const c_void,
        style: isize,
        directory: u8,
    ) -> *mut c_void;
    fn CFURLCopyFileSystemPath(url: *const c_void, style: isize) -> *mut c_void;
    fn CFURLGetFileSystemRepresentation(
        url: *const c_void,
        resolve_against_base: u8,
        output: *mut u8,
        size: isize,
    ) -> u8;
    fn CFDataCreate(allocator: *const c_void, data: *const u8, length: isize) -> *mut c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *mut c_void;
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFGetTypeID(object: *const c_void) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: *const c_void, number_type: isize, output: *mut c_void) -> u8;
    fn CFRetain(object: *const c_void) -> *mut c_void;
    fn CFRelease(object: *const c_void);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceShouldCache: *const c_void;
    static kCGImagePropertyHasAlpha: *const c_void;
    static kCGImagePropertyPixelWidth: *const c_void;
    static kCGImagePropertyPixelHeight: *const c_void;
    fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *mut c_void;
    fn CGImageSourceGetCount(source: *const c_void) -> usize;
    fn CGImageSourceCreateImageAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceGenericRGB: *const c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
}

#[derive(Clone, Copy)]
pub(super) enum CfCall {
    StringFromCString,
    StringFromCharacters,
    StringToCString,
    StringDirect,
    StringEncoding,
    CreateDictionary,
    DictionaryValue,
    UrlFromFsRef,
    UrlFromPath,
    CopyUrlPath,
    ImageFromUrl,
    DecodeImage,
    ImageProperties,
    ImageWidth,
    ImageHeight,
    ImageRelease,
    Release,
}

impl CfCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::X86_64 {
            return None;
        }
        Some(match name {
            "_CFStringCreateWithCString" => Self::StringFromCString,
            "_CFStringCreateWithCharacters" => Self::StringFromCharacters,
            "_CFStringGetCString" => Self::StringToCString,
            "_CFStringGetCStringPtr" => Self::StringDirect,
            "_CFStringGetSystemEncoding" => Self::StringEncoding,
            "_CFDictionaryCreate" => Self::CreateDictionary,
            "_CFDictionaryGetValue" => Self::DictionaryValue,
            "_CFURLCreateFromFSRef" => Self::UrlFromFsRef,
            "_CFURLCreateWithFileSystemPath" => Self::UrlFromPath,
            "_CFURLCopyFileSystemPath" => Self::CopyUrlPath,
            "_CGImageSourceCreateWithURL" => Self::ImageFromUrl,
            "_CGImageSourceCreateImageAtIndex" => Self::DecodeImage,
            "_CGImageSourceCopyPropertiesAtIndex" => Self::ImageProperties,
            "_CGImageGetWidth" => Self::ImageWidth,
            "_CGImageGetHeight" => Self::ImageHeight,
            "_CGImageRelease" => Self::ImageRelease,
            "_CFRelease" => Self::Release,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    String,
    Boolean,
    Dictionary,
    Url,
    Data,
    ImageSource,
    Image,
}

struct Object {
    native: NonNull<c_void>,
    kind: Kind,
    image_bytes: usize,
    pinned: Vec<PinnedEntry>,
    immortal: bool,
}

struct PinnedEntry {
    guest: u64,
    object: Object,
}

impl Object {
    fn new(native: *mut c_void, kind: Kind, image_bytes: usize) -> Option<Self> {
        Some(Self {
            native: NonNull::new(native)?,
            kind,
            image_bytes,
            pinned: Vec::new(),
            immortal: false,
        })
    }

    fn ptr(&self) -> *const c_void {
        self.native.as_ptr()
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // References in this table were created by this worker.
        unsafe { CFRelease(self.ptr()) };
    }
}

enum StringArg<'a> {
    Handle(&'a Object),
    Literal(Object),
}

impl StringArg<'_> {
    fn ptr(&self) -> *const c_void {
        match self {
            Self::Handle(object) => object.ptr(),
            Self::Literal(object) => object.ptr(),
        }
    }
}

pub(super) struct Cf {
    objects: BTreeMap<u64, Object>,
    handles: Range<u64>,
    string_class: Option<u64>,
    system_allocator: u64,
    key_callbacks: u64,
    value_callbacks: u64,
    image_bytes: usize,
    dictionary_pins: usize,
}

impl Cf {
    /// The caller reserves and maps DATA_BYTES at data_base, and reserves
    /// a disjoint opaque guest handle range.
    pub(super) fn new(
        guest: &mut Guest,
        arch: Architecture,
        data_base: u64,
        handles: Range<u64>,
        constant_string_class: Option<u64>,
    ) -> Result<Self, String> {
        let system_allocator = data_base.checked_add(16).ok_or("Invalid CF data base")?;
        let key_callbacks = data_base
            .checked_add(KEY_CALLBACKS_OFFSET)
            .ok_or("Invalid CF data base")?;
        let value_callbacks = data_base
            .checked_add(VALUE_CALLBACKS_OFFSET)
            .ok_or("Invalid CF data base")?;
        let mut bridge = Self {
            objects: BTreeMap::new(),
            handles,
            string_class: constant_string_class,
            system_allocator,
            key_callbacks,
            value_callbacks,
            image_bytes: 0,
            dictionary_pins: 0,
        };
        if arch == Architecture::X86_64 {
            let constants = unsafe {
                [
                    ("_kCFBooleanTrue", kCFBooleanTrue, Kind::Boolean),
                    ("_kCFBooleanFalse", kCFBooleanFalse, Kind::Boolean),
                    (
                        "_kCGImageSourceShouldCache",
                        kCGImageSourceShouldCache,
                        Kind::String,
                    ),
                    (
                        "_kCGImagePropertyHasAlpha",
                        kCGImagePropertyHasAlpha,
                        Kind::String,
                    ),
                    (
                        "_kCGColorSpaceGenericRGB",
                        kCGColorSpaceGenericRGB,
                        Kind::String,
                    ),
                ]
            };
            let mut globals = [0; DATA_BYTES];
            globals[8..16].copy_from_slice(&system_allocator.to_le_bytes());
            for (name, native, kind) in constants {
                let offset = (Self::data_symbol(arch, data_base, name)
                    .ok_or("Invalid CF constant address")?
                    - data_base) as usize;
                if native.is_null() {
                    return Err(format!("Missing host CoreFoundation constant {name}"));
                }
                let mut constant =
                    retained(native, kind).ok_or("Could not retain CoreFoundation constant")?;
                constant.immortal = true;
                let token = bridge.store(Some(constant))?;
                globals[offset..offset + 8].copy_from_slice(&token.to_le_bytes());
            }
            guest.write(data_base, &globals)?;
        }
        Ok(bridge)
    }

    pub(super) fn data_symbol(arch: Architecture, data_base: u64, name: &str) -> Option<u64> {
        if arch != Architecture::X86_64 {
            return None;
        }
        let offset = match name {
            "_kCFAllocatorDefault" => 0,
            "_kCFAllocatorSystemDefault" => 8,
            "_kCFBooleanTrue" => 24,
            "_kCFBooleanFalse" => 32,
            "_kCGImageSourceShouldCache" => 40,
            "_kCGImagePropertyHasAlpha" => 48,
            "_kCGColorSpaceGenericRGB" => 56,
            "_kCFTypeDictionaryKeyCallBacks" => KEY_CALLBACKS_OFFSET,
            "_kCFTypeDictionaryValueCallBacks" => VALUE_CALLBACKS_OFFSET,
            _ => return None,
        };
        data_base.checked_add(offset)
    }

    fn allocator(&self, token: u64) -> Result<*const c_void, String> {
        if token == 0 {
            return Ok(ptr::null());
        }
        if token == self.system_allocator {
            return Ok(unsafe { kCFAllocatorSystemDefault });
        }
        Err("Guest custom CoreFoundation allocator is unsupported".into())
    }

    fn store(&mut self, object: Option<Object>) -> Result<u64, String> {
        let Some(object) = object else {
            return Ok(0);
        };
        let handle = self.handles.start;
        let next = handle
            .checked_add(HANDLE_STRIDE)
            .filter(|&next| next <= self.handles.end)
            .ok_or("Out of guest CoreFoundation handle addresses")?;
        if self.objects.len() >= LIVE_LIMIT {
            return Err("Too many live guest CoreFoundation references".into());
        }
        if object.image_bytes > ALL_IMAGES_LIMIT - self.image_bytes {
            return Err("Guest CoreFoundation image memory limit exceeded".into());
        }
        if object.pinned.len() > DICTIONARY_PINS_LIMIT - self.dictionary_pins {
            return Err("Guest CoreFoundation dictionary memory limit exceeded".into());
        }
        self.image_bytes += object.image_bytes;
        self.dictionary_pins += object.pinned.len();
        self.handles.start = next;
        self.objects.insert(handle, object);
        Ok(handle)
    }

    fn release(&mut self, token: u64) -> Result<u64, String> {
        let object = self
            .objects
            .get(&token)
            .ok_or("Unknown guest CoreFoundation reference")?;
        if !object.immortal {
            self.image_bytes -= object.image_bytes;
            self.dictionary_pins -= object.pinned.len();
            self.objects.remove(&token);
        }
        Ok(0)
    }

    fn object(&self, token: u64, kind: Kind) -> Result<&Object, String> {
        self.objects
            .get(&token)
            .filter(|object| object.kind == kind)
            .ok_or_else(|| format!("Invalid guest CoreFoundation reference {token:#x}"))
    }

    fn string<'a>(&'a self, guest: &Guest, address: u64) -> Result<StringArg<'a>, String> {
        if let Some(object) = self.objects.get(&address) {
            if object.kind != Kind::String {
                return Err("Guest CoreFoundation reference is not a string".into());
            }
            return Ok(StringArg::Handle(object));
        }
        if let Some(entry) = self
            .objects
            .values()
            .flat_map(|object| &object.pinned)
            .find(|entry| entry.guest == address && entry.object.kind == Kind::String)
        {
            // A dictionary may own the last retain on an entry it returned.
            return Ok(StringArg::Handle(&entry.object));
        }
        // Legacy x86-64 constant CFString layout is isa, flags, data, length.
        let mut record = [0; 32];
        guest.read(address, &mut record)?;
        let word = |offset| u64::from_le_bytes(record[offset..offset + 8].try_into().unwrap());
        if self.string_class != Some(word(0)) || word(24) > STRING_LIMIT as u64 {
            return Err("Unsupported x86-64 guest CoreFoundation string".into());
        }
        let flags = u32::from_le_bytes(record[8..12].try_into().unwrap());
        let (encoding, width) = match flags {
            0x7c8 => (ASCII, 1),
            0x7d0 => (UTF16_LE, 2),
            _ => return Err("Unsupported x86-64 guest CoreFoundation string flags".into()),
        };
        let mut bytes = vec![0; word(24) as usize * width];
        guest.read(word(16), &mut bytes)?;
        if encoding == ASCII && !bytes.is_ascii() {
            return Err("Invalid guest constant CoreFoundation ASCII string".into());
        }
        let native = unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                encoding,
                0,
            )
        };
        Object::new(native, Kind::String, 0)
            .map(StringArg::Literal)
            .ok_or_else(|| "Invalid guest constant CoreFoundation string".into())
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: CfCall,
        args: [u64; 6],
        resources: &Resources,
    ) -> Result<u64, String> {
        let [a, b, c, d, ..] = args;
        match routine {
            CfCall::StringFromCString => {
                let allocator = self.allocator(a)?;
                let text = guest_cstring(guest, b)?;
                let native =
                    unsafe { CFStringCreateWithCString(allocator, text.as_ptr(), c as u32) };
                self.store(Object::new(native, Kind::String, 0))
            }
            CfCall::StringFromCharacters => {
                let allocator = self.allocator(a)?;
                if c > STRING_LIMIT as u64 {
                    return Err("Guest CFString UTF-16 input exceeds size limit".into());
                }
                let mut bytes = vec![0; c as usize * 2];
                guest.read(b, &mut bytes)?;
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                let native = unsafe {
                    CFStringCreateWithCharacters(allocator, units.as_ptr(), units.len() as isize)
                };
                self.store(Object::new(native, Kind::String, 0))
            }
            CfCall::StringToCString => {
                if c == 0 {
                    return Ok(0);
                }
                if c > OUTPUT_LIMIT as u64 {
                    return Err("Guest CFString output exceeds size limit".into());
                }
                let string = self.string(guest, a)?;
                let mut bytes = vec![0; c as usize];
                let result = unsafe {
                    CFStringGetCString(
                        string.ptr(),
                        bytes.as_mut_ptr().cast(),
                        bytes.len() as isize,
                        d as u32,
                    )
                };
                if result != 0 {
                    guest.write(b, &bytes)?;
                }
                Ok(result.into())
            }
            CfCall::StringDirect => {
                self.string(guest, a)?;
                // CF permits NULL when no direct representation is exposed.
                // The guest can still request a bounded copying conversion.
                Ok(0)
            }
            CfCall::StringEncoding => Ok(u64::from(unsafe { CFStringGetSystemEncoding() })),
            CfCall::CreateDictionary => self.create_dictionary(guest, args),
            CfCall::DictionaryValue => self.dictionary_value(guest, a, b),
            CfCall::UrlFromFsRef => {
                let allocator = self.allocator(a)?;
                let Some(path) = resources.find_ref(guest, b)? else {
                    return Ok(0);
                };
                let bytes = path.as_os_str().as_bytes();
                let directory = u8::from(path.is_dir());
                let native = unsafe {
                    CFURLCreateFromFileSystemRepresentation(
                        allocator,
                        bytes.as_ptr(),
                        bytes.len() as isize,
                        directory,
                    )
                };
                self.store(Object::new(native, Kind::Url, 0))
            }
            CfCall::UrlFromPath => {
                let allocator = self.allocator(a)?;
                let style = path_style(c)?;
                let path = self.string(guest, b)?;
                let native =
                    unsafe { CFURLCreateWithFileSystemPath(allocator, path.ptr(), style, d as u8) };
                self.store(Object::new(native, Kind::Url, 0))
            }
            CfCall::CopyUrlPath => {
                let url = self.object(a, Kind::Url)?;
                let native = unsafe { CFURLCopyFileSystemPath(url.ptr(), path_style(b)?) };
                self.store(Object::new(native, Kind::String, 0))
            }
            CfCall::ImageFromUrl => self.open_image(a, b, resources),
            CfCall::DecodeImage | CfCall::ImageProperties => {
                self.image_at_index(a, b, c, matches!(routine, CfCall::DecodeImage))
            }
            CfCall::ImageWidth | CfCall::ImageHeight => {
                let image = self.object(a, Kind::Image)?;
                let result = unsafe {
                    if matches!(routine, CfCall::ImageWidth) {
                        CGImageGetWidth(image.ptr())
                    } else {
                        CGImageGetHeight(image.ptr())
                    }
                };
                Ok(result as u64)
            }
            CfCall::ImageRelease => {
                self.object(a, Kind::Image)?;
                self.release(a)
            }
            CfCall::Release => self.release(a),
        }
    }

    fn create_dictionary(&mut self, guest: &Guest, args: [u64; 6]) -> Result<u64, String> {
        let [
            allocator,
            keys,
            values,
            count,
            key_callbacks,
            value_callbacks,
        ] = args;
        let allocator = self.allocator(allocator)?;
        if count > DICTIONARY_LIMIT as u64
            || count as usize * 2 > DICTIONARY_PINS_LIMIT - self.dictionary_pins
        {
            return Err("Guest CFDictionary entry count exceeds size limit".into());
        }
        let key_callbacks = match key_callbacks {
            0 => ptr::null(),
            token if token == self.key_callbacks => {
                (&raw const kCFTypeDictionaryKeyCallBacks).cast()
            }
            _ => return Err("Guest custom CFDictionary key callbacks are unsupported".into()),
        };
        let value_callbacks = match value_callbacks {
            0 => ptr::null(),
            token if token == self.value_callbacks => {
                (&raw const kCFTypeDictionaryValueCallBacks).cast()
            }
            _ => return Err("Guest custom CFDictionary value callbacks are unsupported".into()),
        };
        let mut pins = Vec::with_capacity(count as usize * 2);
        let values = self.dictionary_entries(guest, values, count as usize, false, &mut pins)?;
        let keys = self.dictionary_entries(guest, keys, count as usize, true, &mut pins)?;
        let native = unsafe {
            CFDictionaryCreate(
                allocator,
                keys.as_ptr(),
                values.as_ptr(),
                count as isize,
                key_callbacks,
                value_callbacks,
            )
        };
        let Some(mut object) = Object::new(native, Kind::Dictionary, 0) else {
            return Ok(0);
        };
        // The guest may use null callbacks. Keep our translated entries alive
        // until its dictionary is released, including constant guest strings.
        object.pinned = pins;
        self.store(Some(object))
    }

    fn dictionary_entries(
        &self,
        guest: &Guest,
        address: u64,
        count: usize,
        keys: bool,
        pins: &mut Vec<PinnedEntry>,
    ) -> Result<Vec<*const c_void>, String> {
        if address == 0 && count != 0 {
            return Err("Missing guest CFDictionary entry array".into());
        }
        let mut tokens = vec![0; count * 8];
        guest.read(address, &mut tokens)?;
        tokens
            .chunks_exact(8)
            .map(|token| {
                let address = u64::from_le_bytes(token.try_into().unwrap());
                let object = if !keys
                    && self
                        .objects
                        .get(&address)
                        .is_some_and(|object| object.kind == Kind::Boolean)
                {
                    let boolean = self.object(address, Kind::Boolean)?;
                    retained(boolean.ptr(), Kind::Boolean)
                } else {
                    let string = self.string(guest, address)?;
                    retained(string.ptr(), Kind::String)
                }
                .ok_or("Could not retain guest CFDictionary entry")?;
                let native = object.ptr();
                pins.push(PinnedEntry {
                    guest: address,
                    object,
                });
                Ok(native)
            })
            .collect()
    }

    fn dictionary_value(&self, guest: &Guest, dictionary: u64, key: u64) -> Result<u64, String> {
        let dictionary = self.object(dictionary, Kind::Dictionary)?;
        let matched = dictionary
            .pinned
            .iter()
            .find(|entry| entry.guest == key && entry.object.kind == Kind::String);
        let value = match matched {
            Some(entry) => unsafe { CFDictionaryGetValue(dictionary.ptr(), entry.object.ptr()) },
            None => {
                let key = self.string(guest, key)?;
                unsafe { CFDictionaryGetValue(dictionary.ptr(), key.ptr()) }
            }
        };
        if value.is_null() {
            return Ok(0);
        }
        dictionary
            .pinned
            .iter()
            .find(|entry| entry.object.ptr() == value)
            .map(|entry| entry.guest)
            .or_else(|| {
                self.objects
                    .iter()
                    .find(|(_, object)| object.ptr() == value)
                    .map(|(&token, _)| token)
            })
            .ok_or_else(|| "Unsupported borrowed guest CFDictionary value".into())
    }

    fn options(&self, token: u64) -> Result<*const c_void, String> {
        if token == 0 {
            Ok(ptr::null())
        } else {
            self.object(token, Kind::Dictionary).map(Object::ptr)
        }
    }

    fn image_at_index(
        &mut self,
        token: u64,
        index: u64,
        options: u64,
        decode: bool,
    ) -> Result<u64, String> {
        let source = self.object(token, Kind::ImageSource)?;
        let options = self.options(options)?;
        let index = usize::try_from(index).map_err(|_| "Invalid guest image index")?;
        if index >= unsafe { CGImageSourceGetCount(source.ptr()) } {
            return Ok(0);
        }
        let props = unsafe { CGImageSourceCopyPropertiesAtIndex(source.ptr(), index, options) };
        let props = Object::new(
            props,
            Kind::Dictionary,
            if decode { 0 } else { source.image_bytes },
        );
        if !decode {
            return self.store(props);
        }
        let Some(props) = props else {
            return Ok(0);
        };
        let (width, height) = unsafe {
            (
                image_dimension(props.ptr(), kCGImagePropertyPixelWidth),
                image_dimension(props.ptr(), kCGImagePropertyPixelHeight),
            )
        };
        let image_bytes = width
            .zip(height)
            .and_then(|(width, height)| width.checked_mul(height))
            .and_then(|pixels| pixels.checked_mul(IMAGE_BYTES_PER_PIXEL_LIMIT))
            // Deferred decoding may retain the source data after releasing
            // its guest handle.
            .and_then(|decoded| decoded.checked_add(source.image_bytes))
            .filter(|bytes| *bytes <= ALL_IMAGES_LIMIT - self.image_bytes)
            .ok_or("Guest decoded image exceeds dimension or memory limits")?;
        let image = unsafe { CGImageSourceCreateImageAtIndex(source.ptr(), index, options) };
        self.store(Object::new(image, Kind::Image, image_bytes))
    }

    fn open_image(
        &mut self,
        token: u64,
        options: u64,
        resources: &Resources,
    ) -> Result<u64, String> {
        // Both URL constructors produce file URLs. Convert to a path only;
        // ImageIO receives managed bytes, so it can never open a guest URL.
        let url = self.object(token, Kind::Url)?;
        let options = self.options(options)?;
        let mut bytes = vec![0; PATH_LIMIT];
        let copied = unsafe {
            CFURLGetFileSystemRepresentation(url.ptr(), 0, bytes.as_mut_ptr(), bytes.len() as isize)
        };
        if copied == 0 {
            return Ok(0);
        }
        let length = bytes
            .iter()
            .position(|&byte| byte == 0)
            .ok_or("Unterminated CFURL file path")?;
        let path = Path::new(OsStr::from_bytes(&bytes[..length]));
        let Some(path) = resources.resolve_resource(path) else {
            return Ok(0);
        };
        let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
            .open(path)
        else {
            return Ok(0);
        };
        let Ok(metadata) = file.metadata() else {
            return Ok(0);
        };
        if !metadata.is_file() {
            return Ok(0);
        }
        let budget = IMAGE_LIMIT.min(ALL_IMAGES_LIMIT - self.image_bytes);
        if metadata.len() > budget as u64 {
            return Err("Guest image resource exceeds size limit".into());
        }
        let mut content = Vec::new();
        if file
            .take(budget as u64 + 1)
            .read_to_end(&mut content)
            .is_err()
        {
            return Ok(0);
        }
        if content.len() > budget {
            return Err("Guest image resource exceeds size limit".into());
        }
        let data = unsafe { CFDataCreate(ptr::null(), content.as_ptr(), content.len() as isize) };
        let Some(data) = Object::new(data, Kind::Data, 0) else {
            return Ok(0);
        };
        let native = unsafe { CGImageSourceCreateWithData(data.ptr(), options) };
        self.store(Object::new(native, Kind::ImageSource, content.len()))
    }
}

fn retained(native: *const c_void, kind: Kind) -> Option<Object> {
    let owned = unsafe { CFRetain(native) };
    Object::new(owned, kind, 0)
}

fn image_dimension(dictionary: *const c_void, key: *const c_void) -> Option<usize> {
    let number = unsafe { CFDictionaryGetValue(dictionary, key) };
    if number.is_null() || unsafe { CFGetTypeID(number) != CFNumberGetTypeID() } {
        return None;
    }
    let mut value = 0i64;
    if unsafe { CFNumberGetValue(number, CF_NUMBER_SINT64, (&raw mut value).cast()) } == 0 {
        return None;
    }
    usize::try_from(value)
        .ok()
        .filter(|&size| (1..=IMAGE_DIMENSION_LIMIT).contains(&size))
}

fn path_style(style: u64) -> Result<isize, String> {
    if style > 2 {
        return Err("Unsupported guest CFURL path style".into());
    }
    Ok(style as isize)
}

fn guest_cstring(guest: &Guest, start: u64) -> Result<CString, String> {
    let mut result = Vec::new();
    let mut page = [0; super::guest::PAGE_SIZE];
    while result.len() < STRING_LIMIT {
        let cursor = start
            .checked_add(result.len() as u64)
            .ok_or("Guest CFString input address overflow")?;
        let count =
            (page.len() - (cursor % page.len() as u64) as usize).min(STRING_LIMIT - result.len());
        let bytes = &mut page[..count];
        guest.read(cursor, bytes)?;
        if let Some(end) = bytes.iter().position(|&byte| byte == 0) {
            result.extend_from_slice(&bytes[..end]);
            return CString::new(result).map_err(|error| error.to_string());
        }
        result.extend_from_slice(bytes);
    }
    Err("Unterminated guest CFString input".into())
}
