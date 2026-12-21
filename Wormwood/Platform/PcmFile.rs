//! Process-private scratch space. A file is unreachable by name before any
//! audio is written. Its immutable mapping lives until the last PCM owner drops.
//! No caller can map arbitrary user paths or mutate the backing bytes.
pub(crate) const AVAILABLE: bool = cfg!(any(unix, windows));

#[cfg(any(unix, windows))]
mod native {
    use std::{
        fs::{File, OpenOptions},
        io::{self, Seek, SeekFrom, Write},
        sync::atomic::{AtomicUsize, Ordering},
    };
    pub(crate) struct Writer {
        file: Option<File>,
        samples: usize,
    }
    impl Writer {
        pub(crate) fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            for _ in 0..128 {
                let key = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    ".mirror-pcm-{}-{key}",
                    crate::platform_runtime::process_id()
                ));
                let mut options = OpenOptions::new();
                options.read(true).write(true).create_new(true);
                api::private(&mut options);
                match options.open(&path) {
                    Ok(file) => {
                        api::unlink(path)?;
                        return Ok(Self {
                            file: Some(file),
                            samples: 0,
                        });
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
            Err(io::Error::other("Cannot create a private audio file"))
        }
        // An earlier multi-lane block can fail after writing one lane. Retry at
        // the last accepted offset and never expose an uncommitted partial tail.
        pub(crate) fn append(&mut self, at: usize, values: &[f32]) -> io::Result<()> {
            if at > self.samples {
                return Err(io::Error::other("Gap in recording file"));
            }
            let end = at
                .checked_add(values.len())
                .filter(|&n| n <= isize::MAX as usize / 4)
                .ok_or_else(|| io::Error::other("PCM length overflow"))?;
            let file = self
                .file
                .as_mut()
                .ok_or_else(|| io::Error::other("Recording is sealed"))?;
            if self.samples != at {
                file.seek(SeekFrom::Start(at as u64 * 4))?;
            }
            // f32 has no padding. Scratch samples retain native byte order.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    values.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(values),
                )
            };
            if let Err(e) = file.write_all(bytes) {
                // Force a seek even when the error followed a short write.
                self.samples = usize::MAX;
                return Err(e);
            }
            self.samples = end;
            Ok(())
        }
        pub(crate) fn seal(&mut self, samples: usize) -> io::Result<Mapping> {
            if samples == 0 || samples > self.samples || samples > isize::MAX as usize / 4 {
                return Err(io::Error::other("Invalid recording length"));
            }
            let bytes = samples * 4;
            let file = self
                .file
                .as_mut()
                .ok_or_else(|| io::Error::other("Recording is sealed"))?;
            if file.metadata()?.len() < bytes as u64 {
                return Err(io::Error::other("Short recording file"));
            }
            let address = api::map(file, bytes)?;
            // The Writer is only reachable through a mutable reference here.
            // Revoke its file before exposing the read-only mapping.
            self.file = None;
            self.samples = 0;
            Ok(Mapping { address, samples })
        }
    }
    pub(crate) struct Mapping {
        address: *const f32,
        samples: usize,
    }
    // Private read-only data survives closing the last file handle on both
    // APIs. No application code can write after sealing the scratch file.
    unsafe impl Send for Mapping {}
    unsafe impl Sync for Mapping {}
    impl Mapping {
        pub(crate) fn values(&self) -> &[f32] {
            unsafe { std::slice::from_raw_parts(self.address, self.samples) }
        }
    }
    impl Drop for Mapping {
        fn drop(&mut self) {
            unsafe { api::unmap(self.address, self.samples * 4) }
        }
    }

    #[cfg(unix)]
    mod api {
        use std::{
            ffi::c_void,
            fs::{File, OpenOptions},
            io,
            os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
            path::PathBuf,
        };
        unsafe extern "C" {
            fn mmap(
                addr: *mut c_void,
                length: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                offset: i64,
            ) -> *mut c_void;
            fn munmap(addr: *mut c_void, length: usize) -> i32;
        }
        pub(super) fn private(options: &mut OpenOptions) {
            options.mode(0o600);
        }
        pub(super) fn unlink(path: PathBuf) -> io::Result<()> {
            std::fs::remove_file(path)
        }
        pub(super) fn map(file: &File, bytes: usize) -> io::Result<*const f32> {
            // PROT_READ | MAP_PRIVATE, from offset zero.
            let ptr = unsafe { mmap(std::ptr::null_mut(), bytes, 1, 2, file.as_raw_fd(), 0) };
            if ptr as isize == -1 || ptr.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(ptr.cast())
        }
        pub(super) unsafe fn unmap(ptr: *const f32, bytes: usize) {
            unsafe {
                munmap(ptr.cast_mut().cast(), bytes);
            }
        }
    }

    #[cfg(windows)]
    mod api {
        use std::{
            ffi::c_void,
            fs::{File, OpenOptions},
            io,
            os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
            path::PathBuf,
        };
        type Handle = *mut c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateFileMappingW(
                file: Handle,
                security: Handle,
                protection: u32,
                high: u32,
                low: u32,
                name: *const u16,
            ) -> Handle;
            fn MapViewOfFile(
                file: Handle,
                access: u32,
                high: u32,
                low: u32,
                length: usize,
            ) -> Handle;
            fn UnmapViewOfFile(view: *const c_void) -> i32;
            fn CloseHandle(handle: Handle) -> i32;
        }
        pub(super) fn private(options: &mut OpenOptions) {
            // FILE_FLAG_DELETE_ON_CLOSE. Deny access by other processes.
            options.share_mode(0).custom_flags(0x04000000);
        }
        pub(super) fn unlink(_: PathBuf) -> io::Result<()> {
            Ok(())
        }
        pub(super) fn map(file: &File, bytes: usize) -> io::Result<*const f32> {
            let h = unsafe {
                CreateFileMappingW(
                    file.as_raw_handle(),
                    std::ptr::null_mut(),
                    2,
                    0,
                    0,
                    std::ptr::null(),
                )
            };
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let ptr = unsafe { MapViewOfFile(h, 4, 0, 0, bytes) };
            let result = if ptr.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(ptr as *const f32)
            };
            unsafe {
                CloseHandle(h);
            }
            result
        }
        pub(super) unsafe fn unmap(ptr: *const f32, _: usize) {
            unsafe {
                UnmapViewOfFile(ptr.cast());
            }
        }
    }
}
#[cfg(not(any(unix, windows)))]
mod native {
    use std::io;
    pub(crate) struct Writer;
    pub(crate) struct Mapping;
    impl Writer {
        pub(crate) fn new() -> io::Result<Self> {
            Err(io::Error::other("Host has no disk mappings"))
        }
        pub(crate) fn append(&mut self, _: usize, _: &[f32]) -> io::Result<()> {
            unreachable!()
        }
        pub(crate) fn seal(&mut self, _: usize) -> io::Result<Mapping> {
            unreachable!()
        }
    }
    impl Mapping {
        pub(crate) fn values(&self) -> &[f32] {
            unreachable!()
        }
    }
}
pub(crate) use native::{Mapping, Writer};
