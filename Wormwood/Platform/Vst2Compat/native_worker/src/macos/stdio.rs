//! Bounded Darwin stdio. FILE pointers and varargs always stay in guest memory.
//! The guest may read bundle files or a caller-provided resource mirror.
use super::{
    guest::{GateCall, Guest, PAGE_SIZE},
    macho::Architecture,
    resources::ResourcePaths,
};
use std::{
    ffi::{CString, c_char, c_int},
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
};

pub(super) const DATA_BYTES: usize = 3 * PAGE_SIZE;
const FILE_OFFSET: usize = 256;
const STREAMS: usize = 67;
const LIMIT: usize = 65_536;
const TRANSFER: usize = 4 * 1024 * 1024;
const ENOENT: i32 = 2;
const EBADF: i32 = 9;
const EINVAL: i32 = 22;
const EMFILE: i32 = 24;
const ESPIPE: i32 = 29;
const EROFS: i32 = 30;
const EOVERFLOW: i32 = 84;
const EOF: u64 = u64::MAX;
const FLAG_EOF: u16 = 0x20;
const FLAG_ERROR: u16 = 0x40;

enum Stream {
    Input,
    Output(Vec<u8>),
    File(File),
}

struct FileLayout {
    size: usize,
    flags: usize,
}

impl FileLayout {
    fn for_arch(arch: Architecture) -> Self {
        if arch == Architecture::I386 {
            Self {
                size: 88,
                flags: 12,
            }
        } else {
            Self {
                size: 152,
                flags: 16,
            }
        }
    }
}

pub(super) struct Stdio {
    arch: Architecture,
    base: u64,
    errno: u64,
    layout: FileLayout,
    streams: Vec<Option<Stream>>,
    resources: ResourcePaths,
    numeric_locale: libc::locale_t,
}

impl Stdio {
    /// The caller must map a disjoint, writable DATA_BYTES guest range and
    /// provide the guest's shared errno address.
    pub(super) fn new(
        guest: &mut Guest,
        arch: Architecture,
        base: u64,
        errno: u64,
        plugin: &Path,
        resources: Option<&Path>,
    ) -> Result<Self, String> {
        let resources = ResourcePaths::new(plugin, resources)?;
        let locale =
            unsafe { libc::newlocale(libc::LC_NUMERIC_MASK, c"C".as_ptr(), std::ptr::null_mut()) };
        if locale.is_null() {
            return Err("Could not create C numeric locale for guest formatting".into());
        }
        let mut stdio = Self {
            arch,
            base,
            errno,
            layout: FileLayout::for_arch(arch),
            streams: Vec::new(),
            resources,
            numeric_locale: locale,
        };
        stdio.streams.resize_with(STREAMS, || None);
        for (fd, stream) in [
            Stream::Input,
            Stream::Output(Vec::new()),
            Stream::Output(Vec::new()),
        ]
        .into_iter()
        .enumerate()
        {
            let pointer = stdio.init_stream(guest, fd, stream)?;
            let offset = (fd * arch.pointer_size()) as u64;
            guest.write(base + offset, &pointer.to_le_bytes()[..arch.pointer_size()])?;
        }
        Ok(stdio)
    }

    pub(super) fn data_symbol(arch: Architecture, base: u64, name: &str) -> Option<u64> {
        let width = arch.pointer_size() as u64;
        let offset = match name {
            "___stdinp" => 0,
            "___stdoutp" => width,
            "___stderrp" => 2 * width,
            "___sF" => FILE_OFFSET as u64,
            _ => return None,
        };
        base.checked_add(offset)
    }

    pub(super) fn supports(name: &str, _arch: Architecture) -> bool {
        matches!(
            name,
            "_sprintf"
                | "_snprintf"
                | "_vsprintf"
                | "_vsnprintf"
                | "_fprintf"
                | "_fopen"
                | "_fclose"
                | "_fflush"
                | "_fputs"
                | "_puts"
                | "_fputc"
                | "_putc"
                | "___swbuf"
                | "_fwrite"
                | "_fread"
                | "_fgetc"
                | "_getc"
                | "___srget"
                | "_fseek"
                | "_ftell"
                | "_feof"
                | "_ferror"
                | "_clearerr"
                | "_fileno"
                | "_setvbuf"
                | "_mkdir"
                | "_rmdir"
        )
    }

    fn pointer(&self, fd: usize) -> u64 {
        // Darwin also exports the first three records as the __sF array.
        self.base + (FILE_OFFSET + fd * self.layout.size) as u64
    }

    fn stream(&self, pointer: u64) -> Result<usize, String> {
        let offset = pointer
            .checked_sub(self.base + FILE_OFFSET as u64)
            .ok_or("Invalid guest FILE pointer")? as usize;
        let fd = offset / self.layout.size;
        if !offset.is_multiple_of(self.layout.size)
            || self.streams.get(fd).is_none_or(Option::is_none)
        {
            return Err("Invalid or closed guest FILE pointer".into());
        }
        Ok(fd)
    }

    fn init_stream(&mut self, guest: &mut Guest, fd: usize, stream: Stream) -> Result<u64, String> {
        let mut record = [0; 152];
        let flags: u16 = if matches!(&stream, Stream::Output(_)) {
            10
        } else {
            6
        };
        record[self.layout.flags..self.layout.flags + 2].copy_from_slice(&flags.to_le_bytes());
        record[self.layout.flags + 2..self.layout.flags + 4]
            .copy_from_slice(&(fd as u16).to_le_bytes());
        let pointer = self.pointer(fd);
        guest.write(pointer, &record[..self.layout.size])?;
        self.streams[fd] = Some(stream);
        Ok(pointer)
    }

    fn flags(&self, guest: &Guest, fd: usize) -> Result<u16, String> {
        let mut bytes = [0; 2];
        guest.read(self.pointer(fd) + self.layout.flags as u64, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn set_flags(&self, guest: &mut Guest, fd: usize, flags: u16) -> Result<(), String> {
        guest.write(
            self.pointer(fd) + self.layout.flags as u64,
            &flags.to_le_bytes(),
        )
    }

    fn errno(&self, guest: &mut Guest, value: i32) -> Result<(), String> {
        guest.write(self.errno, &value.to_le_bytes())
    }

    fn open(&mut self, guest: &mut Guest, path: &[u8], mode: &[u8]) -> Result<u64, String> {
        if !matches!(mode, b"r" | b"rb" | b"rt") {
            let writable = matches!(
                mode,
                b"w" | b"wb"
                    | b"wt"
                    | b"a"
                    | b"ab"
                    | b"at"
                    | b"r+"
                    | b"rb+"
                    | b"r+b"
                    | b"rt+"
                    | b"r+t"
                    | b"w+"
                    | b"wb+"
                    | b"w+b"
                    | b"wt+"
                    | b"w+t"
                    | b"a+"
                    | b"ab+"
                    | b"a+b"
                    | b"at+"
                    | b"a+t"
            );
            self.errno(guest, if writable { EROFS } else { EINVAL })?;
            return Ok(0);
        }
        let Some(fd) = (3..STREAMS).find(|&fd| self.streams[fd].is_none()) else {
            self.errno(guest, EMFILE)?;
            return Ok(0);
        };
        let path = Path::new(std::ffi::OsStr::from_bytes(path));
        let file = match self.open_resource(path) {
            Ok(file) => file,
            Err(error) => {
                self.errno(guest, error.raw_os_error().unwrap_or(EINVAL))?;
                return Ok(0);
            }
        };
        self.init_stream(guest, fd, Stream::File(file))
    }

    fn open_resource(&self, path: &Path) -> io::Result<File> {
        let path = self
            .resources
            .resolve(path)
            .ok_or_else(|| io::Error::from_raw_os_error(ENOENT))?;
        let file = OpenOptions::new()
            .read(true)
            // resolve() returns a canonical, contained path. Reject symlinks
            // introduced in any component between resolution and this open.
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
            .open(path)?;
        if file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(io::Error::from_raw_os_error(EINVAL))
        }
    }

    fn write_output(&mut self, guest: &mut Guest, fd: usize, data: &[u8]) -> Result<bool, String> {
        let Some(Stream::Output(output)) = self.streams[fd].as_mut() else {
            let flags = self.flags(guest, fd)?;
            self.set_flags(guest, fd, flags | FLAG_ERROR)?;
            self.errno(guest, if fd >= 3 { EROFS } else { EBADF })?;
            return Ok(false);
        };
        if output.len() + data.len() > LIMIT {
            return Err("Guest standard-output capture exceeds 64 KiB".into());
        }
        output.extend_from_slice(data);
        // Reset the unbuffered FILE's inline putc count.
        guest.write(self.pointer(fd) + (self.layout.flags - 4) as u64, &[0; 4])?;
        Ok(true)
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        symbol: &str,
        call: &GateCall,
    ) -> Result<u64, String> {
        let [a, b, c, d, ..] = call.args;
        match symbol {
            "_sprintf" | "_snprintf" | "_vsprintf" | "_vsnprintf" => {
                let bounded = matches!(symbol, "_snprintf" | "_vsnprintf");
                let fixed = if bounded { 3 } else { 2 };
                let va = symbol.starts_with("_v").then_some(call.args[fixed]);
                let mut args = Arguments::new(guest, self.arch, call, fixed, va)?;
                let mut result = self.format(call.args[fixed - 1], &mut args)?;
                let len = result.len();
                let capacity = if bounded { b } else { (LIMIT + 1) as u64 };
                if capacity > 0 {
                    result.truncate((capacity - 1).min(LIMIT as u64) as usize);
                    result.push(0);
                    guest.write(a, &result)?;
                }
                return Ok(len as u64);
            }
            "_fprintf" => {
                let fd = self.stream(a)?;
                let mut args = Arguments::new(guest, self.arch, call, 2, None)?;
                let data = self.format(b, &mut args)?;
                return Ok(if self.write_output(guest, fd, &data)? {
                    data.len() as u64
                } else {
                    EOF
                });
            }
            "_fopen" => {
                return self.open(
                    guest,
                    &cstring(guest, a, 4096, true)?,
                    &cstring(guest, b, 16, true)?,
                );
            }
            "_mkdir" | "_rmdir" => {
                cstring(guest, a, 4096, true)?;
                self.errno(guest, EROFS)?;
                return Ok(EOF);
            }
            "_puts" => {
                let mut data = cstring(guest, a, LIMIT, true)?;
                data.push(b'\n');
                if self.streams[1].is_none() {
                    self.errno(guest, EBADF)?;
                    return Ok(EOF);
                }
                return Ok(if self.write_output(guest, 1, &data)? {
                    0
                } else {
                    EOF
                });
            }
            "_fflush" if a == 0 => return Ok(0), // all guest streams are unbuffered
            _ => {}
        }
        let pointer = match symbol {
            "_fread" | "_fwrite" => d,
            "_fputs" | "_fputc" | "_putc" | "___swbuf" => b,
            _ => a,
        };
        let fd = self.stream(pointer)?;
        match symbol {
            "_fclose" => {
                self.set_flags(guest, fd, 0)?;
                self.streams[fd] = None;
                Ok(0)
            }
            "_fflush" => Ok(0), // stream exists and no output is pending
            "_fileno" => Ok(fd as u64),
            "_feof" => Ok(u64::from(self.flags(guest, fd)? & FLAG_EOF != 0)),
            "_ferror" => Ok(u64::from(self.flags(guest, fd)? & FLAG_ERROR != 0)),
            "_clearerr" => {
                let flags = self.flags(guest, fd)? & !(FLAG_EOF | FLAG_ERROR);
                self.set_flags(guest, fd, flags)?;
                Ok(0)
            }
            "_setvbuf" => Ok(if c == 2 { 0 } else { EOF }), // only _IONBF implemented
            "_fputs" | "_fputc" | "_putc" | "___swbuf" | "_fwrite" => {
                if symbol == "_fwrite" && (b == 0 || c == 0) {
                    return Ok(0);
                }
                let data = match symbol {
                    "_fputs" => cstring(guest, a, LIMIT, true)?,
                    "_fwrite" => {
                        let mut data = vec![0; transfer_size(b, c)?];
                        guest.read(a, &mut data)?;
                        data
                    }
                    _ => vec![a as u8],
                };
                let written = self.write_output(guest, fd, &data)?;
                Ok(match symbol {
                    "_fwrite" => {
                        if written {
                            c
                        } else {
                            0
                        }
                    }
                    _ if !written => EOF,
                    "_fputs" => 0,
                    _ => a & 255,
                })
            }
            "_fread" | "_fgetc" | "_getc" | "___srget" => {
                let count = if symbol == "_fread" {
                    transfer_size(b, c)?
                } else {
                    1
                };
                if count == 0 {
                    return Ok(0);
                }
                let flags = self.flags(guest, fd)?;
                let mut data = vec![0; count];
                let (mut read, mut new_flags) = (0, flags);
                if flags & FLAG_EOF == 0 {
                    match self.streams[fd].as_mut().unwrap() {
                        Stream::File(file) => {
                            while read < count {
                                match file.read(&mut data[read..]) {
                                    Ok(0) => {
                                        new_flags |= FLAG_EOF;
                                        break;
                                    }
                                    Ok(n) => read += n,
                                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                                    Err(e) => {
                                        self.errno(guest, e.raw_os_error().unwrap_or(EINVAL))?;
                                        new_flags |= FLAG_ERROR;
                                        break;
                                    }
                                }
                            }
                        }
                        Stream::Input => new_flags |= FLAG_EOF,
                        Stream::Output(_) => {
                            self.errno(guest, EBADF)?;
                            new_flags |= FLAG_ERROR;
                        }
                    }
                }
                self.set_flags(guest, fd, new_flags)?;
                guest.write(pointer + (self.layout.flags - 8) as u64, &[0; 4])?;
                if symbol == "_fread" {
                    guest.write(a, &data[..read])?;
                    Ok(read as u64 / b)
                } else if read == 0 {
                    Ok(EOF)
                } else {
                    Ok(u64::from(data[0]))
                }
            }
            "_ftell" | "_fseek" => {
                let Some(Stream::File(file)) = self.streams[fd].as_mut() else {
                    self.errno(guest, ESPIPE)?;
                    return Ok(EOF);
                };
                if symbol == "_ftell" {
                    match file.stream_position() {
                        Ok(pos) if self.arch == Architecture::I386 && pos > i32::MAX as u64 => {
                            self.errno(guest, EOVERFLOW)?;
                            Ok(EOF)
                        }
                        Ok(pos) => Ok(pos),
                        Err(error) => {
                            self.errno(guest, error.raw_os_error().unwrap_or(EINVAL))?;
                            Ok(EOF)
                        }
                    }
                } else {
                    let offset = if self.arch == Architecture::I386 {
                        i64::from(b as i32)
                    } else {
                        b as i64
                    };
                    let from = match c {
                        0 if offset >= 0 => Some(SeekFrom::Start(offset as u64)),
                        1 => Some(SeekFrom::Current(offset)),
                        2 => Some(SeekFrom::End(offset)),
                        _ => None,
                    };
                    let seek = from
                        .ok_or_else(|| io::Error::from_raw_os_error(EINVAL))
                        .and_then(|from| file.seek(from));
                    match seek {
                        Ok(_) => {
                            let flags = self.flags(guest, fd)? & !FLAG_EOF;
                            self.set_flags(guest, fd, flags)?;
                            guest.write(pointer + (self.layout.flags - 8) as u64, &[0; 4])?;
                            Ok(0)
                        }
                        Err(error) => {
                            self.errno(guest, error.raw_os_error().unwrap_or(EINVAL))?;
                            Ok(EOF)
                        }
                    }
                }
            }
            _ => Err(format!("Unsupported guest stdio import {symbol}")),
        }
    }
}

impl Drop for Stdio {
    fn drop(&mut self) {
        // The locale was allocated in new(), and is private to this worker.
        unsafe { libc::freelocale(self.numeric_locale) };
    }
}

fn address(base: u64, offset: usize) -> Result<u64, String> {
    base.checked_add(offset as u64)
        .ok_or_else(|| "Guest stdio address overflow".into())
}
fn transfer_size(size: u64, count: u64) -> Result<usize, String> {
    size.checked_mul(count)
        .filter(|&n| n <= TRANSFER as u64)
        .map(|n| n as usize)
        .ok_or_else(|| "Guest stdio transfer exceeds operation limit".into())
}
fn cstring(guest: &Guest, start: u64, limit: usize, require_null: bool) -> Result<Vec<u8>, String> {
    let mut result = Vec::new();
    let mut page = [0; PAGE_SIZE];
    while result.len() < limit {
        let cursor = address(start, result.len())?;
        let count = (PAGE_SIZE - (cursor % PAGE_SIZE as u64) as usize).min(limit - result.len());
        let bytes = &mut page[..count];
        guest.read(cursor, bytes)?;
        if let Some(end) = bytes.iter().position(|&byte| byte == 0) {
            result.extend_from_slice(&bytes[..end]);
            return Ok(result);
        }
        result.extend_from_slice(bytes);
    }
    if require_null {
        Err("Unterminated or oversized guest stdio string".into())
    } else {
        Ok(result)
    }
}

struct Arguments<'a> {
    guest: &'a Guest,
    arch: Architecture,
    call: &'a GateCall,
    saved: Option<u64>,
    stack: u64,
    gp: usize,
    fp: usize,
}

impl<'a> Arguments<'a> {
    fn new(
        guest: &'a Guest,
        arch: Architecture,
        call: &'a GateCall,
        fixed: usize,
        va_list: Option<u64>,
    ) -> Result<Self, String> {
        let mut args = Self {
            guest,
            arch,
            call,
            saved: None,
            stack: call.caller_stack,
            gp: fixed,
            fp: 0,
        };
        if let Some(va) = va_list {
            if va == 0 {
                return Err("Null guest printf va_list".into());
            }
            if arch == Architecture::I386 {
                args.stack = va;
            } else {
                let mut state = [0; 24];
                guest.read(va, &mut state)?;
                let gp = u32::from_le_bytes(state[0..4].try_into().unwrap()) as usize;
                let fp = u32::from_le_bytes(state[4..8].try_into().unwrap()) as usize;
                if gp > 48
                    || !gp.is_multiple_of(8)
                    || !(48..=176).contains(&fp)
                    || !(fp - 48).is_multiple_of(16)
                {
                    return Err("Invalid guest AMD64 printf va_list".into());
                }
                args.gp = gp / 8;
                args.fp = (fp - 48) / 16;
                args.stack = u64::from_le_bytes(state[8..16].try_into().unwrap());
                args.saved = Some(u64::from_le_bytes(state[16..24].try_into().unwrap()));
            }
        } else if arch == Architecture::I386 {
            args.stack = address(args.stack, fixed * 4)?;
        }
        Ok(args)
    }

    fn read_word(&self, where_: u64, bytes: usize) -> Result<u64, String> {
        let mut word = [0; 8];
        self.guest.read(where_, &mut word[..bytes])?;
        Ok(u64::from_le_bytes(word))
    }

    fn next(&mut self, floating: bool, bits: usize) -> Result<u64, String> {
        if self.arch == Architecture::X86_64 {
            if floating && self.fp < 8 {
                let ordinal = self.fp;
                self.fp += 1;
                return if let Some(saved) = self.saved {
                    self.read_word(address(saved, 48 + ordinal * 16)?, 8)
                } else {
                    self.call.float64(ordinal).map(f64::to_bits)
                };
            }
            if !floating && self.gp < 6 {
                let ordinal = self.gp;
                self.gp += 1;
                return if let Some(saved) = self.saved {
                    self.read_word(address(saved, ordinal * 8)?, 8)
                } else {
                    Ok(self.call.args[ordinal])
                };
            }
        }
        let bytes = if self.arch == Architecture::X86_64 || floating || bits == 64 {
            8
        } else {
            4
        };
        let word = self.read_word(self.stack, bytes)?;
        self.stack = address(self.stack, bytes)?;
        Ok(word)
    }
}

#[derive(Default)]
struct Flags {
    left: bool,
    plus: bool,
    space: bool,
    alternate: bool,
    zero: bool,
}

impl Flags {
    fn accept(&mut self, flag: u8) -> bool {
        match flag {
            b'-' => self.left = true,
            b'+' => self.plus = true,
            b' ' => self.space = true,
            b'#' => self.alternate = true,
            b'0' => self.zero = true,
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Length {
    Default,
    Char,
    Short,
    Long,
    LongLong,
    MaximumInt,
    Size,
    Diff,
    LongDouble,
}

impl Length {
    fn take(format: &[u8], position: &mut usize) -> Self {
        for (prefix, kind) in [
            (&b"hh"[..], Self::Char),
            (&b"ll"[..], Self::LongLong),
            (&b"h"[..], Self::Short),
            (&b"l"[..], Self::Long),
            (&b"j"[..], Self::MaximumInt),
            (&b"z"[..], Self::Size),
            (&b"t"[..], Self::Diff),
            (&b"L"[..], Self::LongDouble),
        ] {
            if format[*position..].starts_with(prefix) {
                *position += prefix.len();
                return kind;
            }
        }
        Self::Default
    }

    fn bits(self, arch: Architecture) -> usize {
        match self {
            Self::Char => 8,
            Self::Short => 16,
            Self::Long | Self::Size | Self::Diff => arch.pointer_size() * 8,
            Self::LongLong | Self::MaximumInt => 64,
            Self::Default | Self::LongDouble => 32,
        }
    }
}

fn decimal(format: &[u8], position: &mut usize) -> Result<usize, String> {
    let mut number = 0;
    while let Some(byte @ b'0'..=b'9') = format.get(*position).copied() {
        *position += 1;
        number = number * 10 + usize::from(byte - b'0');
        if number > LIMIT {
            return Err("Guest printf field exceeds limit".into());
        }
    }
    Ok(number)
}

fn signed(value: u64, bits: usize) -> i64 {
    let shift = 64 - bits;
    ((value << shift) as i64) >> shift
}

// Only floating-point numbers use native libc, with the explicit C locale.
// The format is regenerated from validated flags, bounded decimal fields, and
// exactly one known float conversion. No guest format or pointer goes to libc.
unsafe extern "C" {
    fn snprintf_l(
        buffer: *mut c_char,
        length: usize,
        locale: libc::locale_t,
        format: *const c_char,
        ...
    ) -> c_int;
}

impl Stdio {
    fn float_payload(
        &self,
        value: f64,
        flags: &Flags,
        width: usize,
        precision: Option<usize>,
        kind: u8,
    ) -> Result<Vec<u8>, String> {
        let mut spec = String::from("%");
        for flag in [
            flags.left.then_some('-'),
            flags.plus.then_some('+'),
            flags.space.then_some(' '),
            flags.alternate.then_some('#'),
            flags.zero.then_some('0'),
        ]
        .into_iter()
        .flatten()
        {
            spec.push(flag);
        }
        if width != 0 {
            spec.push_str(&width.to_string());
        }
        if let Some(precision) = precision {
            spec.push('.');
            spec.push_str(&precision.to_string());
        }
        spec.push(kind as char);
        let format = CString::new(spec).map_err(|_| "Invalid floating printf format")?;
        let mut output = vec![0; LIMIT + 1];
        let written = unsafe {
            snprintf_l(
                output.as_mut_ptr().cast(),
                output.len(),
                self.numeric_locale,
                format.as_ptr(),
                value,
            )
        };
        if written < 0 || written as usize > LIMIT {
            return Err("Guest printf floating output exceeds limit or is invalid".into());
        }
        output.truncate(written as usize);
        Ok(output)
    }

    fn format(&self, format_address: u64, args: &mut Arguments<'_>) -> Result<Vec<u8>, String> {
        let format = cstring(args.guest, format_address, LIMIT, true)?;
        let mut output = Vec::new();
        let mut position = 0;
        while let Some(&byte) = format.get(position) {
            position += 1;
            if byte != b'%' || format.get(position) == Some(&b'%') {
                if output.len() == LIMIT {
                    return Err("Guest printf output exceeds limit".into());
                }
                output.push(byte);
                position += usize::from(byte == b'%');
                continue;
            }
            let mut flags = Flags::default();
            while let Some(&flag) = format.get(position) {
                if !flags.accept(flag) {
                    break;
                }
                position += 1;
            }
            let width = if format.get(position) == Some(&b'*') {
                position += 1;
                let width = args.next(false, 32)? as i32;
                flags.left |= width < 0;
                width.unsigned_abs() as usize
            } else {
                decimal(&format, &mut position)?
            };
            let precision = if format.get(position) == Some(&b'.') {
                position += 1;
                if format.get(position) == Some(&b'*') {
                    position += 1;
                    let precision = args.next(false, 32)? as i32;
                    (precision >= 0).then_some(precision as usize)
                } else {
                    Some(decimal(&format, &mut position)?)
                }
            } else {
                None
            };
            if width > LIMIT || precision.is_some_and(|n| n > LIMIT) {
                return Err("Guest printf field exceeds limit".into());
            }
            let length = Length::take(&format, &mut position);
            let kind = *format
                .get(position)
                .ok_or("Incomplete guest printf conversion")?;
            position += 1;
            let mut prefix = Vec::new();
            let numeric = matches!(kind, b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p');
            let payload = match kind {
                b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' if length != Length::LongDouble => {
                    let bits = if kind == b'p' {
                        self.arch.pointer_size() * 8
                    } else {
                        length.bits(self.arch)
                    };
                    let mask = u64::MAX >> (64 - bits);
                    let value = args.next(false, bits)? & mask;
                    let number = if matches!(kind, b'd' | b'i') {
                        let value = signed(value, bits);
                        if value < 0 {
                            prefix.push(b'-');
                        } else if flags.plus {
                            prefix.push(b'+');
                        } else if flags.space {
                            prefix.push(b' ');
                        }
                        value.unsigned_abs()
                    } else {
                        value
                    };
                    let mut digits = if precision == Some(0) && number == 0 && kind != b'p' {
                        Vec::new()
                    } else {
                        match kind {
                            b'o' => format!("{number:o}"),
                            b'x' | b'p' => format!("{number:x}"),
                            b'X' => format!("{number:X}"),
                            _ => number.to_string(),
                        }
                        .into_bytes()
                    };
                    if let Some(precision) = precision.filter(|&value| value > digits.len()) {
                        let zeros = precision - digits.len();
                        digits.splice(0..0, std::iter::repeat_n(b'0', zeros));
                    }
                    if kind == b'p' || flags.alternate && matches!(kind, b'x' | b'X') && number != 0
                    {
                        prefix.extend_from_slice(if kind == b'X' { b"0X" } else { b"0x" });
                    }
                    if flags.alternate && kind == b'o' && digits.first() != Some(&b'0') {
                        prefix.push(b'0');
                    }
                    digits
                }
                b's' if length == Length::Default => {
                    let pointer = args.next(false, self.arch.pointer_size() * 8)?;
                    let max = precision.unwrap_or(LIMIT);
                    if pointer == 0 {
                        b"(null)"[..max.min(6)].to_vec()
                    } else {
                        cstring(args.guest, pointer, max, precision.is_none())?
                    }
                }
                b'c' if length == Length::Default => vec![args.next(false, 32)? as u8],
                b'f' | b'F' | b'e' | b'E' | b'g' | b'G'
                    if matches!(length, Length::Default | Length::Long) =>
                {
                    let value = f64::from_bits(args.next(true, 64)?);
                    let result = self.float_payload(value, &flags, width, precision, kind)?;
                    if output.len() + result.len() > LIMIT {
                        return Err("Guest printf output exceeds limit".into());
                    }
                    output.extend_from_slice(&result);
                    continue;
                }
                // Long double, positional arguments, and writes through %n
                // require separate ABI/behavior support.
                _ => {
                    return Err(format!(
                        "Unsupported guest printf conversion %{}",
                        char::from(kind)
                    ));
                }
            };
            let field = prefix.len() + payload.len();
            let padding = width.saturating_sub(field);
            if output.len() + field + padding > LIMIT {
                return Err("Guest printf output exceeds limit".into());
            }
            let zero_pad = numeric && flags.zero && !flags.left && precision.is_none();
            if !flags.left && !zero_pad {
                output.extend(std::iter::repeat_n(b' ', padding));
            }
            output.extend(prefix);
            if zero_pad {
                output.extend(std::iter::repeat_n(b'0', padding));
            }
            output.extend(payload);
            if flags.left {
                output.extend(std::iter::repeat_n(b' ', padding));
            }
        }
        Ok(output)
    }
}
