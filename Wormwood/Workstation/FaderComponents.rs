//! Original GLB component poses. All authored triangles/materials are retained.
//! Source-defined controller rectangles drive the actual stationary/slider
//! transforms, so clicking a knob and seeing it use exactly the same geometry.
use serde_json::Value;
use std::path::Path;
pub(crate) const BASE: usize = 43_152;
pub(crate) const ROWS: usize = 512;
pub(crate) const EDITOR_BASE: usize = 40_992;
pub(crate) const EDITOR_ROWS: usize = 2160;
pub(crate) const MAX_TRACKS: usize = 64;
pub(crate) const STRIDE: usize = 6;
pub(crate) const HEADER: usize = 8;
pub(crate) const CAP_EDGE:usize=128;
pub(crate) const CAP_BASE:usize=super::track_io_scene::BASE+super::track_io_scene::ROWS;
pub(crate) const MATERIAL_FIRST: i32 = 800_000;
pub(crate) const MATERIAL_END: i32 = 853_760;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Component {
    pub root: usize,
    pub end: usize,
    pub min: [f64; 3],
    pub max: [f64; 3],
}
pub(crate) struct Kit {
    stationary: Component,
    slider: Component,
    meter: Component,
    preview_y: f64,
    left: [usize; 2],
    right: [usize; 2],
}
fn n(v: &Value, key: &str) -> Result<usize, String> {
    v[key]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("invalid mixer {key}"))
}
fn component(v: &Value, used: usize) -> Result<Component, String> {
    let a = Component {
        root: n(v, "root")?,
        end: n(v, "end")?,
        min: serde_json::from_value(v["min"].clone()).map_err(|e| e.to_string())?,
        max: serde_json::from_value(v["max"].clone()).map_err(|e| e.to_string())?,
    };
    if a.root < 12544
        || a.end <= a.root
        || (a.end - a.root) % 3 != 0
        || a.end + n(v, "triangles")? * 6 > 12544 + used
        || (0..3).any(|i| !a.min[i].is_finite() || !a.max[i].is_finite() || a.min[i] >= a.max[i])
    {
        return Err("invalid mixer component bounds".into());
    }
    Ok(a)
}
impl Kit {
    pub(crate) fn load(root: &Path) -> Result<Self, String> {
        let path = root.join("Art/AudioWorkstation/DecorativeControls/controls.json");
        let v: Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let used = n(&v, "rows")?;
        if n(&v, "base")? != 12544 || 12544 + used > EDITOR_BASE {
            return Err("mixer components overlap editor dynamic rows".into());
        }
        let assets = v["assets"].as_array().ok_or("mixer assets required")?;
        let f = assets
            .iter()
            .find(|a| a["name"] == "GemFader_Ivory")
            .ok_or("missing authored fader")?;
        let m = assets
            .iter()
            .find(|a| a["name"] == "GemMeter_Ivory")
            .ok_or("missing authored meter")?;
        let motion = &f["motion_components"];
        let preview_y = motion["preview_y_m"]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or("missing slider origin")?;
        let materials = m["live_spectrum"]["materials"]
            .as_array()
            .ok_or("missing meter material roles")?;
        let range = |channel: &str| -> Result<[usize; 2], String> {
            let mut a = materials
                .iter()
                .filter(|m| m["channel"] == channel)
                .map(|m| n(m, "material"))
                .collect::<Result<Vec<_>, _>>()?;
            a.sort();
            a.dedup();
            if a.is_empty() || a.len() != a[a.len() - 1] - a[0] + 1 || a[a.len() - 1] >= 256 {
                return Err("meter palette must have explicit contiguous material roles".into());
            }
            Ok([a[0], a[a.len() - 1]])
        };
        Ok(Self {
            stationary: component(&motion["stationary"], used)?,
            slider: component(&motion["slider"], used)?,
            meter: component(m, used)?,
            preview_y,
            left: range("L")?,
            right: range("R")?,
        })
    }
    /// view is logical point width/height. depth is resolved logical bottom depth.
    /// Caller must append after static controls, before retained content key.
    pub(crate) fn append(
        &self,
        rows: &mut [[f32; 4]],
        view: [f64; 2],
        depth: f64,
        p: &Value,
    ) -> Result<(), String> {
        if rows.len() < BASE + ROWS {
            return Err("mixer needs complete dynamic frame".into());
        }
        rows[BASE..BASE + ROWS].fill([0.; 4]);
        // Presentation-only theme choice. The LED extent and level data stay
        // identical; both compositors can omit the surrounding meter casing.
        rows[BASE + 6][3] = if p["fader_housing"] == false { 1. } else { 0. };
        rows[BASE + 6][2] = if p["meter_housing"] == false { 1. } else { 0. };
        if p["page"] != 0 {
            return Ok(());
        }
        if view.iter().any(|v| !v.is_finite() || *v <= 0.) || !depth.is_finite() {
            return Err("invalid mixer viewport".into());
        }
        let mpp = 1.3 / view[1];
        let to_world = |r: [f64; 4]| {
            [
                (r[0] + r[2] * 0.5 - view[0] * 0.5) * mpp,
                (view[1] * 0.5 - r[1] - r[3] * 0.5) * mpp,
                r[2] * mpp,
                r[3] * mpp,
            ]
        };
        let outer = rect(&p["panel"])?;
        let panel = if p["content"].is_array() {
            rect(&p["content"])?
        } else {
            [
                outer[0] + 118.,
                outer[1] + 36.,
                (outer[2] - 158.).max(0.),
                (outer[3] - 60.).max(0.),
            ]
        };
        let clip_bounds = |r: [f64; 4]| [
            (r[0] - view[0] * 0.5) * mpp,
            (view[1] * 0.5 - r[1] - r[3]) * mpp,
            (r[0] + r[2] - view[0] * 0.5) * mpp,
            (view[1] * 0.5 - r[1]) * mpp,
        ];
        let clip = clip_bounds(panel);
        let outer_clip = clip_bounds(outer);
        let mut records = Vec::new();
        let faders = p["faders"].as_array().ok_or("mixer faders required")?;
        if faders.len() > MAX_TRACKS {
            return Err("mixer track count exceeds document limit".into());
        }
        for f in faders {
            let h = rect(&f["housing"])?;
            let k = rect(&f["knob"])?;
            let l = rect(&f["meters"][0])?;
            let r = rect(&f["meters"][1])?;
            if !intersects(h, panel) && !intersects(l, panel) && !intersects(r, panel) {
                continue;
            }
            let horizontal=p["horizontal"]==true;
            let spectrum = to_world(if horizontal{[l[0],l[1],l[2],r[1]+r[3]-l[1]]}else{[l[0], l[1], r[0] + r[2] - l[0], l[3]]});
            let z = mpp * 1000.;
            records.push([
                to_world(h),
                to_world(k),
                spectrum,
                [depth, z, level(&f["levels"][0])?, level(&f["levels"][1])?],
                meter_clip(clip, outer_clip, spectrum, horizontal),
                [1., f["normalized"].as_f64().unwrap_or(0.), 0., if horizontal{1.}else{0.}],
            ]);
        }
        let masters = p["master_meters"]
            .as_array()
            .ok_or("master meters required")?;
        if masters.len() > 64 {
            return Err("mixer bus meter capacity exceeded".into());
        }
        for master in masters {
            let r = rect(&master["rect"])?;
            if !intersects(r, panel) {
                continue;
            }
            let peak = level(&master["level"])?;
            let spectrum = to_world(r);
            let horizontal = p["horizontal"] == true;
            records.push([
                [0.; 4],
                [0.; 4],
                spectrum,
                [depth, mpp * 1000., peak, peak],
                meter_clip(clip, outer_clip, spectrum, horizontal),
                // Layout labels identify mix buses independently of bus order/count.
                [2., 0., if master["label"].as_str().unwrap_or("").starts_with("MX") { 2. } else { 1. }, if p["horizontal"]==true{1.}else{0.}],
            ]);
        }
        if HEADER + records.len() * STRIDE > ROWS {
            return Err("mixer dynamic packet capacity exceeded".into());
        }
        rows[BASE] = [
            records.len() as f32,
            12544.,
            self.stationary.min[2] as f32,
            1.,
        ];
        rows[BASE + 1] = [
            self.stationary.root as f32,
            self.stationary.end as f32,
            self.slider.root as f32,
            self.slider.end as f32,
        ];
        rows[BASE + 2] = [
            self.meter.root as f32,
            self.meter.end as f32,
            self.preview_y as f32,
            self.meter.min[2] as f32,
        ];
        rows[BASE + 6][0] = if p["fader_drag"]==true {1.} else {0.};
        rows[BASE + 6][1] = CAP_BASE as f32;
        rows[BASE + 5] = [
            self.left[0] as f32,
            self.left[1] as f32,
            self.right[0] as f32,
            self.right[1] as f32,
        ];
        for (i, r) in records.iter().enumerate() {
            for (j, row) in r.iter().enumerate() {
                rows[BASE + HEADER + i * STRIDE + j] = row.map(|v| v as f32);
            }
        }
        // Bounds are derived from the real component root boxes and transforms.
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for i in 0..records.len() {
            for part in 0..3 {
                if let Some((a, t, s)) = self.pose(&records[i], part) {
                    for axis in 0..3 {
                        lo[axis] = lo[axis].min(t[axis] + a.min[axis] * s[axis]);
                        hi[axis] = hi[axis].max(t[axis] + a.max[axis] * s[axis]);
                    }
                }
            }
        }
        if !records.is_empty() {
            rows[BASE + 3] = [lo[0] as f32, lo[1] as f32, lo[2] as f32, 0.];
            rows[BASE + 4] = [hi[0] as f32, hi[1] as f32, hi[2] as f32, 0.];
        }
        Ok(())
    }
    fn pose(&self, r: &[[f64; 4]; 6], part: usize) -> Option<(Component, [f64; 3], [f64; 3])> {
        if r[5][0] == 2. && part < 2 {
            return None;
        }
        let rect = r[part];
        if rect[2] <= 0. || rect[3] <= 0. {
            return None;
        }
        let a = [self.stationary, self.slider, self.meter][part];
        let w = [0.04, 0.025, 0.01][part];
        let h = [0.18, 0.025, 0.156][part];
        let s = [rect[2] / w, rect[3] / h, r[3][1]];
        let mut t = [
            rect[0],
            rect[1],
            r[3][0]
                - if part == 2 {
                    self.meter.min[2]
                } else {
                    self.stationary.min[2]
                } * s[2],
        ];
        if part == 1 {
            t[1] -= self.preview_y * s[1];
        }
        Some((a, t, s))
    }
}
// The baked meter retains 2 mm of end rim around its 156 mm LED aperture.
// Preserve the aperture exactly: admit that derived rim along its length only,
// bounded by the outer panel. The perpendicular scroll clip is unchanged.
fn meter_clip(mut clip: [f64; 4], outer: [f64; 4], spectrum: [f64; 4], horizontal: bool) -> [f64; 4] {
    let axis = if horizontal { 0 } else { 1 };
    let length = spectrum[if horizontal { 2 } else { 3 }];
    let rim = length * ((0.080 - 0.078) / 0.156);
    clip[axis] = (clip[axis] - rim).max(outer[axis]);
    clip[axis + 2] = (clip[axis + 2] + rim).min(outer[axis + 2]);
    clip
}

fn rect(v: &Value) -> Result<[f64; 4], String> {
    let a: [f64; 4] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    if a.iter().any(|v| !v.is_finite()) || a[2] < 0. || a[3] < 0. {
        return Err("invalid mixer rectangle".into());
    }
    Ok(a)
}
fn level(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0., 1.))
        .ok_or_else(|| "invalid peak meter level".into())
}
fn intersects(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

pub(crate) const CHECK_LANES: usize = 3;

/// Read the same split-component rows the compositor draws. Bus meters can
/// fill an empty panel, so counting records alone would hide missing faders.
/// A diagnostic pose is a center and full size in workstation world units.
pub(crate) fn captured_lane_controls(rows: &Value) -> Result<Vec<(usize, [f64; 4])>, String> {
    let count = rows[BASE][0].as_f64().filter(|v| {
        v.is_finite() && v.fract() == 0. && (0.0..=((ROWS - HEADER) / STRIDE) as f64).contains(v)
    }).ok_or("invalid captured mixer record count")? as usize;
    let width = rows[8][0].as_f64().ok_or("missing capture width")?;
    let height = rows[8][1].as_f64().ok_or("missing capture height")?;
    if width <= 0. || height <= 0. { return Err("invalid mixer viewport".into()); }
    let half_width = 0.65 * width / height;
    let read = |at: usize| -> Result<[f64; 4], String> {
        serde_json::from_value(rows[at].clone()).map_err(|_| format!("missing mixer row {at}"))
    };
    let mut controls = Vec::new();
    for i in 0..count {
        let start = BASE + HEADER + i * STRIDE;
        if read(start + 5)?[0] != 1. { continue; } // master-only record
        let clip = read(start + 4)?;
        for at in [start + 1, start + 2] { // moving cap, stereo meter
            let pose = read(at)?;
            let [x, y, w, h] = pose;
            if w <= 0. || h <= 0. ||
                (x - w/2.).max(clip[0]).max(-half_width) >= (x + w/2.).min(clip[2]).min(half_width) ||
                (y - h/2.).max(clip[1]).max(-0.65) >= (y + h/2.).min(clip[3]).min(0.65) {
                return Err(format!("mixer control at row {at} is hidden"));
            }
            controls.push((at, pose));
        }
    }
    if controls.len() != CHECK_LANES * 2 {
        return Err(format!("expected {CHECK_LANES} visible lanes, found {}", controls.len()/2));
    }
    Ok(controls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mixer_capture_rejects_missing_or_clipped_controls_and_bus_only_records() {
        let mut rows = vec![[0.;4]; BASE+ROWS];
        rows[8] = [1200.,800.,0.,0.];
        rows[BASE][0] = (CHECK_LANES+1) as f64;
        for i in 0..=CHECK_LANES {
            let at=BASE+HEADER+i*STRIDE;
            rows[at+1]=[0.,-0.45,0.05,0.05];
            rows[at+2]=[0.1,-0.45,0.05,0.2];
            rows[at+4]=[-0.4,-0.6,0.4,-0.3];
            rows[at+5][0]=if i==CHECK_LANES {2.} else {1.};
        }
        let mut packet=json!(rows);
        let first=BASE+HEADER;
        assert_eq!(captured_lane_controls(&packet).unwrap().len(),6);
        packet[first+1][3]=json!(0.);
        assert!(captured_lane_controls(&packet).is_err());
        packet[first+1][3]=json!(0.05);
        packet[first+2][1]=json!(-0.9);
        assert!(captured_lane_controls(&packet).is_err());
        packet[first+5][0]=json!(2.);
        assert!(captured_lane_controls(&packet).is_err());
    }

    #[test]
    fn full_cardinal_aperture_keeps_its_extent_and_clips_only_derived_end_rims() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view=[1000.,1000.];let mpp=1.3/view[1];
        let world=|r:[f64;4]|[
            (r[0]+r[2]*0.5-view[0]*0.5)*mpp,
            (view[1]*0.5-r[1]-r[3]*0.5)*mpp,r[2]*mpp,r[3]*mpp];
        let bounds=|r:[f64;4]|[(r[0]-view[0]*0.5)*mpp,
            (view[1]*0.5-r[1]-r[3])*mpp,(r[0]+r[2]-view[0]*0.5)*mpp,
            (view[1]*0.5-r[1])*mpp];
        let close=|actual:[f32;4],expected:[f64;4]|{
            for i in 0..4 {assert!((f64::from(actual[i])-expected[i]).abs()<1e-7,"{actual:?} != {expected:?}");}
        };
        for horizontal in [false,true] {
            let (panel,content,left,right,master,housing)=if horizontal {
                ([20.,30.,300.,900.],[44.,94.,240.,796.],
                 [44.,100.,240.,5.],[44.,105.,240.,5.],
                 [44.,200.,240.,10.],[44.,120.,218.,40.])
            }else{
                ([20.,30.,900.,300.],[84.,66.,796.,240.],
                 [100.,66.,5.,240.],[105.,66.,5.,240.],
                 [200.,66.,10.,240.],[120.,66.,40.,218.])
            };
            let spectrum=if horizontal {[left[0],left[1],left[2],10.]}else{[left[0],left[1],10.,left[3]]};
            for clamped in [false,true] {
                let panel=if !clamped {panel} else if horizontal {[43.,30.,242.,900.]}else{[20.,65.,900.,242.]};
                let packet=json!({"page":0,"horizontal":horizontal,"panel":panel,"content":content,
                    "faders":[{"housing":housing,"knob":[130.,130.,25.,25.],"meters":[left,right],"levels":[0.3,0.7],"normalized":0.6}],
                    "master_meters":[{"rect":master,"label":"ML","level":0.5}]});
                let mut rows=vec![[0.;4];BASE+ROWS];
                kit.append(&mut rows,view,0.12,&packet).unwrap();
                // 300-point Cardinal panels have 240-point live apertures.
                // The encoded live bounds are not shortened to fit their art.
                close(rows[BASE+HEADER+2],world(spectrum));
                close(rows[BASE+HEADER+STRIDE+2],world(master));
                let mut expected=bounds(content);let axis=if horizontal{0}else{1};
                let padding=if clamped{1.}else{240./78.}*mpp;
                expected[axis]-=padding;expected[axis+2]+=padding;
                close(rows[BASE+HEADER+4],expected);
                close(rows[BASE+HEADER+STRIDE+4],expected);
                // The original scroll-axis clipping remains byte-identical.
                let perpendicular=1-axis;let original=bounds(content);
                assert_eq!(rows[BASE+HEADER+4][perpendicular],original[perpendicular] as f32);
                assert_eq!(rows[BASE+HEADER+4][perpendicular+2],original[perpendicular+2] as f32);
            }
        }
        // Timeline copies use their own aperture and outer/content clip; they
        // do not acquire a main-panel-sized allowance when those bounds match.
        assert_eq!(meter_clip([-1.,-1.,1.,1.],[-1.,-1.,1.,1.],[0.,0.,0.01,0.1],false),[-1.,-1.,1.,1.]);
    }

    #[test]
    fn bare_meter_choice_changes_only_presentation_flag() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut packet=json!({"page":0,"panel":[0.,0.,800.,200.],"content":[20.,20.,760.,170.],
            "faders":[{"housing":[100.,20.,30.,160.],"knob":[102.,80.,25.,25.],
                "meters":[[80.,22.,5.,150.],[85.,22.,5.,150.]],"levels":[0.4,0.7],"normalized":0.6}],
            "master_meters":[{"rect":[160.,22.,5.,150.],"label":"L","level":0.5}]});
        let mut housed=vec![[0.;4];BASE+ROWS];let mut bare=housed.clone();
        kit.append(&mut housed,[800.,600.],0.12,&packet).unwrap();
        packet["meter_housing"]=json!(false);
        kit.append(&mut bare,[800.,600.],0.12,&packet).unwrap();
        assert_eq!(housed[BASE+6][2],0.);assert_eq!(bare[BASE+6][2],1.);
        bare[BASE+6][2]=0.;assert_eq!(housed,bare);
        // Timeline meter copies still know the theme choice on another bottom page.
        packet["page"]=json!(3);kit.append(&mut bare,[800.,600.],0.12,&packet).unwrap();
        assert_eq!(bare[BASE+6][2],1.);
    }
}
