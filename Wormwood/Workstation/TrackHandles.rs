//! Fixed display-space handle geometry. Shape belongs to the active theme;
//! size retains its existing separately persisted user preference.
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
static SQUARE: AtomicBool = AtomicBool::new(true);
static SMALL: AtomicBool = AtomicBool::new(false);
static SAVED_SMALL: AtomicBool = AtomicBool::new(false);
static LOADED: OnceLock<()> = OnceLock::new();
fn path() -> Option<std::path::PathBuf> {
    super::settings::preferences_path()?
        .parent()
        .map(|p| p.join("track-handles.json"))
}
fn load_size() {
    LOADED.get_or_init(|| {
        let settings = path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or_default();
        let small = settings["small"] == true;
        SMALL.store(small, Ordering::Relaxed);
        SAVED_SMALL.store(small, Ordering::Relaxed);
    });
}
pub(crate) fn square() -> bool {
    SQUARE.load(Ordering::Relaxed)
}
pub(crate) fn theme_square(document: &Value) -> bool {
    // Stock and legacy themes without an explicit shape use fixed squares.
    document["square_handles"].as_bool().unwrap_or(true)
}
pub(crate) fn select_theme(document: &Value) {
    SQUARE.store(theme_square(document), Ordering::Relaxed);
}
pub(crate) fn small() -> bool {
    load_size();
    SMALL.load(Ordering::Relaxed)
}
pub(crate) fn preview_small(value: bool) {
    load_size();
    SMALL.store(value, Ordering::Relaxed);
}
pub(crate) fn restore() {
    load_size();
    SMALL.store(SAVED_SMALL.load(Ordering::Relaxed), Ordering::Relaxed);
}
pub(crate) fn save() -> Result<(), String> {
    let size = small();
    let path = path().ok_or("Settings location unavailable")?;
    std::fs::create_dir_all(path.parent().ok_or("Missing settings directory")?)
        .map_err(|e| e.to_string())?;
    let temp = path.with_extension("tmp");
    std::fs::write(
        &temp,
        serde_json::to_vec_pretty(&json!({"small":size}))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(temp, path).map_err(|e| e.to_string())?;
    SAVED_SMALL.store(size, Ordering::Relaxed);
    Ok(())
}
fn width(square: bool, small: bool) -> f64 {
    match (square, small) {
        (true, true) => 48.,
        (true, false) => 72.,
        (false, true) => 9.,
        (false, false) => super::arrangement::HANDLE_FACE_WIDTH,
    }
}
pub(crate) fn side() -> f64 {
    width(true, small())
}
/// Empty display-space margin before every lane handle.
pub(crate) const LEFT_INSET: f64 = 20.;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pick_padding: f64,
}
impl Face {
    pub(crate) fn contains(self, point: [f64; 2]) -> bool {
        point[0] >= self.left
            && point[0] < self.left + self.width + self.pick_padding
            && point[1] >= self.top
            && point[1] < self.top + self.height
    }
}
fn layout(track: &Value, lane_height: f64, is_square: bool, small: bool) -> Face {
    // Ordinary lane zoom keeps handles fixed. Shift scales the entire canvas.
    let side = width(true, small) * track["overview_scale"].as_f64().unwrap_or(1.);
    Face {
        left: LEFT_INSET,
        top: if is_square {
            (lane_height - side) * 0.5
        } else {
            0.
        },
        width: if is_square { side } else { width(false, small) },
        height: if is_square { side } else { lane_height },
        pick_padding: if is_square { 3. } else { 6. },
    }
}
pub(crate) fn face(track: &Value, lane_height: f64) -> Face {
    layout(track, lane_height, square(), small())
}
pub(crate) fn gutter() -> f64 {
    LEFT_INSET + width(square(), small())
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]
    fn theme_shape_defaults_to_square_and_only_explicit_thin_opts_out() {
        assert!(theme_square(&json!({})));
        assert!(theme_square(&json!({"square_handles":true})));
        assert!(!theme_square(&json!({"square_handles":false})));
    }
    #[test]
    fn shifted_faces_keep_fixed_sizes_and_exclude_the_left_margin() {
        for kind in ["audio", "cc3d", "midi", "cc", "meter", "channel"] {
            for (small, side, thin) in [(false, 72., 13.), (true, 48., 9.)] {
                let track = json!({"kind":kind});
                for height in [96., 192.] {
                    for is_square in [false, true] {
                        let f = layout(&track, height, is_square, small);
                        assert_eq!(f.left, 20.);
                        assert_eq!(f.width, if is_square { side } else { thin });
                        assert_eq!(f.height, if is_square { side } else { height });
                        assert_eq!(f.top + f.height * 0.5, height * 0.5);
                        assert!(f.contains([f.left + f.width * 0.5, height * 0.5]));
                        assert!(!f.contains([19.999, height * 0.5]));
                        assert!(!f.contains([f.left + f.width + f.pick_padding, height * 0.5]));
                    }
                }
            }
        }
    }
}

pub(crate) fn fresh_session(){
    load_size();
    for flag in [&SMALL,&SAVED_SMALL]{flag.store(false,Ordering::Relaxed);}
}
