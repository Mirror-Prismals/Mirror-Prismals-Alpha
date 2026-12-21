//! User-library import runs outside audio callbacks. The engine file browser only
//! returns paths; one worker converts, validates and publishes files atomically.
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Audio,
    Plugins,
    Mixed,
}
#[derive(Default)]
pub(crate) struct Importer {
    pub picker: super::file_picker::Picker,
    selection: Option<(Vec<PathBuf>, bool)>,
    kind: Kind,
    worker: Option<mpsc::Receiver<(Kind, String, Vec<serde_json::Value>)>>,
    pub midi_lanes: Vec<serde_json::Value>,
    cancel: Arc<AtomicBool>,
    pub notice: Option<String>,
}
impl Importer {
    pub fn open(&mut self, kind: Kind) -> Result<(), String> {
        #[cfg(target_arch="wasm32")]
        {
            if kind==Kind::Plugins{return Err("Desktop VST/AU/CLAP plug-ins cannot run in this browser. Browser plug-in hosting is not available yet.".into());}
            #[link(wasm_import_module="mirror_browser")]
            unsafe extern "C" { fn browser_import_audio(); }
            unsafe{browser_import_audio();}
            return Ok(());
        }
        #[cfg(not(target_arch="wasm32"))]
        if self.worker.is_none() {
            self.kind = kind;
            self.picker.open(kind);
        }
        Ok(())
    }
    pub fn input(&mut self, input: &serde_json::Value, view: super::panel_layout::Viewport) -> bool {
        let owned = self.picker.input(input, view);
        if let Some(selection) = self.picker.take_selection() { self.selection = Some(selection); }
        owned
    }
    pub fn poll(&mut self, root: &Path) -> Result<Option<Kind>, String> {
        if let Some(worker) = &self.worker {
            match worker.try_recv() {
                Ok((kind, notice, midi)) => {
                    self.midi_lanes = midi;
                    self.notice = Some(notice);
                    self.worker = None;
                    return Ok(Some(kind));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    return Err("Audio import worker stopped".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((paths, folders)) = self.selection.take() {
                if folders { self.kind = Kind::Mixed; }
                if paths.is_empty() {
                    return Ok(None);
                }
                let library_root = root.to_owned();
                self.cancel = Arc::new(AtomicBool::new(false));
                let cancel = self.cancel.clone();
                let (tx, rx) = mpsc::channel();
                self.worker = Some(rx);
                self.notice = Some(
                    if folders {
                        "Importing folders…"
                    } else if self.kind == Kind::Mixed {
                        "Importing files…"
                    } else if self.kind == Kind::Plugins {
                        "Importing plugins…"
                    } else {
                        "Importing audio…"
                    }
                    .into(),
                );
                let kind = self.kind;
                std::thread::spawn(move || {
                    let destination = super::audio_library::user_root(&library_root);
                    let mut imported = 0;
                    let mut audio = 0;
                    let mut plugins = 0;
                    let mut errors = Vec::new();
                    let mut midi=Vec::new();
                    let mut notes=0;
                    for path in paths {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if !folders && kind!=Kind::Plugins && path.extension().is_some_and(|x|
                            x.eq_ignore_ascii_case("mid") || x.eq_ignore_ascii_case("midi")) {
                            match super::midi_file::load(&path) {
                                Ok(lanes) => {
                                    notes+=lanes.iter().filter_map(|l|l["notes"].as_array()).map(Vec::len).sum::<usize>();
                                    if notes>super::limits::DOCUMENT_NOTES || midi.len()+lanes.len()>64 {
                                        midi.clear();
                                        errors.push("MIDI selection exceeds the session limit".into());
                                        break;
                                    }
                                    midi.extend(lanes);
                                },
                                Err(error)=>errors.push(format!("{}: {error}",path.display())),
                            }
                            continue;
                        }
                        match if folders {
                            import_folder(&path, &destination, &cancel)
                        } else if kind == Kind::Plugins || (kind == Kind::Mixed && is_plugin_path(&path)) {
                            super::plugin_import::import_file(&path, &destination, &cancel)
                        } else {
                            import_file(&path, &destination.join("USER_SAMPLES"), &cancel)
                        } {
                            Ok(path) => {
                                imported += 1;
                                if path.starts_with(destination.join("USER_SAMPLES")) { audio += 1; }
                                else { plugins += 1; }
                            },
                            Err(e) => errors.push(format!(
                                "{}: {e}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            )),
                        }
                    }
                    let mut notice = if folders {
                        format!("Imported {imported} folder(s) into the user library")
                    } else if kind == Kind::Mixed {
                        format!("Imported {imported} item(s) into the user library")
                    } else if kind == Kind::Plugins {
                        format!("Added {imported} plugin bundle(s) to the user library")
                    } else {
                        format!("Imported {imported} audio file(s) into User Samples")
                    };
                    if !midi.is_empty() && imported==0 {notice.clear();}
                    if !errors.is_empty() {
                        notice = format!("Import failed: {}. {notice}", errors.join("; "));
                    }
                    let completed = completed_kind(kind, audio+usize::from(!midi.is_empty()), plugins);
                    let _ = tx.send((completed, notice, midi));
                });
        }
        let _ = root;
        Ok(None)
    }
    pub fn close(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.picker.close();
        self.midi_lanes.clear();
        self.selection = None;
        self.worker = None;
    }
}

fn completed_kind(requested: Kind, audio: usize, plugins: usize) -> Kind {
    match (audio > 0, plugins > 0) {
        (true, false) => Kind::Audio,
        (false, true) => Kind::Plugins,
        (true, true) => Kind::Mixed,
        _ => requested,
    }
}
impl Drop for Importer {
    fn drop(&mut self) {
        self.close();
    }
}

pub(crate) fn import_file(source: &Path, directory: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    if !source.is_file() {
        return Err("Not a regular audio file".into());
    }
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    // A private staging directory prevents partial imports appearing in scans.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stage = directory.join(format!(
        ".audio-import-{}-{}",
        crate::platform_runtime::process_id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&stage).map_err(|e| e.to_string())?;
    let temp = stage.join("audio.wav");
    let result = (|| {
        if source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            fs::copy(source, &temp).map_err(|e| e.to_string())?;
        } else {
            let mut child = crate::native_services::audio_converter(source, &temp)?
                .spawn()
                .map_err(|e| format!("Audio converter unavailable: {e}. Windows/Linux non-WAV imports require FFmpeg in PATH."))?;
            let start = Instant::now();
            loop {
                if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(120) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Audio conversion cancelled or timed out".into());
                }
                match child.try_wait().map_err(|e| e.to_string())? {
                    Some(status) => {
                        if !status.success() {
                            return Err("The audio converter could not decode this format".into());
                        }
                        break;
                    }
                    None => std::thread::sleep(Duration::from_millis(25)),
                }
            }
        }
        super::audio_library::drag_wave(&temp,cancel).map_err(|e|format!("Unsupported mono/stereo WAV: {e}"))?;
        if cancel.load(Ordering::Relaxed) {
            return Err("Audio import cancelled".into());
        }
        let stem = source.file_stem().unwrap_or_default().to_string_lossy();
        for n in 0..10_000 {
            let name = if n == 0 {
                format!("{stem}.wav")
            } else {
                format!("{stem} ({n}).wav")
            };
            let destination = directory.join(name);
            match fs::hard_link(&temp, &destination) {
                Ok(()) => return Ok(destination),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Too many files with the same name".into())
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

/// Validate the whole tree before copying. Plugin bundles are opaque leaves:
/// their resources are part of the plugin, not mixed library content.
fn folder_contents(source: &Path, cancel: &AtomicBool) -> Result<(Kind, Vec<PathBuf>, Vec<PathBuf>), String> {
    if std::fs::symlink_metadata(source).map_err(|e|e.to_string())?.file_type().is_symlink()
        || !source.is_dir() || is_plugin_path(source) {
        return Err("Choose a folder containing audio files or plugin bundles".into());
    }
    let mut pending = vec![(source.to_owned(), 0usize)];
    let mut files = Vec::new();
    let mut directories = Vec::new();
    let mut kind = None;
    let mut count = 0;
    while let Some((directory, depth)) = pending.pop() {
        if depth > 64 { return Err("Folder nesting exceeds 64 levels".into()); }
        for entry in std::fs::read_dir(&directory).map_err(|e|e.to_string())? {
            if cancel.load(Ordering::Relaxed) { return Err("Folder import cancelled".into()); }
            count += 1;
            if count > 100_000 { return Err("Folder exceeds 100,000 entries".into()); }
            let entry = entry.map_err(|e|e.to_string())?;
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                return Err(format!("Unsupported hidden entry in folder: {}",path.display()));
            }
            let file_type = entry.file_type().map_err(|e|e.to_string())?;
            let item_kind = if file_type.is_symlink() {
                return Err(format!("Links are not supported outside plugin bundles: {}",path.display()));
            } else if is_plugin_path(&path) {
                if !file_type.is_dir() || !path.join("Contents/Info.plist").is_file() || !path.join("Contents/MacOS").is_dir() {
                    return Err(format!("Not a macOS plugin bundle: {}",path.display()));
                }
                Kind::Plugins
            } else if file_type.is_dir() {
                directories.push(path.strip_prefix(source).unwrap().to_owned());
                pending.push((path, depth + 1));
                continue;
            } else if file_type.is_file() && is_audio_path(&path) {
                Kind::Audio
            } else {
                return Err(format!("Unsupported file in folder: {}",path.display()));
            };
            if kind.is_some_and(|previous| previous != item_kind) {
                return Err("Folder must contain only audio files or only plugins, not both".into());
            }
            kind = Some(item_kind);
            files.push(path.strip_prefix(source).unwrap().to_owned());
        }
    }
    files.sort();
    Ok((kind.ok_or("Folder contains no audio files or plugins")?, files, directories))
}

fn is_audio_path(path: &Path) -> bool {
    path.extension().and_then(|s|s.to_str()).is_some_and(|s|
        ["wav","wave","aif","aiff","mp3","m4a","aac","caf","flac"].iter().any(|ext|s.eq_ignore_ascii_case(ext)))
}

fn import_folder(source: &Path, user: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let (kind, files, directories) = folder_contents(source, cancel)?;
    let directory = user.join(if kind == Kind::Audio { "USER_SAMPLES" } else { "USER_PLUGINS" });
    std::fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stage = directory.join(format!(".folder-import-{}-{}",crate::platform_runtime::process_id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    std::fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let result = (|| {
        for relative in directories {
            std::fs::create_dir_all(stage.join(relative)).map_err(|e|e.to_string())?;
        }
        for relative in files {
            if cancel.load(Ordering::Relaxed) { return Err("Folder import cancelled".into()); }
            if kind == Kind::Audio {
                import_file(&source.join(&relative), &stage.join(relative.parent().unwrap()), cancel)?;
            } else {
                super::plugin_import::copy_bundle(&source.join(&relative), &stage.join(&relative), cancel)?;
            }
        }
        if cancel.load(Ordering::Relaxed) { return Err("Folder import cancelled".into()); }
        let name = source.file_name().ok_or("Folder name is missing")?;
        for index in 0..10_000 {
            let name = if index == 0 { name.to_os_string() } else {
                let mut value = name.to_os_string(); value.push(format!(" ({index})")); value
            };
            // Hidden names are reserved for private staging and must not publish invisibly.
            if name.to_string_lossy().starts_with('.') { return Err("Choose a folder whose name does not start with a dot".into()); }
            let destination = directory.join(name);
            match publish_folder(&stage, &destination) {
                Ok(()) => return Ok(destination),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Too many folders with the same name".into())
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

fn publish_folder(source: &Path, destination: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" { fn ww_import_publish_bundle(source: *const std::ffi::c_char, destination: *const std::ffi::c_char) -> i32; }
        let source = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let destination = std::ffi::CString::new(destination.as_os_str().as_bytes())?;
        if unsafe { ww_import_publish_bundle(source.as_ptr(), destination.as_ptr()) } == 0 { Ok(()) }
        else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (source, destination); Err(std::io::Error::new(std::io::ErrorKind::Unsupported,"Folder import requires macOS")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combined_picker_completion_reports_the_content_actually_imported() {
        for (audio, plugins, expected) in [(2,0,Kind::Audio),(0,1,Kind::Plugins),(1,1,Kind::Mixed),(0,0,Kind::Mixed)] {
            let (send, receive)=mpsc::channel();
            let mut importer=Importer::default();
            importer.kind=Kind::Mixed;
            importer.worker=Some(receive);
            send.send((completed_kind(Kind::Mixed,audio,plugins),"Finished".into(),vec![])).unwrap();
            assert_eq!(importer.poll(Path::new("unused")).unwrap(),Some(expected));
            assert_eq!(importer.notice.as_deref(),Some("Finished"));
            assert!(importer.worker.is_none());
        }
    }
    #[test]
    #[ignore = "requires WORMWOOD_IMPORT_FIXTURE_SOURCE and WORMWOOD_IMPORT_FIXTURE_USER"]
    fn selected_audio_import_fixtures() {
        let sources=PathBuf::from(std::env::var_os("WORMWOOD_IMPORT_FIXTURE_SOURCE").unwrap());
        let user=PathBuf::from(std::env::var_os("WORMWOOD_IMPORT_FIXTURE_USER").unwrap());
        for name in ["glass_beach_-_motions_Official_Audio.wav","Last_Christmas_Single_Version.wav"] {
            let source=sources.join(name);
            let copied=import_file(&source,&user.join("USER_SAMPLES"),&AtomicBool::new(false)).unwrap();
            assert_eq!(std::fs::read(source).unwrap(),std::fs::read(&copied).unwrap());
            assert!(super::super::audio_library::scan(&user).unwrap().iter()
                .any(|entry|entry["path"]==copied.to_string_lossy().as_ref()));
        }
    }
    #[test]
    fn streaming_wav_is_copied_unchanged_and_discovered() {
        let root=std::env::temp_dir().join(format!("streaming-import-{}",crate::platform_runtime::process_id()));
        let library=root.join("USER_SAMPLES");
        std::fs::create_dir_all(&root).unwrap();
        // Match streaming exports: unknown RIFF/data lengths and metadata.
        let mut bytes=b"RIFF".to_vec();bytes.extend(u32::MAX.to_le_bytes());
        bytes.extend(b"WAVEfmt ");bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());bytes.extend(2u16.to_le_bytes());
        bytes.extend(48000u32.to_le_bytes());bytes.extend(192000u32.to_le_bytes());
        bytes.extend(4u16.to_le_bytes());bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"LIST");bytes.extend(4u32.to_le_bytes());bytes.extend(b"INFO");
        bytes.extend(b"data");bytes.extend(u32::MAX.to_le_bytes());
        bytes.extend([0u8,32,0,224,0,0,0,0]);
        let source=root.join("streaming.wav");std::fs::write(&source,&bytes).unwrap();
        let copied=import_file(&source,&library,&AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&copied).unwrap(),bytes);
        let decoded=super::super::drum_sample::read_timeline(&copied).unwrap();
        assert_eq!(&decoded.samples[..],&[0.25,-0.25,0.,0.]);
        // scan directly to avoid the application's configured user-root override.
        let entries=super::super::audio_library::scan(&root).unwrap();
        assert!(entries.iter().any(|entry|entry["path"]==copied.to_string_lossy().as_ref()));
        // Explicit lengths must still reject truncation.
        bytes[4..8].copy_from_slice(&1000u32.to_le_bytes());
        std::fs::write(&source,&bytes).unwrap();
        assert!(import_file(&source,&library,&AtomicBool::new(false)).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn imports_song_larger_than_drum_sample_limit() {
        let root=std::env::temp_dir().join(format!("song-import-{}",crate::platform_runtime::process_id()));
        std::fs::create_dir_all(&root).unwrap();let source=root.join("song.wav");
        let n=9*1024*1024usize;let mut bytes=Vec::new();
        bytes.extend_from_slice(b"RIFF");bytes.extend_from_slice(&((n+36)as u32).to_le_bytes());bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&48000u32.to_le_bytes());bytes.extend_from_slice(&192000u32.to_le_bytes());bytes.extend_from_slice(&4u16.to_le_bytes());bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");bytes.extend_from_slice(&(n as u32).to_le_bytes());bytes.resize(n+44,0);std::fs::write(&source,&bytes).unwrap();
        let path=import_file(&source,&root.join("USER_SAMPLES"),&AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(),bytes.len()as u64);
        assert!(super::super::drum_sample::read(&path).is_err());
        let song=super::super::drum_sample::read_timeline(&path).unwrap();assert_eq!(song.samples.len(),n/2);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn imports_without_overwriting_and_rejects_invalid_audio() {
        let dir = std::env::temp_dir().join(format!("audio-import-test-{}", crate::platform_runtime::process_id()));
        let source = dir.join("source");
        let library = dir.join("USER");
        std::fs::create_dir_all(&source).unwrap();
        let wav = source.join("tone.wav");
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&38u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(&48000u32.to_le_bytes());
        bytes.extend_from_slice(&96000u32.to_le_bytes());
        for v in [2u16, 16] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&0i16.to_le_bytes());
        std::fs::write(&wav, &bytes).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            import_file(&wav, &library, &cancel).unwrap(),
            library.join("tone.wav")
        );
        assert_eq!(
            import_file(&wav, &library, &cancel).unwrap(),
            library.join("tone (1).wav")
        );
        assert_eq!(std::fs::read(library.join("tone.wav")).unwrap(), bytes);
        #[cfg(target_os = "macos")]
        {
            let aiff = source.join("converted.aiff");
            assert!(
                std::process::Command::new("/usr/bin/afconvert")
                    .args(["-f", "AIFF", "-d", "BEI16"])
                    .arg(&wav)
                    .arg(&aiff)
                    .status()
                    .unwrap()
                    .success()
            );
            let converted = import_file(&aiff, &library, &cancel).unwrap();
            assert_eq!(converted, library.join("converted.wav"));
            assert!(super::super::audio_library::drag_wave(&converted, &cancel).is_ok());
            std::fs::remove_file(converted).unwrap();
        }
        std::fs::write(&wav, b"broken").unwrap();
        assert!(import_file(&wav, &library, &cancel).is_err());
        assert_eq!(std::fs::read_dir(&library).unwrap().count(), 2);
        cancel.store(true, Ordering::Relaxed);
        assert!(import_file(&library.join("tone.wav"), &library, &cancel).is_err());
        assert_eq!(std::fs::read_dir(&library).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn is_plugin_path(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["vst3", "vst", "clap", "component"].iter().any(|plugin| ext.eq_ignore_ascii_case(plugin))
    })
}

#[cfg(all(test, target_os = "macos"))]
mod folder_tests {
    use super::*;
    use std::fs;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new(label: &str) -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let root=std::env::temp_dir().join(format!("folder-import-{label}-{}-{}",crate::platform_runtime::process_id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir_all(&root).unwrap(); Self(root)
        }
        fn wave(&self, relative: &str) {
            let path=self.0.join(relative);fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut bytes=b"RIFF".to_vec();bytes.extend_from_slice(&38u32.to_le_bytes());bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&48000u32.to_le_bytes());bytes.extend_from_slice(&96000u32.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());bytes.extend_from_slice(&16u16.to_le_bytes());bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&2u32.to_le_bytes());bytes.extend_from_slice(&123i16.to_le_bytes());fs::write(path,bytes).unwrap();
        }
        fn plugin(&self, relative: &str) {
            let path=self.0.join(relative);fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
            fs::write(path.join("Contents/Info.plist"),b"fixture").unwrap();
            fs::write(path.join("Contents/MacOS/Fixture"),b"fixture; not executable").unwrap();
            std::os::unix::fs::symlink("MacOS/Fixture",path.join("Contents/link")).unwrap();
        }
    }
    impl Drop for Fixture { fn drop(&mut self){let _=fs::remove_dir_all(&self.0);} }
    #[test]
    fn audio_folder_preserves_tree_bytes_duplicates_and_discovery() {
        let f=Fixture::new("audio");f.wave("Pack/drums/kick.wav");f.wave("Pack/pad.wav");
        fs::create_dir_all(f.0.join("Pack/empty")).unwrap();
        let user=f.0.join("USER");let cancel=AtomicBool::new(false);
        let copied=import_folder(&f.0.join("Pack"),&user,&cancel).unwrap();
        assert_eq!(copied,user.join("USER_SAMPLES/Pack"));
        assert_eq!(fs::read(copied.join("drums/kick.wav")).unwrap(),fs::read(f.0.join("Pack/drums/kick.wav")).unwrap());
        assert!(copied.join("empty").is_dir());
        let again=import_folder(&f.0.join("Pack"),&user,&cancel).unwrap();assert_eq!(again,user.join("USER_SAMPLES/Pack (1)"));
        let entries=super::super::audio_library::scan(&user).unwrap();assert_eq!(entries.len(),4);
        assert!(entries.iter().any(|e|e["folder"]=="Pack/drums"));
        assert_eq!(fs::read_dir(user.join("USER_SAMPLES")).unwrap().count(),2);
    }
    #[test]
    fn rejects_mixed_unsupported_empty_and_external_links_before_publishing() {
        let f=Fixture::new("reject");let user=f.0.join("USER");let cancel=AtomicBool::new(false);
        f.wave("Mixed/song.wav");f.plugin("Mixed/Plugin.vst3");
        assert!(import_folder(&f.0.join("Mixed"),&user,&cancel).unwrap_err().contains("not both"));
        f.wave("Unsupported/song.wav");fs::write(f.0.join("Unsupported/readme.txt"),b"text").unwrap();
        assert!(import_folder(&f.0.join("Unsupported"),&user,&cancel).unwrap_err().contains("Unsupported"));
        fs::create_dir(f.0.join("Empty")).unwrap();assert!(import_folder(&f.0.join("Empty"),&user,&cancel).is_err());
        fs::create_dir(f.0.join("Links")).unwrap();std::os::unix::fs::symlink("../Mixed/song.wav",f.0.join("Links/song.wav")).unwrap();
        assert!(import_folder(&f.0.join("Links"),&user,&cancel).unwrap_err().contains("Links"));
        assert!(!user.exists());
    }
    #[test]
    fn corrupt_audio_and_cancellation_leave_no_partial_folder() {
        let f=Fixture::new("rollback");f.wave("Pack/a-good.wav");fs::write(f.0.join("Pack/z-broken.wav"),b"not audio").unwrap();
        let user=f.0.join("USER");
        assert!(import_folder(&f.0.join("Pack"),&user,&AtomicBool::new(false)).is_err());
        assert_eq!(fs::read_dir(user.join("USER_SAMPLES")).unwrap().count(),0);
        assert!(import_folder(&f.0.join("Pack"),&user,&AtomicBool::new(true)).is_err());
        assert_eq!(fs::read_dir(user.join("USER_SAMPLES")).unwrap().count(),0);
    }
    #[test]
    fn plugin_folder_preserves_mixed_formats_nested_resources_and_links() {
        let f=Fixture::new("plugins");f.plugin("Effects/One.vst3");f.plugin("Effects/nested/Two.clap");
        f.plugin("Effects/Three.vst");f.plugin("Effects/Four.component");
        let user=f.0.join("USER");let copied=import_folder(&f.0.join("Effects"),&user,&AtomicBool::new(false)).unwrap();
        assert_eq!(copied,user.join("USER_PLUGINS/Effects"));
        assert_eq!(fs::read_link(copied.join("nested/Two.clap/Contents/link")).unwrap(),PathBuf::from("MacOS/Fixture"));
        assert_eq!(fs::read(copied.join("One.vst3/Contents/MacOS/Fixture")).unwrap(),b"fixture; not executable");
        assert_eq!(fs::read_dir(user.join("USER_PLUGINS")).unwrap().count(),1);
        assert!(!user.join("USER_SAMPLES").exists());
    }
    #[test]
    fn staging_folders_are_not_discovered() {
        let f=Fixture::new("staging");f.wave("USER/USER_SAMPLES/.folder-import-pending/a.wav");f.wave("USER/USER_SAMPLES/Visible/a.wav");
        let entries=super::super::audio_library::scan(&f.0.join("USER")).unwrap();assert_eq!(entries.len(),1);assert_eq!(entries[0]["folder"],"Visible");
    }
}
