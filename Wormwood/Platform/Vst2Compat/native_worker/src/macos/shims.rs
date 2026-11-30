//! Bounded C library operations on Intel guest addresses. Every memory access
//! passes through the emulator and no guest pointer becomes a host pointer.
use super::{
    guest::{Guest, PAGE_SIZE},
    macho::Architecture,
};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

const ALLOCATABLE_BYTES: usize = 32 * 1024 * 1024;
pub(super) const HEAP_BYTES: usize = ALLOCATABLE_BYTES + PAGE_SIZE;
const MAX_TRANSFER: usize = 4 * 1024 * 1024;
const MAX_STRING: usize = 64 * 1024;
const ALIGNMENT: usize = 16;
const WCHAR_BYTES: usize = 4;
const EILSEQ: i32 = 92;
const MAX_ACTIVE_GUARDS: usize = 16_384;
pub(super) const REGION_HANDLE_BYTES: u64 = 1024 * 1024;
const MAX_REGIONS: usize = 1024;
const MAX_REGION_DEPTH: u16 = 1024;
const PARAM_ERR: u64 = (-50i64) as u64;
const MAX_KEYS: usize = 4096;
const EPERM: u64 = 1;
const EDEADLK: u64 = 11;

unsafe extern "C" {
    fn rand_r(seed: *mut u32) -> i32;
}

enum Routine {
    Allocate,
    Calloc,
    Realloc,
    Free,
    Copy,
    Set,
    Zero,
    Compare,
    Find,
    StringLength,
    StringCompare,
    BoundedCompare,
    DuplicateString,
    CopyString,
    CopyBoundedString,
    AppendString,
    Uppercase,
    Lowercase,
    WideLength,
    CopyWide,
    CopyBoundedWide,
    AppendBoundedWide,
    CompareBoundedWide,
    CLocaleByte,
    Time,
    RandomSeed,
    Random,
    RandomAt,
    ToWide,
    FromWide,
    Errno,
    GuardAcquire,
    GuardRelease,
    GuardAbort,
    RegionCreate,
    RegionDelete,
    RegionEnter,
    RegionExit,
    KeyLock,
    KeyLockOut,
    KeySetAndUnlock,
}

impl Routine {
    fn by_name(symbol: &str, arch: Architecture) -> Option<Self> {
        Some(match symbol {
            "_malloc" | "__Znwm" | "__Znam" | "__Znwj" | "__Znaj" => Self::Allocate,
            "_calloc" => Self::Calloc,
            "_realloc" => Self::Realloc,
            "_free" | "__ZdlPv" | "__ZdaPv" | "__ZdlPvm" | "__ZdaPvm" | "__ZdlPvj" | "__ZdaPvj" => {
                Self::Free
            }
            "_memcpy" | "_memmove" => Self::Copy,
            "_memset" => Self::Set,
            "_bzero" | "___bzero" => Self::Zero,
            "_memcmp" => Self::Compare,
            "_memchr" => Self::Find,
            "_strlen" => Self::StringLength,
            "_strcmp" => Self::StringCompare,
            "_strncmp" => Self::BoundedCompare,
            "_strdup" => Self::DuplicateString,
            "_strcpy" => Self::CopyString,
            "_strncpy" => Self::CopyBoundedString,
            "_strcat" => Self::AppendString,
            "_toupper" | "___toupper" => Self::Uppercase,
            "_tolower" | "___tolower" => Self::Lowercase,
            "_wcslen" => Self::WideLength,
            "_wcscpy" => Self::CopyWide,
            "_wcsncpy" => Self::CopyBoundedWide,
            "_wcsncat" => Self::AppendBoundedWide,
            "_wcsncmp" => Self::CompareBoundedWide,
            "_wctob" | "_btowc" => Self::CLocaleByte,
            "_time" => Self::Time,
            "_srand" => Self::RandomSeed,
            "_rand" => Self::Random,
            "_rand_r" => Self::RandomAt,
            "_mbstowcs" => Self::ToWide,
            "_wcstombs" => Self::FromWide,
            "___error" => Self::Errno,
            "___cxa_guard_acquire" => Self::GuardAcquire,
            "___cxa_guard_release" => Self::GuardRelease,
            "___cxa_guard_abort" => Self::GuardAbort,
            // These four-byte opaque IDs exist only for the retained i386
            // Multiprocessing Services ABI. They are never host pointers.
            "_MPCreateCriticalRegion" if arch == Architecture::I386 => Self::RegionCreate,
            "_MPDeleteCriticalRegion" if arch == Architecture::I386 => Self::RegionDelete,
            "_MPEnterCriticalRegion" if arch == Architecture::I386 => Self::RegionEnter,
            "_MPExitCriticalRegion" if arch == Architecture::I386 => Self::RegionExit,
            "__keymgr_get_and_lock_processwide_ptr" => Self::KeyLock,
            "__keymgr_get_and_lock_processwide_ptr_2" => Self::KeyLockOut,
            "__keymgr_set_and_unlock_processwide_ptr" => Self::KeySetAndUnlock,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
struct Allocation {
    length: usize,
    capacity: usize,
}

#[derive(Clone, Copy, Default)]
struct KeyRecord {
    pointer: u64,
    locked: bool,
}

pub(super) struct Shims {
    arch: Architecture,
    free: BTreeMap<u64, usize>,
    allocations: BTreeMap<u64, Allocation>,
    scratch: Vec<u8>,
    compare: Vec<u8>,
    errno_address: u64,
    active_guards: BTreeSet<u64>,
    regions: BTreeMap<u32, u16>,
    next_region: u64,
    region_end: u64,
    keys: BTreeMap<u32, KeyRecord>,
    random_seed: u32,
}

impl Shims {
    /// The caller must map a disjoint, writable HEAP_BYTES range in the guest.
    pub(super) fn new(heap_start: u64, arch: Architecture, region_base: u64) -> Self {
        Self {
            arch,
            free: BTreeMap::from([(heap_start, ALLOCATABLE_BYTES)]),
            allocations: BTreeMap::new(),
            scratch: Vec::new(),
            compare: Vec::new(),
            // Each worker runs one guest thread. The final page is outside its
            // allocator and starts zeroed, like the thread-local Darwin errno.
            errno_address: heap_start + ALLOCATABLE_BYTES as u64,
            active_guards: BTreeSet::new(),
            regions: BTreeMap::new(),
            next_region: region_base,
            region_end: region_base + REGION_HANDLE_BYTES,
            keys: BTreeMap::new(),
            random_seed: 1,
        }
    }

    pub(super) fn supports(symbol: &str, arch: Architecture) -> bool {
        Routine::by_name(symbol, arch).is_some()
    }

    fn allocate(&mut self, length: u64) -> Result<u64, String> {
        let length = bounded_size(length, ALLOCATABLE_BYTES, "Guest heap allocation")?;
        let needed = length.max(1).next_multiple_of(ALIGNMENT);
        let (address, capacity) = self
            .free
            .iter()
            .find_map(|(&start, &size)| (size >= needed).then_some((start, size)))
            .ok_or("Guest heap exhausted")?;
        self.free.remove(&address);
        if capacity > needed {
            let next = checked_address(address, needed)?;
            self.free.insert(next, capacity - needed);
        }
        self.allocations.insert(
            address,
            Allocation {
                length,
                capacity: needed,
            },
        );
        Ok(address)
    }

    fn release(&mut self, address: u64) -> Result<(), String> {
        if address == 0 {
            return Ok(());
        }
        let allocation = self
            .allocations
            .remove(&address)
            .ok_or("Invalid guest free/delete")?;
        let next = checked_address(address, allocation.capacity)?;
        let mut begin = address;
        let mut capacity = allocation.capacity;
        // Rejoin neighbouring free ranges so allocation churn does not exhaust
        // a heap with enough available memory.
        if let Some((&start, &size)) = self.free.range(..address).next_back()
            && checked_address(start, size)? == address
        {
            self.free.remove(&start);
            begin = start;
            capacity += size;
        }
        if let Some(size) = self.free.remove(&next) {
            capacity += size;
        }
        self.free.insert(begin, capacity);
        Ok(())
    }

    fn realloc(&mut self, guest: &mut Guest, address: u64, length: u64) -> Result<u64, String> {
        if address == 0 {
            return self.allocate(length);
        }
        let length = bounded_size(length, ALLOCATABLE_BYTES, "Guest realloc")?;
        let old = *self
            .allocations
            .get(&address)
            .ok_or("Invalid guest realloc")?;
        if old.capacity >= length {
            self.allocations.get_mut(&address).unwrap().length = length;
            return Ok(address);
        }
        // A disjoint destination can be copied in bounded chunks while keeping
        // the original valid until every copy succeeds.
        let destination = self.allocate(length as u64)?;
        let transfer = old.length.min(PAGE_SIZE);
        self.scratch.resize(transfer, 0);
        let mut offset = 0;
        while offset < old.length {
            let count = transfer.min(old.length - offset);
            let buffer = &mut self.scratch[..count];
            let copied = guest
                .read(checked_address(address, offset)?, buffer)
                .and_then(|()| guest.write(checked_address(destination, offset)?, buffer));
            if let Err(error) = copied {
                self.release(destination)?;
                return Err(error);
            }
            offset += count;
        }
        self.release(address)?;
        Ok(destination)
    }

    // LFX's legacy guest starts with Darwin's NONE/C encoding. Verified against
    // native macOS libc, where 0xff widens to wchar 0xff and larger wchar values
    // fail to narrow with EILSEQ. Locale switching and UTF-8 are separate APIs.
    fn multibyte_to_wide(
        &mut self,
        guest: &mut Guest,
        destination: u64,
        source: u64,
        limit: u64,
    ) -> Result<u64, String> {
        let query = destination == 0;
        let count = if query {
            MAX_STRING
        } else {
            bounded_size(limit, MAX_STRING, "Guest multibyte conversion")?
        };
        guest_string(guest, source, count, query, &mut self.scratch)?;
        let converted = self.scratch.len();
        if !query {
            self.compare.clear();
            for &byte in &self.scratch {
                self.compare
                    .extend_from_slice(&u32::from(byte).to_le_bytes());
            }
            if converted < count {
                self.compare.extend_from_slice(&[0; WCHAR_BYTES]);
            }
            guest.write(destination, &self.compare)?;
        }
        Ok(converted as u64)
    }

    fn wide_to_multibyte(
        &mut self,
        guest: &mut Guest,
        destination: u64,
        source: u64,
        limit: u64,
    ) -> Result<u64, String> {
        let query = destination == 0;
        let count = if query {
            MAX_STRING
        } else {
            bounded_size(limit, MAX_STRING, "Guest wide-character conversion")?
        };
        self.scratch.clear();
        let mut terminated = false;
        for index in 0..count {
            let mut bytes = [0; WCHAR_BYTES];
            guest.read(checked_address(source, index * WCHAR_BYTES)?, &mut bytes)?;
            let value = u32::from_le_bytes(bytes);
            if value == 0 {
                terminated = true;
                break;
            }
            let Ok(byte) = u8::try_from(value) else {
                if !query {
                    guest.write(destination, &self.scratch)?;
                }
                guest.write(self.errno_address, &EILSEQ.to_le_bytes())?;
                // size_t(-1) is all ones on both guest word sizes.
                return Ok(u64::MAX);
            };
            self.scratch.push(byte);
        }
        if query && !terminated {
            return Err("Unterminated or oversized guest wide string".into());
        }
        let converted = self.scratch.len();
        if !query {
            if terminated {
                self.scratch.push(0);
            }
            guest.write(destination, &self.scratch)?;
        }
        Ok(converted as u64)
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        symbol: &str,
        args: [u64; 6],
    ) -> Result<u64, String> {
        let [a, b, c, ..] = args;
        let routine = Routine::by_name(symbol, self.arch)
            .ok_or_else(|| format!("Unsupported Darwin VST2 import {symbol}"))?;
        match routine {
            Routine::Allocate => self.allocate(a),
            Routine::Calloc => {
                let size = a.checked_mul(b).ok_or("Guest calloc overflow")?;
                let count = bounded_size(size, MAX_TRANSFER, "Guest calloc")?;
                let address = self.allocate(size)?;
                self.scratch.resize(count, 0);
                self.scratch.fill(0);
                guest.write(address, &self.scratch)?;
                Ok(address)
            }
            Routine::Realloc => self.realloc(guest, a, b),
            Routine::Free => {
                self.release(a)?;
                Ok(0)
            }
            Routine::Copy => {
                // Snapshot guest bytes so memmove is correct for either
                // overlap direction. memcpy on nonoverlapping ranges matches.
                let count = bounded_size(c, MAX_TRANSFER, "Guest memory copy")?;
                self.scratch.resize(count, 0);
                guest.read(b, &mut self.scratch)?;
                guest.write(a, &self.scratch)?;
                Ok(a)
            }
            Routine::Set | Routine::Zero => {
                let zero = matches!(routine, Routine::Zero);
                let (byte, size) = if zero { (0, b) } else { (b as u8, c) };
                let count = bounded_size(size, MAX_TRANSFER, "Guest memory fill")?;
                self.scratch.resize(count, byte);
                self.scratch.fill(byte);
                guest.write(a, &self.scratch)?;
                Ok(if zero { 0 } else { a })
            }
            Routine::Compare => {
                let count = bounded_size(c, MAX_TRANSFER, "Guest memory comparison")?;
                self.scratch.resize(count, 0);
                self.compare.resize(count, 0);
                guest.read(a, &mut self.scratch)?;
                guest.read(b, &mut self.compare)?;
                Ok(sign(self.scratch.cmp(&self.compare)))
            }
            Routine::Find => {
                let count = bounded_size(c, MAX_TRANSFER, "Guest memory search")?;
                self.scratch.resize(count, 0);
                guest.read(a, &mut self.scratch)?;
                self.scratch
                    .iter()
                    .position(|&byte| byte == b as u8)
                    .map_or(Ok(0), |offset| checked_address(a, offset))
            }
            Routine::StringLength => {
                guest_string(guest, a, MAX_STRING, true, &mut self.scratch)?;
                Ok(self.scratch.len() as u64)
            }
            Routine::StringCompare | Routine::BoundedCompare => {
                let require_null = matches!(routine, Routine::StringCompare);
                let count = if require_null {
                    MAX_STRING
                } else {
                    bounded_size(c, MAX_TRANSFER, "Guest string comparison")?
                };
                guest_string(guest, a, count, require_null, &mut self.scratch)?;
                guest_string(guest, b, count, require_null, &mut self.compare)?;
                Ok(sign(self.scratch.cmp(&self.compare)))
            }
            Routine::DuplicateString => {
                guest_string(guest, a, MAX_STRING, true, &mut self.scratch)?;
                self.scratch.push(0);
                let address = self.allocate(self.scratch.len() as u64)?;
                guest.write(address, &self.scratch)?;
                Ok(address)
            }
            Routine::CopyString | Routine::CopyBoundedString | Routine::AppendString => {
                let bounded = matches!(routine, Routine::CopyBoundedString);
                let count = if bounded {
                    bounded_size(c, MAX_TRANSFER, "Guest string copy")?
                } else {
                    MAX_STRING
                };
                let destination = if matches!(routine, Routine::AppendString) {
                    guest_string(guest, a, MAX_STRING, true, &mut self.compare)?;
                    checked_address(a, self.compare.len())?
                } else {
                    a
                };
                guest_string(guest, b, count, !bounded, &mut self.scratch)?;
                if bounded {
                    self.scratch.resize(count, 0);
                } else {
                    self.scratch.push(0);
                }
                guest.write(destination, &self.scratch)?;
                Ok(a)
            }
            Routine::Uppercase | Routine::Lowercase => {
                let character = a as i32;
                let converted = u8::try_from(character).map_or(character, |byte| {
                    i32::from(if matches!(routine, Routine::Uppercase) {
                        byte.to_ascii_uppercase()
                    } else {
                        byte.to_ascii_lowercase()
                    })
                });
                Ok(i64::from(converted) as u64)
            }
            Routine::WideLength => {
                guest_wide_string(guest, a, MAX_STRING, true, &mut self.scratch)?;
                Ok((self.scratch.len() / WCHAR_BYTES) as u64)
            }
            Routine::CopyWide | Routine::CopyBoundedWide | Routine::AppendBoundedWide => {
                let require_null = matches!(routine, Routine::CopyWide);
                let count = if require_null {
                    MAX_STRING
                } else {
                    bounded_size(c, MAX_STRING, "Guest wide string copy")?
                };
                let destination = if matches!(routine, Routine::AppendBoundedWide) {
                    guest_wide_string(guest, a, MAX_STRING, true, &mut self.compare)?;
                    checked_address(a, self.compare.len())?
                } else {
                    a
                };
                guest_wide_string(guest, b, count, require_null, &mut self.scratch)?;
                if matches!(routine, Routine::CopyBoundedWide) {
                    self.scratch.resize(count * WCHAR_BYTES, 0);
                } else {
                    self.scratch.extend_from_slice(&[0; WCHAR_BYTES]);
                }
                guest.write(destination, &self.scratch)?;
                Ok(a)
            }
            Routine::CompareBoundedWide => {
                let count = bounded_size(c, MAX_STRING, "Guest wide string comparison")?;
                guest_wide_string(guest, a, count, false, &mut self.scratch)?;
                guest_wide_string(guest, b, count, false, &mut self.compare)?;
                // Darwin wchar_t is a signed 32-bit scalar, not UTF-16.
                Ok(sign(
                    wide_values(&self.scratch).cmp(wide_values(&self.compare)),
                ))
            }
            Routine::CLocaleByte => {
                let value = a as u32;
                Ok(if value <= 255 {
                    u64::from(value)
                } else {
                    u64::MAX
                })
            }
            Routine::Time => {
                let seconds = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_secs();
                let width = self.arch.pointer_size();
                if width == 4 && seconds > i32::MAX as u64 {
                    guest.write(self.errno_address, &libc::EOVERFLOW.to_le_bytes())?;
                    return Ok(u64::MAX);
                }
                if a != 0 {
                    guest.write(a, &seconds.to_le_bytes()[..width])?;
                }
                Ok(seconds)
            }
            Routine::RandomSeed => {
                self.random_seed = a as u32;
                Ok(0)
            }
            Routine::Random | Routine::RandomAt => {
                let indirect = matches!(routine, Routine::RandomAt);
                let mut seed = self.random_seed;
                if indirect {
                    let mut bytes = [0; 4];
                    guest.read(a, &mut bytes)?;
                    seed = u32::from_le_bytes(bytes);
                }
                // Only a locally owned seed pointer reaches the host libc.
                let result = unsafe { rand_r(&mut seed) };
                if indirect {
                    guest.write(a, &seed.to_le_bytes())?;
                } else {
                    self.random_seed = seed;
                }
                Ok(result as u64)
            }
            Routine::ToWide => self.multibyte_to_wide(guest, a, b, c),
            Routine::FromWide => self.wide_to_multibyte(guest, a, b, c),
            Routine::Errno => Ok(self.errno_address),
            Routine::GuardAcquire => {
                // The Itanium C++ ABI uses the first byte of the guard as its
                // initialized flag. Pending initializers are worker-owned.
                let mut initialized = [0];
                guest.read(a, &mut initialized)?;
                if initialized[0] != 0 {
                    return Ok(0);
                }
                if self.active_guards.contains(&a) {
                    return Err("Recursive guest C++ static initialization".into());
                }
                if self.active_guards.len() == MAX_ACTIVE_GUARDS {
                    return Err("Too many active guest C++ static initializers".into());
                }
                self.active_guards.insert(a);
                Ok(1)
            }
            Routine::GuardRelease | Routine::GuardAbort => {
                if !self.active_guards.contains(&a) {
                    return Err("Guest C++ guard released without acquisition".into());
                }
                if matches!(routine, Routine::GuardRelease) {
                    guest.write(a, &[1])?;
                }
                self.active_guards.remove(&a);
                Ok(0)
            }
            Routine::RegionCreate => {
                if self.regions.len() == MAX_REGIONS || self.next_region == self.region_end {
                    return Err("Guest critical-region identity limit exceeded".into());
                }
                let token = u32::try_from(self.next_region)
                    .map_err(|_| "Invalid guest critical-region handle")?;
                guest.write(a, &token.to_le_bytes())?;
                self.regions.insert(token, 0);
                self.next_region += 16;
                Ok(0)
            }
            Routine::RegionDelete | Routine::RegionEnter | Routine::RegionExit => {
                let Ok(token) = u32::try_from(a) else {
                    return Ok(PARAM_ERR);
                };
                let Some(depth) = self.regions.get_mut(&token) else {
                    return Ok(PARAM_ERR);
                };
                // The worker runs one guest task. A valid recursive entry is
                // immediately granted to that task, independent of timeout.
                match routine {
                    Routine::RegionEnter if *depth < MAX_REGION_DEPTH => *depth += 1,
                    Routine::RegionExit if *depth != 0 => *depth -= 1,
                    Routine::RegionDelete if *depth == 0 => {
                        self.regions.remove(&token);
                    }
                    Routine::RegionEnter => {
                        return Err("Guest critical-region recursion limit exceeded".into());
                    }
                    Routine::RegionExit => {
                        return Err("Guest critical region exited without acquisition".into());
                    }
                    _ => return Err("Guest critical region deleted while held".into()),
                }
                Ok(0)
            }
            Routine::KeyLock | Routine::KeyLockOut => {
                let key = a as u32;
                let output_pointer = matches!(routine, Routine::KeyLockOut);
                let current = self.keys.get(&key).copied().unwrap_or_default();
                // Key-manager locks belong to the single guest task. Preserve
                // the public status code on the V2 out-pointer variant.
                if current.locked {
                    return if output_pointer {
                        Ok(EDEADLK)
                    } else {
                        Err("Recursive guest process-wide key-manager lock".into())
                    };
                }
                if !self.keys.contains_key(&key) && self.keys.len() == MAX_KEYS {
                    return Err("Guest process-wide key-manager limit exceeded".into());
                }
                if output_pointer {
                    guest.write(
                        b,
                        &current.pointer.to_le_bytes()[..self.arch.pointer_size()],
                    )?;
                }
                self.keys.insert(
                    key,
                    KeyRecord {
                        locked: true,
                        ..current
                    },
                );
                Ok(if output_pointer { 0 } else { current.pointer })
            }
            Routine::KeySetAndUnlock => {
                let Some(record) = self
                    .keys
                    .get_mut(&(a as u32))
                    .filter(|record| record.locked)
                else {
                    return Ok(EPERM);
                };
                record.pointer = b;
                record.locked = false;
                Ok(0)
            }
        }
    }
}

fn bounded_size(value: u64, max: usize, operation: &str) -> Result<usize, String> {
    usize::try_from(value)
        .ok()
        .filter(|&bytes| bytes <= max)
        .ok_or_else(|| format!("{operation} exceeds supported size"))
}

fn checked_address(base: u64, offset: usize) -> Result<u64, String> {
    base.checked_add(offset as u64)
        .ok_or_else(|| "Guest memory address overflow".into())
}

fn sign(order: Ordering) -> u64 {
    match order {
        Ordering::Less => (-1i64) as u64,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn wide_values(bytes: &[u8]) -> impl Iterator<Item = i32> + '_ {
    bytes
        .chunks_exact(WCHAR_BYTES)
        .map(|part| i32::from_le_bytes(part.try_into().unwrap()))
        // Treat a shorter terminated string as a NUL comparison, including
        // when the other string's next signed wchar is negative.
        .chain(std::iter::once(0))
}

fn guest_string(
    guest: &Guest,
    address: u64,
    limit: usize,
    require_null: bool,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    out.clear();
    let mut buffer = [0; PAGE_SIZE];
    while out.len() < limit {
        let start = checked_address(address, out.len())?;
        // Do not read across a page boundary before checking for the NUL.
        let length = (PAGE_SIZE - (start % PAGE_SIZE as u64) as usize).min(limit - out.len());
        let next = &mut buffer[..length];
        guest.read(start, next)?;
        if let Some(end) = next.iter().position(|&byte| byte == 0) {
            out.extend_from_slice(&next[..end]);
            return Ok(());
        }
        out.extend_from_slice(next);
    }
    if require_null {
        Err("Unterminated or oversized guest string".into())
    } else {
        Ok(())
    }
}

fn guest_wide_string(
    guest: &Guest,
    address: u64,
    limit: usize,
    require_null: bool,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    out.clear();
    let mut buffer = [0; PAGE_SIZE];
    let limit = limit * WCHAR_BYTES;
    while out.len() < limit {
        let start = checked_address(address, out.len())?;
        let page_left = PAGE_SIZE - (start % PAGE_SIZE as u64) as usize;
        // An unaligned wchar can straddle a page. Read only that word across
        // the boundary and go back to page-local reads on the next iteration.
        let bytes = (page_left / WCHAR_BYTES * WCHAR_BYTES)
            .max(WCHAR_BYTES)
            .min(limit - out.len());
        let next = &mut buffer[..bytes];
        guest.read(start, next)?;
        if let Some(index) = next
            .chunks_exact(WCHAR_BYTES)
            .position(|word| word == [0; WCHAR_BYTES])
        {
            out.extend_from_slice(&next[..index * WCHAR_BYTES]);
            return Ok(());
        }
        out.extend_from_slice(next);
    }
    if require_null {
        Err("Unterminated or oversized guest wide string".into())
    } else {
        Ok(())
    }
}
