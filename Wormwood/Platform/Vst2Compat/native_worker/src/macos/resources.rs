//! Read-only resource paths and Carbon queries for isolated plug-ins.
use super::{
    guest::{GateCall, Guest},
    macho::Architecture,
};
use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr, OsString, c_void},
    fs::OpenOptions,
    ops::Range,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
    ptr::{self, NonNull},
};

const NOT_FOUND: i32 = -43;
const BAD_FSREF: i32 = -1401;
const NOT_A_FOLDER: i32 = -1407;
const MAX_REFERENCES: usize = 4096;
const MAX_ITERATORS: usize = 64;
const MAX_BATCH: usize = 256;
const CATALOG_FIELDS: u32 = 0x000b_ffff;
const CATALOG_BYTES: usize = 148;
const FSREF_BYTES: usize = 80;
const UNICODE_NAME_BYTES: usize = 512;

// CarbonCore's Files.h packs FSCatalogInfo and HFSUniStr255 to 2-byte alignment.
#[repr(C, align(2))]
#[derive(Clone, Copy)]
struct Packed<const N: usize>([u8; N]);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSFindFolder(volume: i16, folder_type: u32, create: u8, reference: *mut u8) -> i16;
    fn FSRefMakePath(reference: *const u8, path: *mut u8, capacity: u32) -> i32;
    fn FSPathMakeRefWithOptions(
        path: *const u8,
        options: u32,
        reference: *mut u8,
        directory: *mut u8,
    ) -> i32;
    fn FSOpenIterator(reference: *const u8, flags: u32, iterator: *mut *mut c_void) -> i16;
    fn FSCloseIterator(iterator: *mut c_void) -> i16;
    fn FSGetCatalogInfoBulk(
        iterator: *mut c_void,
        maximum: usize,
        actual: *mut usize,
        changed: *mut u8,
        fields: u32,
        catalog: *mut Packed<CATALOG_BYTES>,
        references: *mut [u8; FSREF_BYTES],
        specs: *mut c_void,
        names: *mut Packed<UNICODE_NAME_BYTES>,
    ) -> i16;
    fn TickCount() -> u32;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetDblTime() -> u32;
}

pub(super) struct ResourcePaths {
    bundle: Option<PathBuf>,
    overlay: Option<PathBuf>,
}

impl ResourcePaths {
    pub(super) fn new(plugin: &Path, explicit_root: Option<&Path>) -> Result<Self, String> {
        let plugin = plugin.canonicalize().map_err(|e| e.to_string())?;
        let bundle = plugin
            .ancestors()
            .find(|path| path.extension() == Some(OsStr::new("vst")) && path.is_dir())
            .map(Path::to_path_buf);
        let overlay = explicit_root
            .map(|path| {
                path.canonicalize()
                    .map_err(|e| format!("Resource root: {e}"))
            })
            .transpose()?;
        if overlay.as_ref().is_some_and(|path| !path.is_dir()) {
            return Err("VST2 resource root must be a directory".into());
        }
        Ok(Self { bundle, overlay })
    }

    pub(super) fn resolve(&self, path: &Path) -> Option<PathBuf> {
        let contained = |root: &Path, candidate: &Path| {
            candidate
                .canonicalize()
                .ok()
                .filter(|path| path.starts_with(root))
        };
        if path.is_absolute() {
            if let Some(resource) = self.overlay.as_ref().and_then(|root| {
                let relative = path.strip_prefix("/").ok()?;
                contained(root, &root.join(relative)).or_else(|| {
                    path.starts_with(root)
                        .then(|| contained(root, path))
                        .flatten()
                })
            }) {
                return Some(resource);
            }
            return self.bundle.as_ref().and_then(|root| contained(root, path));
        }
        self.bundle.as_ref().and_then(|root| {
            contained(root, &root.join("Contents/Resources").join(path))
                .or_else(|| contained(root, &root.join(path)))
        })
    }

    fn allows_canonical(&self, path: &Path) -> bool {
        let allowed = [self.bundle.as_deref(), self.overlay.as_deref()]
            .into_iter()
            .flatten()
            .any(|root| path.starts_with(root));
        allowed && path.canonicalize().is_ok_and(|canonical| canonical == path)
    }

    fn has_classic_files(&self) -> Result<bool, String> {
        let Some(bundle) = &self.bundle else {
            return Ok(false);
        };
        let contents = bundle.join("Contents/Resources");
        // Treat a missing Resources directory as empty. Propagate other
        // inspection failures so the guest does not receive a false negative.
        let entries = match contents.read_dir() {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(format!("Read VST2 bundle resources: {e}")),
        };
        for entry in entries {
            if entry.map_err(|e| e.to_string())?.path().extension() == Some(OsStr::new("rsrc")) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Clone, Copy)]
pub(super) enum ResourceCall {
    FindFolder,
    RefPath,
    PathRef,
    OpenIterator,
    CloseIterator,
    CatalogInfoBulk,
    GetResource,
    ResourceError,
    ResourceFile,
    UseResourceFile,
    Alert,
    TickCount,
    DoubleClickTime,
    ImageCount,
    ImageHeader,
    ImageSlide,
}

impl ResourceCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        Some(match name {
            "_FSFindFolder" => Self::FindFolder,
            "_FSRefMakePath" => Self::RefPath,
            "_FSPathMakeRef" => Self::PathRef,
            "_FSOpenIterator" if arch == Architecture::X86_64 => Self::OpenIterator,
            "_FSCloseIterator" if arch == Architecture::X86_64 => Self::CloseIterator,
            "_FSGetCatalogInfoBulk" if arch == Architecture::X86_64 => Self::CatalogInfoBulk,
            "_GetResource" if arch == Architecture::I386 => Self::GetResource,
            "_ResError" if arch == Architecture::I386 => Self::ResourceError,
            "_CurResFile" if arch == Architecture::I386 => Self::ResourceFile,
            "_UseResFile" if arch == Architecture::I386 => Self::UseResourceFile,
            "_StandardAlert" if arch == Architecture::I386 => Self::Alert,
            "_TickCount" => Self::TickCount,
            "_GetDblTime" if arch == Architecture::I386 => Self::DoubleClickTime,
            "__dyld_image_count" => Self::ImageCount,
            "__dyld_get_image_header" => Self::ImageHeader,
            "__dyld_get_image_vmaddr_slide" => Self::ImageSlide,
            _ => return None,
        })
    }
}

pub(super) struct Resources {
    paths: ResourcePaths,
    classic_files: bool,
    resource_error: i32,
    references: BTreeMap<u64, PathBuf>,
    iterators: BTreeMap<u64, DirectoryIterator>,
    iterator_tokens: Range<u64>,
    image_headers: Vec<Option<u64>>,
}

struct DirectoryIterator {
    pointer: NonNull<c_void>,
    native_ref: [u8; FSREF_BYTES],
    closed: bool,
}

impl DirectoryIterator {
    fn close(&mut self) -> i16 {
        let status = unsafe { FSCloseIterator(self.pointer.as_ptr()) };
        self.closed = status == 0;
        status
    }
}

impl Drop for DirectoryIterator {
    fn drop(&mut self) {
        if !self.closed {
            self.close();
        }
    }
}

impl Resources {
    pub(super) fn new(
        paths: ResourcePaths,
        image_headers: Vec<Option<u64>>,
        iterator_tokens: Range<u64>,
    ) -> Result<Self, String> {
        let classic_files = paths.has_classic_files()?;
        Ok(Self {
            paths,
            classic_files,
            resource_error: 0,
            references: BTreeMap::new(),
            iterators: BTreeMap::new(),
            iterator_tokens,
            image_headers,
        })
    }

    fn save_ref(&mut self, guest: &mut Guest, address: u64, path: PathBuf) -> Result<(), String> {
        if self.references.len() >= MAX_REFERENCES {
            return Err("Too many guest file references".into());
        }
        let token = self.references.len() as u64 + 1;
        let mut reference = [0; FSREF_BYTES];
        reference[..8].copy_from_slice(b"SLMFSREF");
        reference[8..16].copy_from_slice(&token.to_le_bytes());
        guest.write(address, &reference)?;
        self.references.insert(token, path);
        Ok(())
    }

    pub(super) fn find_ref(&self, guest: &Guest, address: u64) -> Result<Option<&Path>, String> {
        let mut reference = [0; FSREF_BYTES];
        guest.read(address, &mut reference)?;
        if &reference[..8] != b"SLMFSREF" || reference[16..].iter().any(|&byte| byte != 0) {
            return Ok(None);
        }
        let token = u64::from_le_bytes(reference[8..16].try_into().unwrap());
        Ok(self.references.get(&token).map(PathBuf::as_path))
    }

    pub(super) fn resolve_resource(&self, path: &Path) -> Option<PathBuf> {
        self.paths.resolve(path)
    }

    fn open_iterator(&mut self, guest: &mut Guest, args: [u64; 6]) -> Result<u64, String> {
        let [reference, flags, destination, ..] = args;
        let Some(path) = self.find_ref(guest, reference)? else {
            return Ok(signed(BAD_FSREF));
        };
        if !self.paths.allows_canonical(path) {
            return Ok(signed(BAD_FSREF));
        }
        if flags as u32 != 0 {
            return Err("Only flat read-only guest directory iteration is supported".into());
        }
        let token = self.iterator_tokens.start;
        let next = token
            .checked_add(16)
            .filter(|&next| next <= self.iterator_tokens.end)
            .ok_or("Out of guest directory iterator token addresses")?;
        if self.iterators.len() >= MAX_ITERATORS {
            return Err("Too many open guest directory iterators".into());
        }
        // Use a fresh, local FSRef. Disallow symlinks introduced since path
        // resolution and verify the path Carbon associated with the ref.
        let path_c = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let _directory_file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_DIRECTORY | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.raw_os_error() == Some(libc::ENOTDIR) => return Ok(signed(NOT_A_FOLDER)),
            Err(_) => return Ok(signed(BAD_FSREF)),
        };
        let mut native_ref = [0; FSREF_BYTES];
        let status = unsafe {
            FSPathMakeRefWithOptions(
                path_c.as_ptr().cast(),
                1,
                native_ref.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        if status != 0 {
            return Ok(signed(status));
        }
        if !native_path(&native_ref).is_ok_and(|actual| actual == path) {
            return Ok(signed(BAD_FSREF));
        }
        let mut native = ptr::null_mut();
        let status = unsafe { FSOpenIterator(native_ref.as_ptr(), 0, &mut native) };
        if status != 0 {
            return Ok(signed(i32::from(status)));
        }
        let iterator = DirectoryIterator {
            pointer: NonNull::new(native).ok_or("Native directory iterator was empty")?,
            native_ref,
            closed: false,
        };
        guest.write(destination, &token.to_le_bytes())?;
        self.iterators.insert(token, iterator);
        self.iterator_tokens.start = next;
        Ok(0)
    }

    fn close_iterator(&mut self, token: u64) -> Result<u64, String> {
        let iterator = self
            .iterators
            .get_mut(&token)
            .ok_or("Unknown guest directory iterator")?;
        let status = iterator.close();
        if status == 0 {
            self.iterators.remove(&token);
        }
        Ok(signed(i32::from(status)))
    }

    fn catalog_info_bulk(&mut self, guest: &mut Guest, call: &GateCall) -> Result<u64, String> {
        let [
            token,
            maximum,
            actual_addr,
            changed_addr,
            fields,
            catalog_addr,
        ] = call.args;
        let iterator = self
            .iterators
            .get(&token)
            .ok_or("Unknown guest directory iterator")?;
        if !(1..=MAX_BATCH as u64).contains(&maximum) {
            return Err("Guest directory batch must contain 1..256 entries".into());
        }
        let fields = fields as u32;
        if fields & !CATALOG_FIELDS != 0 {
            return Err("Unsupported guest directory catalog fields".into());
        }
        let mut spilled = [0; 24];
        guest.read(call.caller_stack, &mut spilled)?;
        let stack_word =
            |offset| u64::from_le_bytes(spilled[offset..offset + 8].try_into().unwrap());
        // Skip the legacy FSSpec output slot. As in the x86-64 Python worker,
        // request the real native batch with NULL for that output and leave
        // the guest's FSSpec storage untouched.
        let (refs_addr, names_addr) = (stack_word(0), stack_word(16));
        let Ok(directory) = native_path(&iterator.native_ref) else {
            return Ok(signed(BAD_FSREF));
        };
        if !self.paths.allows_canonical(&directory) {
            return Ok(signed(BAD_FSREF));
        }

        let maximum = maximum as usize;
        let size = |address: u64| if address == 0 { 0 } else { maximum };
        let mut catalog = vec![Packed([0; CATALOG_BYTES]); size(catalog_addr)];
        let mut references = vec![[0; FSREF_BYTES]; size(refs_addr)];
        let mut names = vec![Packed([0; UNICODE_NAME_BYTES]); size(names_addr)];
        let (mut actual, mut changed) = (0, 0);
        let status = unsafe {
            FSGetCatalogInfoBulk(
                iterator.pointer.as_ptr(),
                maximum,
                &mut actual,
                &mut changed,
                fields,
                optional_buffer(&mut catalog),
                optional_buffer(&mut references),
                ptr::null_mut(),
                optional_buffer(&mut names),
            )
        };
        if actual > maximum {
            return Err("Native directory API returned an oversized batch".into());
        }
        if catalog
            .iter()
            .take(actual)
            .any(|record| record.0[68..76].iter().any(|&byte| byte != 0))
        {
            return Err("Unexpected native file security object".into());
        }
        if !references.is_empty() && actual > MAX_REFERENCES - self.references.len() {
            return Err("Too many guest file references".into());
        }
        guest.write(actual_addr, &(actual as u64).to_le_bytes())?;
        if changed_addr != 0 {
            guest.write(changed_addr, &[changed])?;
        }
        for i in 0..actual {
            if catalog_addr != 0 {
                guest.write(record_addr(catalog_addr, i, CATALOG_BYTES)?, &catalog[i].0)?;
            }
            if refs_addr != 0 {
                let path = native_path(&references[i])
                    .map_err(|status| format!("Read native file reference: {status}"))?;
                if path.parent() != Some(directory.as_path()) {
                    return Err("Native file reference left the requested directory".into());
                }
                self.save_ref(guest, record_addr(refs_addr, i, FSREF_BYTES)?, path)?;
            }
            if names_addr != 0 {
                guest.write(record_addr(names_addr, i, UNICODE_NAME_BYTES)?, &names[i].0)?;
            }
        }
        // Carbon may return errFSNoMoreItems alongside a nonempty last batch.
        Ok(signed(i32::from(status)))
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: ResourceCall,
        call: &GateCall,
    ) -> Result<u64, String> {
        let [a, b, c, d, e, _] = call.args;
        let outcome = match routine {
            ResourceCall::FindFolder => {
                if c as u8 != 0 {
                    return Err("The VST2 worker cannot create folders".into());
                }
                // Native pointers always point to local storage. Only an
                // opaque copied reference may cross into the Intel guest.
                let mut native = [0; FSREF_BYTES];
                let status = unsafe { FSFindFolder(a as i16, b as u32, 0, native.as_mut_ptr()) };
                if status != 0 {
                    return Ok(signed(i32::from(status)));
                }
                let mut path = [0; 4096];
                let status =
                    unsafe { FSRefMakePath(native.as_ptr(), path.as_mut_ptr(), path.len() as u32) };
                if status != 0 {
                    return Ok(signed(status));
                }
                let size = path
                    .iter()
                    .position(|&byte| byte == 0)
                    .ok_or("Unterminated host folder path")?;
                self.save_ref(
                    guest,
                    d,
                    PathBuf::from(OsString::from_vec(path[..size].to_vec())),
                )?;
                0
            }
            ResourceCall::RefPath => {
                let Some(path) = self.find_ref(guest, a)? else {
                    return Ok(signed(BAD_FSREF));
                };
                let bytes = path.as_os_str().as_bytes();
                if !(1..=65536).contains(&c) {
                    return Err("Invalid guest FSRef path buffer size".into());
                }
                if bytes.len() as u64 >= c {
                    return Ok(signed(-2110));
                }
                let mut output = bytes.to_vec();
                output.push(0);
                guest.write(b, &output)?;
                0
            }
            ResourceCall::PathRef => {
                let path = guest_path(guest, a)?;
                let Some(path) = self.paths.resolve(&path) else {
                    return Ok(signed(NOT_FOUND));
                };
                let directory = path.is_dir();
                self.save_ref(guest, b, path)?;
                if c != 0 {
                    guest.write(c, &[u8::from(directory)])?;
                }
                0
            }
            ResourceCall::OpenIterator => return self.open_iterator(guest, call.args),
            ResourceCall::CloseIterator => return self.close_iterator(a),
            ResourceCall::CatalogInfoBulk => return self.catalog_info_bulk(guest, call),
            ResourceCall::GetResource => {
                if self.classic_files {
                    return Err("Classic VST2 resource-file decoding has not been ported".into());
                }
                self.resource_error = -192; // resNotFound in an empty resource chain.
                0
            }
            ResourceCall::ResourceError => return Ok(signed(self.resource_error)),
            ResourceCall::ResourceFile => 0,
            ResourceCall::UseResourceFile => {
                self.resource_error = if a as u16 == 0 { 0 } else { -193 };
                0
            }
            ResourceCall::Alert => {
                // An isolated audio worker has no modal UI. Validate the
                // Pascal string arguments, then report the cancellation.
                for address in [b, c].into_iter().filter(|&value| value != 0) {
                    let mut length = [0];
                    guest.read(address, &mut length)?;
                    let mut text = [0; 255];
                    guest.read(address + 1, &mut text[..usize::from(length[0])])?;
                }
                if e != 0 {
                    guest.write(e, &[0; 2])?;
                }
                return Ok(signed(-128));
            }
            ResourceCall::TickCount => unsafe { TickCount().into() },
            ResourceCall::DoubleClickTime => unsafe { GetDblTime().into() },
            ResourceCall::ImageCount => self.image_headers.len() as u64,
            ResourceCall::ImageHeader => self
                .image_headers
                .get(a as u32 as usize)
                .copied()
                .flatten()
                .unwrap_or(0),
            ResourceCall::ImageSlide => 0, // Images run at their preferred guest addresses.
        };
        Ok(outcome)
    }
}

fn native_path(reference: &[u8; FSREF_BYTES]) -> Result<PathBuf, i32> {
    let mut path = [0; 4096];
    let status = unsafe { FSRefMakePath(reference.as_ptr(), path.as_mut_ptr(), path.len() as u32) };
    if status != 0 {
        return Err(status);
    }
    let size = path.iter().position(|&byte| byte == 0).ok_or(BAD_FSREF)?;
    Ok(PathBuf::from(OsString::from_vec(path[..size].to_vec())))
}

fn optional_buffer<T>(storage: &mut [T]) -> *mut T {
    if storage.is_empty() {
        ptr::null_mut()
    } else {
        storage.as_mut_ptr()
    }
}

fn record_addr(base: u64, index: usize, width: usize) -> Result<u64, String> {
    base.checked_add((index * width) as u64)
        .ok_or_else(|| "Guest directory output address overflow".into())
}

fn signed(status: i32) -> u64 {
    status as i64 as u64
}

fn guest_path(guest: &Guest, start: u64) -> Result<PathBuf, String> {
    let mut bytes = Vec::new();
    for offset in 0..4096 {
        let mut byte = [0];
        guest.read(
            start
                .checked_add(offset)
                .ok_or("Guest file path address overflow")?,
            &mut byte,
        )?;
        if byte[0] == 0 {
            return Ok(PathBuf::from(OsString::from_vec(bytes)));
        }
        bytes.push(byte[0]);
    }
    Err("Unterminated guest file path".into())
}
