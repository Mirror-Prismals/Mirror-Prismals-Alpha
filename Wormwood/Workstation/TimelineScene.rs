//! Document track rows using the existing authored gem buttons and tape meshes.
//! The control thread projects elapsed seconds and packs source-derived stereo
//! rainbow previews into the existing tape surfaces.
use super::{
    arrangement::{LANE_HEIGHT, MAX_VISIBLE_TRACKS, RULER_HEIGHT, clip_body},
    audio_spheres, control_engraving, engraving,
    panel_layout::Viewport,
    piano_roll::Rect,
};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

pub(crate) const BASE: usize = control_engraving::BASE + control_engraving::ROWS;
pub(crate) const ROWS: usize = 262_144;
pub(crate) const HEADER: usize = 248;
pub(crate) const DYNAMIC_BASE: usize = audio_spheres::END;
pub(crate) const MAX_TRACKS: usize = MAX_VISIBLE_TRACKS;
pub(crate) const MAX_CLIPS: usize = 128;
const MAX_HANDLES: usize = MAX_TRACKS * 4;
const MAX_INSTANCES: usize = MAX_HANDLES + MAX_CLIPS;
const LABEL_BASE: usize = DYNAMIC_BASE + MAX_INSTANCES * 3;
pub(crate) const WAVE_STRIDE: usize = 1025;
pub(crate) const WAVE_ROWS: usize = MAX_INSTANCES * WAVE_STRIDE;
// Keep immutable model addresses stable; large display data follows the dynamic tail.
pub(crate) const WAVE_GPU_BASE: usize = super::piano_scene::GPU_BASE + super::routing_rack::END - super::piano_scene::BASE;
pub(crate) const WAVE_BASE: usize = engraving::BASE + engraving::ROWS;
pub(crate) const END: usize = WAVE_BASE + WAVE_ROWS;
const DIRECTORY: &str = "Art/AudioWorkstation/Timeline";

struct Asset {
    root: usize,
    end: usize,
    material_base: usize,
    materials: usize,
    triangles: usize,
    min: [f64; 3],
    max: [f64; 3],
}
pub(crate) struct Kit {
    used: usize,
    assets: Vec<Asset>,
}

fn integer(v: &Value) -> Result<usize, String> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("invalid timeline integer".into())
}
fn number(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or("invalid timeline coordinate".into())
}
fn bounded_file(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("oversized timeline asset".into());
    }
    Ok(bytes)
}

// Mode 9 uses the existing bounded waveform packet for MIDI display geometry.
// Range is clip-local, including tuning and bend endpoints; no audio data changes.
fn midi_preview(clip: &Value, from: f64, span: f64, rows: &mut [[f32; 4]]) -> Result<(), String> {
    rows[0] = [9., from as f32, span as f32, 0.];
    if clip["notes"].is_null() { return Ok(()); }
    let notes = clip["notes"].as_array().ok_or("MIDI preview needs notes")?;
    if notes.is_empty() { return Ok(()); }
    let quarters = number(&clip["length_quarters"])?;
    if quarters <= 0. || notes.len() > super::limits::CLIP_NOTES { return Err("invalid MIDI preview bounds".into()); }
    let mut source = Vec::with_capacity(notes.len());
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for note in notes {
        let pitch = number(&note["pitch"])?;
        let tuning = note["tuning_cents"].as_f64().unwrap_or(0.) / 100.;
        let bend = note["bend_semitones"].as_f64().unwrap_or(0.);
        let start = number(&note["quarter"])? / quarters;
        let length = number(&note["length_quarters"])? / quarters;
        if !(0. ..=127.).contains(&pitch) || !tuning.is_finite() || !bend.is_finite()
            || length <= 0. || start < 0. || start + length > 1. + 1e-9 {
            return Err("invalid MIDI preview note".into());
        }
        let center = pitch + tuning;
        low = low.min(center.min(center + bend));
        high = high.max(center.max(center + bend));
        source.push((start, length, center, pitch, bend));
    }
    let range = high - low;
    // Keep wide-range phrases legible without collapsing their pitch intervals.
    // The note centers still span the clip-local range; ends retain half a body.
    let height = (1. / (range + 1.)).max(0.2);
    let pitch_scale = if range > 0. { (1. - height) / range } else { 0. };
    // Determine pitch range before horizontal culling, so panning cannot resize notes.
    source.retain(|n| n.0 + n.1 > from && n.0 < from + span);
    let count = source.len().min((rows.len()-1)/2);
    rows[0][3] = count as f32;
    for i in 0..count {
        // Dense clips retain representatives across the entire visible duration.
        let (start, length, center, pitch, bend) = source[i * source.len() / count];
        rows[1+i*2] = [start as f32, (height*0.5+(center-low)*pitch_scale) as f32,
            length as f32, height as f32];
        rows[2+i*2] = [pitch as f32, (bend*pitch_scale) as f32, 0., 0.];
    }
    Ok(())
}

impl Kit {
    pub(crate) fn bottom_controls(&self)->[([usize;3],[[f64;3];2]);2]{std::array::from_fn(|i|{let a=&self.assets[i];([a.root,a.end,a.material_base],[a.min,a.max])})}
    /// Reuse the authored mini gem for the neighboring insert navigation.
    pub(crate) fn mini_control(&self) -> ([usize; 3], [[f64; 3]; 2]) {
        let a = &self.assets[1];
        ([a.root, a.end, a.material_base], [a.min, a.max])
    }
    pub(crate) fn load(root: &Path) -> Result<Self, String> {
        let value: Value = serde_json::from_slice(&bounded_file(
            &root.join(DIRECTORY).join("runtime.json"),
            65536,
        )?)
        .map_err(|e| e.to_string())?;
        let used = integer(&value["rows"])?;
        if integer(&value["schema"])? != 1
            || integer(&value["base"])? != BASE
            || integer(&value["capacity"])? != ROWS
            || used > ROWS
            || LABEL_BASE + MAX_HANDLES * 2 > engraving::BASE + engraving::ROWS
        {
            return Err("invalid timeline packet layout".into());
        }
        let source = value["assets"]
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or("timeline needs its three authored meshes")?;
        let mut assets = Vec::new();
        for (v, name) in source
            .iter()
            .zip(["GemButton_Wide", "GemButton_Mini", "TapeClip_Long"])
        {
            let asset = Asset {
                root: integer(&v["root"])?,
                end: integer(&v["end"])?,
                material_base: integer(&v["material_base"])?,
                materials: integer(&v["materials"])?,
                triangles: integer(&v["triangles"])?,
                min: serde_json::from_value(v["min"].clone()).map_err(|e| e.to_string())?,
                max: serde_json::from_value(v["max"].clone()).map_err(|e| e.to_string())?,
            };
            if v["name"] != name
                || !(1..16).contains(&asset.materials)
                || asset.material_base < BASE
                || asset.material_base >= BASE + used
                || asset.root != asset.material_base + asset.materials * 40
                || asset.end <= asset.root
                || asset.end > BASE + used
                || (asset.end - asset.root) % 3 != 0
                || (asset.end - asset.root) / 3 > 16384
                || asset.triangles > ROWS / 6
                || asset.end + asset.triangles * 6 > BASE + used
                || asset.min.iter().chain(&asset.max).any(|x| !x.is_finite())
                || (0..3).any(|i| asset.min[i] >= asset.max[i])
            {
                return Err("invalid timeline mesh bounds".into());
            }
            assets.push(asset);
        }
        Ok(Self { used, assets })
    }

    pub(crate) fn read_geometry(&self, root: &Path) -> Result<Vec<[f32; 4]>, String> {
        let bytes = bounded_file(&root.join(DIRECTORY).join("runtime.bin"), ROWS * 16)?;
        if bytes.len() != self.used * 16 {
            return Err("timeline geometry length mismatch".into());
        }
        let rows: Vec<[f32; 4]> = bytes
            .chunks_exact(16)
            .map(|b| {
                std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
            })
            .collect();
        if rows.iter().flatten().any(|v| !v.is_finite()) {
            return Err("nonfinite timeline geometry".into());
        }
        let address =
            |v: f32| v >= BASE as f32 && v <= (BASE + self.used) as f32 && v.fract() == 0.;
        for asset in &self.assets {
            for at in (asset.root..asset.end).step_by(3) {
                let a = rows[at - BASE];
                let b = rows[at + 1 - BASE];
                let n = rows[at + 2 - BASE][0];
                if !address(a[3])
                    || !address(b[3])
                    || a[3] as usize <= at
                    || a[3] as usize > asset.end
                    || (a[3] as usize - asset.root) % 3 != 0
                    || !(0.0..=4.).contains(&n)
                    || n.fract() != 0.
                    || (b[3] as usize) < asset.end
                    || (b[3] as usize - asset.end) % 6 != 0
                    || b[3] as usize + n as usize * 6 > asset.end + asset.triangles * 6
                    || (0..3).any(|i| a[i] > b[i])
                {
                    return Err("invalid timeline BVH".into());
                }
            }
            for at in (asset.end..asset.end + asset.triangles * 6).step_by(6) {
                let m = rows[at - BASE][3];
                if !(0.0..asset.materials as f32).contains(&m) || m.fract() != 0. {
                    return Err("invalid timeline material reference".into());
                }
            }
        }
        Ok(rows)
    }

    // The live renderer owns an unfinished packet ending just before the
    // waveform area. Write into that new space once, including the zeroes
    // required for unused slots. Reserving the rest of the packet now also
    // avoids moving all 256 waveform slots when the piano rows follow.
    pub(crate) fn append_frame(
        &self,
        rows: &mut Vec<[f32; 4]>,
        view: Viewport,
        value: &Value,
    ) -> Result<(), String> {
        if rows.len() != WAVE_BASE {
            return self.append(rows,view,value);
        }
        rows.reserve_exact(super::routing_rack::END - WAVE_BASE);
        rows.resize(END, [0.;4]);
        let (prefix,waves) = rows.split_at_mut(WAVE_BASE);
        let result = self.pack(prefix,waves,view,value);
        if result.is_err() {
            // pack commits the header and geometry only on success.
            rows.truncate(WAVE_BASE);
        }
        result
    }

    // An existing packet may still hold a usable frame. Keep its contents
    // intact until the entire replacement has been checked.
    pub(crate) fn append(
        &self,
        rows: &mut [[f32; 4]],
        view: Viewport,
        value: &Value,
    ) -> Result<(), String> {
        if rows.len() < END || rows.len() < 256 {
            return Err("timeline needs complete frame storage".into());
        }
        let mut wave_rows = vec![[0.; 4]; WAVE_ROWS];
        self.pack(&mut rows[..WAVE_BASE],&mut wave_rows,view,value)?;
        rows[WAVE_BASE..END].copy_from_slice(&wave_rows);
        Ok(())
    }

    fn pack(
        &self,
        rows: &mut [[f32; 4]],
        wave_rows: &mut [[f32; 4]],
        view: Viewport,
        value: &Value,
    ) -> Result<(), String> {
        let mut packed = vec![[0.; 4]; WAVE_BASE - DYNAMIC_BASE];
        let mut colors=vec![None;MAX_INSTANCES];
        let mut header = [[0.; 4]; 8];
        if value.is_null() {
            rows[HEADER..HEADER+8].copy_from_slice(&header);
            rows[DYNAMIC_BASE..WAVE_BASE].copy_from_slice(&packed);
            return Ok(());
        }
        let canvas = &value["canvas"];
        let get = |key: &str, index: usize| -> Result<f64, String> {
            number(if canvas.is_array() {
                &canvas[index]
            } else {
                &canvas[key]
            })
        };
        let (left, top, width, height) = (
            get("left", 0)?,
            get("top", 1)?,
            get("width", 2)?,
            get("height", 3)?,
        );
        let seconds = number(&value["seconds_per_width"])?;
        let start = number(&value["start_seconds"])?;
        if !(0.000001..=86400.).contains(&seconds)
            || !(-86400.0..=86400.).contains(&start)
            || [left, top, width, height].iter().any(|v| v.abs() > 1e6)
        {
            return Err("timeline view outside supported elapsed-time range".into());
        }
        let mut body = clip_body(Rect {
            left,
            top,
            width:width-super::timeline_controls::reserve(super::timeline_controls::flags(value)),
            height,
        });
        if let Some(r)=value["bar_body"].as_array().filter(|r|r.len()==4){body=Rect{left:number(&r[0])?,top:number(&r[1])?,width:number(&r[2])?,height:number(&r[3])?};}
        if body.width <= 0. || (body.height <= 0.
            && value["rack_controls"].as_array().is_none_or(|c|c.is_empty())
            && value["rack_pads"].as_array().is_none_or(|c|c.is_empty())) {
            return self.pack(rows, wave_rows, view, &Value::Null);
        }
        let tracks = value["tracks"]
            .as_array()
            .ok_or("timeline tracks must be an array")?;
        let clips = value["clips"]
            .as_array()
            .ok_or("timeline clips must be an array")?;
        let scroll = if value["lane_layout"].as_u64()==Some(2) {0}else{integer(&value["scroll_tracks"])?};
        let mpp = 1.3 / view.height;
        let world = |x: f64, y: f64| [(x - view.width * 0.5) * mpp, (view.height * 0.5 - y) * mpp];
        let low = world(left, top + height);
        let high = world(left + width, body.top);
        header[1] = [low[0] as f32, low[1] as f32, high[0] as f32, high[1] as f32];
        header[5][0] = mpp as f32;
        // Persisted finish only selects immutable artwork; silver is the default.
        header[5][1] = match value["clip_finish"].as_str(){Some("black-aluminum")=>1.,Some("liquid-ink"|"porcelain")=>2.,Some("porcelain-bare")=>3.,Some("classic-tape")=>4.,_=>0.};
        header[5][2] = match value["waveform_palette"].as_str(){Some("pcm24-rgb")=>2.,Some("rainbow")=>0.,Some("liquid-ink")=>3.,_=>1.};
        header[5][3] = value["liquid_ink_color"].as_u64().filter(|v|*v<=0xffffff).unwrap_or(super::settings::LIQUID_INK_BASE_COLOR as u64) as f32;
        let mut count = 0;
        let mut visible = Vec::new();
        let visible_indices:Vec<usize>=if value["lane_layout"].as_u64()==Some(2) {
            tracks.iter().enumerate().filter_map(|(i,track)|{
                let lane_top=super::arrangement::lane_top(tracks,0,i);
                let lane_height=super::arrangement::lane_height(track);
                (lane_top+lane_height>0.&&lane_top<body.height).then_some(i)
            }).take(super::arrangement::MAX_VISIBLE_TRACKS).collect()
        } else {
            let rows=super::arrangement::lane_count(tracks,scroll,body.height);
            (scroll..scroll.saturating_add(rows).min(tracks.len())).collect()
        };
        for index in visible_indices {
            let track=&tracks[index];
            let lane_height=super::arrangement::lane_height(track);
            let y = top + RULER_HEIGHT + super::arrangement::lane_top(tracks,scroll,index);
            visible.push((track["id"].as_str().ok_or("track requires an ID")?, y,lane_height));
            if track["trackless"]==true{continue;}
            if track["read_only"]!=true{colors[count]=Some(super::track_color::from_row(track));}
            // Cardinal's unlabelled full-height vertical handle, using exactly
            // the ruler's optical cut rather than a stretched button mesh.
            let face=super::track_handles::face(track,lane_height);
            let w = face.width * mpp;
            let h = face.height * mpp;
            let shape = super::panel_layout::optical_shape(w, h)?;
            let u = shape.local_unit_m;
            let center = world(left + face.left + face.width * 0.5,
                               y + face.top + face.height * 0.5);
            let at = count * 3;
            packed[at] = [center[0] as f32, center[1] as f32,
                         (0.001 + shape.dimensions_m[2] + if value["selected_track"] == track["id"] {2. * mpp} else {0.}) as f32, u as f32];
            // Negative type selects the shared analytic ruler cut. Keep the
            // existing ruby material and instance IDs; no label is packed.
            packed[at + 1] = [0., 0., if track["comp_parent"].is_string(){12704.}else{32.}, if value["selected_track"] == track["id"] {-2.} else {-1.}];
            packed[at + 2] = [(w / (2. * u)) as f32, (h / (2. * u)) as f32,
                             (u / (rows[35][0].min(rows[35][1]) as f64 - 0.000001).max(1e-12)) as f32, 0.];
            count += 1;
        }
        let handles = count;
        let asset = &self.assets[2];
        
        let body_left = body.left;
        let body_width = body.width;
        let body_right = body_left + body_width;
        let clip_left = left;
        let clip_right = left + width;
        let mut clip_count = 0;
        for clip in clips {
            if clip["kind"]=="meter" {continue;}
            let (y,lane_height)=if clip["track"]=="" {
                (number(&clip["free_top"])?,number(&clip["free_height"])?)
            }else{let Some((_,y,h))=visible.iter().find(|(id,_,_)|clip["track"].as_str()==Some(*id))else{continue;};(*y,*h)};
            let x = body_left + (number(&clip["start_seconds"])? - start) / seconds * body_width;
            let clip_width = (number(&clip["duration_seconds"])? / seconds * body_width).max(6.);
            if x + clip_width <= clip_left || x >= clip_right {
                continue;
            }
            if clip_count >= MAX_CLIPS {
                return Err(
                    "visible timeline exceeds 128 clips; zoom or scroll to reduce the view".into(),
                );
            }
            // Window huge offscreen clips before converting to float32, while
            // retaining the authored tile phase at the original clip onset.
            // Perforations therefore stay anchored to the clip when panning.
            let from = x.max(clip_left);
            let to = (x + clip_width).min(clip_right);
            let scale = (if clip["track"]==""{lane_height*(1.-2.*super::arrangement::CLIP_MARGIN/96.)}else{(lane_height-2.*super::arrangement::CLIP_MARGIN).max(lane_height*0.5)}) * mpp / (asset.max[1] - asset.min[1]);
            let center = world(from, y + lane_height*0.5);
            let at = count * 3;
            packed[at] = [
                center[0] as f32,
                center[1] as f32,
                // Equal tape heights preserve reverse document order at
                // overlaps, matching the controller's highest-priority pick.
                0.001,
                scale as f32,
            ];
            colors[count]=if clip["clip_style"]["muted"]==true {Some(0x343438)}
            else {clip["clip_style"]["color"].as_u64().map(|c|c as u32).or_else(||tracks.iter().find(|t|t["id"]==clip["track"]).map(super::track_color::from_row))};
            packed[at + 1] = [
                asset.root as f32,
                asset.end as f32,
                asset.material_base as f32,
                if value["selected_clip"] == clip["id"] || value["selected_clips"].as_array().is_some_and(|ids|ids.contains(&clip["id"])) {2.} else {1.},
            ];
            packed[at + 2] = [
                ((to - from) * mpp / scale) as f32,
                0.036,
                0.00045,
                (((from - x) * mpp / scale).rem_euclid(0.22)) as f32,
            ];
            // Retain the analyzer's complete 128 x 32 field on the tape face.
            if clip["kind"] == "midi" {
                let wave_at = count * WAVE_STRIDE;
                midi_preview(clip, (from-x)/clip_width, (to-from)/clip_width,
                    &mut wave_rows[wave_at..wave_at+WAVE_STRIDE])?;
            } else if let Some(intensity)=clip["clip_spectrogram"]["intensity"].as_array().filter(|v|v.len()==128*32) {
                let wave_at=count*WAVE_STRIDE;
                wave_rows[wave_at]=[3.,((from-x)/clip_width) as f32,((to-from)/clip_width) as f32,0.];
                for (index,energy) in intensity.iter().enumerate() {
                    wave_rows[wave_at+1+index/4][index%4]=energy.as_f64().unwrap_or(0.) as f32;
                }
            } else if let Some(wave)=clip["pcm_rgb_waveform"].as_array().filter(|v|header[5][2]==2.&&!v.is_empty()&&v.len()<=512&&v.iter().all(|r|r.as_array().is_some_and(|r|r.len()==8))) {
                let wave_at=count*WAVE_STRIDE;
                let lo=clip["waveform_view"][0].as_f64().unwrap_or(0.);
                let hi=clip["waveform_view"][1].as_f64().unwrap_or(1.);
                let span=(hi-lo).max(f64::EPSILON);
                wave_rows[wave_at]=[if clip["pcm_rgb_smooth"]==true{7.}else{6.},(((from-x)/clip_width-lo)/span)as f32,((to-from)/clip_width/span)as f32,wave.len()as f32];
                for (index,column) in wave.iter().enumerate(){for c in 0..8{wave_rows[wave_at+1+index*2+c/4][c%4]=column[c].as_f64().unwrap_or(0.)as f32;}}
            } else if let Some(wave)=clip["fft_waveform"].as_array().filter(|v|!v.is_empty()&&v.len()<=512&&v.iter().all(|r|r.as_array().is_some_and(|r|(8..=9).contains(&r.len())))) {
                let wave_at=count*WAVE_STRIDE;
                let lo=clip["waveform_view"][0].as_f64().unwrap_or(0.);
                let hi=clip["waveform_view"][1].as_f64().unwrap_or(1.);
                let span=(hi-lo).max(f64::EPSILON);
                wave_rows[wave_at]=[8.,(((from-x)/clip_width-lo)/span)as f32,((to-from)/clip_width/span)as f32,wave.len()as f32];
                for (index,column) in wave.iter().enumerate(){
                    for c in 0..8 {wave_rows[wave_at+1+index*2+c/4][c%4]=column[c].as_f64().unwrap_or(0.)as f32;}
                    if header[5][2]<0.5 {
                        let hz=column.get(8).unwrap_or(&column[7]).as_f64().unwrap_or(0.)as f32;
                        let position=if hz>0. {super::fft_waveform::rainbow_position(hz)}else{-1.};
                        let rgb=super::fft_waveform::rainbow_color(hz);
                        wave_rows[wave_at+2+index*2]=[rgb[0],rgb[1],rgb[2],position];
                        wave_rows[wave_at][0]=5.;
                    }
                }
            } else {
            let detailed=clip["waveform_detail"].as_array().filter(|v|v.len()==128);
            if let Some(wave) = detailed.or_else(||clip["rainbow_waveform"].as_array().filter(|v| v.len() == 128)) {
                let wave_at = count * WAVE_STRIDE;
                wave_rows[wave_at] = [1., ((from - x) / clip_width) as f32,
                    ((to - from) / clip_width) as f32, 0.];
                if detailed.is_some(){
                    let lo=clip["waveform_view"][0].as_f64().unwrap_or(0.);
                    let hi=clip["waveform_view"][1].as_f64().unwrap_or(1.);
                    let span=(hi-lo).max(f64::EPSILON);
                    wave_rows[wave_at]=[2.,(((from-x)/clip_width-lo)/span) as f32,((to-from)/clip_width/span) as f32,0.];
                }
                for (index, column) in wave.iter().enumerate() {
                    for component in 0..4 {
                        wave_rows[wave_at + 1 + index][component] = column[component].as_f64().unwrap_or(0.) as f32;
                    }
                }
            }
            }
            count += 1;
            clip_count += 1;
        }
        header[0] = [
            count as f32,
            DYNAMIC_BASE as f32,
            LABEL_BASE as f32,
            handles as f32,
        ];
        header[3] = [0.22, 0.036, 0.00045, WAVE_GPU_BASE as f32];
        // The seek hit region has a real thin ruler rail and ticks, suspended
        // over the same studio. Tick positions use elapsed seconds only.
        let ruler_y = world(0., top + RULER_HEIGHT - 8.)[1];
        header[2] = [
            world(body_left, 0.)[0] as f32,
            world(body_right, 0.)[0] as f32,
            ruler_y as f32,
            1.,
        ];
        let target_step = seconds / 8.;
        let magnitude = 10_f64.powf(target_step.log10().floor());
        let step = [1., 2., 5., 10.]
            .into_iter()
            .find(|factor| magnitude * factor >= target_step)
            .unwrap_or(10.)
            * magnitude;
        let zero = value["timeline_zero_seconds"].as_f64().unwrap_or(0.);
        let first = zero + ((start - zero) / step).ceil() * step;
        let tick_count = (((start + seconds - first) / step).floor() + 1.).clamp(0., 32.);
        header[6] = [
            world(body_left + (first - start) / seconds * body_width, 0.)[0] as f32,
            (step / seconds * body_width * mpp) as f32,
            (5. * mpp) as f32,
            tick_count as f32,
        ];
        if let Some(playhead) = value["playhead_seconds"].as_f64().filter(|s| s.is_finite()) {
            let x = body_left + (playhead - start) / seconds * body_width;
            if x >= body_left && x <= body_right {
                header[4] = [world(x, 0.)[0] as f32, low[1] as f32, high[1] as f32, 1.];
            }
        }
        if packed
            .iter()
            .chain(&header)
            .flatten()
            .any(|v| !v.is_finite())
        {
            return Err("nonfinite timeline frame".into());
        }
        let controls=value["rack_controls"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let pads=value["rack_pads"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        if pads.len()>16 {return Err("drum rack requires at most sixteen pads".into());}
        if !controls.is_empty() || !pads.is_empty(){
            let n=controls.len()+pads.len();
            if handles+n>MAX_HANDLES || count+n>192{return Err("rack exceeds timeline instance budget".into());}
            packed.copy_within(handles*3..count*3,(handles+n)*3);
            wave_rows.copy_within(handles*WAVE_STRIDE..count*WAVE_STRIDE,(handles+n)*WAVE_STRIDE);
            colors.copy_within(handles..count,handles+n);colors[handles..handles+n].fill(None);
            wave_rows[handles*WAVE_STRIDE..(handles+n)*WAVE_STRIDE].fill([0.;4]);
            for (i,c) in controls.iter().enumerate(){
                let index=handles+i;let r:&Value=&c["rect"];
                let (x,y,w,h)=(number(&r[0])?,number(&r[1])?,number(&r[2])?,number(&r[3])?);
                if w<=0.||h<=0.{return Err("rack control requires positive dimensions".into());}
                let asset=&self.assets[if w>h*1.7{0}else{1}];
                let scale=(w*mpp/(asset.max[0]-asset.min[0])).min(h*mpp/(asset.max[1]-asset.min[1]));
                let center=world(x+w*0.5,y+h*0.5);let at=index*3;
                packed[at]=[center[0] as f32,center[1] as f32,(-asset.min[2]*scale+if c["popup"]==true{if c["background"]==true{0.25}else{0.263}}else{0.001}+if c["active"]==true{2.*mpp}else{0.}) as f32,scale as f32];
                packed[at+1]=[asset.root as f32,asset.end as f32,asset.material_base as f32,0.];
                let label=c["label"].as_str().filter(|v|v.is_ascii()&&v.len()<=8).ok_or("rack label exceeds eight ASCII characters")?;
                let desired_font=if c["text_only"]==true{h*0.62}else{9.};
                let label_width=if c["text_only"]==true{w*0.78}else{w};
                let font=(desired_font*mpp).min(label_width*mpp/(label.len().max(1) as f64*0.58));
                packed[at+2]=[(asset.max[0]-asset.min[0]) as f32,(asset.max[1]-asset.min[1]) as f32,(asset.max[2]-asset.min[2]) as f32,font as f32];
                for (j,b) in label.bytes().enumerate(){packed[LABEL_BASE-DYNAMIC_BASE+index*2+j/4][j%4]=b as f32;}
                if c["hologram"]==true {packed[at][2]=0.267;packed[at+1][3]=-6.;}
                else if c["text_only"]==true {
                    // Pad numbers/sample names are unlit live text, not miniature gem controls.
                    packed[at][2]=0.266;
                    packed[at+1][3]=-5.;
                } else if c["background"]==true {
                    let shape=super::panel_layout::optical_shape(w*mpp,h*mpp)?;
                    let u=shape.local_unit_m;
                    packed[at]=[center[0] as f32,center[1] as f32,0.25,u as f32];
                    packed[at+1]=[0.,0.,32.,-1.];
                    packed[at+2]=[(w*mpp/(2.*u)) as f32,(h*mpp/(2.*u)) as f32,
                        (u/(rows[35][0].min(rows[35][1]) as f64-0.000001).max(1e-12)) as f32,0.];
                }
                let low=world(x,y+h);let high=world(x+w,y);
                if c["hologram"]==true||c["text_only"]==true{wave_rows[index*WAVE_STRIDE]=[low[0]as f32,low[1]as f32,high[0]as f32,high[1]as f32];wave_rows[index*WAVE_STRIDE+1]=[(w*mpp)as f32,(h*mpp)as f32,u8::from(c["active"]==true) as f32,0.];}
                header[1][0]=header[1][0].min(low[0] as f32);header[1][1]=header[1][1].min(low[1] as f32);
                header[1][2]=header[1][2].max(high[0] as f32);header[1][3]=header[1][3].max(high[1] as f32);
            }
            if !pads.is_empty() {
                let clip=&value["rack_clip"];
                let (x,y,w,h)=(number(&clip[0])?,number(&clip[1])?,number(&clip[2])?,number(&clip[3])?);
                if w<=0.||h<=0.||[x,y,w,h].iter().any(|n|n.abs()>1e6){return Err("drum-pad clip requires bounded positive dimensions".into());}
                let low=world(x,y+h);let high=world(x+w,y);
                let clip=[low[0] as f32,low[1] as f32,high[0] as f32,high[1] as f32];
                for (i,pad) in pads.iter().enumerate() {
                    let index=handles+controls.len()+i;let at=index*3;let rect=&pad["rect"];
                    let (x,y,w,h)=(number(&rect[0])?,number(&rect[1])?,number(&rect[2])?,number(&rect[3])?);
                    let color=integer(&pad["color"])?;let state=integer(&pad["state"])?;
                    if w<=0.||h<=0.||[x,y,w,h].iter().any(|n|n.abs()>1e6)||color>=8||state>=3{return Err("invalid drum-pad appearance".into());}
                    let center=world(x+w*0.5,y+h*0.5);
                    packed[at]=[center[0] as f32,center[1] as f32,0.264,1.];
                    packed[at+1]=[color as f32,state as f32,0.,-4.];
                    packed[at+2]=[(w*mpp) as f32,(h*mpp) as f32,0.,0.];
                    // Pad appearance reuses an otherwise empty bounded preview record.
                    // No frame ABI growth and no audio/waveform operation is involved.
                    wave_rows[index*WAVE_STRIDE]=clip;
                }
                header[1][0]=header[1][0].min(clip[0]);header[1][1]=header[1][1].min(clip[1]);
                header[1][2]=header[1][2].max(clip[2]);header[1][3]=header[1][3].max(clip[3]);
            }
            header[0][0]=(count+n) as f32;header[0][3]=(handles+n) as f32;
        }
        // Normal lane/clip labels are intentionally empty. A negative first
        // word stores exact 24-bit track color without consuming waveform rows.
        for (index,color) in colors.into_iter().enumerate().take(header[0][0]as usize){
            if let Some(color)=color{packed[LABEL_BASE-DYNAMIC_BASE+index*2][0]=-((color+1)as f32);}
        }
        rows[DYNAMIC_BASE..WAVE_BASE].copy_from_slice(&packed);
        rows[HEADER..HEADER + 8].copy_from_slice(&header);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_waveform_tail_matches_replacement_for_racks_clips_and_empty_views() {
        let kit = Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view = Viewport {width:1000.,height:800.,canvas_scale:1.};
        let mut scene = json!({"canvas":[100.,100.,700.,400.],
            "start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,
            "tracks":[{"id":"lane","kind":"audio"}],
            "clips":[{"id":"audio","track":"lane","kind":"audio","start_seconds":0.,
                "duration_seconds":4.,"waveform_detail":vec![[0.,1.,0.,0.];128]},
                {"id":"midi","track":"lane","kind":"midi","start_seconds":5.,
                 "duration_seconds":3.}],
            "rack_controls":[{"rect":[100.,120.,30.,20.],"label":"ONE","text_only":true}],
            "rack_pads":[{"rect":[160.,170.,40.,40.],"color":2,"state":1}],
            "rack_clip":[100.,100.,300.,300.]});
        let mut live = vec![[0.;4];WAVE_BASE];
        let mut previous = vec![[0.;4];END];
        for case in 0..4 {
            match case {
                1 => scene["start_seconds"] = json!(20.),
                2 => scene = json!({"canvas":[100.,100.,700.,400.],"start_seconds":0.,
                    "seconds_per_width":16.,"scroll_tracks":0,"tracks":[],"clips":[]}),
                3 => scene = Value::Null,
                _ => {}
            }
            live.truncate(WAVE_BASE);
            kit.append_frame(&mut live,view,&scene).unwrap();
            kit.append(&mut previous,view,&scene).unwrap();
            assert_eq!(live.len(), END);
            assert!(live.iter().zip(&previous).all(|(a,b)| a.map(f32::to_bits)==b.map(f32::to_bits)));
            if case == 0 {
                assert_eq!(live[WAVE_BASE+3*WAVE_STRIDE][0],2.);
                assert_eq!(live[WAVE_BASE+4*WAVE_STRIDE][0],9.);
            }
            if case >= 2 { assert!(live[WAVE_BASE..].iter().all(|r| *r == [0.;4])); }
        }
    }

    #[test]
    fn rejected_timeline_leaves_no_partial_preview_in_live_packet() {
        let kit = Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view = Viewport {width:1000.,height:800.,canvas_scale:1.};
        let scene = json!({"canvas":[100.,100.,700.,400.],"start_seconds":0.,
            "seconds_per_width":16.,"scroll_tracks":0,"tracks":[],
            "clips":[{"id":"one","track":"","free_top":130.,"free_height":40.,
                "kind":"midi","start_seconds":1.,"duration_seconds":2.}],
            "rack_controls":[{"rect":[0.,0.,0.,0.]}]});
        let mut live = vec![[3.;4];WAVE_BASE];
        assert!(kit.append_frame(&mut live,view,&scene).unwrap_err().contains("rack control"));
        assert_eq!(live.len(), WAVE_BASE);
        assert!(live.iter().all(|r| *r == [3.;4]));
        kit.append_frame(&mut live,view,&Value::Null).unwrap();
        assert!(live[WAVE_BASE..].iter().all(|r| *r == [0.;4]));
    }

    #[test]
    fn clip_finish_is_a_display_selector_and_preserves_geometry(){
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view=Viewport{width:1000.,height:800.,canvas_scale:1.};
        let mut value=json!({"canvas":[100.,100.,700.,400.],"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[],"clips":[]});
        let mut light=vec![[0.;4];END];kit.append(&mut light,view,&value).unwrap();
        assert_eq!(light[HEADER+5][1],0.);
        value["clip_finish"]=json!("black-aluminum");
        let mut dark=vec![[0.;4];END];kit.append(&mut dark,view,&value).unwrap();
        assert_eq!(dark[HEADER+5][1],1.);dark[HEADER+5][1]=0.;assert_eq!(light,dark);
        value["clip_finish"]=json!("liquid-ink");
        let mut ink=vec![[0.;4];END];kit.append(&mut ink,view,&value).unwrap();
        assert_eq!(ink[HEADER+5][1],2.);ink[HEADER+5][1]=0.;assert_eq!(light,ink);
        value["liquid_ink_color"]=json!(0x175880u32);
        let mut blue=vec![[0.;4];END];kit.append(&mut blue,view,&value).unwrap();
        assert_eq!(blue[HEADER+5][3],0x175880u32 as f32);
        blue[HEADER+5][1]=0.;blue[HEADER+5][3]=light[HEADER+5][3];assert_eq!(light,blue);
    }
    #[test]
    fn track_faces_use_shared_shifted_bounds_and_keep_the_clip_gap() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view=Viewport{width:1000.,height:800.,canvas_scale:1.};
        let track=json!({"id":"a","kind":"audio","lane_height":128.});
        let height=super::super::arrangement::lane_height(&track);
        let face=super::super::track_handles::face(&track,height);
        let mut rows=vec![[0.;4];END];
        kit.append(&mut rows,view,&json!({"canvas":[100.,100.,700.,400.],
            "start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,
            "tracks":[track],"clips":[]})).unwrap();
        let pose=rows[DYNAMIC_BASE];let shape=rows[DYNAMIC_BASE+2];let mpp=1.3/view.height;
        let center_x=view.width*0.5+pose[0] as f64/mpp;
        let center_y=view.height*0.5-pose[1] as f64/mpp;
        let width=2.*shape[0] as f64*pose[3] as f64/mpp;
        let rendered_height=2.*shape[1] as f64*pose[3] as f64/mpp;
        assert!((center_x-width*0.5-120.).abs()<1e-4);
        assert!((width-face.width).abs()<1e-4);
        assert!((rendered_height-face.height).abs()<1e-4);
        assert!((center_y-(100.+RULER_HEIGHT+height*0.5)).abs()<1e-4);
        assert_eq!(super::super::arrangement::body_offset()-face.left-face.width,12.);
    }

    #[test]
    fn track_colors_follow_handles_and_clips_without_changing_waveform_or_geometry() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view=Viewport{width:1000.,height:800.,canvas_scale:1.};
        let mut value=json!({"waveform_palette":"cardinal","canvas":[100.,100.,700.,400.],"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,
            "tracks":[{"id":"a","kind":"audio","color":0x329b9cu32},{"id":"b","kind":"audio","color":0xffffffu32}],
            "clips":[{"id":"a1","track":"a","start_seconds":0.,"duration_seconds":8.,"fft_waveform":[[-0.7,0.6,-0.3,0.2,1.,0.2,0.3,375.]]},
                     {"id":"b1","track":"b","start_seconds":0.,"duration_seconds":8.,"fft_waveform":[[-0.2,0.4,-0.1,0.3,0.2,1.,0.4,900.]]}],
            "rack_controls":[{"rect":[150.,100.,40.,20.],"label":"MENU"}]});
        let mut before=vec![[0.;4];END];kit.append(&mut before,view,&value).unwrap();
        assert_eq!(before[HEADER][3],3.);
        for (i,c) in [(0,0x329b9cu32),(1,0xffffff),(3,0x329b9c),(4,0xffffff)]{
            assert_eq!(before[LABEL_BASE+i*2][0],-((c+1)as f32));
        }
        assert_eq!(before[LABEL_BASE+4][0],b'M' as f32);
        value["tracks"][0]["color"]=json!(0xb84e76u32);
        let mut after=vec![[0.;4];END];kit.append(&mut after,view,&value).unwrap();
        assert_ne!(before[LABEL_BASE],after[LABEL_BASE]);assert_ne!(before[LABEL_BASE+6],after[LABEL_BASE+6]);
        after[LABEL_BASE]=before[LABEL_BASE];after[LABEL_BASE+6]=before[LABEL_BASE+6];
        assert_eq!(before,after);
    }
    #[test]
    fn pcm24_rgb_packet_preserves_exact_bytes_for_each_channel(){
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut rows=vec![[0.;4];END];
        let value=json!({"waveform_palette":"pcm24-rgb","canvas":[100.,100.,700.,400.],"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[],
            "clips":[{"id":"c","track":"","free_top":160.,"free_height":96.,"start_seconds":0.,"duration_seconds":16.,
             "pcm_rgb_waveform":[[-0.5,0.5,-1.,1.,4194304.,12582912.,0.5,-0.5]]}]});
        kit.append(&mut rows,Viewport{width:1000.,height:800.,canvas_scale:1.},&value).unwrap();
        assert_eq!(rows[WAVE_BASE],[6.,0.,1.,1.]);
        assert_eq!(rows[WAVE_BASE+1],[-0.5,0.5,-1.,1.]);
        assert_eq!(rows[WAVE_BASE+2],[4194304.,12582912.,0.5,-0.5]);
    }
    #[test]
    fn fft_waveform_packs_full_resolution_extrema_and_colors(){
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut rows=vec![[0.;4];END];
        let fft=vec![[-0.7,0.6,-0.3,0.2,1.,0.2,0.3,375.];512];
        let value=json!({"waveform_palette":"cardinal","canvas":[100.,100.,700.,400.],"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[],
            "clips":[{"id":"c","track":"","lane":0.,"free_top":160.,"free_height":96.,"start_seconds":0.,"duration_seconds":16.,"fft_waveform":fft}]});
        kit.append(&mut rows,Viewport{width:1000.,height:800.,canvas_scale:1.},&value).unwrap();
        assert_eq!(rows[WAVE_BASE],[8.,0.,1.,512.]);
        assert_eq!(rows[WAVE_BASE+1],[-0.7,0.6,-0.3,0.2]);
        assert_eq!(rows[WAVE_BASE+1024],[1.,0.2,0.3,375.]);
        let cardinal=rows.clone();let mut rainbow=value.clone();rainbow["waveform_palette"]=json!("rainbow");
        kit.append(&mut rows,Viewport{width:1000.,height:800.,canvas_scale:1.},&rainbow).unwrap();
        for i in 0..512 {
            assert_eq!(rows[WAVE_BASE+1+i*2],cardinal[WAVE_BASE+1+i*2],"palette changed signed amplitude");
            assert_eq!(rows[WAVE_BASE][0],5.);
            assert!((0. ..=1.).contains(&rows[WAVE_BASE+2+i*2][3]));
            assert_ne!(&rows[WAVE_BASE+2+i*2][..3],&cardinal[WAVE_BASE+2+i*2][..3]);
        }

    }
    #[test]
    fn spectral_clip_packs_real_intensity_and_visible_time_range() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut rows=vec![[0.;4];END];
        let mut intensity=vec![0.;128*32];
        intensity[31*128+127]=0.9;
        let value=json!({"canvas":{"left":100.,"top":100.,"width":700.,"height":400.},
            "start_seconds":8.,"seconds_per_width":8.,"scroll_tracks":0,
            "tracks":[{"id":"one","name":"One","kind":"audio","gain":1.}],
            "clips":[{"id":"clip","track":"one","kind":"audio","start_seconds":0.,"duration_seconds":32.,
                "clip_spectrogram":{"intensity":intensity}}]});
        kit.append(&mut rows,Viewport{width:1000.,height:800.,canvas_scale:1.},&value).unwrap();
        let at=WAVE_BASE+WAVE_STRIDE;
        assert_eq!(rows[at],[3.,0.25,0.25,0.]);
        assert_eq!(rows[at+1024][3],0.9);
        assert_eq!(rows[at+1],[0.;4]);
    }
    #[test]
    fn timeline_uses_document_rows_and_authored_geometry_without_preview_tracks() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let kit = Kit::load(root).unwrap();
        kit.read_geometry(root).unwrap();
        let mut rows = vec![[0.; 4]; END];
        let view = Viewport {
            width: 1000.,
            height: 800.,
            canvas_scale: 1.,
        };
        kit.append(&mut rows,view,&json!({"canvas":{"left":100.,"top":100.,"width":700.,"height":400.},
            "start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[{"id":"one","name":"One","kind":"midi","gain":0.5}],
            "clips":[{"id":"clip","track":"one","start_seconds":4.,"duration_seconds":4.}]})).unwrap();
        assert_eq!(rows[HEADER][0], 2.);
        assert_eq!(rows[HEADER][3], 1.);
        let pose = rows[DYNAMIC_BASE + 3];
        // With no visible controls the full canvas runs from x=100 to 800.
        // A four-second clip at 4s in this 16s view occupies [275, 450].
        let expected = (275. - 500.) * 1.3 / 800.;
        assert!((pose[0] as f64 - expected).abs() < 1e-7);
        let width_px = rows[DYNAMIC_BASE + 5][0] as f64 * pose[3] as f64 * 800. / 1.3;
        assert!((width_px - 175.).abs() < 1e-4);
        kit.append(&mut rows, view, &Value::Null).unwrap();
        assert!(rows[HEADER..HEADER + 8].iter().flatten().all(|v| *v == 0.));
    }

    #[test]
    fn timeline_windowing_keeps_tape_pattern_anchored_and_selection_preserves_overlap_height() {
        let kit = Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view = Viewport {
            width: 1000.,
            height: 800.,
            canvas_scale: 1.,
        };
        let canvas = Rect {
            left: 100.,
            top: 100.,
            width: 700.,
            height: 400.,
        };
        let body = clip_body(canvas);
        let mut value = json!({"canvas":{"left":canvas.left,"top":canvas.top,"width":canvas.width,"height":canvas.height},
            "start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,
            "selected_track":"track","selected_clip":"earlier","tracks":[{"id":"track","name":"Audio","kind":"audio","gain":1.}],
            "clips":[{"id":"earlier","track":"track","start_seconds":0.,"duration_seconds":32.},
                     {"id":"later","track":"track","start_seconds":1.,"duration_seconds":24.}]});
        let mut rows = vec![[0.; 4]; END];
        let mut source_at_twelve = None::<f64>;
        for start in [2., 3., 11.9] {
            value["start_seconds"] = json!(start);
            kit.append(&mut rows, view, &value).unwrap();
            let first = DYNAMIC_BASE + rows[HEADER][3] as usize * 3;
            assert_eq!(rows[DYNAMIC_BASE+1][3],-2.,"selected handle carries blue display state");
            assert_eq!(rows[first+1][3],2.,"selected tape carries blue display state");
            assert_eq!(rows[first+4][3],1.,"other tape retains its artwork");
            let pose = rows[first];
            let phase = rows[first + 2][3] as f64;
            assert!((0.0..0.22).contains(&phase));
            assert!(
                phase > 0.001,
                "an offscreen onset must not restart its tape tile"
            );
            assert_eq!(
                pose[2],
                rows[first + 3][2],
                "selection must not override later-clip picking priority"
            );
            let x = body.left + (12. - start) / 16. * body.width;
            let world_x = (x - view.width * 0.5) * 1.3 / view.height;
            let sampled = (phase + (world_x - pose[0] as f64) / pose[3] as f64).rem_euclid(0.22);
            if let Some(expected) = source_at_twelve {
                assert!(
                    (sampled - expected).abs() < 1e-6,
                    "panning changed the tape surface at elapsed second12"
                );
            } else {
                source_at_twelve = Some(sampled);
            }
        }
    }

    #[test]
    fn timeline_rows_have_only_unlabelled_vertical_handles_and_a_ruler() {
        let kit = Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view = Viewport {
            width: 1000.,
            height: 800.,
            canvas_scale: 1.,
        };
        let mut rows = vec![[0.; 4]; END];
        kit.append(
            &mut rows,
            view,
            &json!({"canvas":{"left":100.,"top":100.,"width":700.,"height":400.},
            "start_seconds":3.,"seconds_per_width":16.,"scroll_tracks":0,
            "tracks":[{"id":"cc","name":"Envelope","kind":"cc"},
                      {"id":"midi","name":"Piano","kind":"midi","gain":1.}],"clips":[]}),
        )
        .unwrap();
        assert_eq!(rows[HEADER][3], 2., "one handle per track of any kind");
        let mpp = 1.3 / view.height;
        for instance in 0..2 {
            let pose = rows[DYNAMIC_BASE + instance * 3];
            let shape = rows[DYNAMIC_BASE + instance * 3 + 2];
            assert_eq!(rows[DYNAMIC_BASE + instance * 3 + 1][3], -1.);
            assert!((2. * shape[0] as f64 * pose[3] as f64 / mpp - 13.).abs() < 1e-4);
            assert!((2. * shape[1] as f64 * pose[3] as f64 / mpp - LANE_HEIGHT).abs() < 1e-4);
            assert_eq!(rows[LABEL_BASE + instance * 2], [-((super::super::track_color::DEFAULT+1)as f32),0.,0.,0.]);
        }
        assert_eq!(
            rows[HEADER + 2][3],
            1.,
            "seek ruler must render even with no clips"
        );
        assert!(rows[HEADER + 2][0] < rows[HEADER + 2][1]);
        assert!(rows[HEADER + 6][1] > 0. && rows[HEADER + 6][3] > 0.);
        assert!(
            rows[HEADER + 2][2] > rows[HEADER + 1][3],
            "ruler must be above lane clipping"
        );
    }
    #[test]
    fn variable_lanes_pack_handles_and_tapes_at_the_shared_bounds() {
        let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let view=Viewport{width:1000.,height:800.,canvas_scale:1.};
        let mut rows=vec![[0.;4];END];
        kit.append(&mut rows,view,&json!({"canvas":[100.,100.,700.,400.],
            "start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,
            "tracks":[{"id":"a","lane_height":112.},{"id":"b","lane_height":48.}],
            "clips":[{"id":"c","track":"b","start_seconds":0.,"duration_seconds":2.}]})).unwrap();
        assert_eq!(rows[HEADER][3],2.);
        let mpp=1.3/view.height;
        for (i,(height,center)) in [(112.,100.+RULER_HEIGHT+56.),(48.,100.+RULER_HEIGHT+112.+24.)].into_iter().enumerate(){
            let p=rows[DYNAMIC_BASE+i*3];let shape=rows[DYNAMIC_BASE+i*3+2];
            assert!((2.*shape[1] as f64*p[3] as f64/mpp-height).abs()<1e-4);
            assert!((view.height*0.5-p[1] as f64/mpp-center).abs()<1e-4);
        }
        assert_eq!(rows[DYNAMIC_BASE+7][3],1.);
        assert!((rows[DYNAMIC_BASE+6][1]-rows[DYNAMIC_BASE+3][1]).abs()<1e-6);
    }

}

#[cfg(test)]mod signed_timeline_view_tests {
 use super::*;use serde_json::json;
 #[test]fn negative_viewport_is_finite_and_keeps_clips_at_their_document_time(){
  let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let mut rows=vec![[0.;4];END];
  let view=Viewport{width:1000.,height:800.,canvas_scale:1.};
  let mut packet=json!({"canvas":{"left":100.,"top":100.,"width":700.,"height":400.},
   "start_seconds":-4.,"seconds_per_width":16.,"scroll_tracks":0,
   "tracks":[{"id":"one","name":"One","kind":"midi","gain":1.}],
   "clips":[{"id":"clip","track":"one","start_seconds":0.,"duration_seconds":4.}]});
  // Zero is one quarter of the distance from -4 to +12. An explicit
  // time axis with a visible left rail and arm controls spans [132, 760].
  for (body, zero_px) in [(Value::Null,275.),(json!([132.,200.,628.,300.]),289.)] {
   packet["bar_body"]=body;
   kit.append(&mut rows,view,&packet).unwrap();
   let pose=rows[DYNAMIC_BASE+3];
   let screen_x=pose[0] as f64*800./1.3+500.;
   assert!((screen_x-zero_px).abs()<1e-4);
   assert!(rows.iter().flatten().all(|n|n.is_finite()));
  }
 }
}

#[cfg(test)]mod drum_rack_scene_tests{
 use super::*;use serde_json::json;
 #[test]fn drum_pad_packet_preserves_all_sixteen_images_and_text_without_extra_control_bodies(){
  let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let pads:Vec<_>=(0..16).map(|i|json!({"rect":[100.+(i%4)as f64*60.,150.+(i/4)as f64*60.,50.,50.],"color":i%8,"state":i%3})).collect();
  let packet=json!({"canvas":[0.,100.,760.,375.],"seconds_per_width":16.,"start_seconds":0.,"scroll_tracks":0,"tracks":[],"clips":[],
    "rack_controls":[{"rect":[120.,178.,30.,12.],"label":"01 KICK","text_only":true}],"rack_pads":pads,"rack_clip":[100.,150.,240.,240.]});
  let mut rows=vec![[0.;4];END];
  kit.append(&mut rows,Viewport{width:760.,height:600.,canvas_scale:1.},&packet).unwrap();
  assert_eq!(rows[HEADER][0],17.);assert_eq!(rows[HEADER][3],17.);
  assert_eq!(rows[DYNAMIC_BASE+1][3],-5.);
  assert_eq!(rows[LABEL_BASE][0],b'0' as f32);
  for i in 0..16 {
   let at=DYNAMIC_BASE+(i+1)*3;
   assert_eq!(rows[at+1],[(i%8)as f32,(i%3)as f32,0.,-4.]);
   assert!((rows[at+2][0]-50.*1.3/600.).abs()<1e-6);
   assert_eq!(rows[WAVE_BASE+(i+1)*WAVE_STRIDE],rows[WAVE_BASE+WAVE_STRIDE]);
  }
  assert!(rows.iter().flatten().all(|v|v.is_finite()));
  let before=rows.clone();let mut invalid=packet;
  invalid["rack_pads"][15]["color"]=json!(8);
  assert!(kit.append(&mut rows,Viewport{width:760.,height:600.,canvas_scale:1.},&invalid).is_err());
  assert_eq!(rows,before,"invalid pad packets cannot partly mutate a frame");
 }
}

#[cfg(test)]mod drum_rack_small_canvas_tests{
 use super::*;use serde_json::json;
 #[test]fn drum_rack_remains_visible_when_no_timeline_lane_fits(){let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut rows=vec![[0.;4];END];kit.append(&mut rows,Viewport{width:960.,height:600.,canvas_scale:1.},&json!({"canvas":[220.,360.,500.,40.],"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[],"clips":[],"rack_controls":[{"rect":[220.,200.,80.,25.],"label":"DRUMS","active":true}]})).unwrap();assert_eq!(rows[HEADER][0],1.);assert_eq!(rows[HEADER][3],1.);assert_eq!(rows[LABEL_BASE][0],b'D' as f32);}
}

#[cfg(test)]mod comp_lane_tests{
 use super::*;use serde_json::json;
 #[test]fn comp_lane_handle_uses_ivory_casing_palette_with_same_gem_cut(){
  let kit=Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut rows=vec![[0.;4];END];
  kit.append(&mut rows,Viewport{width:1000.,height:800.,canvas_scale:1.},&json!({"canvas":{"left":100.,"top":100.,"width":700.,"height":400.},"start_seconds":0.,"seconds_per_width":16.,"scroll_tracks":0,"tracks":[{"id":"a","kind":"audio","lane_height":64.},{"id":"take","kind":"audio","comp_parent":"a","lane_height":96.}],"clips":[]})).unwrap();
  assert_eq!(rows[DYNAMIC_BASE+1],[0.,0.,32.,-1.]);assert_eq!(rows[DYNAMIC_BASE+4],[0.,0.,12704.,-1.]);
  assert_eq!(rows[DYNAMIC_BASE][3],rows[DYNAMIC_BASE+3][3]);assert_eq!(rows[DYNAMIC_BASE+2][0],rows[DYNAMIC_BASE+5][0]);
  assert!((rows[DYNAMIC_BASE+5][1]/rows[DYNAMIC_BASE+2][1]-1.5).abs()<1e-6);
 }
}

#[cfg(test)]
mod midi_preview_tests {
    use super::*;
    use serde_json::json;
    fn clip(notes: Value) -> Value { json!({"kind":"midi","length_quarters":8.,"notes":notes}) }
    fn note(q:f64,len:f64,pitch:f64)->Value { json!({"quarter":q,"length_quarters":len,"pitch":pitch}) }
    fn pack(clip:&Value,from:f64,span:f64)->Vec<[f32;4]> {
        let mut rows=vec![[0.;4];WAVE_STRIDE];midi_preview(clip,from,span,&mut rows).unwrap();rows
    }
    #[test] fn single_pitch_fills_height_without_stretching_time() {
        let rows=pack(&clip(json!([note(2.,1.,60.),note(4.,2.,60.)])),0.,1.);
        assert_eq!(rows[0],[9.,0.,1.,2.]);
        assert_eq!(rows[1],[0.25,0.5,0.125,1.]);
        assert_eq!(rows[3],[0.5,0.5,0.25,1.]);
    }
    #[test] fn local_range_preserves_pitch_order_and_is_transposition_invariant() {
        let a=pack(&clip(json!([note(0.,2.,60.),note(4.,2.,64.)])),0.,1.);
        let b=pack(&clip(json!([note(0.,2.,72.),note(4.,2.,76.)])),0.,1.);
        assert_eq!(a[1],b[1]);assert_eq!(a[3],b[3]);
        assert!((a[1][1]-0.1).abs()<1e-6);assert!((a[3][1]-0.9).abs()<1e-6);
        assert_eq!(a[1][3],0.2);
    }
    #[test] fn wide_pitch_ranges_keep_large_bodies_and_relative_intervals() {
        let rows=pack(&clip(json!([note(0.,1.,0.),note(2.,1.,64.),note(4.,1.,127.)])),0.,1.);
        assert_eq!(rows[1][3],0.2);assert_eq!(rows[3][3],0.2);
        assert!((rows[1][1]-0.1).abs()<1e-6);assert!((rows[5][1]-0.9).abs()<1e-6);
        assert!((rows[3][1]-(0.1+64./127.*0.8)).abs()<1e-6);
    }
    #[test] fn panning_culls_notes_without_changing_pitch_scale_or_duration() {
        let c=clip(json!([note(0.,2.,60.),note(4.,4.,64.)]));
        let full=pack(&c,0.,1.);let cropped=pack(&c,0.6,0.3);
        assert_eq!(cropped[0],[9.,0.6,0.3,1.]);assert_eq!(cropped[1],full[3]);
    }
    #[test] fn tuning_and_bends_fit_inside_clip_range() {
        let mut n=note(0.,8.,60.);n["tuning_cents"]=json!(25.);n["bend_semitones"]=json!(2.);
        let rows=pack(&clip(json!([n])),0.,1.);
        assert!((rows[1][1]-1./6.).abs()<1e-6);
        assert!((rows[2][1]-2./3.).abs()<1e-6);
        assert!((rows[1][1]+rows[2][1]+rows[1][3]/2.-1.).abs()<1e-6);
    }
    #[test] fn empty_and_dense_clips_are_bounded_and_invalid_notes_are_rejected() {
        assert_eq!(pack(&clip(json!([])),0.,1.)[0][3],0.);
        let notes:Vec<_>=(0..2048).map(|i|note(i as f64/256.,1./256.,(i%128)as f64)).collect();
        let rows=pack(&clip(json!(notes)),0.,1.);assert_eq!(rows[0][3],512.);
        assert!(rows.iter().flatten().all(|v|v.is_finite()));
        assert!(midi_preview(&clip(json!([note(7.,2.,60.)])),0.,1.,&mut vec![[0.;4];WAVE_STRIDE]).is_err());
    }
}
