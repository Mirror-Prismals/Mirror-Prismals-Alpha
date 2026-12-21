//! Device configuration is saved and applied outside audio callbacks.
use crate::platform_profile::CURRENT;
use serde_json::{Value, json};
fn privacy_links() -> bool {
    crate::native_services::privacy_links_available()
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub output: Option<String>,
    pub input: Option<String>,
    pub sample_rate: u32,
    pub buffer_frames: u32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            output: None,
            input: None,
            sample_rate: 48000,
            buffer_frames: 256,
        }
    }
}
fn path() -> Option<std::path::PathBuf> {
    super::settings::preferences_path().map(|p| p.with_file_name("audio-settings.json"))
}
impl Config {
    pub fn load() -> Self {
        if path().is_some_and(|p| !p.exists()) {
            return Self {
                output: std::env::var("WORMWOOD_JACK_DEFAULT_OUTPUT").ok(),
                ..Self::default()
            };
        }
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .filter(|c| {
                [44100, 48000, 96000].contains(&c.sample_rate)
                    && [128, 256, 512, 1024].contains(&c.buffer_frames)
            })
            .unwrap_or_default()
    }
    fn save(&self) -> Result<(), String> {
        let p = path().ok_or("Audio settings location unavailable")?;
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let temp = p.with_extension("json.tmp");
        std::fs::write(
            &temp,
            serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(temp, p).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod privacy_tests {
    use super::*;
    #[test]
    fn privacy_controls_are_platform_appropriate_and_do_not_overlap_audio_controls() {
        let ui = Ui::default();
        let buttons = ui.buttons();
        let privacy: Vec<_> = buttons.iter().filter(|(_, _, id)| *id >= 8).collect();
        if privacy_links() {
            assert_eq!(privacy.len(), 3);
            for (rect, _, _) in privacy {
                assert!(rect[1] >= 458. && rect[1] + rect[3] <= 526.);
            }
        } else {
            assert!(privacy.is_empty());
        }
    }
}
#[derive(Default)]
pub(crate) struct Ui {
    pub open: bool,
    config: Config,
    devices: Vec<Value>,
    pub status: Value,
    pub error: Option<String>,
    pub runtime_error: Option<String>,
    pub restart: bool,
    pub test_sound: bool,
}
impl Ui {
    pub fn show(&mut self) {
        self.open = true;
        self.config = Config::load();
        self.refresh();
    }
    fn refresh(&mut self) {
        match crate::native_services::audio_devices() {
            Ok(devices) => {
                self.devices = devices;
                self.error = None;
            }
            Err(e) => {
                self.devices.clear();
                self.error = Some(e);
            }
        }
    }
    pub fn action(&mut self, id: usize) {
        match id {
            0 | 1 => {
                let input = id == 1;
                let mut choices = if input && !CURRENT.devices().default_input() {
                    vec![]
                } else {
                    vec![None]
                };
                if input {
                    choices.push(Some(String::new()));
                }
                choices.extend(
                    self.devices
                        .iter()
                        .filter(|d| {
                            d[if input { "inputs" } else { "outputs" }]
                                .as_u64()
                                .unwrap_or(0)
                                > 0
                        })
                        .filter_map(|d| d["uid"].as_str().map(|s| Some(s.to_owned()))),
                );
                let value = if input {
                    &mut self.config.input
                } else {
                    &mut self.config.output
                };
                let n = choices.iter().position(|v| v == value).unwrap_or(0);
                *value = choices[(n + 1) % choices.len()].clone();
            }
            2 => {
                let v = [44100, 48000, 96000];
                self.config.sample_rate = v[(v
                    .iter()
                    .position(|r| *r == self.config.sample_rate)
                    .unwrap_or(0)
                    + 1)
                    % v.len()];
            }
            3 => {
                let v = [128, 256, 512, 1024];
                self.config.buffer_frames = v[(v
                    .iter()
                    .position(|r| *r == self.config.buffer_frames)
                    .unwrap_or(0)
                    + 1)
                    % v.len()];
            }
            4 => self.refresh(),
            5 => {
                if self.status["transport"]["recording"] == true {
                    self.error = Some("Stop recording before changing audio devices".into());
                } else {
                    if let Err(error) = crate::native_services::validate_devices(
                        self.config.input.as_deref(),
                        self.config.output.as_deref(),
                    ) {
                        self.error = Some(error);
                        return;
                    }
                    match self.config.save() {
                        Ok(()) => {
                            self.restart = true;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            6 => self.config = Config::default(),
            7 => self.test_sound = true,
            8..=10 => {
                if let Err(e) = crate::native_services::open_privacy_settings(id - 8) {
                    self.error = Some(e)
                }
            }
            _ => {}
        }
    }
    fn name(&self, v: &Option<String>) -> String {
        match v {
            None => "System default".into(),
            Some(s) if s.is_empty() => "Off (playback only)".into(),
            Some(s) => self
                .devices
                .iter()
                .find(|d| d["uid"] == *s)
                .and_then(|d| d["name"].as_str())
                .unwrap_or(s)
                .into(),
        }
    }
    pub fn buttons(&self) -> Vec<([f64; 4], String, usize)> {
        let mut buttons = vec![
            (
                [254., 152., 820., 44.],
                format!("Output: {}", self.name(&self.config.output)),
                0,
            ),
            (
                [254., 220., 820., 44.],
                format!(
                    "Input: {}",
                    if self.config.input.is_none() && !CURRENT.devices().default_input() {
                        "Off (select to enable)".into()
                    } else {
                        self.name(&self.config.input)
                    }
                ),
                1,
            ),
            (
                [254., 288., 400., 44.],
                format!("Sample rate: {} Hz", self.config.sample_rate),
                2,
            ),
            (
                [674., 288., 400., 44.],
                format!("Buffer: {} frames", self.config.buffer_frames),
                3,
            ),
            ([254., 360., 240., 40.], "Refresh devices".into(), 4),
            ([514., 360., 290., 40.], "Apply devices & return".into(), 5),
            ([254., 418., 240., 40.], "Use system defaults".into(), 6),
            ([514., 418., 290., 40.], "Play test sound".into(), 7),
        ];
        if privacy_links() {
            buttons.extend([
                ([254., 478., 260., 36.], "Microphone privacy…".into(), 8),
                (
                    [534., 478., 260., 36.],
                    "Files & folders privacy…".into(),
                    9,
                ),
                ([814., 478., 260., 36.], "Photos privacy…".into(), 10),
            ]);
        }
        buttons
    }
    pub fn labels(&self) -> Vec<([f64; 4], String)> {
        let active = self.status["active"] == true;
        vec![
            (
                [254., 112., 820., 30.],
                if active {
                    format!(
                        "Audio active · {} Hz",
                        self.status["transport"]["sample_rate"]
                    )
                } else {
                    "No active audio device".into()
                },
            ),
            (
                [254., if privacy_links() { 526. } else { 478. }, 820., 28.],
                "Click a device, rate or buffer to cycle the available choices.".into(),
            ),
            (
                [254., if privacy_links() { 554. } else { 510. }, 820., 28.],
                "Output works without microphone access. Input Off disables capture.".into(),
            ),
            (
                [254., if privacy_links() { 584. } else { 552. }, 820., 42.],
                self.error
                    .clone()
                    .or_else(|| self.runtime_error.clone())
                    .unwrap_or_else(|| {
                        if privacy_links() {
                            "Privacy buttons open macOS settings to review or change access.".into()
                        } else {
                            "Apply restarts only audio; your project stays open.".into()
                        }
                    }),
            ),
        ]
    }
}
