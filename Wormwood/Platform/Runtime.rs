//! Process metadata shared by native hosts and the isolated browser game worker.
pub(crate) fn process_id() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::process::id()
    }
    // One application owns each worker-local filesystem; no OS PID is exposed.
    #[cfg(target_arch = "wasm32")]
    {
        1
    }
}
/// Flush directory metadata where the platform supports opening directories as
/// files. Windows rejects a regular File::open on a directory with error 5;
/// project data itself is flushed before its atomic rename on every platform.
pub(crate) fn sync_parent_directory(path: &std::path::Path) -> std::io::Result<()> {
    // Windows cannot open a directory with the ordinary file API. All file
    // contents are already synced before replacement; other native systems also
    // sync the parent to make the directory entry durable after a crash.
    if std::env::consts::OS == "windows" {
        return Ok(());
    }
    std::fs::File::open(path)?.sync_all()
}
/// WASI has no symlinks in this application's mounted asset/save trees. Resolve
/// components and verify existence there; native builds retain OS canonicalization.
pub(crate) trait CanonicalPath {
    fn mirror_canonicalize(&self) -> std::io::Result<std::path::PathBuf>;
}
impl<T: AsRef<std::path::Path> + ?Sized> CanonicalPath for T {
    fn mirror_canonicalize(&self) -> std::io::Result<std::path::PathBuf> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.as_ref().canonicalize()
        }
        #[cfg(target_arch = "wasm32")]
        {
            use std::path::{Component, PathBuf};
            let mut out = PathBuf::new();
            for component in self.as_ref().components() {
                match component {
                    Component::RootDir => out.push("/"),
                    Component::Normal(name) => out.push(name),
                    Component::CurDir => {}
                    Component::ParentDir => {
                        if !out.pop() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::PermissionDenied,
                                "path escapes browser mount",
                            ));
                        }
                    }
                    _ => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "invalid browser path",
                        ));
                    }
                }
            }
            if !out.is_absolute() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "browser paths must be absolute",
                ));
            }
            std::fs::metadata(&out)?;
            Ok(out)
        }
    }
}

// Keep platform error numbers and dynamic library names out of callers.
pub(crate) fn log_rotation_blocked(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy
    ) || (std::env::consts::OS == "windows" && error.raw_os_error() == Some(32))
}
pub(crate) fn library_target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

// Compare the directory and staged file identities before aborting an export.
// A name or timestamp cannot establish ownership after an external replacement.
// Keep unsupported filesystems fail-closed before creating any files.
pub(crate) mod export_identity {
    use std::{fs::File, path::Path};
    pub(crate) const SUPPORTED: bool = cfg!(any(unix, windows));
    pub(crate) type Identity = (u64, u64);

    #[cfg(unix)]
    pub(crate) fn file_identity(file: &File) -> Result<Identity, String> {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata().map_err(|e| e.to_string())?;
        Ok((m.dev(), m.ino()))
    }
    #[cfg(unix)]
    pub(crate) fn path_identity(path: &Path) -> Result<Identity, String> {
        use std::os::unix::fs::MetadataExt;
        let m = path.symlink_metadata().map_err(|e| e.to_string())?;
        Ok((m.dev(), m.ino()))
    }

    #[cfg(windows)]
    pub(crate) fn path_identity(path: &Path) -> Result<Identity, String> {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the directory or file itself, including any reparse point, for
        // metadata only. Never follow a substituted link during cleanup.
        let f = File::options().access_mode(0x80)
            .custom_flags(0x02000000 | 0x00200000)
            .open(path).map_err(|e| format!("inspect export identity: {e}"))?;
        file_identity(&f)
    }
    #[cfg(windows)]
    pub(crate) fn file_identity(file: &File) -> Result<Identity, String> {
        use std::os::windows::io::AsRawHandle;
        // BY_HANDLE_FILE_INFORMATION is thirteen DWORDs including three FILETIMEs.
        #[repr(C)]
        #[derive(Default)]
        struct Info {
            attributes: u32, times: [u32; 6], volume: u32, size: [u32; 2],
            links: u32, index_high: u32, index_low: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetFileInformationByHandle(handle: *mut std::ffi::c_void, info: *mut Info) -> i32;
        }
        let mut info = Info::default();
        // SAFETY: the borrowed File keeps the handle alive, and the output
        // is a properly aligned, initialized writable Win32 structure.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let id = (u64::from(info.index_high) << 32) | u64::from(info.index_low);
        if id == 0 { return Err("The export filesystem returned no file identifier".into()); }
        Ok((u64::from(info.volume), id))
    }

    #[cfg(not(any(unix, windows)))]
    pub(crate) fn file_identity(_: &File) -> Result<Identity, String> {
        Err("File identity unavailable".into())
    }
    #[cfg(not(any(unix, windows)))]
    pub(crate) fn path_identity(_: &Path) -> Result<Identity, String> {
        Err("File identity unavailable".into())
    }
}

#[path = "PcmFile.rs"]
pub(crate) mod pcm_file;
