//! CC components are ordinary, simultaneously active automation tracks.
//! Only the arrangement projection collapses them; playback keeps every owner.
use super::document::{Content, State, Track};
use serde_json::{Value, json};

pub(crate) const COLORS: [[f64; 3]; 7] = [
    [1., 0.12, 0.10], [1., 0.46, 0.04], [1., 0.88, 0.06],
    [0.18, 0.86, 0.25], [0.10, 0.48, 1.], [0.34, 0.20, 0.82],
    [0.74, 0.24, 1.],
];
const NAMES: [&str; 7] = ["Red", "Orange", "Yellow", "Green", "Blue", "Indigo", "Violet"];

pub(super) fn children(s: &State, parent: &str) -> Vec<String> {
    s.track_order.iter().filter(|id| s.tracks[*id].cc_comp_parent.as_deref() == Some(parent)).cloned().collect()
}
pub(super) fn group_order(s: &State, order: &[String]) -> Vec<String> {
    order.iter().filter(|id| s.tracks[*id].cc_comp_parent.is_none()).flat_map(|id| {
        std::iter::once(id.clone()).chain(order.iter().filter(|child| s.tracks[*child].cc_comp_parent.as_deref() == Some(id)).cloned())
    }).collect()
}
pub(super) fn decorate(s: &State, track: &Track, value: &mut Value) {
    let parent = track.cc_comp_parent.as_deref().unwrap_or(&track.id);
    let lanes = children(s, parent);
    if lanes.is_empty() { return; }
    let index = if track.id == parent { 0 } else { lanes.iter().position(|id| id == &track.id).unwrap() + 1 };
    value["color"] = json!(s.tracks[parent].color);
    value["cc_comp_parent"] = json!(parent);
    value["cc_comp_index"] = json!(index);
    value["cc_comp_expanded"] = json!(s.tracks[parent].cc_comp_expanded);
    value["cc_comp_children"] = json!(lanes);
    value["cc_color"] = json!(COLORS[index]);
}
pub(super) fn command(s: &mut State, input: &Value) -> Result<Value, String> {
    let id = input["id"].as_str().ok_or("CC track required")?;
    let track = s.tracks.get(id).filter(|t| t.kind == "cc").ok_or("CC comp requires a CC track")?;
    let parent = track.cc_comp_parent.clone().unwrap_or_else(|| id.into());
    let lanes = children(s, &parent);
    match input["action"].as_str() {
        Some("toggle_lanes") => {
            let root = s.tracks.get_mut(&parent).unwrap();
            root.cc_comp_expanded = !root.cc_comp_expanded;
        }
        Some("new") => {
            if lanes.len() >= 6 { return Err("CC comp has seven rows; no more lanes can be added".into()); }
            if s.tracks.len() >= 64 { return Err("track capacity reached".into()); }
            // A new component starts with the fundamental's shape, but its own
            // identity and disconnected target. It never overwrites a target
            // merely because the user has added an editing lane.
            let originals = s.clip_order.iter().filter_map(|id| s.clips.get(id)).filter(|c| c.track == parent).cloned().collect::<Vec<_>>();
            if s.clips.len() + s.audio_playlists.extra_count() + originals.len() > super::limits::CLIPS {
                return Err("CC comp exceeds document clip capacity".into());
            }
            let points = |c: &super::document::Clip| match &c.content { Content::Cc { points, .. } => points.len(), _ => 0 };
            if s.clips.values().map(points).sum::<usize>() + originals.iter().map(points).sum::<usize>() > super::limits::DOCUMENT_POINTS {
                return Err("CC comp exceeds document CC point capacity".into());
            }
            let child = (1..).map(|n| format!("cc-component-{n}")).find(|id| !s.tracks.contains_key(id) && !s.buses.contains(id) && !s.plugins.has_track(id, false)).unwrap();
            let mut added = s.tracks[&parent].clone();
            added.id = child.clone();
            while added.name.len() > 100 { added.name.pop(); }
            added.name = format!("{} · {}", added.name, NAMES[lanes.len() + 1]);
            added.cc_comp_parent = Some(parent.clone());
            added.cc_comp_expanded = false;
            added.cc_lane = super::track_io::CcLane::None;
            added.cc_device_slot = 0;
            added.cc_parameter_slot = 0;
            added.gain_target = None;
            added.io.arm_mode = 0;
            s.tracks.insert(child.clone(), added);
            let position = s.track_order.iter().position(|id| id == lanes.last().unwrap_or(&parent)).unwrap() + 1;
            s.track_order.insert(position, child.clone());
            for mut clip in originals {
                clip.id = (1..).map(|n| format!("cc-curve-{n}")).find(|id| !s.clips.contains_key(id) && !s.audio_playlists.contains(id)).unwrap();
                clip.track = child.clone();
                s.clip_order.push(clip.id.clone());
                s.clips.insert(clip.id.clone(), clip);
            }
            s.tracks.get_mut(&parent).unwrap().cc_comp_expanded = true;
        }
        _ => return Err("unknown CC comp action".into()),
    }
    Ok(s.changed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::document::dispatch;
    fn edit(s: &mut State, hook: &str, mut input: Value) -> Result<Value, String> {
        input["document_revision"] = json!(s.revision); dispatch(s, hook, &input)
    }
    fn fixture() -> State {
        let mut s = State::default();
        edit(&mut s, "PutTrack", json!({"id":"cc","name":"Control","kind":"cc"})).unwrap();
        edit(&mut s, "PutClip", json!({"id":"curve","track":"cc","kind":"cc","start_seconds":0.,"duration_seconds":4.,"points":[{"offset_seconds":0.,"value":0.2},{"offset_seconds":4.,"value":0.8}]})).unwrap();
        s
    }
    #[test]
    fn cc_comp_all_targets_remain_active_when_collapsed() {
        let mut s=fixture();
        edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"new"})).unwrap();
        let child=children(&s,"cc")[0].clone();
        for (id,param) in [("cc",0),(child.as_str(),1)] {
            edit(&mut s,"SetTrackMix",json!({"id":id,"cc_action":"target_lane"})).unwrap();
            edit(&mut s,"SetTrackMix",json!({"id":id,"cc_action":"target_param_pick","cc_parameter_slot":param})).unwrap();
        }
        let before=super::super::stage_lighting::evaluate(&s,2.);
        assert_eq!(before[0][3],0.5);assert_eq!(before[0][0],0.5);
        edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"toggle_lanes"})).unwrap();
        assert_eq!(super::super::stage_lighting::evaluate(&s,2.),before);
        edit(&mut s,"ReorderTracks",json!({"ids":[child,"cc"]})).unwrap();
        assert_eq!(s.track_order[0],"cc");
    }
    #[test]
    fn cc_comp_independent_owners_limit_collapse_and_undo() {
        let mut s = fixture();
        edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"new"})).unwrap();
        let child=children(&s,"cc")[0].clone();
        assert_eq!(s.clips.len(),2);assert!(s.tracks[&child].gain_target.is_none());
        let copy=s.clip_order[1].clone();
        edit(&mut s,"PutClip",json!({"id":copy,"track":child,"kind":"cc","start_seconds":0.,"duration_seconds":4.,"points":[{"offset_seconds":0.,"value":0.9}]})).unwrap();
        assert!(matches!(&s.clips["curve"].content,Content::Cc{points,..} if points[0].value==0.2));
        edit(&mut s,"AudioPlaylist",json!({"id":child,"action":"toggle_lanes"})).unwrap();
        assert!(!s.tracks["cc"].cc_comp_expanded);assert_eq!(s.clips.len(),2);
        for _ in 1..6 {edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"new"})).unwrap();}
        let revision=s.revision;
        assert!(edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"new"})).is_err());
        assert_eq!(s.revision,revision);assert_eq!(children(&s,"cc").len(),6);
        edit(&mut s,"Undo",json!({})).unwrap();assert_eq!(children(&s,"cc").len(),5);
        edit(&mut s,"Redo",json!({})).unwrap();assert_eq!(children(&s,"cc").len(),6);
        edit(&mut s,"RemoveTrack",json!({"id":"cc"})).unwrap();assert!(s.tracks.is_empty());assert!(s.clips.is_empty());
        edit(&mut s,"Undo",json!({})).unwrap();assert_eq!(s.tracks.len(),7);assert_eq!(s.clips.len(),7);
    }
}

/// Project live owners into expanded rows or a shared collapsed row.
pub(crate) fn project(tracks: &mut Vec<Value>, clips: &mut [Value]) {
    let source = tracks.clone();
    for clip in clips {
        let Some(track) = source.iter().find(|t| t["id"] == clip["track"]) else { continue; };
        if let Some(parent) = track["cc_comp_parent"].as_str() {
            clip["cc_color"] = track["cc_color"].clone();
            clip["cc_owner"] = clip["track"].clone();
            clip["cc_line_width"] = json!(10.5);
            if track["cc_comp_expanded"] != true {
                clip["track"] = json!(parent);
                let count=track["cc_comp_children"].as_array().map_or_else(||source.iter().filter(|t|t["cc_comp_parent"]==parent&&t["id"]!=parent).count(),Vec::len)+1;
                let width=10.5/count as f64;
                clip["cc_line_width"]=json!(width);
                clip["cc_display_offset"]=json!((track["cc_comp_index"].as_f64().unwrap_or(0.)-(count as f64-1.)*0.5)*width);
            }
        }
    }
    tracks.clear();
    for parent in source.iter().filter(|t| t["cc_comp_parent"].as_str().is_none_or(|id| t["id"] == id)) {
        tracks.push(parent.clone());
        if parent["cc_comp_expanded"] == true {
            for child in source.iter().filter(|t| t["cc_comp_parent"] == parent["id"] && t["id"] != parent["id"]) {
                let mut row = child.clone();
                row["comp_parent"] = parent["id"].clone();
                tracks.push(row);
            }
        }
    }
}

/// Shape-preserving cubic display segments. Tangents flatten at reversals, so
/// the rainbow rounds through its points without inventing overshoot. This is
/// presentation geometry; stored CC points and automation evaluation are owned
/// by Automation.rs.
pub(crate) fn display_curves(points: &[[f64; 2]]) -> Vec<[[f64; 2]; 3]> {
    if points.len() < 2 { return Vec::new(); }
    let slopes=points.windows(2).map(|p| {
        let dx=p[1][0]-p[0][0];
        if dx>1e-9 {(p[1][1]-p[0][1])/dx}else{0.}
    }).collect::<Vec<_>>();
    let tangent=|i:usize| {
        if i==0 {return slopes[0];}
        if i==points.len()-1 {return slopes[i-1];}
        let a=slopes[i-1];let b=slopes[i];
        super::automation::rounded_tangent(a,b)
    };
    points.windows(2).enumerate().map(|(i,p)| {
        let third=(p[1][0]-p[0][0])/3.;
        [[p[0][0]+third,p[0][1]+tangent(i)*third],
         [p[1][0]-third,p[1][1]-tangent(i+1)*third],p[1]]
    }).collect()
}

#[cfg(test)]
mod curve_tests {
    use super::*;
    #[test]
    fn cc_comp_display_curves_round_peaks_and_keep_endpoints() {
        let points=[[0.,0.],[1.,1.],[2.,0.],[3.,0.]];
        let curves=display_curves(&points);
        assert_eq!(curves.len(),3);
        assert_eq!(display_value(&points,1.),1.);
        assert!(display_value(&points,0.25)>0.25);
        for step in 0..=300 {assert!((0.0..=1.0).contains(&display_value(&points,step as f64/100.)));}
        assert_eq!(curves[0][1][1],1.);assert_eq!(curves[1][0][1],1.);
        for (segment,ends) in curves.iter().zip(points.windows(2)) {
            assert_eq!(segment[2],ends[1]);
            for control in segment {assert!((ends[0][1].min(ends[1][1])..=ends[0][1].max(ends[1][1])).contains(&control[1]));}
        }
        assert!(display_curves(&[]).is_empty());
        assert_eq!(display_curves(&[[0.,0.],[0.,1.]])[0][2],[0.,1.]);
    }
}

pub(crate) fn display_value(points: &[[f64; 2]], x: f64) -> f64 {
    let Some(first)=points.first() else { return 0.5; };
    if x<=first[0] {return first[1];}
    let curves=display_curves(points);
    for (start,segment) in points.iter().zip(curves) {
        let end=segment[2];
        if x>end[0] || end[0]<=start[0] {continue;}
        let t=((x-start[0])/(end[0]-start[0])).clamp(0.,1.);let u=1.-t;
        return u*u*u*start[1]+3.*u*u*t*segment[0][1]+3.*u*t*t*segment[1][1]+t*t*t*end[1];
    }
    points.last().unwrap()[1]
}
