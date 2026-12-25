//! macOS native package policy. The signed app's resource is the only source
//! of official fingerprints. A mod name, version, or stock flag grants nothing.
use std::{
    collections::BTreeMap,
    fs::{self, File},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

unsafe extern "C" {
    fn ww_confirm_custom_native_mods() -> i32;
    fn ww_custom_native_mods() -> i32;
    fn ww_set_custom_native_mods(enabled: i32) -> i32;
    fn ww_mod_digest(fd: i32, out: *mut u8) -> i32;
}

fn permission() -> &'static AtomicBool {
    static SETTING: OnceLock<AtomicBool> = OnceLock::new();
    SETTING.get_or_init(|| AtomicBool::new(unsafe { ww_custom_native_mods() == 1 }))
}

pub(super) fn allowed() -> bool {
    permission().load(Ordering::Acquire)
}

pub(super) fn toggle() -> Result<(), String> {
    let enabled = !allowed();
    if enabled && unsafe { ww_confirm_custom_native_mods() } != 1 {
        return Ok(());
    }
    if unsafe { ww_set_custom_native_mods(i32::from(enabled)) } != 1 {
        return Err("Could not save the native mod permission.".into());
    }
    permission().store(enabled, Ordering::Release);
    Ok(())
}

type Files = BTreeMap<String, (u64, String)>;
type Catalog = BTreeMap<String, Files>;

fn catalog() -> Result<&'static Catalog, String> {
    static OFFICIAL: OnceLock<Result<Catalog, String>> = OnceLock::new();
    OFFICIAL
        .get_or_init(|| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            if !exe.ends_with("Contents/MacOS/wormwood-engine") {
                return Err("No official package list in this development executable.".into());
            }
            let path = exe
                .ancestors()
                .nth(2)
                .ok_or("Missing app resources")?
                .join("Resources/official-mods.json");
            let bytes =
                fs::read(path).map_err(|_| "Missing official package list. Reinstall Mirror.")?;
            serde_json::from_slice(&bytes)
                .map_err(|_| "Invalid official package list. Reinstall Mirror.".into())
        })
        .as_ref()
        .map_err(Clone::clone)
}

// Checking a cached library should not stream hundreds of MiB for every
// additional instance of a stock processor. A replacement or edit invalidates
// the cached result. Cache only successful comparisons to the app's digest.
#[derive(PartialEq, Eq, Clone, Copy)]
struct Identity(u64, u64, u64, i64, i64, i64, i64);
fn identity(m: &fs::Metadata) -> Identity {
    Identity(
        m.dev(),
        m.ino(),
        m.len(),
        m.ctime(),
        m.ctime_nsec(),
        m.mtime(),
        m.mtime_nsec(),
    )
}

fn check_file(path: &Path, expected: &(u64, String)) -> Result<(), String> {
    static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, (Identity, String)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != expected.0 {
        return Err("Unexpected file type or size".into());
    }
    let stamp = identity(&meta);
    if cache
        .lock()
        .map_err(|_| "Mod cache unavailable")?
        .get(path)
        .is_some_and(|(old, digest)| *old == stamp && digest == &expected.1)
    {
        return Ok(());
    }
    let mut bytes = [0u8; 32];
    if unsafe { ww_mod_digest(file.as_raw_fd(), bytes.as_mut_ptr()) } != 1 {
        return Err("Could not read the complete mod file".into());
    }
    let digest: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if digest != expected.1 || identity(&file.metadata().map_err(|e| e.to_string())?) != stamp {
        return Err("File contents differ".into());
    }
    let mut cache = cache.lock().map_err(|_| "Mod cache unavailable")?;
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(path.to_owned(), (stamp, digest));
    Ok(())
}

fn verify_tree(root: &Path, files: &Files) -> Result<(), String> {
    if !files.contains_key("mod.json") || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err("Missing package directory or manifest".into());
    }
    let mut pending = vec![root.to_owned()];
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let key = path
                .strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .ok_or("Invalid mod path")?;
            if kind.is_dir() {
                let prefix = format!("{key}/");
                if !files.keys().any(|name| name.starts_with(&prefix)) {
                    return Err(format!("Unexpected directory {key}"));
                }
                pending.push(path);
            } else if kind.is_file() {
                if entry.file_name() == ".DS_Store" {
                    continue;
                }
                let expected = files
                    .get(key)
                    .ok_or_else(|| format!("Unexpected file {key}"))?;
                check_file(&path, expected).map_err(|err| format!("{key} ({err})"))?;
                count += 1;
            } else {
                return Err("Package contains a link or special file".into());
            }
        }
    }
    if count != files.len() {
        return Err("Missing required files".into());
    }
    Ok(())
}

pub(crate) fn verify(id: &str, root: &Path) -> Result<(), String> {
    // Cargo unit fixtures use generated libraries outside an app bundle.
    authorize(cfg!(test) || allowed(), id, root, catalog)
}

fn authorize<'a>(
    custom: bool,
    id: &str,
    root: &Path,
    inventory: impl FnOnce() -> Result<&'a Catalog, String>,
) -> Result<(), String> {
    if custom {
        return Ok(());
    }
    let result = inventory().and_then(|index| {
        let files = index.get(id).ok_or("Not supplied with this build")?;
        verify_tree(root, files)
    });
    result.map_err(|reason|format!("Blocked native mod {id}. {reason}. Install the matching package from this Mirror release or disable it in Manage mods."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_explicit_permission_accepts_an_unlisted_package() {
        let empty = Catalog::new();
        let path = Path::new("unlisted");
        assert!(authorize(false, "example", path, || Ok(&empty)).is_err());
        assert!(authorize(false, "prismals", path, || Err("missing inventory".into())).is_err());
        assert!(authorize(true, "example", path, || panic!("unnecessary inventory")).is_ok());
    }

    #[test]
    fn official_package_checks_content_membership_and_links() {
        let root = std::env::temp_dir().join(format!(
            "mirror-mod-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let manifest = root.join("mod.json");
        let library = root.join("lib/test.dylib");
        fs::create_dir(root.join("lib")).unwrap();
        fs::write(&manifest, b"{}").unwrap();
        fs::write(&library, b"abc").unwrap();
        let files = Files::from([
            (
                "mod.json".into(),
                (
                    2,
                    "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a".into(),
                ),
            ),
            (
                "lib/test.dylib".into(),
                (
                    3,
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
                ),
            ),
        ]);
        assert!(verify_tree(&root, &files).is_ok());
        fs::write(root.join(".DS_Store"), b"finder").unwrap();
        assert!(verify_tree(&root, &files).is_ok());
        fs::write(root.join("extra"), b"x").unwrap();
        assert!(verify_tree(&root, &files).is_err());
        fs::remove_file(root.join("extra")).unwrap();
        fs::write(&library, b"xyz").unwrap();
        assert!(verify_tree(&root, &files).is_err());
        fs::remove_file(&library).unwrap();
        assert!(verify_tree(&root, &files).is_err());
        symlink(&manifest, &library).unwrap();
        assert!(verify_tree(&root, &files).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
