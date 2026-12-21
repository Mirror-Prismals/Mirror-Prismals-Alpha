//! A recording has two independent owners. Playback maps an anonymous scratch
//! file so deleting or editing the original in another application cannot
//! invalidate a live mapping. The player's original is a normal float WAV.
//! Nothing here runs on the device callback. Only armed, accepted input is
//! written, never monitoring, count-in, or material outside the punch range.
use std::{
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const HEADER: u64 = 44;
// Whole stereo frames. Continue in a sibling WAV before hitting the RIFF limit.
const PART_VALUES: usize = (u32::MAX as usize - 36) / 8 * 2;

pub(super) fn float_header(rate: u32, channels: u16, count: Option<usize>) -> [u8; 44] {
    // Mirror's streaming WAV reader uses the actual file length for the
    // two sentinel sizes. After a crash no header repair is necessary.
    let mut h = *b"RIFF....WAVEfmt ....................data....";
    let data = count.map(|n| (n * 4) as u32);
    h[4..8].copy_from_slice(&data.map_or(u32::MAX, |n| n + 36).to_le_bytes());
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&3u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 4 * channels as u32).to_le_bytes());
    h[32..34].copy_from_slice(&(channels * 4).to_le_bytes());
    h[34..36].copy_from_slice(&32u16.to_le_bytes());
    h[40..44].copy_from_slice(&data.unwrap_or(u32::MAX).to_le_bytes());
    h
}

pub(super) struct Originals {
    prefix: PathBuf,
    rate: u32,
    channels: u16,
    parts: Vec<File>,
    values: usize,
    buffer: Vec<u8>,
}

impl Originals {
    pub(super) fn new(
        dir: &Path,
        lane: &str,
        frame: u64,
        rate: u32,
        channels: usize,
    ) -> io::Result<Self> {
        if !matches!(channels, 1 | 2) || !(8000..=192000).contains(&rate) {
            return Err(io::Error::other("Unsupported recording format"));
        }
        fs::create_dir_all(dir)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let label: String = lane
            .chars()
            .take(40)
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        static SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let prefix = dir.join(format!("Take {stamp}-{number} {label} at {frame}"));
        Ok(Self {
            prefix,
            rate,
            channels: channels as u16,
            parts: Vec::new(),
            values: 0,
            buffer: Vec::new(),
        })
    }

    fn path(&self, index: usize) -> PathBuf {
        self.prefix.with_extension(format!("{:03}.wav", index + 1))
    }

    pub(super) fn append(&mut self, mut at: usize, mut samples: &[f32]) -> io::Result<()> {
        if at > self.values
            || !at.is_multiple_of(self.channels as usize)
            || !samples.len().is_multiple_of(self.channels as usize)
        {
            return Err(io::Error::other("Discontinuous recording"));
        }
        while !samples.is_empty() {
            let part = at / PART_VALUES;
            let offset = at % PART_VALUES;
            let n = samples.len().min(PART_VALUES - offset);
            if self.parts.len() == part {
                let mut f = File::create_new(self.path(part))?;
                f.write_all(&float_header(self.rate, self.channels, None))?;
                self.parts.push(f);
            }
            let file = &mut self.parts[part];
            if at != self.values {
                // A later lane rejected the block. Replay at the last committed
                // offset, including a retry after a short write.
                let pos = HEADER + offset as u64 * 4;
                file.seek(SeekFrom::Start(pos))?;
                file.set_len(pos)?;
            }
            self.buffer.clear();
            for sample in &samples[..n] {
                self.buffer.extend_from_slice(&sample.to_le_bytes());
            }
            if let Err(error) = file.write_all(&self.buffer) {
                // A disk-full write can stop mid-frame. Keep every previously
                // accepted frame importable and let a retry resume right here.
                let pos = HEADER + offset as u64 * 4;
                let _ = file.set_len(pos);
                let _ = file.seek(SeekFrom::Start(pos));
                self.values = at;
                return Err(error);
            }
            at += n;
            self.values = at;
            samples = &samples[n..];
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, count: usize) -> io::Result<()> {
        if count > self.values || count.div_ceil(PART_VALUES) > self.parts.len() {
            return Err(io::Error::other("Incomplete recording"));
        }
        for i in 0..self.parts.len() {
            let n = count.saturating_sub(i * PART_VALUES).min(PART_VALUES);
            let header = float_header(self.rate, self.channels, Some(n));
            let f = &mut self.parts[i];
            f.set_len(HEADER + n as u64 * 4)?;
            f.rewind()?;
            f.write_all(&header)?;
            f.sync_data()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_file_is_importable_and_retry_replaces_tail() {
        let dir = std::env::temp_dir().join(format!("mirror-wav-{}", std::process::id()));
        let mut w = Originals::new(&dir, "test/../../input", 48000, 48000, 2).unwrap();
        let path = w.path(0);
        assert_eq!(path.parent(), Some(dir.as_path()));
        w.append(0, &[0.1, -0.1, 1.5, -1.5]).unwrap();
        let read = || crate::workstation::drum_sample::read_timeline(&path).unwrap();
        let before = read();
        assert_eq!((before.channels, before.sample_rate), (2, 48000));
        assert_eq!(&before.samples[..], &[0.1, -0.1, 1.5, -1.5]);
        w.append(2, &[0.9, -0.8]).unwrap();
        w.finish(4).unwrap();
        drop(w);
        assert_eq!(&read().samples[..], &[0.1, -0.1, 0.9, -0.8]);
        assert_eq!(fs::metadata(&path).unwrap().len(), 60);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
