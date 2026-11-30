//! Intel 32-bit CoreFoundation values and resource-only bundle queries.
use super::{
    guest::{GateCall, Guest, PAGE_SIZE},
    macho::Architecture,
    resources::Resources,
};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    ffi::c_void,
    fs::{File, OpenOptions},
    ops::Range,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Component, Path, PathBuf},
    ptr::{self, NonNull},
};

const UTF8: u32 = 0x0800_0100;
const ASCII: u32 = 0x0600;
const STRING_LIMIT: usize = 65_536;
const OBJECT_LIMIT: usize = 1_024;

#[repr(C)]
struct CfRange {
    location: isize,
    length: isize,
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
    fn CFStringGetLength(string: *const c_void) -> isize;
    fn CFStringGetBytes(
        string: *const c_void,
        range: CfRange,
        encoding: u32,
        lost_byte: u8,
        external_representation: u8,
        bytes: *mut u8,
        capacity: isize,
        used: *mut isize,
    ) -> isize;
    fn CFRelease(object: *const c_void);
}

struct NativeString(NonNull<c_void>);

impl NativeString {
    fn decode(bytes: &[u8], encoding: u32) -> Option<Self> {
        if encoding == ASCII && !bytes.is_ascii() {
            return None;
        }
        NonNull::new(unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                encoding,
                0,
            )
        })
        .map(Self)
    }

    fn encode(&self, encoding: u32, capacity: usize) -> Option<Vec<u8>> {
        let length = unsafe { CFStringGetLength(self.0.as_ptr()) };
        let mut bytes = vec![0; capacity];
        let mut written = 0;
        let converted = unsafe {
            CFStringGetBytes(
                self.0.as_ptr(),
                CfRange {
                    location: 0,
                    length,
                },
                encoding,
                0,
                0,
                bytes.as_mut_ptr(),
                bytes.len() as isize,
                &mut written,
            )
        };
        if converted != length || !(0..=capacity as isize).contains(&written) {
            return None;
        }
        bytes.truncate(written as usize);
        Some(bytes)
    }
}

impl Drop for NativeString {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0.as_ptr()) };
    }
}

#[derive(Clone, Copy)]
pub(super) enum Cf32Call {
    MakeString,
    FormatString,
    GetString,
    StringLength,
    CompareStrings,
    Retain,
    Release,
    MakeUrl,
    DeleteLastPathComponent,
    UrlPath,
    PathExtension,
    UrlFsRef,
    MakeBundle,
    BundleResource,
}

impl Cf32Call {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::I386 {
            return None;
        }
        Some(match name {
            "_CFStringCreateWithCString" => Self::MakeString,
            "_CFStringCreateWithFormat" => Self::FormatString,
            "_CFStringGetCString" => Self::GetString,
            "_CFStringGetLength" => Self::StringLength,
            "_CFStringCompare" => Self::CompareStrings,
            "_CFRetain" => Self::Retain,
            "_CFRelease" => Self::Release,
            "_CFURLCreateFromFileSystemRepresentation" => Self::MakeUrl,
            "_CFURLCreateCopyDeletingLastPathComponent" => Self::DeleteLastPathComponent,
            "_CFURLGetFileSystemRepresentation" => Self::UrlPath,
            "_CFURLCopyPathExtension" => Self::PathExtension,
            "_CFURLGetFSRef" => Self::UrlFsRef,
            "_CFBundleCreate" => Self::MakeBundle,
            "_CFBundleCopyResourceURL" => Self::BundleResource,
            _ => return None,
        })
    }
}

enum Value {
    String(String),
    Url(PathBuf),
    Bundle(PathBuf),
}

struct Owned {
    value: Value,
    refs: u32,
}

pub(super) struct Cf32 {
    handles: Range<u64>,
    constant_class: Option<u64>,
    objects: BTreeMap<u64, Owned>,
}

impl Cf32 {
    pub(super) fn new(handles: Range<u64>, constant_string_class: Option<u64>) -> Self {
        Self {
            handles,
            constant_class: constant_string_class,
            objects: BTreeMap::new(),
        }
    }

    fn insert(&mut self, value: Value) -> Result<u64, String> {
        let token = take_token(&mut self.handles)?;
        if self.objects.len() >= OBJECT_LIMIT {
            return Err("Too many live i386 CoreFoundation objects".into());
        }
        self.objects.insert(token, Owned { value, refs: 1 });
        Ok(token)
    }

    fn insert_string(&mut self, value: String) -> Result<u64, String> {
        if value.encode_utf16().count() > STRING_LIMIT {
            return Err("i386 CoreFoundation string exceeds size limit".into());
        }
        self.insert(Value::String(value))
    }

    fn string<'a>(&'a self, guest: &Guest, token: u64) -> Result<Cow<'a, str>, String> {
        if let Some(object) = self.objects.get(&token) {
            if let Value::String(text) = &object.value {
                return Ok(Cow::Borrowed(text));
            }
            return Err("i386 CoreFoundation object is not a string".into());
        }
        let mut record = [0; 16];
        guest.read(token, &mut record)?;
        let word = |offset| u32::from_le_bytes(record[offset..offset + 4].try_into().unwrap());
        let (isa, flags, data, len) = (word(0) as u64, word(4), word(8) as u64, word(12) as usize);
        if Some(isa) != self.constant_class || len > STRING_LIMIT {
            return Err("Unsupported i386 CoreFoundation string representation".into());
        }
        let text = match flags {
            0x7c8 => {
                let mut bytes = vec![0; len];
                guest.read(data, &mut bytes)?;
                if !bytes.is_ascii() {
                    return Err("Invalid i386 CoreFoundation constant ASCII bytes".into());
                }
                String::from_utf8(bytes).map_err(|e| e.to_string())?
            }
            0x7d0 => {
                let mut bytes = vec![0; len * 2];
                guest.read(data, &mut bytes)?;
                let words: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                    .collect();
                String::from_utf16(&words).map_err(|e| e.to_string())?
            }
            _ => return Err("Unsupported i386 CoreFoundation constant string flags".into()),
        };
        Ok(Cow::Owned(text))
    }

    fn url(&self, token: u64) -> Result<&Path, String> {
        match self.objects.get(&token).map(|object| &object.value) {
            Some(Value::Url(path)) => Ok(path),
            _ => Err("Invalid i386 CoreFoundation URL handle".into()),
        }
    }

    fn bundle(&self, token: u64) -> Result<&Path, String> {
        match self.objects.get(&token).map(|object| &object.value) {
            Some(Value::Bundle(path)) => Ok(path),
            _ => Err("Invalid i386 CoreFoundation bundle handle".into()),
        }
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: Cf32Call,
        call: &GateCall,
        resources: &mut Resources,
    ) -> Result<u64, String> {
        let [a, b, c, d, ..] = call.args;
        match routine {
            Cf32Call::MakeString => {
                default_allocator(a)?;
                let encoding = encoding(c)?;
                let bytes = guest_cstring(guest, b)?;
                let value = if encoding == UTF8 {
                    String::from_utf8(bytes).ok()
                } else {
                    NativeString::decode(&bytes, encoding)
                        .and_then(|native| native.encode(UTF8, bytes.len() * 4))
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                };
                match value {
                    Some(text) => self.insert_string(text),
                    None => Ok(0),
                }
            }
            Cf32Call::FormatString => {
                default_allocator(a)?;
                if b != 0 {
                    return Err("Custom i386 CoreFoundation format options unsupported".into());
                }
                let template = self.string(guest, c)?;
                let result = format_string(guest, call.caller_stack, &template)?;
                self.insert_string(result)
            }
            Cf32Call::GetString => {
                let encoding = encoding(d)?;
                if c > STRING_LIMIT as u64 {
                    return Err("Oversized i386 CoreFoundation string output".into());
                }
                let text = self.string(guest, a)?;
                if c == 0 {
                    return Ok(0);
                }
                let Some(mut result) = encode_text(&text, encoding, c as usize - 1) else {
                    return Ok(0);
                };
                result.push(0);
                guest.write(b, &result)?;
                Ok(1)
            }
            Cf32Call::StringLength => Ok(self.string(guest, a)?.encode_utf16().count() as u64),
            Cf32Call::CompareStrings => {
                if c != 0 {
                    return Err("i386 CoreFoundation string comparison options unsupported".into());
                }
                let first = self.string(guest, a)?;
                let second = self.string(guest, b)?;
                Ok(first.cmp(&second) as i32 as u32 as u64)
            }
            Cf32Call::Retain | Cf32Call::Release => {
                let retain = matches!(routine, Cf32Call::Retain);
                if let Some(object) = self.objects.get_mut(&a) {
                    if retain {
                        object.refs = object
                            .refs
                            .checked_add(1)
                            .ok_or("i386 CoreFoundation retain count overflow")?;
                    } else {
                        object.refs -= 1;
                        if object.refs == 0 {
                            self.objects.remove(&a);
                        }
                    }
                } else {
                    self.string(guest, a)?;
                }
                Ok(if retain { a } else { 0 })
            }
            Cf32Call::MakeUrl => {
                default_allocator(a)?;
                if c > STRING_LIMIT as u64 {
                    return Err("Oversized i386 file URL".into());
                }
                let mut bytes = vec![0; c as usize];
                guest.read(b, &mut bytes)?;
                let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
                let path = PathBuf::from(text);
                if path.as_os_str().as_bytes().contains(&0) || !path.is_absolute() {
                    return Err("Invalid absolute i386 file URL".into());
                }
                self.insert(Value::Url(path))
            }
            Cf32Call::DeleteLastPathComponent => {
                default_allocator(a)?;
                let path = self.url(b)?;
                self.insert(Value::Url(path.parent().unwrap_or(path).to_owned()))
            }
            Cf32Call::UrlPath => {
                let bytes = self.url(a)?.as_os_str().as_bytes();
                if d > STRING_LIMIT as u64 {
                    return Err("Oversized i386 CoreFoundation URL output".into());
                }
                if bytes.len() >= d as usize {
                    return Ok(0);
                }
                let mut output = bytes.to_vec();
                output.push(0);
                guest.write(c, &output)?;
                Ok(1)
            }
            Cf32Call::PathExtension => {
                let extension = self.url(a)?.extension().and_then(|value| value.to_str());
                match extension.filter(|text| !text.is_empty()) {
                    Some(value) => self.insert_string(value.to_owned()),
                    None => Ok(0),
                }
            }
            Cf32Call::UrlFsRef => {
                let Some(path) = resources.resolve_resource(self.url(a)?) else {
                    return Ok(0);
                };
                resources.save_ref(guest, b, path)?;
                Ok(1)
            }
            Cf32Call::MakeBundle => {
                default_allocator(a)?;
                let Some(path) = resources.resolve_resource(self.url(b)?) else {
                    return Ok(0);
                };
                let info = path.join("Contents/Info.plist");
                if !path.is_dir() || regular_file(&info).is_none() {
                    return Ok(0);
                }
                self.insert(Value::Bundle(path))
            }
            Cf32Call::BundleResource => {
                let base = self.bundle(a)?.join("Contents/Resources");
                let Some(base) = resources.resolve_resource(&base) else {
                    return Ok(0);
                };
                let name = self.string(guest, b)?;
                let extension = if c == 0 {
                    Cow::Borrowed("")
                } else {
                    self.string(guest, c)?
                };
                let subdirectory = if d == 0 {
                    Cow::Borrowed("")
                } else {
                    self.string(guest, d)?
                };
                if [&*name, &*extension, &*subdirectory]
                    .iter()
                    .any(|value| !safe_relative(value))
                {
                    return Ok(0);
                }
                let file = if extension.is_empty() {
                    name.into_owned()
                } else {
                    format!("{name}.{extension}")
                };
                let path = base.join(&*subdirectory).join(file);
                let Some(path) = resources
                    .resolve_resource(&path)
                    .filter(|actual| actual.starts_with(&base))
                else {
                    return Ok(0);
                };
                if regular_file(&path).is_none() {
                    return Ok(0);
                }
                self.insert(Value::Url(path))
            }
        }
    }
}

fn take_token(range: &mut Range<u64>) -> Result<u64, String> {
    let token = range.start;
    range.start = token
        .checked_add(16)
        .filter(|&next| next <= range.end && u32::try_from(token).is_ok() && token != 0)
        .ok_or("Out of i386 resource token addresses")?;
    Ok(token)
}

fn default_allocator(token: u64) -> Result<(), String> {
    if token != 0 {
        return Err("Custom i386 CoreFoundation allocator unsupported".into());
    }
    Ok(())
}

fn format_string(guest: &Guest, stack: u64, template: &str) -> Result<String, String> {
    if template.contains('\0') {
        return Err("Embedded NUL in i386 CoreFoundation format".into());
    }
    // The verified VSTGUI path formats a signed int for the bundle ID. Read
    // its cdecl arguments in guest memory and reject unimplemented formats.
    let mut offset = 12; // allocator, options, format
    let mut format = template.chars();
    let mut output = String::new();
    while let Some(character) = format.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        match format.next() {
            Some('%') => output.push('%'),
            Some('d' | 'i') => {
                let address = stack
                    .checked_add(offset)
                    .ok_or("i386 CF format stack overflow")?;
                let mut word = [0; 4];
                guest.read(address, &mut word)?;
                output.push_str(&i32::from_le_bytes(word).to_string());
                offset += 4;
            }
            _ => return Err("Unsupported i386 CoreFoundation formatting conversion".into()),
        }
    }
    Ok(output)
}

fn encoding(value: u64) -> Result<u32, String> {
    match value {
        0 | 0x0201 => Ok(value as u32),
        val if val == u64::from(UTF8) || val == u64::from(ASCII) => Ok(val as u32),
        _ => Err("Unsupported i386 CoreFoundation string encoding".into()),
    }
}

fn encode_text(value: &str, encoding: u32, capacity: usize) -> Option<Vec<u8>> {
    if encoding == UTF8 || encoding == ASCII && value.is_ascii() {
        return (value.len() <= capacity).then(|| value.as_bytes().to_vec());
    }
    if encoding == ASCII {
        return None;
    }
    NativeString::decode(value.as_bytes(), UTF8)?.encode(encoding, capacity)
}

fn safe_relative(value: &str) -> bool {
    !value.contains('\0')
        && Path::new(value)
            .components()
            .all(|item| matches!(item, Component::Normal(_)))
}

fn regular_file(path: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

fn guest_cstring(guest: &Guest, address: u64) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut page = [0; PAGE_SIZE];
    while data.len() < STRING_LIMIT {
        let cursor = address
            .checked_add(data.len() as u64)
            .ok_or("i386 CF string address overflow")?;
        let count =
            (PAGE_SIZE - (cursor % PAGE_SIZE as u64) as usize).min(STRING_LIMIT - data.len());
        guest.read(cursor, &mut page[..count])?;
        if let Some(end) = page[..count].iter().position(|&byte| byte == 0) {
            data.extend_from_slice(&page[..end]);
            return Ok(data);
        }
        data.extend_from_slice(&page[..count]);
    }
    Err("Unterminated i386 CoreFoundation string".into())
}

// QuickTime's 32-bit Graphics Importer maps legacy file identities to
// validated resource paths and decodes still images using host ImageIO.
const FSSPEC_BYTES: usize = 70;
const IMPORTER_LIMIT: usize = 256;
const RESOURCE_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMAGE_PIXELS: usize = 4 * 1024 * 1024;
const BAD_PARAMETER: u64 = (-50i32) as u32 as u64;
const BAD_NAME: u64 = (-37i32) as u32 as u64;
const BAD_FSREF: u64 = (-1401i32) as u32 as u64;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: *const c_void, data: *const u8, length: isize) -> *mut c_void;
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, number_type: isize, value: *mut c_void) -> u8;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyPixelWidth: *const c_void;
    static kCGImagePropertyPixelHeight: *const c_void;

    fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *mut c_void;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageSourceCreateImageAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGImageRelease(image: *const c_void);
}

struct CfOwned(NonNull<c_void>);

impl CfOwned {
    fn new(native: *mut c_void) -> Option<Self> {
        NonNull::new(native).map(Self)
    }
    fn ptr(&self) -> *const c_void {
        self.0.as_ptr()
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.ptr()) };
    }
}

/// A host-only graphics reference. The graphics bridge can wrap it in a
/// separate guest image token without sharing any host address with the guest.
pub(super) struct ResourceImage {
    native: NonNull<c_void>,
    width: usize,
    height: usize,
}

impl ResourceImage {
    pub(super) fn ptr(&self) -> *const c_void {
        self.native.as_ptr()
    }

    pub(super) fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn load(path: &Path, resources: &Resources) -> Result<Option<Self>, String> {
        use std::io::Read;

        let Some(path) = resources.resolve_resource(path) else {
            return Ok(None);
        };
        let Some(file) = regular_file(&path) else {
            return Ok(None);
        };
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        if metadata.len() > RESOURCE_IMAGE_BYTES as u64 {
            return Err("i386 image resource exceeds file limit".into());
        }
        let mut bytes = Vec::new();
        file.take(RESOURCE_IMAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Read i386 image resource: {e}"))?;
        if bytes.len() > RESOURCE_IMAGE_BYTES {
            return Err("i386 image resource exceeds file limit".into());
        }
        let data = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize) };
        let Some(data) = CfOwned::new(data) else {
            return Ok(None);
        };
        let source = unsafe { CGImageSourceCreateWithData(data.ptr(), ptr::null()) };
        let Some(source) = CfOwned::new(source) else {
            return Ok(None);
        };
        let properties =
            unsafe { CGImageSourceCopyPropertiesAtIndex(source.ptr(), 0, ptr::null()) };
        let Some(properties) = CfOwned::new(properties) else {
            return Ok(None);
        };
        let dimension = |key| -> Result<usize, String> {
            let number = unsafe { CFDictionaryGetValue(properties.ptr(), key) };
            let mut value = 0_i64;
            if number.is_null()
                || unsafe { CFNumberGetValue(number, 4, (&mut value as *mut i64).cast()) } == 0
                || !(1..=4096).contains(&value)
            {
                return Err("Invalid i386 image dimensions".into());
            }
            Ok(value as usize)
        };
        let width = dimension(unsafe { kCGImagePropertyPixelWidth })?;
        let height = dimension(unsafe { kCGImagePropertyPixelHeight })?;
        if width * height > MAX_IMAGE_PIXELS {
            return Err("i386 image resource exceeds pixel limit".into());
        }
        let image = unsafe { CGImageSourceCreateImageAtIndex(source.ptr(), 0, ptr::null()) };
        let Some(native) = NonNull::new(image) else {
            return Ok(None);
        };
        let image = Self {
            native,
            width,
            height,
        };
        if (unsafe { CGImageGetWidth(image.ptr()) }, unsafe {
            CGImageGetHeight(image.ptr())
        }) != (width, height)
        {
            return Err("Decoded i386 image dimensions differ from metadata".into());
        }
        Ok(Some(image))
    }
}

impl Drop for ResourceImage {
    fn drop(&mut self) {
        unsafe { CGImageRelease(self.ptr()) };
    }
}

#[derive(Clone, Copy)]
pub(super) enum Image32Call {
    CatalogFsspec,
    OpenImporter,
    SetDataFile,
    CreateImage,
    GetSourceRect,
    SetGWorld,
    Draw,
    Close,
}

impl Image32Call {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::I386 {
            return None;
        }
        Some(match name {
            "_FSGetCatalogInfo" => Self::CatalogFsspec,
            "_GetGraphicsImporterForFile" => Self::OpenImporter,
            "_GraphicsImportSetDataFile" => Self::SetDataFile,
            "_GraphicsImportCreateCGImage" => Self::CreateImage,
            "_GraphicsImportGetSourceRect" => Self::GetSourceRect,
            "_GraphicsImportSetGWorld" => Self::SetGWorld,
            "_GraphicsImportDraw" => Self::Draw,
            "_CloseComponent" => Self::Close,
            _ => return None,
        })
    }
}

pub(super) enum Image32Result {
    Value(u64),
    Export {
        destination: u64,
        image: std::rc::Rc<ResourceImage>,
    },
    BindWorld {
        importer: u64,
        world: u64,
    },
    Draw {
        world: u64,
        image: std::rc::Rc<ResourceImage>,
    },
}

struct Importer {
    path: PathBuf,
    image: Option<std::rc::Rc<ResourceImage>>,
    world: Option<u64>,
}

pub(super) struct Images32 {
    handles: Range<u64>,
    specs: BTreeMap<[u8; FSSPEC_BYTES], PathBuf>,
    directories: BTreeMap<PathBuf, i32>,
    importers: BTreeMap<u64, Importer>,
}

impl Images32 {
    pub(super) fn new(handles: Range<u64>) -> Self {
        Self {
            handles,
            specs: BTreeMap::new(),
            directories: BTreeMap::new(),
            importers: BTreeMap::new(),
        }
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: Image32Call,
        call: &GateCall,
        resources: &Resources,
    ) -> Result<Image32Result, String> {
        let [a, b, c, d, e, f] = call.args;
        let outcome = match routine {
            Image32Call::CatalogFsspec => {
                if b != 0 || c != 0 || d != 0 || f != 0 {
                    return Err("Unimplemented i386 catalog metadata beyond legacy FSSpec".into());
                }
                self.catalog_fsspec(guest, resources, a, e)?
            }
            Image32Call::OpenImporter => {
                let path = self.read_spec(guest, a)?;
                if b == 0 {
                    return Ok(Image32Result::Value(BAD_PARAMETER));
                }
                if self.importers.len() >= IMPORTER_LIMIT {
                    return Err("Too many open i386 graphics importers".into());
                }
                let token = take_token(&mut self.handles)?;
                guest.write(b, &(token as u32).to_le_bytes())?;
                self.importers.insert(
                    token,
                    Importer {
                        path,
                        image: None,
                        world: None,
                    },
                );
                0
            }
            Image32Call::SetDataFile => {
                let path = self.read_spec(guest, b)?;
                let importer = self
                    .importers
                    .get_mut(&a)
                    .ok_or("Unknown i386 graphics importer")?;
                importer.path = path;
                importer.image = None;
                importer.world = None;
                0
            }
            Image32Call::CreateImage => {
                if c != 0 {
                    return Err("Unsupported i386 graphics import flags".into());
                }
                let Some(image) = self.image(resources, a)? else {
                    guest.write(b, &[0; 4])?;
                    return Ok(Image32Result::Value(BAD_PARAMETER));
                };
                return Ok(Image32Result::Export {
                    destination: b,
                    image,
                });
            }
            Image32Call::GetSourceRect => {
                let Some(image) = self.image(resources, a)? else {
                    return Ok(Image32Result::Value(BAD_PARAMETER));
                };
                let (width, height) = image.size();
                let mut rect = [0; 8];
                rect[4..6].copy_from_slice(&(height as i16).to_le_bytes());
                rect[6..8].copy_from_slice(&(width as i16).to_le_bytes());
                guest.write(b, &rect)?;
                0
            }
            Image32Call::SetGWorld => {
                if !self.importers.contains_key(&a) || b == 0 || c != 0 {
                    return Err("Unsupported i386 graphics import draw destination".into());
                }
                // The graphics bridge owns GWorld handles and validates the
                // destination before calling bind_world to commit the change.
                return Ok(Image32Result::BindWorld {
                    importer: a,
                    world: b,
                });
            }
            Image32Call::Draw => {
                let world = self
                    .importers
                    .get(&a)
                    .and_then(|value| value.world)
                    .ok_or("i386 graphics importer has no destination world")?;
                let image = self
                    .image(resources, a)?
                    .ok_or("i386 graphics importer has no image")?;
                return Ok(Image32Result::Draw { world, image });
            }
            Image32Call::Close => {
                self.importers
                    .remove(&a)
                    .ok_or("Unknown i386 graphics importer")?;
                0
            }
        };
        Ok(Image32Result::Value(outcome))
    }

    /// Store a destination verified by the GWorld owner.
    pub(super) fn bind_world(&mut self, importer: u64, world: u64) -> Result<(), String> {
        self.importers
            .get_mut(&importer)
            .ok_or("Unknown i386 graphics importer")?
            .world = Some(world);
        Ok(())
    }

    fn read_spec(&self, guest: &Guest, address: u64) -> Result<PathBuf, String> {
        let mut record = [0; FSSPEC_BYTES];
        guest.read(address, &mut record)?;
        self.specs
            .get(&record)
            .cloned()
            .ok_or_else(|| "Unknown i386 guest FSSpec".into())
    }

    fn catalog_fsspec(
        &mut self,
        guest: &mut Guest,
        resources: &Resources,
        reference: u64,
        destination: u64,
    ) -> Result<u64, String> {
        if destination == 0 {
            return Ok(BAD_PARAMETER);
        }
        let Some(path) = resources
            .find_ref(guest, reference)?
            .and_then(|path| resources.resolve_resource(path))
        else {
            return Ok(BAD_FSREF);
        };
        let Some((Some(parent), Some(filename))) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| (path.parent(), encode_text(name, 0, 63)))
        else {
            return Ok(BAD_NAME);
        };
        if self.specs.len() >= OBJECT_LIMIT || self.directories.len() >= OBJECT_LIMIT {
            return Err("Too many legacy i386 file identities".into());
        }
        let next = self.directories.len() as i32 + 1;
        let directory = *self.directories.entry(parent.to_owned()).or_insert(next);
        let mut record = [0; FSSPEC_BYTES];
        record[..2].copy_from_slice(&1_i16.to_le_bytes());
        record[2..6].copy_from_slice(&directory.to_le_bytes());
        record[6] = filename.len() as u8;
        record[7..7 + filename.len()].copy_from_slice(&filename);
        guest.write(destination, &record)?;
        self.specs.insert(record, path);
        Ok(0)
    }

    fn image(
        &mut self,
        resources: &Resources,
        token: u64,
    ) -> Result<Option<std::rc::Rc<ResourceImage>>, String> {
        let importer = self
            .importers
            .get(&token)
            .ok_or("Unknown i386 graphics importer")?;
        if let Some(image) = &importer.image {
            return Ok(Some(image.clone()));
        }
        let Some(image) = ResourceImage::load(&importer.path, resources)? else {
            return Ok(None);
        };
        let existing: usize = self
            .importers
            .values()
            .filter_map(|entry| entry.image.as_ref())
            .map(|image| image.width * image.height)
            .sum();
        if existing + image.width * image.height > MAX_IMAGE_PIXELS * 4 {
            return Err("i386 graphics importer pixel budget exceeded".into());
        }
        let image = std::rc::Rc::new(image);
        self.importers.get_mut(&token).unwrap().image = Some(image.clone());
        Ok(Some(image))
    }
}
