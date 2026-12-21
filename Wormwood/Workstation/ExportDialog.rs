//! The same export transaction drives desktop and portable presentation.
//! Where a floating settings window is unavailable, the workstation provides
//! one modal panel and writes each render to a fresh folder under USER.
use super::piano_roll::Input;
pub(crate) use crate::native_services::export_dialog::{HAS_WINDOW, close, open, poll, update};
use serde_json::{Value, json};
use std::path::PathBuf;

const MODES: [&str; 3] = ["stereo", "stems", "lanes"];
const DEPTHS: [u16; 3] = [32, 24, 16];
const LABELS: [&str; 14] = [
    "Stereo mix",
    "L/S/FF/R",
    "Lane stems",
    "32-bit float",
    "24-bit PCM",
    "16-bit PCM",
    "TPDF dither",
    "Close",
    "Export",
    "Start",
    "End",
    "Sample rate",
    "Reset range",
    "Tail +1 s",
];

pub(crate) struct Panel {
    defaults: Value,
    original: Value,
    drag: Option<(usize, f64, f64)>,
    root: PathBuf,
    mode: usize,
    depth: usize,
    dither: bool,
    held: bool,
    pending: Value,
    progress: Option<f64>,
    status: String,
    location: String,
}

impl Panel {
    pub fn new(defaults: Value, root: PathBuf) -> Self {
        let location = root.to_string_lossy().into_owned();
        Self {
            original: defaults.clone(),
            defaults,
            drag: None,
            root,
            mode: 0,
            depth: 0,
            dither: false,
            held: false,
            pending: Value::Null,
            progress: None,
            status: String::new(),
            location,
        }
    }
    fn request(&self) -> Result<Value, String> {
        if !crate::platform_runtime::export_identity::SUPPORTED {
            return Err("This host cannot publish WAV files to a local folder".into());
        }
        std::fs::create_dir_all(&self.root)
            .map_err(|e| format!("Could not open export folder: {e}"))?;
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis();
        Ok(
            json!({"action":"start","start_seconds":self.defaults["start_seconds"],"end_seconds":self.defaults["end_seconds"],
            "sample_rate":self.defaults["sample_rate"],"mode":MODES[self.mode],"bit_depth":DEPTHS[self.depth],"dither":self.dither,
            "destination":root.join(format!("Mirror {} {stamp}",MODES[self.mode]))}),
        )
    }
    pub fn poll(&mut self) -> Value {
        self.pending.take()
    }
    pub fn update(&mut self, report: &Value) {
        self.progress =
            (report["phase"] == "rendering").then(|| report["progress"].as_f64().unwrap_or(0.));
        self.status = match report["phase"].as_str() {
            Some("completed") => format!(
                "Saved {} WAV file(s)",
                report["files"].as_array().map_or(0, Vec::len)
            ),
            Some("cancelled") => "Export cancelled".into(),
            Some("failed") => report["error"].as_str().unwrap_or("Export failed").into(),
            _ => format!("Rendering   {:.0}%", self.progress.unwrap_or(0.) * 100.),
        };
        if let Some(path) = report["destination"].as_str() {
            self.location = path.to_owned();
        }
    }
    fn bounds([w, h]: [f64; 2]) -> [f64; 4] {
        let width = (w - 24.).clamp(1., 564.);
        let height = (h - 24.).clamp(1., 448.);
        [(w - width) * 0.5, (h - height) * 0.5, width, height]
    }
    fn control(view: [f64; 2], i: usize) -> [f64; 4] {
        let [x, y, w, h] = Self::bounds(view);
        let cell = w / 3.;
        let row = [0.115, 0.232, 0.349, 0.863, 0.466][match i {
            0..=2 => 0,
            3..=5 => 1,
            6 | 12 | 13 => 2,
            9..=11 => 4,
            _ => 3,
        }];
        let col = match i {
            7 | 12 => 1,
            8 | 13 => 2,
            _ => i % 3,
        };
        [
            x + cell * col as f64 + 6.,
            y + h * row,
            (cell - 12.).max(0.),
            h * 0.094,
        ]
    }
    fn enabled(&self, i: usize) -> bool {
        i == 7 || (self.progress.is_none() && (i != 6 || self.depth != 0))
    }
    pub fn input(&mut self, input: &Input, view: [f64; 2]) {
        let pressed = input.left && !self.held;
        self.held = input.left;
        if !input.left || input.escape || self.progress.is_some() {
            self.drag = None;
        }
        if let (Some((i, x, start)), Some([px, _])) = (self.drag, input.pointer) {
            let step = if input.shift {
                0.001
            } else if input.alt {
                1.
            } else {
                0.05
            };
            self.set_time(i, start + (px - x) * step);
            return;
        }
        let index = if input.escape {
            Some(7)
        } else if pressed {
            input.pointer.and_then(|[px, py]| {
                (0..LABELS.len()).find(|&i| {
                    let [x, y, w, h] = Self::control(view, i);
                    px >= x && px < x + w && py >= y && py < y + h
                })
            })
        } else {
            None
        };
        let Some(i) = index.filter(|&i| self.enabled(i)) else {
            return;
        };
        match i {
            0..=2 => self.mode = i,
            3..=5 => {
                self.depth = i - 3;
                if self.depth == 0 {
                    self.dither = false;
                }
            }
            6 => self.dither = !self.dither,
            7 => self.pending = json!({"action":if self.progress.is_some(){"cancel"}else{"close"}}),
            9 | 10 => {
                let x = input.pointer.unwrap()[0];
                let key = if i == 9 {
                    "start_seconds"
                } else {
                    "end_seconds"
                };
                self.drag = Some((i, x, self.defaults[key].as_f64().unwrap_or(0.)));
            }
            11 => {
                let current = self.defaults["sample_rate"].as_u64().unwrap_or(48000);
                let mut rates = vec![44100, 48000, 96000, 192000];
                if let Some(original) = self.original["sample_rate"]
                    .as_u64()
                    .filter(|n| !rates.contains(n))
                {
                    rates.push(original);
                }
                let next = rates
                    .iter()
                    .position(|n| *n == current)
                    .map_or(0, |n| (n + 1) % rates.len());
                self.defaults["sample_rate"] = json!(rates[next]);
            }
            12 => {
                for key in ["start_seconds", "end_seconds"] {
                    self.defaults[key] = self.original[key].clone();
                }
            }
            13 => self.set_time(10, self.defaults["end_seconds"].as_f64().unwrap_or(0.) + 1.),
            _ => match self.request() {
                Ok(request) => self.pending = request,
                Err(e) => self.status = e,
            },
        }
    }
    fn set_time(&mut self, i: usize, time: f64) {
        let end = self.defaults["end_seconds"].as_f64().unwrap_or(0.);
        let start = self.defaults["start_seconds"].as_f64().unwrap_or(0.);
        if i == 9 {
            self.defaults["start_seconds"] = json!(time.clamp(0., (end - 0.001).max(0.)));
        } else {
            self.defaults["end_seconds"] = json!(time.clamp((start + 0.001).min(86400.), 86400.));
        }
    }
    pub fn surface(&self, view: [f64; 2]) -> Value {
        let [x, y, w, h] = Self::bounds(view);
        let mut faces = vec![
            json!({"rect":[0.,0.,view[0],view[1]],"color":[0,0,0],"alpha":0.52,"radius":0.}),
            json!({"rect":[x,y,w,h],"color":[20,22,29],"alpha":1.,"radius":8.}),
        ];
        let size = (w / 34.).min(h / 22.).clamp(1., 14.);
        let mut labels = Vec::new();
        let mut accessibility = Vec::new();
        let zero = self.defaults["timeline_zero_seconds"].as_f64().unwrap_or(0.);
        let fields = [
            format!(
                "Start  {:.3} s",
                self.defaults["start_seconds"].as_f64().unwrap_or(0.) - zero
            ),
            format!(
                "End  {:.3} s",
                self.defaults["end_seconds"].as_f64().unwrap_or(0.) - zero
            ),
            format!("{} Hz", self.defaults["sample_rate"]),
        ];
        for (i, &name) in LABELS.iter().enumerate() {
            let name = if (9..=11).contains(&i) {
                fields[i - 9].as_str()
            } else {
                name
            };
            let name = if i == 7 && self.progress.is_some() {
                "Cancel"
            } else {
                name
            };
            let rect = Self::control(view, i);
            let active = i == self.mode || i == 3 + self.depth || (i == 6 && self.dither) || i == 8;
            let enabled = self.enabled(i);
            let color = if enabled && active {
                [47, 95, 130]
            } else {
                [43, 48, 61]
            };
            faces.push(json!({"rect":rect,"color":color,"alpha":1.,"radius":4.}));
            labels.push(json!({"rect":rect,"text":name,"size":size,"center":true,"color":if enabled {[245,248,255]}else{[140,147,155]}}));
            if enabled {
                accessibility.push(super::localization::button(
                    format!("export-{i}"),
                    name.to_string(),
                    rect,
                ));
            }
        }
        let summary = format!(
            "Export audio     {:.3} s",
            self.defaults["end_seconds"].as_f64().unwrap_or(0.)
                - self.defaults["start_seconds"].as_f64().unwrap_or(0.)
        );
        let tip = match self.mode {
            0 => "Includes Mix Bus processing",
            1 => "Four mono files before the stereo fold",
            _ => "One stereo file per audio or MIDI lane after its fader",
        };
        let status = if self.status.is_empty() {
            tip
        } else {
            &self.status
        };
        let path = self
            .location
            .strip_prefix(r"\\?\")
            .unwrap_or(&self.location);
        let tail = path
            .chars()
            .skip(path.chars().count().saturating_sub(70))
            .collect::<String>();
        for (row, text) in [
            (0.012, summary.as_str()),
            (
                0.561,
                "Drag Start or End. Shift for milliseconds, Alt for seconds.",
            ),
            (0.651, status),
            (0.741, &tail),
        ] {
            let limit = if row == 0.045 { 48 } else { 80 };
            let t = super::plugin_surface::label_text(text, limit);
            let font = size.min((w - 24.).max(1.) / (t.chars().count().max(1) as f64 * 0.57));
            labels.push(json!({"rect":[x+8.,y+row*h,(w-16.).max(0.),0.09*h],"text":t,"size":font,"center":true,"color":[225,233,244]}));
        }
        json!({"clip":[0.,0.,view[0],view[1]],"labels":labels,"browser_faces":faces,"accessibility":accessibility})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn before_zero_export_displays_ruler_time_but_preserves_render_frames() {
        let p=Panel::new(json!({"start_seconds":2.75,"end_seconds":6.,"timeline_zero_seconds":5.,"sample_rate":48000}),PathBuf::new());
        let view=p.surface([1280.,720.]);
        let labels=view["labels"].as_array().unwrap();
        assert!(labels.iter().any(|l|l["text"]=="Start  -2.250 s"));
        assert!(labels.iter().any(|l|l["text"]=="End  1.000 s"));
        assert_eq!(p.defaults["start_seconds"],2.75);
    }
    #[test]
    fn portable_export_can_choose_render_range_rate_and_tail() {
        let mut p = Panel::new(
            json!({"start_seconds":0.,"end_seconds":3.,"sample_rate":44100}),
            PathBuf::new(),
        );
        let view = [1280., 720.];
        for (i, dx) in [(9, 20.), (10, 40.), (11, 0.), (13, 0.)] {
            let [x, y, w, h] = Panel::control(view, i);
            for d in [0., dx] {
                p.input(
                    &Input {
                        left: true,
                        pointer: Some([x + w / 2. + d, y + h / 2.]),
                        ..Default::default()
                    },
                    view,
                );
            }
            p.input(&Input::default(), view);
        }
        assert_eq!(
            p.defaults,
            json!({"start_seconds":1.,"end_seconds":6.,"sample_rate":48000})
        );
        assert!(p.poll().is_null());
    }
    #[test]
    fn export_surface_and_clicks_share_coordinates() {
        let mut panel = Panel::new(
            json!({"sample_rate":44100,"end_seconds":0.1}),
            PathBuf::from("USER/Exports"),
        );
        for view in [[640., 360.], [1440., 900.]] {
            assert!(super::super::plugin_surface::valid(
                &json!({"groups":[panel.surface(view)]})
            ));
            for i in [2, 4, 6, 3, 7] {
                let [x, y, w, h] = Panel::control(view, i);
                panel.input(
                    &Input {
                        left: true,
                        pointer: Some([x + w * 0.5, y + h * 0.5]),
                        ..Default::default()
                    },
                    view,
                );
                panel.input(&Input::default(), view);
                if i == 6 {
                    assert!(panel.dither);
                }
            }
            assert_eq!(panel.mode, 2);
            assert!(!panel.dither);
            assert_eq!(panel.poll()["action"], "close");
        }
    }
}
