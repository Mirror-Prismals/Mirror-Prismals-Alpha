//! Instance management runs in a separate process from the game and its plugins.
use crate::{instances, modding};
use serde_json::{Value, json};
#[path = "LauncherCatalog.rs"]
mod catalog;
#[path = "ModTrust.rs"]
pub(crate) mod trust;
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString, c_char},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
unsafe extern "C" {
    fn ww_launcher_dashboard(model: *const c_char, selected: *mut usize) -> i32;
    fn ww_menu_choose(
        title: *const c_char,
        prompt: *const c_char,
        choices: *const c_char,
        backend: *const c_char,
    ) -> i32;
    fn ww_menu_input(
        title: *const c_char,
        prompt: *const c_char,
        initial: *const c_char,
        backend: *const c_char,
        out: *mut c_char,
        capacity: usize,
    ) -> i32;
    fn ww_menu_finish();
    fn ww_pick_mod(initial: *const c_char, out: *mut c_char, capacity: usize) -> i32;
}
fn cstr(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "Text contains a null character".into())
}
fn choose(title: &str, subtitle: &str, labels: &[String]) -> Result<Option<usize>, String> {
    let json = serde_json::to_string(labels).map_err(|e| e.to_string())?;
    let i = unsafe {
        ww_menu_choose(
            cstr(title)?.as_ptr(),
            cstr(subtitle)?.as_ptr(),
            cstr(&json)?.as_ptr(),
            c"".as_ptr(),
        )
    };
    if i == -1 {
        return Ok(None);
    }
    if i < 0 || i as usize >= labels.len() {
        return Err(
            "Could not display the Mirror menu. Open Mirror Installer to choose a graphics API."
                .into(),
        );
    }
    Ok(Some(i as usize))
}
fn notice(error: &str) -> Result<(), String> {
    choose("Mirror Launcher", error, &["Back".into()]).map(|_| ())
}
fn instance_name() -> Result<Option<String>, String> {
    let mut buf = [0i8; 512];
    match unsafe {
        ww_menu_input(
            c"Create instance".as_ptr(),
            c"Instance name".as_ptr(),
            c"".as_ptr(),
            c"".as_ptr(),
            buf.as_mut_ptr(),
            buf.len(),
        )
    } {
        0 => Ok(None),
        1 => Ok(Some(
            unsafe { CStr::from_ptr(buf.as_ptr()) }
                .to_string_lossy()
                .into_owned(),
        )),
        _ => Err("Could not display instance name entry".into()),
    }
}
fn installed_dir() -> Result<PathBuf, String> {
    std::env::var_os("MIRROR_MOD_PATH")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|p| PathBuf::from(p).join("Library/Application Support/Mirror/Mods"))
        })
        .ok_or_else(|| "The Mirror Mods directory could not be located".into())
}
fn package_source() -> Result<PathBuf, String> {
    let engine = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(engine
        .ancestors()
        .nth(4)
        .ok_or("Mirror.app is missing")?
        .join("Mirror Mod Packages"))
}
fn copy_package(source: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir(dest).map_err(|e| e.to_string())?;
    for item in fs::read_dir(source).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let kind = item.file_type().map_err(|e| e.to_string())?;
        let out = dest.join(item.file_name());
        if kind.is_dir() {
            copy_package(&item.path(), &out)?;
        } else if kind.is_file() {
            fs::copy(item.path(), out).map_err(|e| e.to_string())?;
        } else {
            return Err("A mod package must contain regular files and directories".into());
        }
    }
    Ok(())
}
fn install_mod(directory: &Path) -> Result<(), String> {
    let initial = package_source()?;
    let mut buffer = [0i8; 4096];
    let result = unsafe {
        ww_pick_mod(
            cstr(&initial.to_string_lossy())?.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
        )
    };
    if result == 0 {
        return Ok(());
    }
    if result != 1 {
        return Err("Could not read the selected package path".into());
    }
    let source = PathBuf::from(
        unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_str()
            .map_err(|e| e.to_string())?,
    );
    let package = modding::Package::read(&source)?;
    trust::verify(&package.id, &package.root)?;
    let existing = modding::inventory(&[directory.to_path_buf()])?.remove(&package.id);
    if let Some(old) = &existing {
        let message = format!(
            "Replace {} {} with {}? Running Mirror instances must be restarted to use the update. A backup of the previous package will be kept.",
            old.name, old.version, package.version
        );
        if choose(
            "Update mod",
            &message,
            &["Update mod".into(), "Cancel".into()],
        )? != Some(0)
        {
            return Ok(());
        }
    }
    let backup = install_package(
        &source,
        directory,
        existing.as_ref().map(|p| p.root.as_path()),
    )?;
    if backup.is_some() {
        notice(
            "Mod updated. Restart any running Mirror instance to use it. The previous package was retained in the Mod Backups folder beside Mods.",
        )?;
    } else {
        notice("Mod installed. Enable it in Manage mods for the instance you want to use.")?;
    }
    Ok(())
}

// Package replacement is atomic within the Mods filesystem. Validation and the
// full copy finish before the installed directory is moved; a failed final
// rename restores it. Backups live outside discovery, so they cannot create a
// duplicate mod ID or change any instance selection.
fn install_package(
    source: &Path,
    directory: &Path,
    existing: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    install_package_checked(source, directory, existing, |_| Ok(()))
}
fn install_package_checked(
    source: &Path,
    directory: &Path,
    existing: Option<&Path>,
    validate: impl FnOnce(&modding::Package) -> Result<(), String>,
) -> Result<Option<PathBuf>, String> {
    let package = modding::Package::read(source)?;
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let directory = directory.canonicalize().map_err(|e| e.to_string())?;
    let parent = directory.parent().ok_or("Invalid Mods directory")?;
    let stamp = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let staging = parent.join(format!(".mod-install-{}-{stamp}", package.id));
    let src = source.canonicalize().map_err(|e| e.to_string())?;
    if parent.starts_with(&src) {
        return Err("Select an individual mod package folder".into());
    }
    let target = if let Some(old) = existing {
        let old = old.canonicalize().map_err(|e| e.to_string())?;
        if old.parent() != Some(directory.as_path()) || old == src {
            return Err("Select a separate update package, not the installed mod".into());
        }
        old
    } else {
        directory.join(&package.id)
    };
    let mut backup = None;
    let result = (|| {
        copy_package(&src, &staging)?;
        let staged = modding::Package::read(&staging)?;
        if staged.id != package.id || staged.version != package.version {
            return Err("Package changed while copying".into());
        }
        trust::verify(&staged.id, &staged.root)?;
        validate_library(&staged)?;
        validate(&staged)?;
        if existing.is_some() {
            let backups = parent.join("Mod Backups");
            fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
            let old = backups.join(format!("{}-{stamp}", package.id));
            fs::rename(&target, &old).map_err(|e| e.to_string())?;
            backup = Some(old);
        } else if target.exists() {
            return Err(format!(
                "A folder named {} already exists in Mods",
                package.id
            ));
        }
        if let Err(error) = fs::rename(&staging, &target) {
            if let Some(old) = &backup {
                if let Err(rollback) = fs::rename(old, &target) {
                    return Err(format!(
                        "Install failed: {error}; restore the package from {} ({rollback})",
                        old.display()
                    ));
                }
            }
            return Err(error.to_string());
        }
        Ok(backup.clone())
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn validate_library(package: &modding::Package) -> Result<(), String> {
    let manifest: Value = serde_json::from_slice(
        &fs::read(package.root.join("mod.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let arch = crate::platform_runtime::library_target();
    let library = if manifest["kind"] == "mirror-stock" {
        "lib/stock.dylib"
    } else {
        manifest["libraries"][&arch]
            .as_str()
            .ok_or_else(|| format!("No mod library for {arch}"))?
    };
    if !package.root.join(library).is_file() {
        return Err("This mod package is missing its compiled library".into());
    }
    Ok(())
}

// Prismals 0.1.3 adds the high-resolution backroom material bank. Each of its
// eight RGBA slots stores the complete 512x512 through 1x1 mip chain, slot-major.
// Check the files as well as the version: an interrupted or incomplete package
// can advertise the current version and still fail before the title appears.
const PRISMALS_BACKROOM_MATERIAL_BYTES: u64 = 11_184_800;
const PRISMALS_REQUIRED_ASSETS: &[&str] = &[
    "Procedures/Title/scene.json",
    "Procedures/Assets/Nightworld/site.json",
    "Procedures/Assets/Nightworld/backrooms.json",
    "Procedures/Assets/Nightworld/Backrooms/backrooms_materials.rgba",
    "Procedures/Assets/Player/prismal_player_welded_rigged.glb",
    "Procedures/Assets/Player/prismal_player.rgba",
];

fn required_prismals_asset(package: &modding::Package, relative: &str) -> Result<PathBuf, String> {
    let path = package
        .asset(Path::new(relative))
        .map_err(|_| format!("missing or invalid Assets/{relative}"))?;
    if !path.is_file() || fs::metadata(&path).map_err(|e| e.to_string())?.len() == 0 {
        return Err(format!("missing or empty Assets/{relative}"));
    }
    Ok(path)
}

fn validate_prismals_backrooms(package: &modding::Package) -> Result<(), String> {
    let atlas = required_prismals_asset(
        package,
        "Procedures/Assets/Nightworld/Backrooms/backrooms_materials.rgba",
    )?;
    if fs::metadata(atlas).map_err(|e| e.to_string())?.len() != PRISMALS_BACKROOM_MATERIAL_BYTES {
        return Err(format!(
            "the Prismals backroom material bank must contain {PRISMALS_BACKROOM_MATERIAL_BYTES} bytes (eight complete 512x512 mip chains)"
        ));
    }
    let path = required_prismals_asset(package, "Procedures/Assets/Nightworld/backrooms.json")?;
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("the Prismals backroom scene is too large".into());
    }
    // Count geometry without retaining its large vertex/collision arrays. Only
    // the material fields consumed by the new renderer need inspection here.
    #[derive(serde::Deserialize)]
    struct Materials {
        schema_version: u32,
        material_atlas: String,
        night: Vec<serde::de::IgnoredAny>,
        night_surfaces: Vec<[f32; 3]>,
        night_surface_gains: Vec<f32>,
    }
    let scene: Materials = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("the Prismals backroom material data is invalid: {e}"))?;
    let count = scene.night.len();
    if scene.schema_version != 1
        || scene.material_atlas != "Backrooms/backrooms_materials.rgba"
        || count == 0
        || count % 3 != 0
        || count > 180_000
        || scene.night_surfaces.len() != count
        || scene.night_surface_gains.len() != count
    {
        return Err("the Prismals backroom material schema or vertex counts are invalid".into());
    }
    if scene
        .night_surfaces
        .iter()
        .any(|s| s.iter().any(|v| !v.is_finite()) || !(s[2] == 0. || (300. ..324.).contains(&s[2])))
        || scene
            .night_surfaces
            .chunks_exact(3)
            .any(|triangle| triangle.iter().any(|s| s[2] != triangle[0][2]))
        || !scene.night_surfaces.iter().any(|s| s[2] >= 316.)
        || scene
            .night_surface_gains
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=4.).contains(v))
    {
        return Err("the Prismals backroom image UVs, tags or lighting gains are invalid".into());
    }
    Ok(())
}

fn validate_prismals(package: &modding::Package) -> Result<(), String> {
    trust::verify(&package.id, &package.root)?;
    if package.id != "prismals" {
        return Err("the replacement is not a Prismals package".into());
    }
    let release = package.version.split(['-', '+']).next().unwrap_or("");
    let version = release
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok();
    if !version.is_some_and(|v| {
        v.len() == 3
            && v.as_slice() >= [0, 1, 3].as_slice()
            && (v.as_slice() > [0, 1, 3].as_slice() || !package.version.contains('-'))
    }) {
        return Err("this Mirror build requires Prismals 0.1.3 or newer".into());
    }
    validate_library(package)?;
    let mut scene_path = None;
    for relative in PRISMALS_REQUIRED_ASSETS {
        let path = required_prismals_asset(package, relative)?;
        if *relative == "Procedures/Title/scene.json" {
            scene_path = Some(path);
        }
    }
    validate_prismals_backrooms(package)?;
    let bytes = fs::read(scene_path.unwrap()).map_err(|e| e.to_string())?;
    if bytes.len() > 16384 {
        return Err("the Prismals title scene is too large".into());
    }
    let scene: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("the Prismals title scene is invalid: {e}"))?;
    if !matches!(scene["space"].as_str(), Some("nightworld" | "theatre")) {
        return Err("the Prismals title scene has an unsupported coordinate space".into());
    }
    let vector = |field: &str| -> Result<[f64; 3], String> {
        let values = scene[field]
            .as_array()
            .filter(|values| values.len() == 3)
            .ok_or_else(|| format!("the Prismals title scene has an invalid {field}"))?;
        let mut out = [0.; 3];
        for (index, value) in values.iter().enumerate() {
            out[index] = value
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| format!("the Prismals title scene has an invalid {field}"))?;
        }
        Ok(out)
    };
    let position = vector("position")?;
    let target = vector("target")?;
    let delta: [f64; 3] = std::array::from_fn(|i| target[i] - position[i]);
    let length = delta.iter().map(|v| v * v).sum::<f64>().sqrt();
    let horizontal = delta[0].hypot(delta[2]);
    if !length.is_finite() || length < 0.001 || horizontal / length < 0.001 {
        return Err("the Prismals title scene has an invalid camera target".into());
    }
    let songs = scene["music"]
        .as_array()
        .filter(|songs| !songs.is_empty() && songs.len() <= 16)
        .ok_or("the Prismals title playlist is missing or invalid")?;
    for song in songs {
        let relative = song.as_str().ok_or("invalid Prismals title song path")?;
        required_prismals_asset(package, relative)?;
    }
    Ok(())
}

#[derive(Debug)]
struct PrismalsUpdate {
    installed: modding::Package,
    replacement: modding::Package,
    reason: String,
}

fn play_preflight(
    enabled: &[String],
    directory: &Path,
    bundled: &Path,
) -> Result<Option<PrismalsUpdate>, String> {
    if !enabled.iter().any(|id| id == "prismals") {
        return Ok(None);
    }
    let installed = modding::inventory(&[directory.to_path_buf()])?
        .remove("prismals")
        .ok_or("Prismals is enabled but is not installed. Choose Install / update mod… to install the current Prismals package, or disable Prismals in Manage mods.")?;
    let Err(reason) = validate_prismals(&installed) else {
        return Ok(None);
    };
    let replacement = modding::Package::read(&bundled.join("prismals")).and_then(|package| {
        validate_prismals(&package)?;
        if package.root == installed.root {
            return Err("the bundled replacement is the installed package".into());
        }
        Ok(package)
    });
    match replacement {
        Ok(replacement) => Ok(Some(PrismalsUpdate {
            installed,
            replacement,
            reason,
        })),
        Err(error) => Err(format!(
            "Prismals {} cannot start with this Mirror build: {reason}. A compatible bundled replacement is unavailable ({error}). Choose Install / update mod… with the matching Prismals package from this release, or disable Prismals in Manage mods.",
            installed.version
        )),
    }
}

fn prepare_packages_for_play(
    enabled: &[String],
    directory: &Path,
    bundled: &Path,
    confirm: impl FnOnce(&PrismalsUpdate) -> Result<bool, String>,
) -> Result<bool, String> {
    let Some(update) = play_preflight(enabled, directory, bundled)? else {
        return Ok(true);
    };
    if !confirm(&update)? {
        return Ok(false);
    }
    // A user can leave the confirmation open while another launcher updates a
    // package. Only replace the version and source that the user approved.
    let current = modding::Package::read(&update.installed.root)?;
    let replacement = modding::Package::read(&update.replacement.root)?;
    if current.version != update.installed.version
        || replacement.version != update.replacement.version
    {
        return Err("Prismals changed while confirming the update. Press Play again to check the current package.".into());
    }
    install_package_checked(
        &replacement.root,
        directory,
        Some(&current.root),
        validate_prismals,
    )?;
    // Rebuild inventory after the atomic replacement instead of trusting the
    // package metadata and paths captured before confirmation.
    if play_preflight(enabled, directory, bundled)?.is_some() {
        return Err("Prismals still needs repair after the update. Choose Install / update mod… with a complete current package.".into());
    }
    Ok(true)
}

fn play_instance(id: &str, directory: &Path) -> Result<bool, String> {
    let profile = instances::get(id)?;
    let bundled = package_source()?;
    if !prepare_packages_for_play(&profile.enabled, directory, &bundled, |update| {
        let message = format!(
            "Prismals {} cannot start with this Mirror build: {}. Update it to the bundled Prismals {} and play? The previous package will be kept in Mod Backups. Other running Mirror instances must be restarted to use the update.",
            update.installed.version, update.reason, update.replacement.version
        );
        Ok(choose(
            "Update Prismals",
            &message,
            &["Update Prismals and play".into(), "Cancel".into()],
        )? == Some(0))
    })? {
        return Ok(false);
    }
    // Selection can also change while the update prompt is open. Refresh it
    // before launching; do not change the instance's enabled-mod selection.
    let profile = instances::get(id)?;
    if play_preflight(&profile.enabled, directory, &bundled)?.is_some() {
        return Err(
            "The selected mods changed. Press Play again to review the required Prismals update."
                .into(),
        );
    }
    let installed = modding::inventory(&[directory.to_path_buf()])?;
    modding::trusted_order(&installed, &profile.enabled)?;
    let wrapper = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("Wormwood");
    Command::new(wrapper)
        .args(["--instance", id])
        .spawn()
        .map_err(|e| format!("Could not start Mirror: {e}"))?;
    Ok(true)
}

fn configure(id: &str, directory: &Path) -> Result<(), String> {
    loop {
        let profile = instances::get(id)?;
        let packages = modding::inventory(&[directory.to_path_buf()])?;
        let mut names: BTreeMap<String, String> =
            packages.iter().map(|(id, p)| (id.clone(), p.name.clone())).collect();
        for missing in &profile.enabled {
            names
                .entry(missing.clone())
                .or_insert_with(|| format!("{missing} (missing)"));
        }
        let items = names.into_iter().collect::<Vec<_>>();
        let mut labels = items
            .iter()
            .map(|(id, name)| {
                format!(
                    "{}   {}",
                    if profile.enabled.contains(id) {
                        "✓"
                    } else {
                        "○"
                    },
                    name
                )
            })
            .collect::<Vec<_>>();
        labels.extend([
            "Install / update mod…".into(),
            "Open Mods Folder".into(),
            format!("Allow unofficial native mods   {}", if trust::allowed() {"ON"} else {"OFF"}),
            "Back".into(),
        ]);
        let Some(choice) = choose(&profile.name, "Enabled mods for this instance", &labels)? else {
            return Ok(());
        };
        let action = if choice < items.len() {
            let mut enabled = profile.enabled;
            let id = &items[choice].0;
            if enabled.contains(id) {
                enabled.retain(|s| s != id);
            } else {
                if let Err(error) = modding::trusted_order(&packages, std::slice::from_ref(id)) {
                    notice(&error)?;
                    continue;
                }
                enabled.push(id.clone());
            }
            instances::set_enabled(&profile.id, &enabled).map(|_| ())
        } else if choice == items.len() {
            install_mod(directory)
        } else if choice == items.len() + 1 {
            open_mods(directory)
        } else if choice == items.len() + 2 {
            trust::toggle()
        } else {
            return Ok(());
        };
        if let Err(e) = action {
            notice(&e)?;
        }
    }
}
fn open_mods(directory: &Path) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let status = Command::new("/usr/bin/open")
        .arg(directory)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Finder could not open the Mods folder".into())
    }
}
fn asset_root() -> Result<PathBuf, String> {
    std::env::var_os("WORMWOOD_ASSET_ROOT")
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(|| std::env::current_dir().map_err(|e| e.to_string()))
}
fn current_version(root: &Path) -> String {
    let date = root
        .parent()
        .and_then(|r| fs::read(r.join("build-info.json")).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| {
            v["built_at_utc"]
                .as_str()
                .map(|s| s.chars().take(10).collect::<String>())
        });
    format!(
        "Version {}{}",
        env!("CARGO_PKG_VERSION"),
        date.map(|d| format!(" · {d}")).unwrap_or_default()
    )
}
fn slides_for(root: &Path, title: &str, caption: &str) -> Vec<Value> {
    let config = root.join("Launcher/screenshots.json");
    let paths = fs::read(config)
        .ok()
        .filter(|b| b.len() <= 65536)
        .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        .unwrap_or_default();
    let base = root.canonicalize().ok();
    let mut slides = Vec::new();
    for relative in paths.into_iter().take(16) {
        let path = Path::new(&relative);
        if path.is_absolute()
            || path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        if let (Some(base), Ok(image)) = (&base, root.join(path).canonicalize()) {
            if image.starts_with(base) && image.is_file() {
                slides
                    .push(json!({"title":title,"caption":caption,"image":image.to_string_lossy()}));
            }
        }
    }
    if slides.is_empty() {
        slides.push(json!({"title":title,"caption":caption,"image":""}));
    }
    slides
}
fn dashboard(
    profiles: &[instances::Instance],
    directory: &Path,
    selected: &mut usize,
) -> Result<i32, String> {
    let root = asset_root()?;
    let mut slides = slides_for(
        &root.join("Procedures/Assets"),
        "Mirror",
        "Your audio workstation.",
    );
    for package in modding::inventory(&[directory.to_path_buf()])?.values() {
        if trust::verify(&package.id, &package.root).is_err() { continue; }
        slides.extend(slides_for(
            &package.root.join("Assets"),
            &package.name,
            &format!("Installed mod · {}", package.version),
        ));
    }
    let mut version = current_version(&root);
    if trust::allowed() { version.push_str(" · Unofficial mods allowed"); }
    let model = json!({"version":version,"instances":profiles.iter().map(|p|json!({"name":p.name,"id":p.id})).collect::<Vec<_>>(),"slides":slides});
    let data = cstr(&model.to_string())?;
    let action = unsafe { ww_launcher_dashboard(data.as_ptr(), selected) };
    if action < -1 || *selected >= profiles.len() {
        return Err("Could not display the Mirror launcher".into());
    }
    Ok(action)
}
fn check_updates() -> Result<(), String> {
    let releases = catalog::check()?;
    if releases.is_empty() {
        return notice("No downloads are currently listed in the update catalog.");
    }
    let mut labels = releases
        .iter()
        .map(|r| format!("Download {} {}", r.name, r.version))
        .collect::<Vec<_>>();
    labels.push("Back".into());
    if let Some(index) = choose(
        "Available downloads",
        "Downloads are saved separately. Nothing is installed or replaced automatically.",
        &labels,
    )? {
        if let Some(release) = releases.get(index) {
            let path = catalog::download(release)?;
            notice(&format!(
                "Downloaded {} to {}. Quit Mirror before replacing the app. For mods, unpack the download and choose Install / update mod…",
                release.name,
                path.display()
            ))?;
        }
    }
    Ok(())
}
fn manage() -> Result<(), String> {
    let directory = installed_dir()?;
    let mut selected = 0;
    loop {
        let profiles = instances::list()?;
        selected = selected.min(profiles.len().saturating_sub(1));
        let action = dashboard(&profiles, &directory, &mut selected)?;
        let result = match action {
            0 => match play_instance(&profiles[selected].id, &directory) {
                Ok(true) => return Ok(()),
                Ok(false) => Ok(()),
                Err(error) => Err(error),
            },
            1 => {
                if let Some(name) = instance_name()? {
                    instances::create(&name).map(|_| ())
                } else {
                    Ok(())
                }
            }
            2 => configure(&profiles[selected].id, &directory),
            3 => install_mod(&directory),
            4 => check_updates(),
            5 => open_mods(&directory),
            _ => return Ok(()),
        };
        if let Err(error) = result {
            notice(&error)?;
        }
    }
}

pub(crate) fn run() -> Result<(), String> {
    let result = manage();
    if let Err(error) = &result {
        let _ = notice(error);
    }
    unsafe {
        ww_menu_finish();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> PathBuf {
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mirror-mod-install-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        root
    }
    fn package(path: &Path, version: &str, with_library: bool) {
        fs::create_dir_all(path.join("lib")).unwrap();
        let arch = crate::platform_runtime::library_target();
        fs::write(path.join("mod.json"),json!({"schema_version":1,"api_version":1,"id":"prismals","name":"Prismals","version":version,"libraries":{arch:"lib/test.dylib"},"dependencies":[],"exports":[],"capabilities":[]}).to_string()).unwrap();
        if with_library {
            fs::write(path.join("lib/test.dylib"), version).unwrap();
        }
    }
    fn prismals_assets(path: &Path) {
        for relative in PRISMALS_REQUIRED_ASSETS {
            let asset = path.join("Assets").join(relative);
            fs::create_dir_all(asset.parent().unwrap()).unwrap();
            fs::write(asset, "test asset").unwrap();
        }
        fs::write(
            path.join("Assets/Procedures/Title/scene.json"),
            json!({"space":"nightworld","position":[0.,0.,0.],"target":[1.,0.,0.],"music":["Procedures/Title/music.opus"]}).to_string(),
        )
        .unwrap();
        fs::write(path.join("Assets/Procedures/Title/music.opus"), "music").unwrap();
        fs::write(
            path.join("Assets/Procedures/Assets/Nightworld/Backrooms/backrooms_materials.rgba"),
            vec![255; PRISMALS_BACKROOM_MATERIAL_BYTES as usize],
        )
        .unwrap();
        fs::write(
            path.join("Assets/Procedures/Assets/Nightworld/backrooms.json"),
            backrooms_scene().to_string(),
        )
        .unwrap();
    }
    fn backrooms_scene() -> Value {
        json!({
            "schema_version":1,
            "material_atlas":"Backrooms/backrooms_materials.rgba",
            "night":[[0.,0.,0.,1.,1.,1.,1.],[1.,0.,0.,1.,1.,1.,1.],[0.,0.,1.,1.,1.,1.,1.]],
            "night_surfaces":[[0.,0.,316.],[1.,0.,316.],[0.,1.,316.]],
            "night_surface_gains":[1.,1.,1.]
        })
    }
    fn complete_prismals(path: &Path, version: &str) {
        package(path, version, true);
        prismals_assets(path);
    }
    fn selected_prismals() -> Vec<String> {
        vec!["prismals".into()]
    }
    #[test]
    fn local_package_update_retains_previous_package() {
        let root = root();
        let mods = root.join("Mods");
        let old = mods.join("prismals");
        let new = root.join("new");
        package(&old, "0.1.0", true);
        package(&new, "0.2.0", true);
        let backup = install_package(&new, &mods, Some(&old)).unwrap().unwrap();
        assert_eq!(modding::Package::read(&old).unwrap().version, "0.2.0");
        assert_eq!(modding::Package::read(&backup).unwrap().version, "0.1.0");
        assert_eq!(modding::inventory(&[mods]).unwrap().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn invalid_update_keeps_installed_package() {
        let root = root();
        let mods = root.join("Mods");
        let old = mods.join("prismals");
        let new = root.join("new");
        package(&old, "0.1.0", true);
        package(&new, "0.2.0", false);
        assert!(install_package(&new, &mods, Some(&old)).is_err());
        assert_eq!(modding::Package::read(&old).unwrap().version, "0.1.0");
        assert!(!root.join("Mod Backups").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn disabled_prismals_does_not_require_assets_or_a_bundled_replacement() {
        let root = root();
        let mods = root.join("Mods");
        package(&mods.join("prismals"), "0.1.0", true);
        assert!(
            play_preflight(&[], &mods, &root.join("missing packages"))
                .unwrap()
                .is_none()
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn complete_current_or_newer_prismals_can_play_without_bundled_packages() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        for version in ["0.1.3", "0.1.4", "0.2.0", "1.0.0"] {
            complete_prismals(&installed, version);
            assert!(
                play_preflight(&selected_prismals(), &mods, &root.join("absent"))
                    .unwrap()
                    .is_none(),
                "{version}"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn older_prismals_offers_bundled_hq_update_without_replacing_files() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        complete_prismals(&bundled.join("prismals"), "0.1.3");
        for version in ["0.1.0", "0.1.1", "0.1.2", "0.1.3-preview"] {
            complete_prismals(&installed, version);
            let update = play_preflight(&selected_prismals(), &mods, &bundled)
                .unwrap()
                .unwrap();
            assert_eq!(update.installed.version, version);
            assert_eq!(update.replacement.version, "0.1.3");
            assert!(update.reason.contains("0.1.3 or newer"));
            assert_eq!(modding::Package::read(&installed).unwrap().version, version);
            assert!(!root.join("Mod Backups").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn current_version_with_missing_required_assets_still_requires_repair() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        complete_prismals(&bundled.join("prismals"), "0.1.3");
        for relative in PRISMALS_REQUIRED_ASSETS
            .iter()
            .copied()
            .chain(["Procedures/Title/music.opus"])
        {
            complete_prismals(&installed, "0.1.3");
            fs::remove_file(installed.join("Assets").join(relative)).unwrap();
            let update = play_preflight(&selected_prismals(), &mods, &bundled)
                .unwrap()
                .unwrap();
            assert!(update.reason.contains(relative), "{relative}");
            assert_eq!(update.installed.version, update.replacement.version);
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn incompatible_bundled_replacement_blocks_play_with_repair_instructions() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        complete_prismals(&installed, "0.1.0");
        for replacement in [None, Some("0.1.0"), Some("0.1.2"), Some("0.1.3")] {
            if let Some(version) = replacement {
                package(&bundled.join("prismals"), version, true);
            }
            let error = play_preflight(&selected_prismals(), &mods, &bundled).unwrap_err();
            assert!(error.contains("compatible bundled replacement is unavailable"));
            assert!(error.contains("Install / update mod"));
            assert!(error.contains("disable Prismals"));
            assert_eq!(modding::Package::read(&installed).unwrap().version, "0.1.0");
            assert!(!root.join("Mod Backups").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn invalid_title_camera_cannot_be_offered_as_a_compatible_replacement() {
        let root = root();
        let mods = root.join("Mods");
        let bundled = root.join("Mirror Mod Packages");
        let replacement = bundled.join("prismals");
        package(&mods.join("prismals"), "0.1.0", true);
        complete_prismals(&replacement, "0.1.3");
        let scene_path = replacement.join("Assets/Procedures/Title/scene.json");
        let valid: Value = serde_json::from_slice(&fs::read(&scene_path).unwrap()).unwrap();
        for (field, value) in [
            ("space", json!("unknown")),
            ("position", Value::Null),
            ("position", json!([0., 0.])),
            ("target", json!([0., 0., 0.])),
            ("target", json!([0., 1., 0.])),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = value;
            fs::write(&scene_path, invalid.to_string()).unwrap();
            let error = play_preflight(&selected_prismals(), &mods, &bundled).unwrap_err();
            assert!(error.contains("compatible bundled replacement is unavailable"));
            assert!(!root.join("Mod Backups").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn wrong_sized_material_bank_cannot_be_offered_as_a_compatible_replacement() {
        let root = root();
        let mods = root.join("Mods");
        let bundled = root.join("Mirror Mod Packages");
        let replacement = bundled.join("prismals");
        complete_prismals(&mods.join("prismals"), "0.1.1");
        complete_prismals(&replacement, "0.1.3");
        for size in [
            0,
            18_432, // Previous 24x24 bank, even if the manifest claims 0.1.3.
            8 * 512 * 512 * 4, // Full resolution without the required mip levels.
            PRISMALS_BACKROOM_MATERIAL_BYTES as usize - 1,
            PRISMALS_BACKROOM_MATERIAL_BYTES as usize + 1,
        ] {
            fs::write(
                replacement
                    .join("Assets/Procedures/Assets/Nightworld/Backrooms/backrooms_materials.rgba"),
                vec![255; size],
            )
            .unwrap();
            let error = play_preflight(&selected_prismals(), &mods, &bundled).unwrap_err();
            assert!(error.contains("compatible bundled replacement is unavailable"));
            assert!(!root.join("Mod Backups").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn malformed_backroom_material_data_requires_repair_at_the_current_version() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        complete_prismals(&installed, "0.1.3");
        complete_prismals(&bundled.join("prismals"), "0.1.3");
        let scene_path = installed.join("Assets/Procedures/Assets/Nightworld/backrooms.json");
        for (field, value) in [
            ("material_atlas", json!("wrong.rgba")),
            ("night", json!([])),
            ("night", json!([[], []])),
            ("night_surfaces", Value::Null),
            ("night_surfaces", json!([[0., 0., 316.], [1., 0., 316.]])),
            (
                "night_surfaces",
                json!([[0., 0., 999.], [1., 0., 999.], [0., 1., 999.]]),
            ),
            (
                "night_surfaces",
                json!([[0., 0., 316.], [1., 0., 317.], [0., 1., 316.]]),
            ),
            (
                "night_surfaces",
                json!([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]),
            ),
            ("night_surface_gains", Value::Null),
            ("night_surface_gains", json!([1., 1.])),
            ("night_surface_gains", json!([1., 5., 1.])),
        ] {
            let mut invalid = backrooms_scene();
            invalid[field] = value;
            fs::write(&scene_path, invalid.to_string()).unwrap();
            let update = play_preflight(&selected_prismals(), &mods, &bundled)
                .unwrap()
                .unwrap();
            assert_eq!(update.installed.version, "0.1.3");
            assert_eq!(update.replacement.version, "0.1.3");
            assert!(update.reason.contains("backroom"));
            assert!(!root.join("Mod Backups").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn cancelling_prismals_repair_keeps_the_installed_package() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        package(&installed, "0.1.0", true);
        complete_prismals(&bundled.join("prismals"), "0.1.3");
        let can_play =
            prepare_packages_for_play(&selected_prismals(), &mods, &bundled, |_| Ok(false))
                .unwrap();
        assert!(!can_play);
        assert_eq!(modding::Package::read(&installed).unwrap().version, "0.1.0");
        assert!(!installed.join("Assets").exists());
        assert!(!root.join("Mod Backups").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn approved_prismals_repair_rebuilds_inventory_and_retains_backup() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let bundled = root.join("Mirror Mod Packages");
        package(&installed, "0.1.0", true);
        complete_prismals(&bundled.join("prismals"), "0.1.3");
        let enabled = selected_prismals();
        assert!(prepare_packages_for_play(&enabled, &mods, &bundled, |_| Ok(true)).unwrap());
        assert_eq!(enabled, selected_prismals());
        let inventory = modding::inventory(&[mods.clone()]).unwrap();
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory["prismals"].version, "0.1.3");
        assert!(play_preflight(&enabled, &mods, &bundled).unwrap().is_none());
        let backups = fs::read_dir(root.join("Mod Backups"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            modding::Package::read(&backups[0]).unwrap().version,
            "0.1.0"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn incomplete_prismals_copy_is_rejected_before_the_installed_package_moves() {
        let root = root();
        let mods = root.join("Mods");
        let installed = mods.join("prismals");
        let source = root.join("new");
        complete_prismals(&installed, "0.1.3");
        complete_prismals(&source, "0.1.4");
        fs::remove_file(source.join("Assets/Procedures/Title/music.opus")).unwrap();
        assert!(
            install_package_checked(&source, &mods, Some(&installed), validate_prismals).is_err()
        );
        assert_eq!(modding::Package::read(&installed).unwrap().version, "0.1.3");
        validate_prismals(&modding::Package::read(&installed).unwrap()).unwrap();
        assert!(!root.join("Mod Backups").exists());
        assert!(fs::read_dir(&root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".mod-install-")
        }));
        fs::remove_dir_all(root).unwrap();
    }
}
