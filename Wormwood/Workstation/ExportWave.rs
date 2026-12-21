//! Control/worker-side streaming export, never an audio callback operation.
//!
//! A bundle owns mono matrix stems, a stereo mix or stereo lane stems.
//! Float WAV preserves headroom, integer PCM saturates at full scale.
//! The complete length is checked before creating a new destination directory.
//! Files are staged there, synced, then published using non-replacing hard links.
//! A successful finish owns the output permanently; abort/Drop only clean up an
//! unfinished bundle. File identity checks preserve externally replaced entries.
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

const HEADER_BYTES: u64 = 58;
const BLOCK_FRAMES: usize = 4096;

use crate::platform_runtime::export_identity::{Identity, SUPPORTED, file_identity, path_identity};

#[derive(Debug)]
pub(super) struct Bundle {
    stereo: bool,
    depth: u16,
    dither: bool,
    random: Vec<u64>,
    sample_rate: u32,
    destination: PathBuf,
    directory_identity: Identity,
    directory_owned: bool,
    partial: Vec<PathBuf>,
    paths: Vec<PathBuf>,
    files: Vec<Option<File>>,
    published: Vec<bool>,
    variable_length: bool,
    total_frames: u64,
    written_frames: u64,
    active: bool,
    finished: bool,
}

fn validate_names(names: &[String]) -> Result<(), String> {
    for (index, name) in names.iter().enumerate() {
        if name.is_empty()
            || name.len() > 200
            || name.trim() != name
            || name == "."
            || name == ".."
            || name.ends_with('.')
            || name
                .chars()
                .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        {
            return Err(format!("invalid export stem name at bus {index}"));
        }
        let folded = name.to_lowercase();
        if names[..index]
            .iter()
            .any(|other| other.to_lowercase() == folded)
        {
            return Err("export stem names must be distinct ignoring case".into());
        }
    }
    Ok(())
}

fn header_for(sample_rate: u32, frames: u64, channels: u16, depth: u16) -> Result<Vec<u8>, String> {
    if !(8000..=192000).contains(&sample_rate) {
        return Err("export sample rate must be within 8000..192000 Hz".into());
    }
    if frames == 0 {
        return Err("export must contain at least one frame".into());
    }
    let float = depth == 32;
    let header_size = if float { HEADER_BYTES } else { 44 };
    let alignment = channels * (depth / 8);
    let size = frames
        .checked_mul(u64::from(alignment))
        .filter(|n| *n <= u32::MAX as u64)
        .ok_or("WAV data size overflow")?;
    // PCM24 mono with an odd number of frames needs a pad byte. The data
    // chunk size excludes this byte but the outer RIFF length includes it.
    let riff = u32::try_from(size + (size & 1) + header_size - 8)
        .map_err(|_| "export exceeds the RIFF32 WAV size limit")?;
    let mut h = Vec::with_capacity(header_size as usize);
    h.extend(b"RIFF");
    h.extend(riff.to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(if float { 18u32 } else { 16u32 }.to_le_bytes());
    h.extend(if float { 3u16 } else { 1u16 }.to_le_bytes());
    h.extend(channels.to_le_bytes());
    h.extend(sample_rate.to_le_bytes());
    h.extend((sample_rate * u32::from(alignment)).to_le_bytes());
    h.extend(alignment.to_le_bytes());
    h.extend(depth.to_le_bytes());
    if float {
        h.extend(b"\0\0fact");
        h.extend(4u32.to_le_bytes());
        h.extend((frames as u32).to_le_bytes());
    }
    h.extend(b"data");
    h.extend((size as u32).to_le_bytes());
    Ok(h)
}

// Persistent per-file streams make triangular dither independent of block
// boundaries. Use distinct draws on each channel and never dither float.
fn uniform(state: &mut u64) -> f64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    (state.wrapping_mul(0x2545f4914f6cdd1d) >> 11) as f64 / (1u64 << 53) as f64
}

fn encode(sample: f32, depth: u16, dither: bool, rng: &mut u64) -> [u8; 4] {
    if depth == 32 {
        return sample.to_le_bytes();
    }
    let scale = (1u32 << (depth - 1)) as f64;
    let noise = if dither {
        uniform(rng) - uniform(rng)
    } else {
        0.
    };
    ((f64::from(sample) * scale + noise)
        .round()
        .clamp(-scale, scale - 1.) as i32)
        .to_le_bytes()
}

impl Bundle {
    pub(super) fn create(
        destination: &Path,
        names: &[String; 4],
        sample_rate: u32,
        total_frames: u64,
    ) -> Result<Self, String> {
        Self::create_mode(
            destination,
            names,
            sample_rate,
            total_frames,
            false,
            32,
            false,
        )
    }
    pub(super) fn create_mode(
        destination: &Path,
        names: &[String],
        sample_rate: u32,
        total_frames: u64,
        stereo: bool,
        depth: u16,
        dither: bool,
    ) -> Result<Self, String> {
        // Other platforms must supply equally reliable file identities before
        // enabling cleanup. Refuse before mutation instead of deleting by name.
        if !SUPPORTED {
            return Err("safe export file ownership is not implemented on this platform".into());
        }
        validate_names(names)?;
        if !matches!(depth, 16 | 24 | 32) || (dither && depth == 32) {
            return Err("Select 16 or 24 bit PCM with optional dither, or 32 bit float".into());
        }
        if !(1..=64).contains(&names.len()) || (!stereo && names.len() != 4) {
            return Err("Invalid number of WAV outputs".into());
        }
        let header = header_for(sample_rate, total_frames, if stereo { 2 } else { 1 }, depth)?;
        if !matches!(
            destination.components().next_back(),
            Some(Component::Normal(_))
        ) {
            return Err("export destination must name a new directory".into());
        }
        let destination = if destination.is_absolute() {
            destination.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| format!("resolve export directory: {e}"))?
                .join(destination)
        };
        let parent = destination
            .parent()
            .ok_or("export directory needs a parent")?;
        if !parent.is_dir() {
            return Err("export destination parent must already exist".into());
        }
        // create_dir is exclusive, unlike create_dir_all. Never adopt an existing
        // directory, including a symlink, as an owned export destination.
        fs::create_dir(&destination)
            .map_err(|e| format!("create new export directory {}: {e}", destination.display()))?;
        let directory_metadata = fs::symlink_metadata(&destination).map_err(|e| {
            format!(
                "cannot establish ownership of new export directory {}; directory retained: {e}",
                destination.display()
            )
        })?;
        if !directory_metadata.is_dir() {
            return Err(
                "new export directory changed before ownership could be established".into(),
            );
        }
        let mut bundle = Self {
            stereo,
            depth,
            dither,
            sample_rate,
            random: (1..=names.len())
                .map(|i| (i as u64).wrapping_mul(0x9e3779b97f4a7c15))
                .collect(),
            directory_identity: path_identity(&destination)?,
            directory_owned: true,
            partial: names
                .iter()
                .map(|name| destination.join(format!(".{name}.wav.partial")))
                .collect(),
            paths: names
                .iter()
                .map(|name| destination.join(format!("{name}.wav")))
                .collect(),
            destination,
            files: (0..names.len()).map(|_| None).collect(),
            published: vec![false; names.len()],
            variable_length: false,
            total_frames,
            written_frames: 0,
            active: true,
            finished: false,
        };
        for index in 0..names.len() {
            if let Err(error) = bundle.check_directory() {
                return Err(bundle.fail(error));
            }
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&bundle.partial[index]);
            match file {
                Ok(file) => bundle.files[index] = Some(file),
                Err(error) => {
                    return Err(bundle.fail(format!("create export bus {index}: {error}")));
                }
            }
            if let Err(error) = bundle.files[index].as_mut().unwrap().write_all(&header) {
                return Err(bundle.fail(format!("write WAV header for bus {index}: {error}")));
            }
        }
        Ok(bundle)
    }

    pub(super) fn variable_length(&mut self) {
        self.variable_length = true;
        self.total_frames = (u32::MAX as u64 - 51) / self.bytes_per_frame();
    }
    pub(super) fn written_frames(&self) -> u64 {
        self.written_frames
    }
    fn bytes_per_frame(&self) -> u64 {
        u64::from(self.depth / 8) * if self.stereo { 2 } else { 1 }
    }
    pub(super) fn write(&mut self, frames: &[[f32; 4]]) -> Result<(), String> {
        if frames.iter().flatten().any(|s| !s.is_finite()) {
            return Err(self.fail("export samples must all be finite".into()));
        }
        self.write_block(frames.len(), |bus, i, ch| frames[i][bus + ch])
    }
    pub(super) fn write_lanes(&mut self, lanes: &[Vec<[f32; 2]>]) -> Result<(), String> {
        let frames = lanes.first().map_or(0, Vec::len);
        if !self.stereo
            || lanes.len() != self.files.len()
            || lanes.iter().any(|pcm| pcm.len() != frames)
        {
            return Err(self.fail("Lane stem block shape mismatch".into()));
        }
        self.write_block(frames, |bus, i, ch| lanes[bus][i][ch])
    }
    fn write_block(
        &mut self,
        frames: usize,
        sample: impl Fn(usize, usize, usize) -> f32,
    ) -> Result<(), String> {
        if !self.active {
            return Err("export bundle is no longer writable".into());
        }
        if frames > BLOCK_FRAMES {
            return Err(self.fail("export write exceeds 4096 frames".into()));
        }
        let next = self.written_frames.checked_add(frames as u64);
        if next.is_none_or(|n| n > self.total_frames) {
            return Err(self.fail("export write exceeds declared frame count".into()));
        }
        if let Err(error) = self.check_directory() {
            return Err(self.fail(error));
        }
        let channels = if self.stereo { 2 } else { 1 };
        let stride = usize::from(self.depth / 8);
        let mut bytes = [0u8; BLOCK_FRAMES * 8];
        for bus in 0..self.files.len() {
            if let Err(error) = self.check_file(bus, &self.partial[bus]) {
                return Err(self.fail(error));
            }
            for i in 0..frames {
                for ch in 0..channels {
                    let s = sample(bus, i, ch);
                    if !s.is_finite() {
                        return Err(self.fail("export samples must all be finite".into()));
                    }
                    let at = (i * channels + ch) * stride;
                    let word = encode(s, self.depth, self.dither, &mut self.random[bus]);
                    bytes[at..at + stride].copy_from_slice(&word[..stride]);
                }
            }
            if let Err(error) = self.files[bus]
                .as_mut()
                .unwrap()
                .write_all(&bytes[..frames * channels * stride])
            {
                return Err(self.fail(format!("write export bus {bus}: {error}")));
            }
        }
        self.written_frames = next.unwrap();
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<Vec<PathBuf>, String> {
        if !self.active {
            return Err("export bundle is no longer active".into());
        }
        if !self.variable_length && self.written_frames != self.total_frames {
            return Err(self.fail("export ended before its declared frame count".into()));
        }
        let result = (|| {
            self.check_directory()?;
            if self.variable_length {
                self.total_frames = self.written_frames;
            }
            let header = header_for(
                self.sample_rate,
                self.total_frames,
                if self.stereo { 2 } else { 1 },
                self.depth,
            )?;
            let data = self.total_frames * self.bytes_per_frame();
            let expected = header.len() as u64 + data + (data & 1);
            // Sync every complete stem before any final filename becomes visible.
            for bus in 0..self.files.len() {
                self.check_file(bus, &self.partial[bus])?;
                let file = self.files[bus].as_mut().unwrap();
                if data & 1 != 0 {
                    file.write_all(&[0]).map_err(|e| e.to_string())?;
                }
                if self.variable_length {
                    file.seek(SeekFrom::Start(0))
                        .and_then(|_| file.write_all(&header))
                        .map_err(|e| format!("finalize varispeed WAV: {e}"))?;
                }
                file.flush()
                    .and_then(|_| file.sync_all())
                    .map_err(|e| format!("flush/sync export bus {bus}: {e}"))?;
                let size = file
                    .metadata()
                    .map_err(|e| format!("inspect completed bus {bus}: {e}"))?
                    .len();
                if size != expected {
                    return Err(format!(
                        "export bus {bus} length changed before publication"
                    ));
                }
            }
            for bus in 0..self.files.len() {
                self.check_directory()?;
                self.check_file(bus, &self.partial[bus])?;
                fs::hard_link(&self.partial[bus], &self.paths[bus]).map_err(|e| {
                    format!(
                        "publish {} without replacing a file: {e}",
                        self.paths[bus].display()
                    )
                })?;
                self.published[bus] = true;
                self.check_file(bus, &self.paths[bus])?;
            }
            self.sync_directory()?;
            for bus in 0..self.files.len() {
                self.check_directory()?;
                self.remove_owned_file(bus, &self.partial[bus])?;
            }
            self.sync_directory()?;
            Ok::<(), String>(())
        })();
        if let Err(error) = result {
            return Err(self.fail(error));
        }
        self.finished = true;
        self.active = false;
        self.files.clear();
        Ok(self.paths.clone())
    }

    /// Idempotent cleanup; completed exports are never removed by abort or Drop.
    pub(super) fn abort(&mut self) -> Result<(), String> {
        if self.finished || !self.directory_owned {
            return Ok(());
        }
        self.active = false;
        self.cleanup()
    }

    fn fail(&mut self, error: String) -> String {
        match self.abort() {
            Ok(()) => error,
            Err(cleanup) => format!("{error}; cleanup incomplete: {cleanup}"),
        }
    }

    fn check_directory(&self) -> Result<(), String> {
        let metadata = fs::symlink_metadata(&self.destination).map_err(|e| {
            format!(
                "inspect owned export directory {}: {e}",
                self.destination.display()
            )
        })?;
        if !metadata.is_dir() || path_identity(&self.destination)? != self.directory_identity {
            return Err(format!(
                "export directory identity changed; retained {}",
                self.destination.display()
            ));
        }
        Ok(())
    }

    fn check_file(&self, bus: usize, path: &Path) -> Result<(), String> {
        let owned = self.files[bus]
            .as_ref()
            .ok_or("export file ownership missing")?;
        let found = fs::symlink_metadata(path)
            .map_err(|e| format!("inspect export file {}: {e}", path.display()))?;
        if !found.is_file() || path_identity(path)? != file_identity(owned)? {
            return Err(format!(
                "export file identity changed; retained {}",
                path.display()
            ));
        }
        Ok(())
    }

    fn remove_owned_file(&self, bus: usize, path: &Path) -> Result<(), String> {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("inspect cleanup path {}: {error}", path.display())),
            Ok(_) => {}
        }
        self.check_file(bus, path)?;
        fs::remove_file(path)
            .map_err(|e| format!("remove owned export file {}: {e}", path.display()))
    }

    fn sync_directory(&self) -> Result<(), String> {
        self.check_directory()?;
        crate::platform_runtime::sync_parent_directory(&self.destination)
            .map_err(|e| format!("sync export directory: {e}"))?;
        self.check_directory()
    }

    fn cleanup(&mut self) -> Result<(), String> {
        self.check_directory()?;
        let mut errors = Vec::new();
        for bus in 0..self.files.len() {
            if self.files[bus].is_none() {
                continue;
            }
            if self.published[bus] {
                if let Err(error) = self.remove_owned_file(bus, &self.paths[bus]) {
                    errors.push(error);
                }
            }
            if let Err(error) = self.remove_owned_file(bus, &self.partial[bus]) {
                errors.push(error);
            }
        }
        self.files.clear(); // Release Windows delete-pending handles before removing the directory.
        // remove_dir deliberately leaves external files and nonempty folders.
        match self.check_directory().and_then(|_| {
            fs::remove_dir(&self.destination).map_err(|e| {
                format!(
                    "retain export directory {}: {e}",
                    self.destination.display()
                )
            })
        }) {
            Ok(()) => self.directory_owned = false,
            Err(error) => errors.push(error),
        }
        if errors.is_empty() {
            self.files.clear();
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        if !self.finished && self.directory_owned {
            let _ = self.cleanup();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "wormwood-export-wave-{}-{time}-{}",
                crate::platform_runtime::process_id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn destination(&self) -> PathBuf {
            self.0.join("export")
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn names() -> [String; 4] {
        ["L", "S", "FF", "R"].map(str::to_owned)
    }
    fn u16_at(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
    }
    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    // Walk RIFF chunks, independently of the writer's fixed byte offsets.
    fn decode(path: &Path, rate: u32, count: u32) -> Vec<f32> {
        let bytes = fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u32_at(&bytes, 4) as usize, bytes.len() - 8);
        let mut at = 12;
        let mut format = false;
        let mut fact = false;
        let mut samples = None;
        while at < bytes.len() {
            let size = u32_at(&bytes, at + 4) as usize;
            let data = &bytes[at + 8..at + 8 + size];
            match &bytes[at..at + 4] {
                b"fmt " => {
                    assert_eq!(size, 18);
                    assert_eq!(u16_at(data, 0), 3);
                    assert_eq!(u16_at(data, 2), 1);
                    assert_eq!(u32_at(data, 4), rate);
                    assert_eq!(u32_at(data, 8), rate * 4);
                    assert_eq!(u16_at(data, 12), 4);
                    assert_eq!(u16_at(data, 14), 32);
                    assert_eq!(u16_at(data, 16), 0);
                    format = true;
                }
                b"fact" => {
                    assert_eq!(size, 4);
                    assert_eq!(u32_at(data, 0), count);
                    fact = true;
                }
                b"data" => {
                    assert_eq!(size, count as usize * 4);
                    samples = Some(
                        data.chunks_exact(4)
                            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                            .collect(),
                    );
                }
                other => panic!("unexpected chunk {other:?}"),
            }
            at += 8 + size + size % 2;
        }
        assert_eq!(at, bytes.len());
        assert!(format && fact);
        samples.unwrap()
    }

    #[test]
    fn streaming_wavs_preserve_bus_order_sample_bits_and_headroom() {
        let root = Root::new();
        let destination = root.destination();
        let frames = [
            [1., 0., 0., 0.],
            [0., -2., 0., 0.],
            [0., 0., 3., 0.],
            [0., 0., 0., -4.],
            [-0., f32::MAX, f32::MIN_POSITIVE, -f32::MAX],
        ];
        let mut bundle =
            Bundle::create(&destination, &names(), 48000, frames.len() as u64).unwrap();
        bundle.write(&frames[..2]).unwrap();
        bundle.write(&frames[2..]).unwrap();
        assert!(!destination.join("L.wav").exists());
        let paths = bundle.finish().unwrap();
        bundle.abort().unwrap(); // Successful output survives abort and Drop.
        drop(bundle);
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 4);
        for bus in 0..4 {
            assert_eq!(
                paths[bus],
                destination.join(format!("{}.wav", names()[bus]))
            );
            let samples = decode(&paths[bus], 48000, 5);
            assert_eq!(
                samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                frames
                    .iter()
                    .map(|frame| frame[bus].to_bits())
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn invalid_names_rates_ranges_and_missing_parent_create_nothing() {
        let root = Root::new();
        let destination = root.destination();
        for invalid in [
            "",
            ".",
            "..",
            "../escape",
            "a/b",
            "a\\b",
            "a:b",
            "a\0b",
            " a",
            "a.",
        ] {
            let mut stems = names();
            stems[1] = invalid.into();
            assert!(
                Bundle::create(&destination, &stems, 48000, 1).is_err(),
                "{invalid:?}"
            );
            assert!(!destination.exists());
        }
        let mut duplicate = names();
        duplicate[1] = "l".into();
        assert!(Bundle::create(&destination, &duplicate, 48000, 1).is_err());
        for rate in [0, 7999, 192001, u32::MAX] {
            assert!(Bundle::create(&destination, &names(), rate, 1).is_err());
        }
        let max = (u32::MAX as u64 - (HEADER_BYTES - 8)) / 4;
        assert!(header_for(48000, max, 1, 32).is_ok());
        for frames in [0, max + 1, u64::MAX] {
            assert!(Bundle::create(&destination, &names(), 48000, frames).is_err());
            assert!(!destination.exists());
        }
        assert!(Bundle::create(&root.0.join("missing/export"), &names(), 48000, 1).is_err());
        assert!(!root.0.join("missing").exists());
    }

    #[test]
    fn existing_destination_is_never_adopted_or_modified() {
        let root = Root::new();
        let destination = root.destination();
        fs::create_dir(&destination).unwrap();
        let sentinel = destination.join("L.wav");
        fs::write(&sentinel, b"original").unwrap();
        assert!(Bundle::create(&destination, &names(), 48000, 1).is_err());
        assert_eq!(fs::read(sentinel).unwrap(), b"original");
        let file = root.0.join("file");
        fs::write(&file, b"keep").unwrap();
        assert!(Bundle::create(&file, &names(), 48000, 1).is_err());
        assert_eq!(fs::read(file).unwrap(), b"keep");
    }

    #[test]
    fn abort_drop_and_invalid_audio_remove_unfinished_owned_outputs() {
        let root = Root::new();
        let destination = root.destination();
        let mut bundle = Bundle::create(&destination, &names(), 8000, 2).unwrap();
        bundle.write(&[[0.; 4]]).unwrap();
        bundle.abort().unwrap();
        bundle.abort().unwrap();
        assert!(!destination.exists());
        assert!(bundle.write(&[[0.; 4]]).is_err());
        drop(bundle);
        {
            let mut unfinished = Bundle::create(&destination, &names(), 8000, 2).unwrap();
            unfinished.write(&[[0.; 4]]).unwrap();
        }
        assert!(!destination.exists());
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bundle = Bundle::create(&destination, &names(), 8000, 1).unwrap();
            assert!(bundle.write(&[[0., 0., bad, 0.]]).is_err());
            assert!(!destination.exists());
        }
    }

    #[test]
    fn frame_count_and_block_limit_failures_clean_up() {
        let root = Root::new();
        let destination = root.destination();
        let mut short = Bundle::create(&destination, &names(), 48000, 2).unwrap();
        short.write(&[[0.; 4]]).unwrap();
        assert!(short.finish().is_err());
        assert!(!destination.exists());
        let mut long = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        assert!(long.write(&[[0.; 4]; 2]).is_err());
        assert!(!destination.exists());
        let mut block = Bundle::create(&destination, &names(), 48000, 4097).unwrap();
        assert!(block.write(&vec![[0.; 4]; 4097]).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn write_errors_and_truncated_staging_data_never_publish() {
        let root = Root::new();
        let destination = root.destination();
        let mut bundle = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        // An actual read-only descriptor makes write_all fail after earlier buses
        // have received data, without depending on disk capacity or user IDs.
        bundle.files[2] = Some(File::open(&bundle.partial[2]).unwrap());
        assert!(
            bundle
                .write(&[[1.; 4]])
                .unwrap_err()
                .contains("write export bus 2")
        );
        assert!(!destination.exists());
        let mut truncated = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        truncated.write(&[[1.; 4]]).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&truncated.partial[1])
            .unwrap()
            .set_len(HEADER_BYTES)
            .unwrap();
        assert!(truncated.finish().unwrap_err().contains("length changed"));
        assert!(!destination.exists());
    }

    #[test]
    fn publication_conflict_preserves_external_file_and_removes_own_links() {
        let root = Root::new();
        let destination = root.destination();
        let mut bundle = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        bundle.write(&[[1., 2., 3., 4.]]).unwrap();
        let conflict = destination.join("FF.wav");
        fs::write(&conflict, b"external").unwrap();
        let error = bundle.finish().unwrap_err();
        assert!(error.contains("without replacing"));
        assert!(error.contains("cleanup incomplete"));
        drop(bundle);
        assert_eq!(fs::read(&conflict).unwrap(), b"external");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }

    #[test]
    fn replaced_staging_file_is_not_deleted_as_owned() {
        let root = Root::new();
        let destination = root.destination();
        let mut bundle = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        bundle.write(&[[0.; 4]]).unwrap();
        let replaced = destination.join(".S.wav.partial");
        fs::remove_file(&replaced).unwrap();
        fs::write(&replaced, b"external replacement").unwrap();
        let error = bundle.finish().unwrap_err();
        assert!(error.contains("identity changed"));
        drop(bundle);
        assert_eq!(fs::read(&replaced).unwrap(), b"external replacement");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }

    #[test]
    fn replaced_directory_is_preserved_and_cleanup_is_reported() {
        let root = Root::new();
        let destination = root.destination();
        let mut bundle = Bundle::create(&destination, &names(), 48000, 1).unwrap();
        let moved = root.0.join("moved");
        fs::rename(&destination, &moved).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("external"), b"keep").unwrap();
        assert!(
            bundle
                .abort()
                .unwrap_err()
                .contains("directory identity changed")
        );
        drop(bundle);
        assert_eq!(fs::read(destination.join("external")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(moved).unwrap().count(), 4);
    }
}

#[cfg(test)]
mod pcm_tests {
    use super::*;
    #[test]
    fn export_integer_wav_padding_saturation_and_dither_continuity() {
        let mut rng = 987654321;
        assert_eq!(&encode(-2., 24, false, &mut rng)[..3], &[0, 0, 128]);
        assert_eq!(&encode(1., 24, false, &mut rng)[..3], &[255, 255, 127]);
        assert_eq!(&encode(1.3, 16, false, &mut rng)[..2], &[255, 127]);
        assert_eq!(encode(-2., 32, true, &mut rng), (-2f32).to_le_bytes());
        if !SUPPORTED {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "mirror-pcm-test-{}-{}",
            crate::platform_runtime::process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let names = ["L", "S", "FF", "R"].map(str::to_owned);
        std::fs::create_dir(&root).unwrap();
        let mut first = vec![];
        for (index, blocks) in [vec![1001], vec![700, 301]].iter().enumerate() {
            let mut writer = Bundle::create_mode(
                &root.join(index.to_string()),
                &names,
                44100,
                1001,
                false,
                24,
                true,
            )
            .unwrap();
            for &n in blocks {
                writer.write(&vec![[0.; 4]; n]).unwrap();
            }
            let files = writer.finish().unwrap();
            let bytes = std::fs::read(&files[0]).unwrap();
            assert_ne!(bytes, std::fs::read(&files[1]).unwrap());
            assert_eq!(bytes.len(), 44 + 3003 + 1);
            assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 3040);
            assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 3003);
            assert_eq!(&bytes[20..24], &[1, 0, 1, 0]);
            assert_eq!(&bytes[32..36], &[3, 0, 24, 0]);
            assert_eq!(*bytes.last().unwrap(), 0);
            assert!(
                bytes[44..]
                    .chunks_exact(3)
                    .all(|x| matches!(x, [255, 255, 255] | [0, 0, 0] | [1, 0, 0]))
            );
            if index == 0 {
                first = bytes;
            } else {
                assert_eq!(first, bytes);
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
