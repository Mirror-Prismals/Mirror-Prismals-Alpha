use super::{ServiceAction, Services};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};

static CLOUD: AtomicU32 = AtomicU32::new(1);
static LEVELS: [AtomicU32; 7] = [const { AtomicU32::new(1f32.to_bits()) }; 7];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Preferences {
    pub mode: usize,
    clouds: usize,
    pub native: bool,
    levels: [f64; 7],
    wet: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            // Match the Mac first run. An explicitly saved windowed choice wins.
            mode: 1,
            clouds: 1,
            native: false,
            levels: [1.; 7],
            wet: true,
        }
    }
}
fn path() -> Result<std::path::PathBuf, String> {
    crate::workstation::settings::preferences_path()
        .map(|p| p.with_file_name("game-settings.json"))
        .ok_or("Game settings location unavailable".into())
}
impl Preferences {
    pub fn load() -> Result<Self, String> {
        let bytes = match std::fs::read(path()?) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        let p: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if p.mode > 2
            || !matches!(p.clouds, 1 | 2 | 4)
            || p.levels.iter().any(|x| !(0. ..=1.).contains(x))
        {
            return Err("Invalid game preferences".into());
        }
        Ok(p)
    }
    pub fn services(&self) -> Services {
        Services {
            game_world: true,
            graphics: true,
            live_resolution: true,
            sound: true,
            display_mode: self.mode,
            cloud_scale: self.clouds,
            native_pixels: self.native,
            active_native_pixels: self.native,
            sound_levels: self.levels,
            reflection_wet: self.wet,
            ..Default::default()
        }
    }
    pub fn changed(&self, c: ServiceAction) -> Result<Self, String> {
        let mut next = self.clone();
        match c.id {
            20 => next.mode = (self.mode + 1) % 3,
            21 => {
                next.clouds = match self.clouds {
                    1 => 2,
                    2 => 4,
                    _ => 1,
                }
            }
            22 => next.native = !self.native,
            30..=36 if c.fraction.is_finite() => {
                next.levels[(c.id - 30) as usize] = c.fraction.clamp(0., 1.)
            }
            37 => next.wet = !self.wet,
            38 => next.levels = [1.; 7],
            _ => return Err("Unsupported pause action".into()),
        }
        Ok(next)
    }
    pub fn save(&self) -> Result<(), String> {
        let p = path()?;
        std::fs::create_dir_all(p.parent().ok_or("Missing settings directory")?)
            .map_err(|e| e.to_string())?;
        let temp = p.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(
            &temp,
            serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(&temp, &p).map_err(|e| e.to_string())
    }
    pub fn apply(&self) {
        CLOUD.store(self.clouds as u32, Ordering::Relaxed);
        for (dst, v) in LEVELS.iter().zip(self.levels) {
            dst.store((v as f32).to_bits(), Ordering::Relaxed);
        }
        let _ = crate::audio::reflection_control::set_gain(if self.wet { 1. } else { 0. });
    }
}
pub(crate) fn clouds() -> u32 {
    CLOUD.load(Ordering::Relaxed)
}
pub(crate) fn gain(channel: usize) -> f32 {
    let slot = match channel {
        2 => 1,
        12..=15 => 2,
        10 => 3,
        8 => 4,
        9 => 5,
        11 => 6,
        _ => return 1.,
    };
    let level = |i: usize| f32::from_bits(LEVELS[i].load(Ordering::Relaxed));
    level(0) * level(slot)
}
#[test]
fn settings_roundtrip() {
    let mut p = Preferences::default();
    assert_eq!(p.mode, 1);
    for id in [20, 21, 22, 30, 36, 37] {
        p = p.changed(ServiceAction { id, fraction: 0.25 }).unwrap();
    }
    assert_eq!(
        p,
        serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap()
    );
    assert_eq!((p.mode, p.clouds, p.native, p.wet), (2, 2, true, false));
    assert_eq!(p.services().sound_levels[6], 0.25);
    assert_eq!(
        p.changed(ServiceAction {
            id: 38,
            fraction: 0.
        })
        .unwrap()
        .levels,
        [1.; 7]
    );
}
