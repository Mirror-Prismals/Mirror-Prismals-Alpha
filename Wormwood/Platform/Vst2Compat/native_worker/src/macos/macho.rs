//! Bounded Intel Mach-O inspection. All VM addresses belong to the guest.
//! Keep images at their preferred addresses and let the runtime resolve imports.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    ops::Range,
    path::{Component, Path, PathBuf},
    process::Command,
};

const MAX_IMAGE: usize = 256 * 1024 * 1024;
const MAX_RECORDS: usize = 1_000_000;
const MH_DYLIB: u32 = 6;
const MH_BUNDLE: u32 = 8;
const LC_SYMTAB: u32 = 2;
const LC_DYSYMTAB: u32 = 11;
const LC_ID_DYLIB: u32 = 13;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Architecture {
    X86_64,
    I386,
}

impl Architecture {
    fn from_cpu(cpu: u32) -> Option<Self> {
        match cpu {
            0x01000007 => Some(Self::X86_64),
            7 => Some(Self::I386),
            _ => None,
        }
    }

    pub(super) fn pointer_size(self) -> usize {
        match self {
            Self::X86_64 => 8,
            Self::I386 => 4,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::I386 => "i386",
        }
    }
}

pub(super) struct Segment {
    pub(super) address: u64,
    pub(super) size: u64,
    pub(super) offset: usize,
    pub(super) file_size: usize,
    pub(super) protection: u32,
}

pub(super) struct Binding {
    pub(super) address: u64,
    pub(super) name: String,
    pub(super) addend: i64,
    pub(super) weak: bool,
}

pub(super) struct Image {
    pub(super) data: Vec<u8>,
    pub(super) arch: Architecture,
    pub(super) segments: Vec<Segment>,
    /// VST entry address, or zero for a guest support library.
    pub(super) entry: u64,
    /// Addresses of initializer pointers, dereferenced after binding.
    pub(super) initializers: Vec<u64>,
    pub(super) bindings: Vec<Binding>,
    /// i386 indirect executable entries to patch with a five-byte relative jump.
    pub(super) stub_bindings: Vec<Binding>,
    pub(super) imports: Vec<String>,
    pub(super) symbols: BTreeMap<String, u64>,
    pub(super) exports: BTreeMap<String, u64>,
    pub(super) weak_definitions: BTreeSet<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum ImageKind {
    Plugin,
    Library,
}

impl Image {
    pub(super) fn load(path: &Path, requested: Option<Architecture>) -> Result<Self, String> {
        let path = bundle_executable(path)?;
        Self::load_file(&path, requested, ImageKind::Plugin)
    }

    /// Inspect a support library for the same Intel ABI as its plug-in. Its
    /// exports and initializers use their preferred guest addresses.
    pub(super) fn load_library(path: &Path, arch: Architecture) -> Result<Self, String> {
        Self::load_file(path, Some(arch), ImageKind::Library)
    }

    fn load_file(
        path: &Path,
        requested: Option<Architecture>,
        kind: ImageKind,
    ) -> Result<Self, String> {
        let metadata = path
            .metadata()
            .map_err(|error| format!("Inspect Intel Mach-O: {error}"))?;
        if !metadata.is_file() {
            return Err("Intel Mach-O must be a regular file".into());
        }
        if metadata.len() > MAX_IMAGE as u64 {
            return Err("Intel Mach-O exceeds file size limit".into());
        }
        let file = File::open(path).map_err(|error| format!("Open Intel Mach-O: {error}"))?;
        let mut data = Vec::new();
        file.take(MAX_IMAGE as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|error| format!("Read Intel Mach-O: {error}"))?;
        if data.len() > MAX_IMAGE {
            return Err("Intel Mach-O exceeds file size limit".into());
        }
        let (arch, selected) = select_slice(&data, requested)?;
        if selected.len() != data.len() {
            let size = selected.len();
            data.copy_within(selected, 0);
            data.truncate(size);
        }
        parse_image(data, arch, kind)
    }

    fn segment_at(&self, address: u64, size: u64) -> Result<&Segment, String> {
        self.segments
            .iter()
            .find(|segment| {
                address
                    .checked_sub(segment.address)
                    .is_some_and(|offset| offset <= segment.size && size <= segment.size - offset)
            })
            .ok_or_else(|| "Relocation target outside Mach-O image".into())
    }

    fn pointer_at(&self, address: u64) -> Result<i64, String> {
        let width = self.arch.pointer_size();
        let segment = self.segment_at(address, width as u64)?;
        let offset = (address - segment.address) as usize;
        let mut bytes = [0; 8];
        if offset < segment.file_size {
            let available = width.min(segment.file_size - offset);
            bytes[..available].copy_from_slice(read(
                &self.data,
                segment.offset + offset,
                available,
            )?);
        }
        Ok(i64::from_le_bytes(bytes))
    }
}

fn bundle_executable(path: &Path) -> Result<PathBuf, String> {
    let resolved = path
        .canonicalize()
        .map_err(|error| format!("Resolve VST2 path: {error}"))?;
    if !resolved.is_dir() {
        return Ok(resolved);
    }
    let info = resolved.join("Contents/Info.plist");
    if info
        .metadata()
        .map_err(|error| format!("Read VST2 bundle Info.plist: {error}"))?
        .len()
        > 1024 * 1024
    {
        return Err("Oversized VST2 bundle Info.plist".into());
    }
    // The system's read-only plist parser supports binary and XML. It never
    // loads the bundle or invokes any executable named by its contents.
    let output = Command::new("/usr/bin/plutil")
        .args([
            "-extract",
            "CFBundleExecutable",
            "raw",
            "-expect",
            "string",
            "-n",
            "--",
        ])
        .arg(info)
        .output()
        .map_err(|error| format!("Inspect VST2 bundle Info.plist: {error}"))?;
    if !output.status.success() {
        return Err("VST2 bundle has no valid CFBundleExecutable".into());
    }
    let name = std::str::from_utf8(&output.stdout).map_err(|_| "Invalid VST2 executable name")?;
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(Component::Normal(part)) if part == name)
        || components.next().is_some()
        || name.contains('\0')
    {
        return Err("VST2 bundle has no valid CFBundleExecutable".into());
    }
    let binary = resolved
        .join("Contents/MacOS")
        .join(name)
        .canonicalize()
        .map_err(|error| format!("Resolve VST2 bundle executable: {error}"))?;
    if !binary.starts_with(resolved) {
        return Err("VST2 executable escapes its bundle".into());
    }
    Ok(binary)
}

fn read(data: &[u8], offset: usize, size: usize) -> Result<&[u8], String> {
    data.get(offset..offset.saturating_add(size))
        .filter(|bytes| bytes.len() == size)
        .ok_or_else(|| "Truncated or out-of-range Mach-O data".into())
}

fn word(data: &[u8], offset: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        read(data, offset, 4)?.try_into().unwrap(),
    ))
}

fn wide(data: &[u8], offset: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(
        read(data, offset, 8)?.try_into().unwrap(),
    ))
}

fn cstring(data: &[u8], offset: usize) -> Result<(&[u8], usize), String> {
    let rest = data.get(offset..).ok_or("Mach-O string is out of range")?;
    let length = rest
        .iter()
        .take(16384)
        .position(|&byte| byte == 0)
        .ok_or("Unterminated or oversized Mach-O string")?;
    Ok((&rest[..length], offset + length + 1))
}

fn select_slice(
    data: &[u8],
    requested: Option<Architecture>,
) -> Result<(Architecture, Range<usize>), String> {
    let (big_endian, fat64) = match read(data, 0, 4)? {
        [0xca, 0xfe, 0xba, 0xbe] => (true, false),
        [0xbe, 0xba, 0xfe, 0xca] => (false, false),
        [0xca, 0xfe, 0xba, 0xbf] => (true, true),
        [0xbf, 0xba, 0xfe, 0xca] => (false, true),
        _ => {
            let arch = Architecture::from_cpu(word(data, 4)?)
                .ok_or("Mach-O has no supported Intel architecture")?;
            if requested.is_some_and(|expected| expected != arch)
                || word(data, 0)?
                    != match arch {
                        Architecture::X86_64 => 0xfeedfacf,
                        Architecture::I386 => 0xfeedface,
                    }
            {
                return Err(
                    "Mach-O does not match the requested little-endian Intel architecture".into(),
                );
            }
            return Ok((arch, 0..data.len()));
        }
    };
    let word = |offset| {
        let value = word(data, offset)?;
        Ok::<_, String>(if big_endian {
            value.swap_bytes()
        } else {
            value
        })
    };
    let field = |offset| {
        if fat64 {
            let value = wide(data, offset)?;
            Ok(if big_endian {
                value.swap_bytes()
            } else {
                value
            })
        } else {
            word(offset).map(u64::from)
        }
    };
    let count = word(4)? as usize;
    if count > 64 {
        return Err("Too many Mach-O universal slices".into());
    }
    let stride = if fat64 { 32 } else { 20 };
    let table_end = 8 + count * stride;
    read(data, 0, table_end)?;
    let mut x64 = None;
    let mut x86 = None;
    for index in 0..count {
        let row = 8 + index * stride;
        let cpu = word(row)?;
        let start = usize::try_from(field(row + 8)?).map_err(|_| "Mach-O slice offset overflow")?;
        let size = usize::try_from(field(row + if fat64 { 16 } else { 12 })?)
            .map_err(|_| "Mach-O slice size overflow")?;
        if start < table_end || size < 8 {
            return Err("Invalid Mach-O universal slice bounds".into());
        }
        read(data, start, size)?;
        let selection = start..start + size;
        match Architecture::from_cpu(cpu) {
            Some(Architecture::X86_64) => {
                x64.get_or_insert(selection);
            }
            Some(Architecture::I386) => {
                x86.get_or_insert(selection);
            }
            None => {}
        }
    }
    let choice = match requested {
        Some(Architecture::X86_64) => x64.map(|selection| (Architecture::X86_64, selection)),
        Some(Architecture::I386) => x86.map(|selection| (Architecture::I386, selection)),
        None => x64
            .map(|selection| (Architecture::X86_64, selection))
            .or_else(|| x86.map(|selection| (Architecture::I386, selection))),
    };
    choice.ok_or_else(|| "Universal Mach-O has no matching Intel slice".into())
}

struct IndirectSection {
    address: u64,
    count: usize,
    first: usize,
    stub: bool,
}

struct Symbol {
    name: String,
    kind: u8,
    value: u64,
}

#[derive(Default)]
struct ClassicDyld {
    rebase: Range<usize>,
    bindings: Range<usize>,
    weak_bindings: Range<usize>,
    lazy_bindings: Range<usize>,
}

fn parse_image(data: Vec<u8>, arch: Architecture, role: ImageKind) -> Result<Image, String> {
    let width = arch.pointer_size();
    let is_64 = width == 8;
    let magic = if is_64 { 0xfeedfacf } else { 0xfeedface };
    if word(&data, 0)? != magic || Architecture::from_cpu(word(&data, 4)?) != Some(arch) {
        return Err("Invalid selected Mach-O slice header".into());
    }
    let kind = word(&data, 12)?;
    match role {
        ImageKind::Plugin if !matches!(kind, MH_DYLIB | MH_BUNDLE) => {
            return Err("VST2 image must be MH_BUNDLE or MH_DYLIB".into());
        }
        ImageKind::Library if kind != MH_DYLIB => {
            return Err("VST2 support library must be MH_DYLIB".into());
        }
        _ => {}
    }
    let count = word(&data, 16)? as usize;
    let command_length = word(&data, 20)? as usize;
    let flags = word(&data, 24)?;
    if flags & 0x10 != 0 || count > 4096 {
        return Err("Unsupported prebound image or excess Mach-O commands".into());
    }
    let command_offset = if is_64 { 32 } else { 28 };
    read(&data, command_offset, command_length)?;
    let mut image = Image {
        data,
        arch,
        segments: Vec::new(),
        entry: 0,
        initializers: Vec::new(),
        bindings: Vec::new(),
        stub_bindings: Vec::new(),
        imports: Vec::new(),
        symbols: BTreeMap::new(),
        exports: BTreeMap::new(),
        weak_definitions: BTreeSet::new(),
    };
    // Borrow the original byte storage independently while filling load records.
    let data = std::mem::take(&mut image.data);
    let commands = read(&data, command_offset, command_length)?;
    let mut position = 0;
    let mut symtab = None;
    let mut dysymtab = None;
    let mut dyld = None;
    let mut has_library_id = false;
    let mut indirect = Vec::new();
    for _ in 0..count {
        let cmd = word(commands, position)?;
        let size = word(commands, position + 4)? as usize;
        if size < 8 || !size.is_multiple_of(width) {
            return Err("Invalid Mach-O load command size".into());
        }
        let command = read(commands, position, size)?;
        match cmd {
            0x19 if is_64 => parse_segment(&mut image, &data, command, &mut indirect)?,
            1 if !is_64 => parse_segment(&mut image, &data, command, &mut indirect)?,
            0x19 | 1 => return Err("Mach-O segment width does not match selected Intel ABI".into()),
            LC_SYMTAB => {
                if symtab.replace(read(command, 8, 16)?).is_some() {
                    return Err("Duplicate Mach-O symbol table".into());
                }
            }
            LC_DYSYMTAB => {
                let table: [u8; 80] = read(command, 0, 80)?.try_into().unwrap();
                if dysymtab.replace(table).is_some() {
                    return Err("Duplicate Mach-O dynamic symbol table".into());
                }
            }
            0xc | 0x80000018 | 0x8000001f | 0x80000023 => {
                let offset = word(command, 8)? as usize;
                if offset < 24 {
                    return Err("Invalid Mach-O dylib name offset".into());
                }
                cstring(command, offset)?;
            }
            LC_ID_DYLIB if role == ImageKind::Library => {
                let offset = word(command, 8)? as usize;
                if has_library_id || offset < 24 || cstring(command, offset)?.0.is_empty() {
                    return Err("Invalid Mach-O support library install name".into());
                }
                has_library_id = true;
            }
            0x22 | 0x80000022 if is_64 => {
                let range = |field| {
                    let offset = word(command, field)? as usize;
                    let len = word(command, field + 4)? as usize;
                    read(&data, offset, len)?;
                    Ok::<_, String>(offset..offset + len)
                };
                if dyld
                    .replace(ClassicDyld {
                        rebase: range(8)?,
                        bindings: range(16)?,
                        weak_bindings: range(24)?,
                        lazy_bindings: range(32)?,
                    })
                    .is_some()
                {
                    return Err("Multiple Mach-O dyld info commands".into());
                }
                range(40)?;
            }
            0x22 | 0x80000022 | 0x80000033 if !is_64 => {
                return Err("Unsupported compressed i386 dyld metadata".into());
            }
            0x80000034 => return Err("Unsupported Mach-O chained fixups".into()),
            _ => {}
        }
        position += size;
    }
    if position != commands.len() {
        return Err("Mach-O load command count does not match command bytes".into());
    }
    if role == ImageKind::Library && !has_library_id {
        return Err("Mach-O support library has no install name".into());
    }
    let mut ranges: Vec<_> = image
        .segments
        .iter()
        .filter(|segment| segment.size != 0)
        .map(|segment| segment.address..segment.address + segment.size)
        .collect();
    ranges.sort_unstable_by_key(|segment| segment.start);
    let total = ranges
        .iter()
        .map(|segment| segment.end - segment.start)
        .sum::<u64>();
    if total > MAX_IMAGE as u64 || ranges.windows(2).any(|pair| pair[0].end > pair[1].start) {
        return Err("Overlapping or oversized Mach-O image".into());
    }
    if role == ImageKind::Library && ranges.is_empty() {
        return Err("Mach-O support library has no loadable segments".into());
    }
    let symbols = if let Some(symtab) = symtab {
        parse_symbols(&mut image, &data, symtab)?
    } else {
        Vec::new()
    };
    image.data = data;
    if let Some(dysymtab) = dysymtab {
        parse_legacy(
            &mut image,
            &dysymtab,
            &symbols,
            &indirect,
            flags,
            dyld.is_some(),
        )?;
    } else if !indirect.is_empty() && (dyld.is_none() || !is_64) {
        return Err("Indirect Mach-O sections require a dynamic symbol table".into());
    }
    if let Some(dyld) = dyld {
        validate_rebases(&image.data[dyld.rebase], &image.segments)?;
        for (range, weak, lazy) in [
            (dyld.bindings, false, false),
            (dyld.weak_bindings, true, false),
            (dyld.lazy_bindings, false, true),
        ] {
            let bindings = decode_bindings(&image.data[range], &image, weak, lazy)?;
            if image.bindings.len() + bindings.len() > MAX_RECORDS {
                return Err("Too many Mach-O pointer bindings".into());
            }
            image.bindings.extend(bindings);
        }
    }
    if role == ImageKind::Plugin {
        let entry = ["_VSTPluginMain", "_main_macho", "_main"]
            .iter()
            .find_map(|name| image.symbols.get(*name).copied())
            .ok_or("VST entry symbol not found in Mach-O symbol table")?;
        if image.segment_at(entry, 1)?.protection & 4 == 0 {
            return Err("VST entry symbol is outside executable guest memory".into());
        }
        image.entry = entry;
    }
    image.imports.sort_unstable();
    image.imports.dedup();
    Ok(image)
}

fn parse_segment(
    image: &mut Image,
    data: &[u8],
    command: &[u8],
    indirect: &mut Vec<IndirectSection>,
) -> Result<(), String> {
    let width = image.arch.pointer_size();
    let is_64 = width == 8;
    let field = |data: &[u8], offset| {
        if is_64 {
            wide(data, offset)
        } else {
            word(data, offset).map(u64::from)
        }
    };
    let address = field(command, 24)?;
    let size = field(command, 24 + width)?;
    let offset = usize::try_from(field(command, 24 + width * 2)?)
        .map_err(|_| "Invalid Mach-O segment offset")?;
    let file_size = usize::try_from(field(command, 24 + width * 3)?)
        .map_err(|_| "Invalid Mach-O segment size")?;
    let end = address
        .checked_add(size)
        .ok_or("Mach-O guest address overflow")?;
    if size > MAX_IMAGE as u64
        || file_size as u64 > size
        || end > if is_64 { 1 << 40 } else { 1 << 32 }
    {
        return Err("Mach-O segment exceeds guest image limits".into());
    }
    read(data, offset, file_size)?;
    let protection = word(command, 28 + width * 4)? & 7;
    let sections = word(command, 32 + width * 4)? as usize;
    let (header, stride) = if is_64 { (72, 80) } else { (56, 68) };
    let section_bytes = sections
        .checked_mul(stride)
        .ok_or("Mach-O sections size overflow")?;
    let sections = read(command, header, section_bytes)?;
    image.segments.push(Segment {
        address,
        size,
        offset,
        file_size,
        protection,
    });
    for section in sections.chunks_exact(stride) {
        let start = field(section, 32)?;
        let len = field(section, 32 + width)?;
        let section_end = start
            .checked_add(len)
            .ok_or("Mach-O section address overflow")?;
        if start < address || section_end > end {
            return Err("Mach-O section outside its segment".into());
        }
        if word(section, 44 + width * 2)? != 0 {
            return Err("Unsupported Mach-O section relocations".into());
        }
        let kind = word(section, 48 + width * 2)? & 0xff;
        if (0x11..=0x15).contains(&kind) {
            return Err("Unsupported Mach-O thread-local storage".into());
        }
        if matches!(kind, 6 | 7 | 9) && len % width as u64 != 0 {
            return Err("Invalid Mach-O pointer section size".into());
        }
        if kind == 9 {
            let count = len as usize / width;
            if image.initializers.len() + count > MAX_RECORDS {
                return Err("Too many Mach-O initializers".into());
            }
            image
                .initializers
                .extend((start..section_end).step_by(width));
        }
        if matches!(kind, 6 | 7) || (kind == 8 && !is_64) {
            let stride = if kind == 8 {
                if word(section, 56 + width * 2)? != 5 || len % 5 != 0 {
                    return Err("Unsupported non-five-byte i386 jump stubs".into());
                }
                5
            } else {
                width
            };
            indirect.push(IndirectSection {
                address: start,
                count: len as usize / stride,
                first: word(section, 52 + width * 2)? as usize,
                stub: kind == 8,
            });
        }
    }
    Ok(())
}

fn parse_symbols(image: &mut Image, data: &[u8], symtab: &[u8]) -> Result<Vec<Symbol>, String> {
    let count = word(symtab, 4)? as usize;
    if count > MAX_RECORDS {
        return Err("Too many Mach-O symbols".into());
    }
    let width = image.arch.pointer_size();
    let rows = read(data, word(symtab, 0)? as usize, count * (8 + width))?;
    let strings = read(data, word(symtab, 8)? as usize, word(symtab, 12)? as usize)?;
    let mut table = Vec::with_capacity(count);
    for row in rows.chunks_exact(8 + width) {
        let offset = word(row, 0)? as usize;
        let kind = row[4];
        let desc = u16::from_le_bytes([row[6], row[7]]);
        let value = if width == 8 {
            wide(row, 8)?
        } else {
            u64::from(word(row, 8)?)
        };
        let name = if offset == 0 {
            String::new()
        } else {
            String::from_utf8_lossy(cstring(strings, offset)?.0).into_owned()
        };
        if kind & 0xe0 == 0 && !name.is_empty() {
            match kind & 0x0e {
                0 => image.imports.push(name.clone()),
                2 | 0x0e => {
                    image.symbols.insert(name.clone(), value);
                    if kind & 1 != 0 && kind & 0x10 == 0 {
                        image.exports.insert(name.clone(), value);
                        if desc & 0x80 != 0 {
                            image.weak_definitions.insert(name.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        table.push(Symbol { name, kind, value });
    }
    Ok(table)
}

fn relocation_name(symbols: &[Symbol], index: u32) -> Result<&str, String> {
    let symbol = symbols
        .get(index as usize)
        .ok_or("Mach-O relocation symbol index out of range")?;
    if symbol.name.is_empty()
        || symbol.kind & 0xe0 != 0
        || !matches!(symbol.kind & 0x0e, 0 | 2 | 0x0e)
    {
        return Err("Unsupported Mach-O relocation symbol".into());
    }
    if symbol.kind & 0x0e == 0 && symbol.value != 0 {
        return Err("Unsupported Mach-O common-symbol allocation".into());
    }
    Ok(&symbol.name)
}

fn parse_legacy(
    image: &mut Image,
    table: &[u8],
    symbols: &[Symbol],
    indirect: &[IndirectSection],
    flags: u32,
    compressed: bool,
) -> Result<(), String> {
    let width = image.arch.pointer_size();
    let is_64 = width == 8;
    let indirect_count = word(table, 60)? as usize;
    let external_count = word(table, 68)? as usize;
    let local_count = word(table, 76)? as usize;
    if indirect_count
        .saturating_add(external_count)
        .saturating_add(local_count)
        > MAX_RECORDS
    {
        return Err("Too many legacy Mach-O relocations".into());
    }
    let indirect_table = read(&image.data, word(table, 56)? as usize, indirect_count * 4)?;
    let ext_table = read(&image.data, word(table, 64)? as usize, external_count * 8)?;
    let loc_table = read(&image.data, word(table, 72)? as usize, local_count * 8)?;
    let base = image
        .segments
        .iter()
        .find(|segment| (!is_64 && flags & 0x20 == 0) || segment.protection & 2 != 0)
        .map(|segment| segment.address);
    for (relocations, external) in [(loc_table, false), (ext_table, true)] {
        for record in relocations.chunks_exact(8) {
            let relative = word(record, 0)?;
            if !is_64 && relative & 0x80000000 != 0 {
                return Err("Unsupported scattered i386 relocation".into());
            }
            let bits = word(record, 4)?;
            let expected = ((if is_64 { 3 } else { 2 }) << 25) | (u32::from(external) << 27);
            if bits & 0xff000000 != expected {
                return Err("Unsupported legacy Mach-O relocation type".into());
            }
            let base = base.ok_or("Legacy Mach-O relocations have no base segment")?;
            let relative = if is_64 {
                i64::from(relative as i32)
            } else {
                i64::from(relative)
            };
            let address = base
                .checked_add_signed(relative)
                .ok_or("Mach-O relocation address overflow")?;
            image.segment_at(address, width as u64)?;
            // Local pointers already have their preferred addresses at slide zero.
            if external {
                image.bindings.push(Binding {
                    address,
                    name: relocation_name(symbols, bits & 0x00ffffff)?.into(),
                    addend: image.pointer_at(address)?,
                    weak: false,
                });
            }
        }
    }
    if compressed {
        return Ok(()); // The compressed stream owns lazy and nonlazy sections.
    }
    for section in indirect {
        if section.first > indirect_count || section.count > indirect_count - section.first {
            return Err("Mach-O indirect section exceeds its symbol table".into());
        }
        let stride = if section.stub { 5 } else { width };
        for index in 0..section.count {
            let symbol = word(indirect_table, (section.first + index) * 4)?;
            let address = section.address + (index * stride) as u64;
            image.segment_at(address, stride as u64)?;
            if symbol & 0xc0000000 != 0 {
                if !matches!(symbol, 0x80000000 | 0x40000000 | 0xc0000000) {
                    return Err("Invalid Mach-O indirect local/absolute marker".into());
                }
                continue;
            }
            let binding = Binding {
                address,
                name: relocation_name(symbols, symbol)?.into(),
                addend: 0,
                weak: false,
            };
            if image.bindings.len() + image.stub_bindings.len() == MAX_RECORDS {
                return Err("Too many legacy Mach-O bindings".into());
            }
            if section.stub {
                image.stub_bindings.push(binding);
            } else {
                image.bindings.push(binding);
            }
        }
    }
    Ok(())
}

fn read_leb(data: &[u8], position: &mut usize, signed: bool) -> Result<i128, String> {
    let mut value = 0i128;
    for shift in (0..64).step_by(7) {
        let byte = *data
            .get(*position)
            .ok_or("Truncated Mach-O LEB128 operand")?;
        *position += 1;
        value |= i128::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            if signed && byte & 0x40 != 0 {
                value -= 1i128 << (shift + 7);
            }
            if (signed && i64::try_from(value).is_err())
                || (!signed && u64::try_from(value).is_err())
            {
                return Err("Mach-O LEB128 operand exceeds 64 bits".into());
            }
            return Ok(value);
        }
    }
    Err("Invalid Mach-O LEB128 operand".into())
}

fn pointer_address(
    segments: &[Segment],
    segment: Option<usize>,
    offset: u64,
) -> Result<u64, String> {
    let segment = segment
        .and_then(|index| segments.get(index))
        .ok_or("Mach-O dyld stream has no valid segment")?;
    if offset > segment.size || segment.size - offset < 8 {
        return Err("Mach-O dyld pointer falls outside its segment".into());
    }
    Ok(segment.address + offset)
}

fn decode_bindings(
    data: &[u8],
    image: &Image,
    weak: bool,
    lazy: bool,
) -> Result<Vec<Binding>, String> {
    let mut result = Vec::new();
    let (mut position, mut segment, mut offset, mut symbol, mut addend, mut kind) =
        (0, None, 0u64, "", 0i64, 1);
    while let Some(&byte) = data.get(position) {
        position += 1;
        let (op, immediate) = (byte & 0xf0, byte & 0x0f);
        match op {
            0 if !lazy => break,
            0 => (segment, offset, symbol, addend, kind) = (None, 0, "", 0, 1),
            0x10 | 0x20 | 0x30 if weak => {
                return Err("Library ordinal in weak Mach-O bind stream".into());
            }
            0x10 | 0x30 => {}
            0x20 => {
                read_leb(data, &mut position, false)?;
            }
            0x40 => {
                let (name, next) = cstring(data, position)?;
                symbol =
                    std::str::from_utf8(name).map_err(|_| "Non-UTF-8 Mach-O binding symbol")?;
                position = next;
                if weak
                    && immediate & 8 != 0
                    && (!image.exports.contains_key(symbol)
                        || image.weak_definitions.contains(symbol))
                {
                    return Err("Invalid Mach-O strong-definition announcement".into());
                }
            }
            0x50 => kind = immediate,
            0x60 => addend = read_leb(data, &mut position, true)? as i64,
            0x70 => {
                segment = Some(immediate as usize);
                offset = read_leb(data, &mut position, false)? as u64;
            }
            0x80 => offset = offset.wrapping_add(read_leb(data, &mut position, false)? as u64),
            0x90 | 0xa0 | 0xb0 | 0xc0 => {
                let count = if op == 0xc0 {
                    read_leb(data, &mut position, false)? as u64
                } else {
                    1
                };
                let skip = match op {
                    0xa0 | 0xc0 => read_leb(data, &mut position, false)? as u64,
                    0xb0 => u64::from(immediate) * 8,
                    _ => 0,
                };
                if kind != 1 || symbol.is_empty() || count > (MAX_RECORDS - result.len()) as u64 {
                    return Err("Unsupported or excessive Mach-O dyld binding".into());
                }
                // Classic bind opcodes use dyld's uint64_t arithmetic, including
                // offsets that represent backwards movement modulo 2^64.
                for _ in 0..count {
                    let address = pointer_address(&image.segments, segment, offset)?;
                    result.push(Binding {
                        address,
                        name: symbol.into(),
                        addend,
                        weak,
                    });
                    offset = offset.wrapping_add(8).wrapping_add(skip);
                }
            }
            _ => return Err(format!("Unsupported Mach-O dyld bind opcode 0x{op:02x}")),
        }
    }
    Ok(result)
}

fn validate_rebases(data: &[u8], segments: &[Segment]) -> Result<(), String> {
    let (mut position, mut segment, mut offset, mut kind, mut seen) = (0, None, 0u64, 1, 0u64);
    while let Some(&byte) = data.get(position) {
        position += 1;
        let (op, immediate) = (byte & 0xf0, byte & 0x0f);
        match op {
            0 => break,
            0x10 => kind = immediate,
            0x20 => {
                segment = Some(immediate as usize);
                offset = read_leb(data, &mut position, false)? as u64;
            }
            0x30 => offset = offset.wrapping_add(read_leb(data, &mut position, false)? as u64),
            0x40 => offset = offset.wrapping_add(u64::from(immediate) * 8),
            0x50 | 0x60 | 0x70 | 0x80 => {
                let count = match op {
                    0x50 => u64::from(immediate),
                    0x60 | 0x80 => read_leb(data, &mut position, false)? as u64,
                    _ => 1,
                };
                let skip = if matches!(op, 0x70 | 0x80) {
                    read_leb(data, &mut position, false)? as u64
                } else {
                    0
                };
                seen = seen.saturating_add(count);
                if kind != 1 || seen > MAX_RECORDS as u64 {
                    return Err("Unsupported or excessive Mach-O dyld rebase".into());
                }
                for _ in 0..count {
                    pointer_address(segments, segment, offset)?;
                    offset = offset.wrapping_add(8).wrapping_add(skip);
                }
            }
            _ => return Err(format!("Unsupported Mach-O dyld rebase opcode 0x{op:02x}")),
        }
    }
    Ok(())
}
