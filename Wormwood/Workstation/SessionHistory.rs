//! Local, immutable project revisions. No network or audio work runs here.
//! A locked writer publishes HEAD last; incomplete objects never become revisions.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs::{self, File, OpenOptions}, io::Write, path::{Path, PathBuf}};

pub(crate) const LIMIT: usize = 64 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Revision {
    pub revision: u64,
    pub hash: String,
    pub parent: Option<u64>,
    pub created_ms: u128,
    pub origin: String,
}
#[derive(Serialize, Deserialize)]
struct Head { version: u32, current: Revision, source_hash: String }
pub(crate) struct History {
    directory: PathBuf,
    pub id: String,
    head: Head,
    _lock: File,
}
fn canonical(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > LIMIT { return Err("Session exceeds the 64 MiB sync limit".into()); }
    let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !value.is_object() { return Err("Invalid session document".into()); }
    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT { return Err("Session exceeds the 64 MiB sync limit".into()); }
    Ok(bytes)
}
fn digest(bytes: &[u8]) -> String { super::control_engraving::sha256(bytes) }
fn read_source(file: File) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    canonical(&bytes)
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("pending");
    let mut file = File::create(&temp).map_err(|e| e.to_string())?;
    file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
    fs::rename(&temp, path).map_err(|e| e.to_string())?;
    File::open(path.parent().unwrap()).and_then(|f| f.sync_all()).map_err(|e| e.to_string())
}
impl History {
    pub fn open(source: &Path) -> Result<Self, String> {
        let source = fs::canonicalize(source).map_err(|e| e.to_string())?;
        let bytes = read_source(File::open(&source).map_err(|e| e.to_string())?)?;
        let source_hash = digest(&bytes);
        let id = digest(source.to_string_lossy().as_bytes());
        let directory = source.parent().unwrap().join(".mirror-history").join(&id);
        fs::create_dir_all(directory.join("objects")).and_then(|_| fs::create_dir_all(directory.join("revisions"))).map_err(|e| e.to_string())?;
        let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(directory.join("writer.lock")).map_err(|e| e.to_string())?;
        // OS releases this lock on crash; a second host must not write this session.
        #[cfg(unix)] {
            use std::os::fd::AsRawFd;
            unsafe extern "C" { fn flock(fd: i32, operation: i32) -> i32; }
            if unsafe { flock(lock.as_raw_fd(), 2 | 4) } != 0 { return Err("This session is already being hosted".into()); }
        }
        #[cfg(not(unix))] { return Err("Session hosting currently requires a Unix file lock".into()); }
        let head_path = directory.join("HEAD.json");
        let head = if head_path.exists() {
            let head: Head = serde_json::from_slice(&fs::read(&head_path).map_err(|e|e.to_string())?).map_err(|e|format!("Invalid session history: {e}"))?;
            if head.version != 1 { return Err("Unsupported session history".into()); }
            head
        } else {
            Head { version: 1, current: Revision {revision:0, hash:source_hash.clone(), parent:None, created_ms:now(), origin:"desktop".into()}, source_hash:source_hash.clone() }
        };
        let mut history = Self {directory, id, head, _lock:lock};
        if !head_path.exists() {
            history.stage_canonical(&bytes)?;
            history.write_record(&history.head.current)?;
            history.write_head()?;
        } else {
            // Verify both the referenced record and content before trusting HEAD.
            let record = history.record(history.revision())?;
            if record.hash != history.head.current.hash {return Err("Session history HEAD does not match its revision".into());}
            history.read(history.revision())?;
            if source_hash != history.head.source_hash {
                history.commit_canonical(&bytes, "desktop", source_hash)?;
            }
        }
        Ok(history)
    }
    pub fn revision(&self) -> u64 { self.head.current.revision }
    #[cfg(target_os="macos")]
    pub fn source_at_head(&self) -> bool { self.head.current.hash == self.head.source_hash }
    #[cfg(target_os="macos")]
    pub fn commit_desktop_save(&mut self, source: File) -> Result<u64, String> {
        let bytes = read_source(source)?;
        let source_hash = digest(&bytes);
        self.commit_canonical(&bytes, "desktop", source_hash)
    }
    pub fn stage(&self, bytes: &[u8]) -> Result<PathBuf, String> {
        let bytes = canonical(bytes)?;
        self.stage_canonical(&bytes)
    }
    // Call only after canonical(). Parsing serialized floats again can change
    // their decimal representation. The bytes hashed into HEAD must be exactly
    // the bytes stored under that hash, not a second normalization of them.
    fn stage_canonical(&self, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = self.object(&digest(bytes))?;
        if path.exists() {
            if fs::read(&path).map_err(|e| e.to_string())?.as_slice() != bytes {return Err("Session history object is corrupt".into());}
        } else { atomic(&path, bytes)?; }
        Ok(path)
    }
    fn object(&self, hash: &str) -> Result<PathBuf, String> {
        if hash.len()!=64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Invalid revision hash".into()); }
        Ok(self.directory.join("objects").join(format!("{hash}.wormwood")))
    }
    fn record_path(&self, revision: u64) -> PathBuf { self.directory.join("revisions").join(format!("{revision}.json")) }
    fn record(&self, revision: u64) -> Result<Revision, String> {
        if revision > self.revision() { return Err("Unknown session revision".into()); }
        let record: Revision = serde_json::from_slice(&fs::read(self.record_path(revision)).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        if record.revision != revision || record.parent != revision.checked_sub(1) {return Err("Invalid session revision record".into());}
        Ok(record)
    }
    pub fn read(&self, revision: u64) -> Result<Vec<u8>, String> {
        let record = self.record(revision)?;
        let path = self.object(&record.hash)?;
        if fs::metadata(&path).map_err(|e|e.to_string())?.len() > LIMIT as u64 {return Err("Oversized session revision".into());}
        let bytes = fs::read(path).map_err(|e|e.to_string())?;
        if digest(&bytes) != record.hash {return Err("Session revision failed its content check".into());}
        Ok(bytes)
    }
    pub fn list(&self) -> Result<Vec<Revision>, String> {
        // Recent window; older revisions remain on disk and can still be restored.
        (self.revision().saturating_sub(99)..=self.revision()).rev().map(|r| self.record(r)).collect()
    }
    pub fn commit(&mut self, expected: u64, bytes: &[u8], origin: &str) -> Result<u64, String> {
        if expected != self.revision() { return Err("Session changed; refresh history before sending edits".into()); }
        let bytes = canonical(bytes)?;
        self.commit_canonical(&bytes, origin, self.head.source_hash.clone())
    }
    fn commit_canonical(&mut self, bytes: &[u8], origin: &str, source_hash: String) -> Result<u64, String> {
        let hash = digest(&bytes);
        let current = if hash == self.head.current.hash {
            if source_hash == self.head.source_hash {return Ok(self.revision());}
            self.head.current.clone()
        } else {
            self.stage_canonical(bytes)?;
            let expected = self.revision();
            let record = Revision {revision:expected.checked_add(1).ok_or("Revision exhausted")?, parent:Some(expected), hash, created_ms:now(), origin:origin.into()};
            self.write_record(&record)?;
            record
        };
        let head = Head {version:1,current,source_hash};
        atomic(&self.directory.join("HEAD.json"), &serde_json::to_vec(&head).map_err(|e|e.to_string())?)?;
        self.head = head;
        Ok(self.revision())
    }
    fn write_head(&self) -> Result<(), String> {atomic(&self.directory.join("HEAD.json"), &serde_json::to_vec(&self.head).map_err(|e|e.to_string())?)}
    fn write_record(&self, record: &Revision) -> Result<(), String> {
        atomic(&self.record_path(record.revision), &serde_json::to_vec(record).map_err(|e|e.to_string())?)
    }
}
fn now() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() }

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn dense_decimal_audio_keeps_head_hash_equal_to_stored_object() {
        // Decimal samples exercise serde_json's fast float parser. Re-parsing
        // its own output is not guaranteed to produce byte-identical text.
        let dir=std::env::temp_dir().join(format!("mirror-history-floats-{}-{}",std::process::id(),now()));
        fs::create_dir(&dir).unwrap();let source=dir.join("float-audio.wormwood");
        let mut seed=0xdefa_ce42_cafe_beefu64;
        let samples=(0..4096).map(|_|{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);format!("{:.17}",(seed>>11)as f64/((1u64<<53)as f64)*2.-1.)}).collect::<Vec<_>>().join(",");
        let initial=format!(r#"{{"version":1,"samples":[{samples}],"name":"initial"}}"#).into_bytes();
        fs::write(&source,&initial).unwrap();
        let expected=canonical(&initial).unwrap();let mut history=History::open(&source).unwrap();
        assert_eq!(history.read(0).unwrap(),expected);
        assert_eq!(history.head.current.hash,digest(&expected));
        let changed=format!(r#"{{"version":1,"samples":[{samples}],"name":"changed"}}"#).into_bytes();
        let committed=canonical(&changed).unwrap();assert_eq!(history.commit(0,&changed,"web").unwrap(),1);
        assert_eq!(history.read(1).unwrap(),committed);assert_eq!(history.head.current.hash,digest(&committed));
        drop(history);let reopened=History::open(&source).unwrap();assert_eq!(reopened.revision(),1);
        assert_eq!(reopened.read(0).unwrap(),expected);assert_eq!(reopened.read(1).unwrap(),committed);
        assert_eq!(fs::read(&source).unwrap(),initial);drop(reopened);fs::remove_dir_all(dir).unwrap();
    }
    #[test] fn revisions_survive_restart_and_conflicts_preserve_history() {
        let dir=std::env::temp_dir().join(format!("mirror-history-{}-{}",std::process::id(),now()));fs::create_dir_all(&dir).unwrap();
        let file=dir.join("test.wormwood");fs::write(&file,br#"{"version":1,"name":"first"}"#).unwrap();
        let mut h=History::open(&file).unwrap();assert!(History::open(&file).is_err());
        let first=h.read(0).unwrap();let edit=br#"{"version":1,"name":"second"}"#;
        assert_eq!(h.commit(0,edit,"web").unwrap(),1);assert!(h.commit(0,b"{}","web").is_err());drop(h);
        let mut h=History::open(&file).unwrap();assert_eq!(h.revision(),1);assert_eq!(h.read(0).unwrap(),first);
        assert_eq!(h.commit(1,&first,"restore").unwrap(),2);assert_eq!(h.list().unwrap().len(),3);drop(h);
        fs::write(&file,br#"{"version":1,"name":"desktop edit"}"#).unwrap();let h=History::open(&file).unwrap();assert_eq!(h.revision(),3);
        assert_eq!(serde_json::from_slice::<Value>(&h.read(1).unwrap()).unwrap()["name"],"second");
        fs::write(h.object(&h.head.current.hash).unwrap(),b"{}").unwrap();drop(h);assert!(History::open(&file).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(target_os="macos")]
    #[test]
    fn foreground_history_recovers_peer_edit_before_the_next_autosave() {
        let directory=std::env::temp_dir().join(format!("mirror-live-history-{}-{}",std::process::id(),now()));
        fs::create_dir(&directory).unwrap();
        let source=directory.join("Current.wormwood");
        fs::write(&source, br#"{"name":"initial"}"#).unwrap();
        let mut history=History::open(&source).unwrap();
        let desktop=br#"{"name":"desktop edit"}"#;
        fs::write(&source,desktop).unwrap();
        assert_eq!(history.commit_desktop_save(File::open(&source).unwrap()).unwrap(),1);
        assert!(history.source_at_head());
        let peer=br#"{"name":"peer edit"}"#;
        assert_eq!(history.commit(1,peer,"peer").unwrap(),2);
        assert!(!history.source_at_head());
        drop(history);

        let mut history=History::open(&source).unwrap();
        assert_eq!(history.read(2).unwrap(),peer);
        assert_eq!(history.read(1).unwrap(),desktop);
        assert!(history.commit(1,desktop,"peer").is_err());
        fs::write(&source,peer).unwrap();
        assert_eq!(history.commit_desktop_save(File::open(&source).unwrap()).unwrap(),2);
        assert!(history.source_at_head());
        drop(history);
        fs::remove_dir_all(directory).unwrap();
    }
}
