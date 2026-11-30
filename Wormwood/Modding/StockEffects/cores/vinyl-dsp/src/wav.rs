use crate::Sample;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
fn u16le(x: &[u8]) -> u16 {
    u16::from_le_bytes(x[..2].try_into().unwrap())
}
fn u32le(x: &[u8]) -> u32 {
    u32::from_le_bytes(x[..4].try_into().unwrap())
}
pub fn load(path: &Path) -> Result<Sample, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut h = [0; 12];
    f.read_exact(&mut h).map_err(|e| e.to_string())?;
    if &h[..4] != b"RIFF" || &h[8..] != b"WAVE" {
        return Err("Choose a RIFF/WAVE audio file".into());
    }
    let (mut format, mut channels, mut bits, mut align, mut rate) = (0, 0, 0, 0, 0);
    let (mut data_pos, mut data_size) = (0, 0);
    for _ in 0..4096 {
        let mut h = [0; 8];
        if f.read_exact(&mut h).is_err() {
            break;
        }
        let size = u32le(&h[4..]);
        let start = f.stream_position().map_err(|e| e.to_string())?;
        if &h[..4] == b"fmt " {
            if size < 16 {
                return Err("Incomplete WAV format".into());
            }
            let mut fmt = [0; 40];
            f.read_exact(&mut fmt[..(size as usize).min(40)])
                .map_err(|e| e.to_string())?;
            format = u16le(&fmt);
            channels = u16le(&fmt[2..]);
            rate = u32le(&fmt[4..]);
            align = u16le(&fmt[12..]);
            bits = u16le(&fmt[14..]);
            if format == 0xfffe && size >= 40 {
                format = u16le(&fmt[24..]);
            }
        }
        if &h[..4] == b"data" {
            data_pos = start;
            data_size = size;
        }
        f.seek(SeekFrom::Start(start + size as u64 + (size & 1) as u64))
            .map_err(|e| e.to_string())?;
        if data_size > 0 && rate > 0 {
            break;
        }
    }
    if data_size == 0 || !(1..=32).contains(&channels) || !(8000..=384000).contains(&rate) {
        return Err("Unsupported or empty WAV".into());
    }
    if (format != 1 && format != 3)
        || (format == 1 && ![8, 16, 24, 32].contains(&bits))
        || (format == 3 && ![32, 64].contains(&bits))
    {
        return Err("Use PCM 8/16/24/32-bit or float 32/64-bit WAV".into());
    }
    let bytes = bits as usize / 8;
    if align as usize != channels as usize * bytes {
        return Err("Invalid WAV block alignment".into());
    }
    let n = data_size as usize / align as usize;
    if n < 2 || n > rate as usize * 600 || n > 32_000_000 || data_size > 256 * 1024 * 1024 {
        return Err("WAV exceeds supported duration/size".into());
    }
    if f.metadata().map_err(|e| e.to_string())?.len() < data_pos + data_size as u64 {
        return Err("Truncated WAV".into());
    }
    let mut raw = vec![0; data_size as usize];
    f.seek(SeekFrom::Start(data_pos))
        .map_err(|e| e.to_string())?;
    f.read_exact(&mut raw).map_err(|e| e.to_string())?;
    let decode = |p: &[u8]| -> f32 {
        let v = if format == 3 {
            if bits == 32 {
                f32::from_le_bytes(p[..4].try_into().unwrap()) as f64
            } else {
                f64::from_le_bytes(p[..8].try_into().unwrap())
            }
        } else {
            match bits {
                8 => (p[0] as i32 - 128) as f64 / 128.,
                16 => i16::from_le_bytes(p[..2].try_into().unwrap()) as f64 / 32768.,
                24 => {
                    ((p[0] as i32 | ((p[1] as i32) << 8) | ((p[2] as i32) << 16)) << 8 >> 8) as f64
                        / 8388608.
                }
                _ => i32::from_le_bytes(p[..4].try_into().unwrap()) as f64 / 2147483648.,
            }
        };
        if v.is_finite() {
            v.clamp(-1., 1.) as f32
        } else {
            0.
        }
    };
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let p = i * align as usize;
        l.push(decode(&raw[p..]));
        r.push(decode(&raw[p + if channels > 1 { bytes } else { 0 }..]));
    }
    Sample::new(rate as f64, l, r, path.to_string_lossy().into())
}
