//! Desktop launch profiles. Display names are independent of filesystem IDs.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instance {
    schema_version: u32,
    pub id: String,
    pub name: String,
    pub enabled: Vec<String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn ww_ios_instance_id() -> *const std::ffi::c_char;
    fn ww_ios_instances_dir() -> *const std::ffi::c_char;
}
#[cfg(target_os = "ios")]
fn ios_value(pointer: *const std::ffi::c_char) -> Result<String, String> {
    if pointer.is_null() {
        return Err("Unavailable iOS instance context".into());
    }
    unsafe { std::ffi::CStr::from_ptr(pointer) }
        .to_str()
        .map(str::to_owned)
        .map_err(|e| e.to_string())
}

pub fn active_id() -> Result<String, String> {
    #[cfg(target_os = "ios")]
    let id = ios_value(unsafe { ww_ios_instance_id() })?;
    #[cfg(not(target_os = "ios"))]
    let id = std::env::var("MIRROR_INSTANCE_ID").unwrap_or_else(|_| "default".into());
    if valid_id(&id) {
        Ok(id)
    } else {
        Err("Invalid Mirror instance ID".into())
    }
}

#[cfg(target_os = "ios")]
pub fn directory() -> Result<PathBuf, String> {
    ios_value(unsafe { ww_ios_instances_dir() }).map(PathBuf::from)
}

#[cfg(not(target_os = "ios"))]
pub fn directory() -> Result<PathBuf, String> {
    // The launcher and the game must see the same profiles and world
    // sessions even when a removable library has a new mount point.
    if let Some(root) = std::env::var_os("MIRROR_PORTABLE_ROOT") {
        let root = PathBuf::from(root);
        if !root.is_absolute() || !root.is_dir() {
            return Err("Mirror portable storage is unavailable".into());
        }
        return Ok(root.join("Instances"));
    }
    let home =
        PathBuf::from(std::env::var_os("HOME").ok_or("No home directory for Mirror instances")?);
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/MirrorPrismals")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("MirrorPrismals")
    };
    Ok(base.join("Instances"))
}

pub fn active_root() -> Result<PathBuf, String> {
    Ok(directory()?.join(active_id()?))
}

fn validate(instance: &Instance, id: &str) -> Result<(), String> {
    if instance.schema_version != 1
        || instance.id != id
        || !valid_id(id)
        || instance.name.trim().is_empty()
        || instance.name.chars().count() > 64
        || instance.name.chars().any(char::is_control)
        || instance.enabled.len() > 256
        || instance.enabled.iter().any(|id| !valid_id(id))
    {
        return Err(format!("Invalid instance configuration for {id}"));
    }
    Ok(())
}

pub fn get(id: &str) -> Result<Instance, String> {
    if !valid_id(id) {
        return Err("Invalid Mirror instance ID".into());
    }
    let path = directory()?.join(id).join("instance.json");
    match fs::read(&path) {
        Ok(bytes) => {
            let instance: Instance =
                serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            validate(&instance, id)?;
            Ok(instance)
        }
        Err(e) if id == "default" && e.kind() == std::io::ErrorKind::NotFound => {
            // Only a user's explicitly saved old selection is inherited. In
            // particular the old bundled Color Distortion default is ignored.
            let mut enabled = Vec::new();
            // Only Standard's parent is Application Support. A portable
            // library must never probe a sibling directory on the drive.
            if cfg!(target_os = "macos") && std::env::var_os("MIRROR_PORTABLE_ROOT").is_none() {
                let legacy = directory()?
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .join("Mirror/Mods/enabled.json");
                match fs::read(&legacy) {
                    Ok(bytes) => {
                        #[derive(Deserialize)]
                        struct Selection {
                            schema_version: u32,
                            enabled: Vec<String>,
                        }
                        let selection: Selection = serde_json::from_slice(&bytes)
                            .map_err(|e| format!("{}: {e}", legacy.display()))?;
                        if selection.schema_version != 1 {
                            return Err("Unsupported saved mod selection".into());
                        }
                        enabled = selection.enabled;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("{}: {e}", legacy.display())),
                }
            }
            let instance = Instance {
                schema_version: 1,
                id: id.into(),
                name: "Default".into(),
                enabled,
            };
            validate(&instance, id)?;
            Ok(instance)
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn list() -> Result<Vec<Instance>, String> {
    let mut profiles = vec![get("default")?];
    match fs::read_dir(directory()?) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|e| e.to_string())?;
                let id = entry.file_name();
                let Some(id) = id.to_str() else { continue };
                if id != "default"
                    && valid_id(id)
                    && entry.file_type().map_err(|e| e.to_string())?.is_dir()
                    && entry.path().join("instance.json").is_file()
                {
                    profiles.push(get(id)?);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    profiles[1..].sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(profiles)
}

static SERIAL: AtomicU64 = AtomicU64::new(0);
fn token() -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{time:x}-{:x}-{:x}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    )
}

fn save(instance: &Instance) -> Result<(), String> {
    validate(instance, &instance.id)?;
    let root = directory()?.join(&instance.id);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let temp = root.join(format!(".instance-{}.tmp", token()));
    let bytes = serde_json::to_vec_pretty(instance).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = file
        .write_all(&bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&temp, root.join("instance.json")));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| e.to_string())
}

pub fn create(name: &str) -> Result<Instance, String> {
    let instance = Instance {
        schema_version: 1,
        id: token(),
        name: name.trim().to_owned(),
        enabled: Vec::new(),
    };
    save(&instance)?;
    Ok(instance)
}

pub fn set_enabled(id: &str, enabled: &[String]) -> Result<Instance, String> {
    let mut instance = get(id)?;
    instance.enabled = enabled.to_vec();
    instance.enabled.sort();
    instance.enabled.dedup();
    save(&instance)?;
    Ok(instance)
}
