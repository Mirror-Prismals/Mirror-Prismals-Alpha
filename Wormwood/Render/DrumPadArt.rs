//! Immutable Blender drum-pad states. Interaction selects images; it never lights a pad.
use serde_json::Value;
use std::{io::Read, path::Path};

pub(super) struct Bank {
    images: [[[f32; 4]; 3]; 8],
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| format!("Missing baked drum-pad artwork {}: {e}", path.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > limit {
        return Err("Oversized drum-pad artwork".into());
    }
    Ok(data)
}

impl Bank {
    pub fn load(root: &Path, base: usize) -> Result<(Self, Vec<u8>), String> {
        let dir = root.join("Art/AudioWorkstation/DrumPads");
        let manifest: Value = serde_json::from_slice(&read(&dir.join("manifest.json"), 32768)?)
            .map_err(|e| e.to_string())?;
        if manifest["schema"] != 1 || manifest["width"] != 256 || manifest["height"] != 256
            || manifest["colors"] != 8 || manifest["states"] != 3
        {
            return Err("Invalid drum-pad artwork schema".into());
        }
        let data = read(&dir.join("images.rgba8"), 8 * 1024 * 1024)?;
        if data.is_empty() || data.len() % 4 != 0 {
            return Err("Invalid drum-pad image storage".into());
        }
        let entries = manifest["entries"].as_array().filter(|v| v.len() == 24)
            .ok_or("Drum pads require eight colors and three states")?;
        let mut images = [[[0.; 4]; 3]; 8];
        let mut seen = [[false; 3]; 8];
        for e in entries {
            let n = |key: &str| e[key].as_u64().and_then(|v| usize::try_from(v).ok())
                .ok_or("Invalid drum-pad image entry");
            let (color, state, offset, w, h) = (n("color")?, n("state")?, n("offset")?, n("width")?, n("height")?);
            let address = base.checked_add(offset).ok_or("Drum-pad image address overflow")?;
            if color >= 8 || state >= 3 || w != 256 || h != 256
                || offset.checked_add(w * h).is_none_or(|end| end > data.len() / 4)
                || address > u32::MAX as usize || address as f32 as usize != address
            {
                return Err("Invalid drum-pad image bounds".into());
            }
            if seen[color][state] { return Err("Duplicate drum-pad image state".into()); }
            seen[color][state] = true;
            images[color][state] = [address as f32, w as f32, h as f32, 0.];
        }
        Ok((Self { images }, data))
    }

    pub fn image(&self, color: usize, state: usize) -> [f32; 4] {
        self.images[color.min(7)][state.min(2)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drum_pad_bank_has_distinct_lit_and_pressed_states_and_transparent_corners() {
        let (bank, data) = Bank::load(Path::new(env!("CARGO_MANIFEST_DIR")), 0).unwrap();
        for color in 0..8 {
            assert_ne!(bank.image(color, 1)[0], bank.image(color, 2)[0]);
            for state in 0..3 {
                let image = bank.image(color, state);
                let at = image[0] as usize * 4;
                assert_eq!(data[at + 3], 0, "pad corners must reveal the existing panel");
                assert!(data[at + (128 * 256 + 128) * 4 + 3] > 200);
            }
        }
        let base = 20_000_000usize.next_multiple_of(65536);
        let (relocated, _) = Bank::load(Path::new(env!("CARGO_MANIFEST_DIR")), base).unwrap();
        assert_eq!(relocated.image(7, 2)[0] as usize, base + bank.image(7, 2)[0] as usize);
    }
}
