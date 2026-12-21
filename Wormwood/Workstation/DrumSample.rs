//! Bounded WAV loading on the control thread. No audio callback filesystem work.
use super::playback::Source;
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
};
pub(super) fn read(path: &Path) -> Result<Source, String> {
    read_limit(path, 8_388_608)
}
// Resident-only PCM budget. Long songs use the disk-backed decoder.
pub(crate) const MAX_TIMELINE_VALUES: usize = 67_108_864;
pub(crate) fn read_timeline(path: &Path) -> Result<Source, String> {
    read_limit(path, usize::MAX)
}
fn read_limit(path: &Path, limit: usize) -> Result<Source, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    decode_reader(file, limit)
}
#[cfg(test)]
fn decode(b: &[u8]) -> Result<Source, String> {
    decode_reader(std::io::Cursor::new(b), 8_388_608)
}
// Seek across metadata (including data-before-fmt files) and decode aligned
// blocks. No temporary whole-file byte buffer for large imports.
fn decode_reader(mut file: impl Read + Seek, limit: usize) -> Result<Source, String> {
    let len = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut header = [0; 12];
    file.rewind()
        .and_then(|_| file.read_exact(&mut header))
        .map_err(|e| e.to_string())?;
    if len > limit as u64 || &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Err("WAV file exceeds the selected loader budget or has an invalid header".into());
    }
    let declared = u32::from_le_bytes(header[4..8].try_into().unwrap());
    let end = if declared == u32::MAX {
        len
    } else {
        8 + declared as u64
    };
    if end > len || end < 12 {
        return Err("truncated WAV".into());
    }
    let (mut format, mut data) = (None, None);
    let mut p = 12u64;
    while p + 8 <= end {
        let mut chunk = [0; 8];
        file.seek(SeekFrom::Start(p))
            .and_then(|_| file.read_exact(&mut chunk))
            .map_err(|e| e.to_string())?;
        let declared = u32::from_le_bytes(chunk[4..].try_into().unwrap());
        let start = p + 8;
        let size = if &chunk[..4] == b"data" && declared == u32::MAX {
            end - start
        } else {
            declared as u64
        };
        if size > end - start {
            return Err("truncated WAV chunk".into());
        }
        match &chunk[..4] {
            b"fmt " => {
                if size < 16 {
                    return Err("short WAV format".into());
                }
                let mut b = [0; 16];
                file.read_exact(&mut b).map_err(|e| e.to_string())?;
                let u16le = |p: usize| u16::from_le_bytes(b[p..p + 2].try_into().unwrap());
                format = Some((
                    u16le(0),
                    u16le(2) as usize,
                    u32::from_le_bytes(b[4..8].try_into().unwrap()),
                    u16le(12) as usize,
                    u16le(14) as usize,
                ));
            }
            b"data" => data = Some((start, size)),
            _ => {}
        }
        p = start + size + size % 2;
    }
    let (encoding, channels, sample_rate, align, bits) = format.ok_or("WAV format missing")?;
    let (start, size) = data.ok_or("WAV data missing")?;
    if !(1..=2).contains(&channels)
        || !(8000..=192000).contains(&sample_rate)
        || !matches!((encoding, bits), (1, 8 | 16 | 24 | 32) | (3, 32))
        || align != channels * (bits / 8)
        || size == 0
        || size % align as u64 != 0
        || size / align as u64 > 86400 * sample_rate as u64
    {
        return Err(
            "WAV needs mono/stereo PCM8/16/24/32 or float32 at 8–192 kHz within one day".into(),
        );
    }
    file.seek(SeekFrom::Start(start))
        .map_err(|e| e.to_string())?;
    let mut samples = super::pcm::Decoder::default();
    let mut block = vec![0u8; 8192 * align];
    let mut remaining = size;
    while remaining > 0 {
        let n = remaining.min(block.len() as u64) as usize;
        file.read_exact(&mut block[..n])
            .map_err(|e| e.to_string())?;
        remaining -= n as u64;
        for v in block[..n].chunks_exact(bits / 8) {
            let x = match (encoding, bits) {
                (1, 8) => (v[0] as f32 - 128.) / 128.,
                (1, 16) => i16::from_le_bytes(v.try_into().unwrap()) as f32 / 32768.,
                (1, 24) => {
                    ((v[0] as i32 | ((v[1] as i32) << 8) | ((v[2] as i32) << 16)) << 8 >> 8) as f32
                        / 8388608.
                }
                (1, 32) => i32::from_le_bytes(v.try_into().unwrap()) as f32 / 2147483648.,
                _ => f32::from_le_bytes(v.try_into().unwrap()),
            };
            if x.is_finite() && x.abs() <= 64. {
                samples.push(x)?;
            } else {
                return Err("non-finite/out-of-range WAV sample".into());
            }
        }
    }
    Ok(Source {
        sample_rate,
        channels,
        samples: samples.finish()?,
    })
}
#[cfg(test)]
mod drum_rack_sample_tests {
    use super::*;
    fn wav(format: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(format.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(8000u32.to_le_bytes());
        b.extend((8000u32 * (bits as u32 / 8)).to_le_bytes());
        b.extend((bits / 8).to_le_bytes());
        b.extend(bits.to_le_bytes());
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }
    #[test]
    fn signed_pcm24_extremes_decode_without_sign_errors() {
        let b = wav(1, 24, &[0, 0, 128, 255, 255, 127]);
        let s = decode(&b).unwrap();
        assert_eq!(s.samples[0], -1.);
        assert!(s.samples[1] > 0.999);
    }
    #[test]
    fn rejects_truncated_chunks_and_nonfinite_float() {
        let mut b = wav(1, 16, &[0, 1]);
        b.pop();
        assert!(decode(&b).is_err());
        assert!(decode(&wav(3, 32, &f32::NAN.to_le_bytes())).is_err());
    }
}
