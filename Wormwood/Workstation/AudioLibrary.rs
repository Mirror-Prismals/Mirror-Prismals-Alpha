//! USER/USER_SAMPLES discovery runs on one worker; the control thread only polls.
//! Accepted drops decode sources; cancellable drag workers stream preview envelopes.
//! Neither path performs filesystem work in the device callback.
use crate::platform_runtime::CanonicalPath;
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, time::{Duration, Instant}};

pub(crate) fn user_root(root: &Path) -> PathBuf {
    if let Some(path) = std::env::var_os("WORMWOOD_USER_ROOT") { return path.into(); }
    default_user_root(root, std::env::var_os("HOME").as_deref().map(Path::new))
}

fn default_user_root(root: &Path, home: Option<&Path>) -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = home {
        return home.join("Library/Application Support/MirrorPrismals/USER");
    }
    let _ = home;
    root.join("USER")
}

// Trash is outside USER_SAMPLES: discovery never traverses it. No expiry policy.
pub(crate) fn trash_operation(root: &Path, operation: &str, source: Option<&Path>) -> Result<Vec<String>, String> {
    let user = user_root(root);
    trash_in(&user, operation, source).map_err(|e| format!("Sample trash: {e}"))
}
fn trash_in(user: &Path, operation: &str, source: Option<&Path>) -> Result<Vec<String>, String> {
    if !matches!(operation,"move"|"list"|"clear") { return Err("Unknown trash operation".into()); }
    let trash = user.join("Trash");
    if operation == "move" {
        let source = source.ok_or("Missing sample path")?;
        // Only actual catalog files are eligible, including legacy shallow USER WAVs.
        // The picker and the scanner can use different separators on Windows.
        // Compare path components and still require the exact catalog entry.
        if !scan(user)?.iter().any(|e| e["path"].as_str().map(Path::new) == Some(source)) {
            return Err("Sample is no longer in the user library".into());
        }
        let canonical_user = user.mirror_canonicalize().map_err(|e|e.to_string())?;
        let canonical_source = source.mirror_canonicalize().map_err(|e|e.to_string())?;
        if !canonical_source.starts_with(&canonical_user) { return Err("Sample is outside the user directory".into()); }
        std::fs::create_dir_all(&trash).map_err(|e|e.to_string())?;
        if std::fs::symlink_metadata(&trash).map_err(|e|e.to_string())?.file_type().is_symlink() { return Err("Trash must not be a symbolic link".into()); }
        // An exclusive directory reserves the destination without replacing another sample.
        for id in 0..=100_000u64 {
            if id==100_000 { return Err("Trash is full".into()); }
            let slot=trash.join(format!("sample-{id}"));
            match std::fs::create_dir(&slot) {
                Ok(()) => {
                    let destination=slot.join(source.file_name().ok_or("Missing filename")?);
                    if let Err(e)=std::fs::rename(source,&destination) { let _=std::fs::remove_dir(&slot); return Err(e.to_string()); }
                    break;
                },
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }

        }
    }
    if trash.exists() && std::fs::symlink_metadata(&trash).map_err(|e|e.to_string())?.file_type().is_symlink() { return Err("Trash must not be a symbolic link".into()); }
    if operation == "clear" && trash.exists() {
        std::fs::remove_dir_all(&trash).map_err(|e|e.to_string())?;
    }
    let mut names=Vec::new();
    if trash.exists() {
        for slot in std::fs::read_dir(&trash).map_err(|e|e.to_string())? {
            let slot=slot.map_err(|e|e.to_string())?;
            if !slot.file_type().map_err(|e|e.to_string())?.is_dir(){continue;}
            for entry in std::fs::read_dir(slot.path()).map_err(|e|e.to_string())? {
                names.push(entry.map_err(|e|e.to_string())?.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.sort(); Ok(names)
}

type ScanResult = Result<Vec<Value>, String>;
#[derive(Default)]
pub(crate) struct Library {
    pub entries: Vec<Value>,
    checked: Option<Instant>,
    root: Option<PathBuf>,
    pending: Option<std::sync::mpsc::Receiver<ScanResult>>,
    invalidated: bool,
}
impl Library {
    pub(crate) fn scan_pending(&self)->bool{self.pending.is_some()}
    pub(crate) fn invalidate(&mut self) { self.checked = None; self.invalidated = true; }
    fn start(&mut self, scan: impl FnOnce() -> ScanResult + Send + 'static) -> Result<(), String> {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        #[cfg(target_arch="wasm32")] {let _=send.send(scan());}
        #[cfg(not(target_arch="wasm32"))]
        std::thread::Builder::new().name("workstation-library-scan".into()).spawn(move || {
            let _ = send.send(scan());
        }).map_err(|e| format!("Audio library worker: {e}"))?;
        self.pending = Some(receive);
        self.invalidated = false;
        Ok(())
    }
    fn poll(&mut self) -> Result<(), String> {
        let Some(receive) = &self.pending else { return Ok(()); };
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(()),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Audio library worker stopped".into()),
        };
        self.pending = None;
        // An import or root change while scanning must not publish stale results.
        if self.invalidated { return Ok(()); }
        self.checked = Some(Instant::now());
        self.entries = result?;
        Ok(())
    }
    pub(crate) fn refresh(&mut self, root: &Path) -> Result<(), String> {
        // Even resolving USER can touch a protected/slow filesystem. Do it on
        // the worker, never in the window's enable-click/event-pump path.
        if self.root.as_deref() != Some(root) {
            self.root = Some(root.to_owned());
            self.invalidate();
        }
        self.poll()?;
        if self.pending.is_some() || self.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { return Ok(()); }
        let root = root.to_owned();
        self.start(move || {
            let mut entries=scan(&user_root(&root))?;
            // Built-in practice material stays in the signed bundle; it is not
            // copied into or allowed to be trashed from the user's library.
            let mut practice=scan(&root.join("Procedures/soundtrack/onboarding"))?;
            for entry in &mut practice {entry["folder"]=json!("Wormwood Tutorial");}
            entries.extend(practice);
            Ok(entries)
        })
    }
}
pub(super) fn scan(root: &Path) -> Result<Vec<Value>, String> {
    let mut entries = Vec::new();
    // The legacy USER root is shallow; imported USER_SAMPLES folders recurse.
    let samples = root.join("USER_SAMPLES");
    let mut pending = vec![(root.to_owned(), false, 0usize), (samples.clone(), true, 0)];
    let mut visited = 0;
    while let Some((dir, recurse, depth)) = pending.pop() {
        let files = match std::fs::read_dir(&dir) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Audio library {}: {e}", dir.display())),
        };
        for file in files {
            visited += 1;
            if visited > 100_000 { return Err("Audio library exceeds 100,000 entries".into()); }
            let file = file.map_err(|e| e.to_string())?;
            if file.file_name().to_string_lossy().starts_with('.') { continue; }
            let path = file.path();
            let kind = file.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() && recurse {
                if depth >= 64 { return Err("Audio library nesting exceeds 64 levels".into()); }
                pending.push((path, true, depth + 1));
                continue;
            }
            if !kind.is_file() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")) { continue; }
            let metadata=file.metadata().map_err(|e|e.to_string())?;
            let modified=metadata.modified().ok().and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t|t.as_nanos().to_string());
            let folder = path.parent().and_then(|p|p.strip_prefix(&samples).ok()).map(|p|p.to_string_lossy().into_owned()).unwrap_or_default();
            entries.push(json!({"name":file.file_name().to_string_lossy(),"format":"WAV","path":path,"folder":folder,"bytes":metadata.len(),"modified":modified}));
        }
    }
    entries.sort_by(|a,b| a["name"].as_str().cmp(&b["name"].as_str()).then_with(||a["path"].as_str().cmp(&b["path"].as_str())));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(target_os = "macos")]
    fn default_library_is_outside_documents_and_the_app_bundle() {
        let home=Path::new("/Users/test");
        let expected=home.join("Library/Application Support/MirrorPrismals/USER");
        for root in ["/Users/test/Documents/Wormwood", "/Applications/Mirror.app/Contents/Resources/EngineAssets"] {
            assert_eq!(default_user_root(Path::new(root),Some(home)),expected);
        }
    }
    #[test]
    fn stalled_scan_does_not_block_poll_or_publish_invalidated_results() {
        let mut library = Library::default();
        library.entries = vec![json!({"name":"existing.wav"})];
        let (release, blocked) = std::sync::mpsc::channel();
        let (finished, done) = std::sync::mpsc::channel();
        library.start(move || {
            blocked.recv().unwrap();
            finished.send(()).unwrap();
            Ok(vec![json!({"name":"stale.wav"})])
        }).unwrap();
        // The worker cannot complete until this test releases it. Polling must
        // nevertheless return and preserve the current visible catalog.
        library.poll().unwrap();
        assert!(library.pending.is_some());
        assert_eq!(library.entries[0]["name"], "existing.wav");
        library.invalidate();
        release.send(()).unwrap(); done.recv_timeout(Duration::from_secs(2)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while library.pending.is_some() && Instant::now() < deadline {
            library.poll().unwrap(); std::thread::yield_now();
        }
        assert!(library.pending.is_none());
        assert!(library.checked.is_none());
        assert_eq!(library.entries[0]["name"], "existing.wav");
    }
    #[test]
    fn scan_errors_are_reported_without_clearing_existing_entries() {
        let mut library = Library::default();
        library.entries = vec![json!({"name":"existing.wav"})];
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        send.send(Err("permission denied".into())).unwrap();
        library.pending = Some(receive);
        assert_eq!(library.poll().unwrap_err(), "permission denied");
        assert!(library.pending.is_none());
        assert!(library.checked.is_some());
        assert_eq!(library.entries[0]["name"], "existing.wav");
    }
    #[test]
    fn discovers_only_wavs_in_user_and_samples_sorted() {
        let root=std::env::temp_dir().join(format!("wormwood-audio-library-{}",crate::platform_runtime::process_id()));
        std::fs::create_dir_all(root.join("USER_SAMPLES")).unwrap();
        std::fs::write(root.join("z.wav"), []).unwrap();
        std::fs::write(root.join("USER_SAMPLES/a.WAV"), []).unwrap();
        std::fs::write(root.join("ignored.txt"), []).unwrap();
        let entries=scan(&root).unwrap();
        assert_eq!(entries.len(),2); assert_eq!(entries[0]["name"],"a.WAV");
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// One cancellable, bounded worker-side envelope pass. Streams PCM instead of
/// allocating a second decoded source; larger ordinary timeline samples work too.
pub(crate) fn drag_wave(path:&Path,cancel:&std::sync::atomic::AtomicBool)->Result<Value,String>{
    use std::io::{Read,Seek,SeekFrom};
    use std::sync::atomic::Ordering;
    let mut file=std::io::BufReader::new(std::fs::File::open(path).map_err(|e|e.to_string())?);
    let mut header=[0u8;12];file.read_exact(&mut header).map_err(|e|e.to_string())?;
    if &header[..4]!=b"RIFF"||&header[8..]!=b"WAVE"{return Err("WAV header".into());}
    // Streaming WAV exporters use UINT32_MAX when lengths were not known.
    // Bound those chunks by the actual file, while still rejecting truncated
    // files with explicit lengths.
    let file_end=file.get_ref().metadata().map_err(|e|e.to_string())?.len();
    let declared=u32::from_le_bytes(header[4..8].try_into().unwrap());
    let end=if declared==u32::MAX {file_end}else{declared as u64+8};
    if end>file_end||end<12{return Err("truncated WAV".into());}
    let mut position=12u64;let mut format=None;let mut data=None;
    while position+8<=end {
        file.seek(SeekFrom::Start(position)).map_err(|e|e.to_string())?;
        let mut chunk=[0u8;8];file.read_exact(&mut chunk).map_err(|e|e.to_string())?;
        let declared=u32::from_le_bytes(chunk[4..].try_into().unwrap());
        let size=if &chunk[..4]==b"data"&&declared==u32::MAX {end-position-8}else{declared as u64};
        if position+8+size>end{return Err("WAV chunk".into());}
        if &chunk[..4]==b"fmt " && size>=16 {
            let mut f=[0u8;16];file.read_exact(&mut f).map_err(|e|e.to_string())?;
            let u=|i|u16::from_le_bytes([f[i],f[i+1]]) as usize;
            format=Some((u(0),u(2),u(12),u(14)));
        }else if &chunk[..4]==b"data" {data=Some((position+8,size as usize));}
        position+=8+size+(size%2);
    }
    let (encoding,channels,align,bits)=format.ok_or("WAV format")?;
    let (offset,bytes)=data.ok_or("WAV data")?;
    if !(1..=2).contains(&channels)||!matches!((encoding,bits),(1,8|16|24|32)|(3,32))||align!=channels*(bits/8)||bytes%align!=0||bytes==0{return Err("WAV preview format or budget".into());}
    file.seek(SeekFrom::Start(offset)).map_err(|e|e.to_string())?;
    let frames=bytes/align;let mut wave=Vec::with_capacity(128);let mut buffer=[0u8;16384];
    for bin in 0..128 {
        let mut remaining=((bin+1)*frames/128-bin*frames/128)*align;let mut range=[0f32;2];
        while remaining>0 {
            if cancel.load(Ordering::Relaxed){return Err("cancelled".into());}
            let size=remaining.min(buffer.len()/align*align);file.read_exact(&mut buffer[..size]).map_err(|e|e.to_string())?;
            for sample in buffer[..size].chunks_exact(bits/8){
                let value=match (encoding,bits){
                    (1,8)=>(sample[0] as f32-128.)/128.,
                    (1,16)=>i16::from_le_bytes(sample.try_into().unwrap()) as f32/32768.,
                    (1,24)=>((i32::from_le_bytes([0,sample[0],sample[1],sample[2]]))>>8) as f32/8388608.,
                    (1,32)=>i32::from_le_bytes(sample.try_into().unwrap()) as f32/2147483648.,
                    (3,32)=>f32::from_le_bytes(sample.try_into().unwrap()),_=>unreachable!()
                };
                if !value.is_finite(){return Err("nonfinite WAV".into());}
                range[0]=range[0].min(value.clamp(-1.,1.));range[1]=range[1].max(value.clamp(-1.,1.));
            }
            remaining-=size;
        }
        wave.push(range);
    }
    Ok(json!(wave))
}

#[cfg(test)]mod drag_wave_tests{
 use super::*;use std::sync::atomic::AtomicBool;
 #[test]fn streams_large_sample_envelope_and_cancels(){
  let path=std::env::temp_dir().join(format!("wormwood-drag-wave-{}.wav",crate::platform_runtime::process_id()));
  let n=9*1024*1024usize;let mut bytes=Vec::with_capacity(n+44);
  bytes.extend_from_slice(b"RIFF");bytes.extend_from_slice(&((n+36)as u32).to_le_bytes());bytes.extend_from_slice(b"WAVEfmt ");bytes.extend_from_slice(&16u32.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());bytes.extend_from_slice(&48000u32.to_le_bytes());bytes.extend_from_slice(&48000u32.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());bytes.extend_from_slice(&8u16.to_le_bytes());bytes.extend_from_slice(b"data");bytes.extend_from_slice(&(n as u32).to_le_bytes());bytes.resize(n+44,128);
  for i in 0..128{bytes[44+i*n/128]=0;bytes[44+(i+1)*n/128-1]=255;}
  std::fs::write(&path,bytes).unwrap();let wave=drag_wave(&path,&AtomicBool::new(false)).unwrap();
  assert_eq!(wave.as_array().unwrap().len(),128);for bin in wave.as_array().unwrap(){assert_eq!(bin,&json!([-1.,127./128.]));}
  assert_eq!(drag_wave(&path,&AtomicBool::new(true)).unwrap_err(),"cancelled");std::fs::remove_file(path).unwrap();
 }
}

#[cfg(test)]
mod trash_tests {
    use super::*;
    #[test]
    fn trash_retains_duplicate_names_hides_samples_and_only_clears_explicitly() {
        let root=std::env::temp_dir().join(format!("wormwood-trash-{}",crate::platform_runtime::process_id()));
        let _=std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("USER_SAMPLES/Kit")).unwrap();
        let a=root.join("hit.wav");let b=root.join("USER_SAMPLES/Kit/hit.wav");
        std::fs::write(&a,b"first").unwrap();std::fs::write(&b,b"second").unwrap();
        assert_eq!(trash_in(&root,"move",Some(&a)).unwrap(),vec!["hit.wav"]);
        assert_eq!(scan(&root).unwrap().len(),1);
        assert_eq!(trash_in(&root,"move",Some(&b)).unwrap().len(),2);
        assert!(scan(&root).unwrap().is_empty());
        assert_eq!(std::fs::read(root.join("Trash/sample-0/hit.wav")).unwrap(),b"first");
        assert_eq!(std::fs::read(root.join("Trash/sample-1/hit.wav")).unwrap(),b"second");
        assert_eq!(trash_in(&root,"list",None).unwrap().len(),2);
        let outside=root.with_extension("wav");std::fs::write(&outside,b"keep").unwrap();
        assert!(trash_in(&root,"move",Some(&outside)).is_err());
        assert!(trash_in(&root,"clear",None).unwrap().is_empty());
        assert_eq!(std::fs::read(&outside).unwrap(),b"keep");
        std::fs::remove_file(outside).unwrap();std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn trash_rejects_linked_destinations_and_sources() {
        let root=std::env::temp_dir().join(format!("wormwood-trash-links-{}",crate::platform_runtime::process_id()));
        let _=std::fs::remove_dir_all(&root);std::fs::create_dir_all(root.join("USER_SAMPLES")).unwrap();
        let outside=root.join("outside");std::fs::create_dir(&outside).unwrap();
        std::fs::write(root.join("USER_SAMPLES/a.wav"),b"keep").unwrap();
        std::os::unix::fs::symlink(&outside,root.join("Trash")).unwrap();
        assert!(trash_in(&root,"move",Some(&root.join("USER_SAMPLES/a.wav"))).is_err());
        assert!(trash_in(&root,"clear",None).is_err());
        assert!(root.join("USER_SAMPLES/a.wav").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
