//! The title catalog owns world identity and the DAW session each world opens.
//! Session contents stay in ordinary Wormwood project files.
use crate::workstation::project;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MANIFEST: &str = "world.json";
const HOME_SESSION: &str = "session.wormwood";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Theatre,
    Landscape,
    Daw,
}

#[derive(Clone, Serialize, Deserialize)]
struct World {
    version: u32,
    name: String,
    kind: Kind,
    // Unset uses the world's original session. Within this instance, references
    // are relative to Worlds so moving an instance keeps the links intact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_session: Option<PathBuf>,
}

#[derive(Clone)]
struct Entry {
    directory: PathBuf,
    world: World,
    home: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WorldLaunch {
    pub(crate) name: String,
    pub(crate) daw_only: bool,
    pub(crate) start_at_computer: bool,
    pub(crate) project: PathBuf,
    pub(crate) world_dir: PathBuf,
}

fn id() -> Result<String, String> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{:032x}-{:08x}",
        time.as_nanos(),
        crate::platform_runtime::process_id()
    ))
}

fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("Enter a name between 1 and 64 characters.".into());
    }
    Ok(())
}

fn read_world(dir: &Path) -> Result<World, String> {
    let file = fs::File::open(dir.join(MANIFEST)).map_err(|e| e.to_string())?;
    let world: World = serde_json::from_reader(file).map_err(|e| e.to_string())?;
    if world.version != 1 {
        return Err("Unsupported world save version".into());
    }
    check_name(&world.name)?;
    if let Some(path) = world.active_session.as_ref() {
        if !path.is_absolute()
            && (path.components().count() != 2
                || !path.components().all(|c| matches!(c, Component::Normal(_)))
                || path.file_name() != Some(HOME_SESSION.as_ref()))
        {
            return Err("Invalid session reference in world save".into());
        }
    }
    Ok(world)
}

fn write_world(dir: &Path, world: &World) -> Result<(), String> {
    let temp = dir.join(format!(".world-{}.tmp", id()?));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, world).map_err(|e| e.to_string())?;
        file.flush()
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        fs::rename(&temp, dir.join(MANIFEST)).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

impl Entry {
    fn selected_project(&self) -> PathBuf {
        let Some(reference) = &self.world.active_session else {
            return self.home.clone();
        };
        self.directory
            .parent()
            .expect("catalog directory")
            .join(reference)
    }

    fn launch(&self, project: PathBuf) -> WorldLaunch {
        WorldLaunch {
            name: self.world.name.clone(),
            daw_only: self.world.kind == Kind::Daw,
            start_at_computer: self.world.kind == Kind::Theatre,
            project,
            world_dir: self.directory.clone(),
        }
    }
}

impl WorldLaunch {
    // Called after the new document opens successfully. A DAW-only entry
    // represents one project; opening that project elsewhere edits the same file.
    pub(crate) fn remember_project(&self, path: &Path) -> Result<(), String> {
        if self.daw_only {
            return Ok(());
        }
        if !path.is_absolute() {
            return Err("Expected an absolute session path".into());
        }
        let mut world = read_world(&self.world_dir)?;
        let catalog = self
            .world_dir
            .parent()
            .ok_or("World has no catalog directory")?;
        let next = if path == self.world_dir.join(HOME_SESSION) {
            None
        } else if let Ok(relative) = path.strip_prefix(catalog)
            && relative.components().count() == 2
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && relative.file_name() == Some(HOME_SESSION.as_ref())
        {
            Some(relative.to_owned())
        } else {
            Some(path.to_owned())
        };
        if world.active_session != next {
            world.active_session = next;
            write_world(&self.world_dir, &world)?;
        }
        Ok(())
    }
}

struct Catalog {
    directory: PathBuf,
    legacy: Option<PathBuf>,
}

impl Catalog {
    fn open(root: &Path, instance: &Path) -> Result<Self, String> {
        let directory = instance.join("Worlds");
        fs::create_dir_all(&directory)
            .map_err(|e| format!("Could not create worlds directory: {e}"))?;
        let legacy = if instance.file_name() == Some("default".as_ref()) {
            project::legacy_session(root)
        } else {
            None
        };
        Ok(Self {
            directory: fs::canonicalize(directory).map_err(|e| e.to_string())?,
            legacy,
        })
    }

    fn list(&self) -> Result<(Vec<Entry>, Vec<String>), String> {
        let mut entries = Vec::new();
        let mut damaged = Vec::new();
        for child in fs::read_dir(&self.directory).map_err(|e| e.to_string())? {
            let child = child.map_err(|e| e.to_string())?;
            let filename = child.file_name();
            if filename.to_string_lossy().starts_with('.')
                || !child.file_type().map_err(|e| e.to_string())?.is_dir()
            {
                continue;
            }
            let dir = child.path();
            match read_world(&dir) {
                Ok(world) => entries.push(Entry {
                    home: dir.join(HOME_SESSION),
                    directory: dir,
                    world,
                }),
                Err(error) => damaged.push(format!("{}: {error}", filename.to_string_lossy())),
            }
        }
        if let Some(home) = &self.legacy {
            entries.push(Entry {
                directory: self.directory.join(".legacy"),
                home: home.clone(),
                world: World {
                    version: 1,
                    name: "Previous workstation session".into(),
                    kind: Kind::Daw,
                    active_session: None,
                },
            });
        }
        entries.sort_by_key(|e| e.world.name.to_lowercase());
        Ok((entries, damaged))
    }

    fn create(&self, name: &str, kind: Kind) -> Result<Entry, String> {
        let name = name.trim();
        check_name(name)?;
        if self
            .list()?
            .0
            .iter()
            .any(|e| e.world.name.to_lowercase() == name.to_lowercase())
        {
            return Err("That name is already in use in this instance.".into());
        }
        let identity = id()?;
        let directory = self.directory.join(&identity);
        let stage = self.directory.join(format!(".creating-{identity}"));
        fs::create_dir(&stage).map_err(|e| e.to_string())?;
        let world = World {
            version: 1,
            name: name.to_owned(),
            kind,
            active_session: None,
        };
        let result = (|| {
            project::create_world_session(&stage.join(HOME_SESSION))?;
            write_world(&stage, &world)?;
            fs::rename(&stage, &directory).map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(stage);
            return Err(format!("Could not create world: {e}"));
        }
        Ok(Entry {
            home: directory.join(HOME_SESSION),
            directory,
            world,
        })
    }
}

pub(crate) trait Menu {
    fn pick(&mut self, title:&str, subtitle:&str, labels:&[String])->Result<Option<usize>,String>;
    fn input(&mut self, title:&str, prompt:&str, initial:&str)->Result<Option<String>,String>;
}
mod menu {
    pub(super) fn pick<T:AsRef<str>>(menu:&mut dyn super::Menu, _backend:&str, title:&str, subtitle:&str, labels:&[T])->Result<Option<usize>,String>{
        menu.pick(title,subtitle,&labels.iter().map(|s|s.as_ref().to_owned()).collect::<Vec<_>>())
    }
    pub(super) fn input(menu:&mut dyn super::Menu,_backend:&str,title:&str,prompt:&str,initial:&str)->Result<Option<String>,String>{menu.input(title,prompt,initial)}
}

fn create(menu:&mut dyn Menu, catalog: &Catalog, backend: &str) -> Result<Option<WorldLaunch>, String> {
    let kind = match menu::pick(
        menu,
        backend,
        "CREATE NEW WORLD",
        "Choose where to start",
        &[
            "Theatre computer",
            "Explore the landscape",
            "DAW only",
            "Back",
        ],
    )? {
        Some(0) => Kind::Theatre,
        Some(1) => Kind::Landscape,
        Some(2) => Kind::Daw,
        _ => return Ok(None),
    };
    let heading = if kind == Kind::Daw {
        "CREATE DAW SESSION"
    } else {
        "CREATE NEW WORLD"
    };
    let mut prompt = "Name".to_owned();
    let mut draft = String::new();
    loop {
        let Some(name) = menu::input(menu,backend, heading, &prompt, &draft)? else {
            return Ok(None);
        };
        match catalog.create(&name, kind) {
            Ok(entry) => return Ok(Some(entry.launch(entry.home.clone()))),
            Err(e) => {
                prompt = e;
                draft = name;
            }
        }
    }
}

fn session_name(path: &Path, entries: &[Entry]) -> String {
    entries
        .iter()
        .find(|e| e.home == path)
        .map(|e| e.world.name.clone())
        .unwrap_or_else(|| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}

fn choose_session(
    menu:&mut dyn Menu,
    backend: &str,
    entry: &Entry,
    entries: &[Entry],
) -> Result<Option<PathBuf>, String> {
    let mut rows: Vec<String> = entries.iter().map(|e| e.world.name.clone()).collect();
    rows.extend(["Open a session file…".into(), "Back".into()]);
    match menu::pick(menu,backend, "CHOOSE DAW SESSION", &entry.world.name, &rows)? {
        Some(i) if i < entries.len() => Ok(Some(entries[i].home.clone())),
        Some(i) if i == entries.len() => project::choose(false),
        _ => Ok(None),
    }
}

fn load(menu:&mut dyn Menu, catalog: &Catalog, backend: &str) -> Result<Option<WorldLaunch>, String> {
    loop {
        let (entries, damaged) = catalog.list()?;
        let mut rows: Vec<_> = entries
            .iter()
            .map(|e| {
                let kind = if e.world.kind == Kind::Daw {
                    "DAW session"
                } else {
                    "World"
                };
                format!("{}  ·  {kind}", e.world.name)
            })
            .collect();
        rows.push("Back".into());
        let subtitle = if !damaged.is_empty() {
            format!("Unreadable world save: {}", damaged[0])
        } else if entries.is_empty() {
            "No worlds or sessions in this instance yet".into()
        } else {
            String::new()
        };
        let Some(selected) = menu::pick(menu,backend, "LOAD WORLD", &subtitle, &rows)? else {
            return Ok(None);
        };
        let Some(entry) = entries.get(selected) else {
            return Ok(None);
        };
        let mut path = entry.selected_project();
        loop {
            let missing = !path.is_file();
            let mut subtitle = format!("Session · {}", session_name(&path, &entries));
            if missing {
                subtitle.push_str(" (file unavailable)");
            }
            let rows = if entry.world.kind == Kind::Daw {
                vec!["Open session", "Back"]
            } else {
                vec!["Enter world", "Choose DAW session", "Back"]
            };
            match menu::pick(menu,backend, &entry.world.name, &subtitle, &rows)? {
                Some(0) if !missing => return Ok(Some(entry.launch(path))),
                Some(0) => {
                    menu::pick(
        menu,
                        backend,
                        "SESSION UNAVAILABLE",
                        &path.display().to_string(),
                        &["Back"],
                    )?;
                }
                Some(1) if entry.world.kind != Kind::Daw => {
                    if let Some(next) = choose_session(menu,backend, entry, &entries)? {
                        path = next;
                    }
                }
                _ => break,
            }
        }
    }
}

pub(crate) fn choose(
    root: &Path,
    instance: &Path,
    backend: &str,
    menu:&mut dyn Menu,
) -> Result<Option<WorldLaunch>, String> {
    let catalog = Catalog::open(root, instance)?;
    loop {
        let selected = match menu::pick(
        menu,
            backend,
            "MIRROR",
            "",
            &["Load world", "Create new world", "Quit"],
        )? {
            Some(0) => load(menu,&catalog, backend)?,
            Some(1) => create(menu,&catalog, backend)?,
            _ => return Ok(None),
        };
        if selected.is_some() {
            return Ok(selected);
        }
    }
}
