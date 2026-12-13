//! Versioned self-contained sessions. Only control-side code enters this module.
use super::{
    document::{Clip, State, Track},
    playback::Source,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::base_system::layer_one::plugin_connection_system::PreservedPluginMode;
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
};
#[cfg(any(target_os="ios",test))]
#[path="ProjectMerge.rs"]
mod merge;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    tracks: BTreeMap<String, Track>,
    track_order: Vec<String>,
    clips: BTreeMap<String, Clip>,
    clip_order: Vec<String>,
    sources: BTreeMap<String, Source>,
    buses: super::buses::Buses,
    #[serde(default,skip_serializing_if="Value::is_null")]
    summer: Value,
    playlists: super::audio_playlists::State,
    timing: super::musical_time::Timing,
    zero: f64,
    treatments: BTreeMap<String, super::clip_treatment::Treatment>,
    warp: BTreeMap<String, super::warp_treatment::Entry>,
    drums: Vec<super::drum_rack::Channel>,
    drum_bpm: f64,
    drum_instances: BTreeMap<String, usize>,
    #[serde(default)]
    drum_page: Option<usize>,
    #[serde(default)]
    drum_instance_pages: BTreeMap<String, usize>,
    plugins: Vec<Value>,
    frozen: BTreeMap<String, super::track_freeze::Frozen>,
}
fn idle(s: &State) -> Result<(), String> {
    if s.recording.status()["recording"] == true
        || s.recording.status()["pending_frames"].as_u64().unwrap_or(0) > 0
        || s.recording.midi.pending()
        || s.freeze.busy()
        || s.export_active()
    {
        return Err(
            "Stop recording/export and finish freezing before saving or opening a project".into(),
        );
    }
    Ok(())
}
fn plugin_owner_kind<'a>(s: &'a State, track: &str, row: &'a Value) -> &'a str {
    // Freeze temporarily presents a MIDI instrument track as an audio track.
    if row["instrument"] == true && s.freeze.frozen(track) {
        return "midi";
    }
    s.tracks.get(track).map(|t| t.kind.as_str())
        .or_else(|| s.buses.rows.iter().find(|b| b.id == track).map(|b| b.kind.as_str()))
        .unwrap_or_else(|| {
            // Track deletion retains the insert so a later undo can restore it.
            if row["instrument"] == true {
                "midi"
            } else {
                row["owner_kind"].as_str().unwrap_or("audio")
            }
        })
}
fn capture(s: &State) -> Result<Project, String> {
    idle(s)?;
    let plugins = capture_plugins(s)?;
    Ok(Project {
        version: 1,
        tracks: s.tracks.clone(),
        track_order: s.track_order.clone(),
        clips: s.clips.clone(),
        clip_order: s.clip_order.clone(),
        sources: s.sources.clone(),
        buses: s.buses.clone(),
        summer:s.timeline_summer.borrow().snapshot(),
        playlists: s.audio_playlists.clone(),
        timing: s.musical_time.clone(),
        zero: s.timeline_zero_seconds,
        treatments: s.clip_treatments.clone(),
        warp: s.warp.entries.clone(),
        drums: s.drum_rack.channels.clone(),
        drum_bpm: s.drum_rack.bpm,
        drum_instances: s.drum_rack.instances.clone(),
        drum_page: Some(s.drum_rack.page),
        drum_instance_pages: s.drum_rack.instance_pages.clone(),
        frozen: s.freeze.frozen.clone(),
        plugins,
    })
}
fn capture_plugins(s: &State) -> Result<Vec<Value>, String> {
    let preserved=s.plugins.remote_rows();
    let status=if preserved.is_some(){Value::Null}else{s.plugins.status()};
    let mut plugins = preserved.unwrap_or_default();
    for row in status["inserts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        #[cfg(target_os="ios")]
        if row["remote"]==true && let Some(original)=s.plugins.mobile.borrow().rows.iter().find(|r|r.meta["id"]==row["id"]).map(|r|r.meta.clone()){
            plugins.push(original);continue;
        }
        let mut row = row.clone();
        row["owner_kind"] = json!(plugin_owner_kind(s, row["track"].as_str().unwrap_or(""), &row));
        row["saved_state"] =
            s.plugins.command(&json!({"op":"save","id":row["id"]}))?["state"].clone();
        plugins.push(row);
    }
    Ok(plugins)
}
fn atomic_write(path: &Path, p: &Project) -> Result<(), String> {
    let parent = path.parent().ok_or("Project needs a parent folder")?;
    let temp = parent.join(format!(
        ".wormwood-{}-{}.tmp",
        crate::platform_runtime::process_id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, p).map_err(|e| e.to_string())?;
        f.flush()
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        std::fs::rename(&temp, path).map_err(|e| e.to_string())?;
        crate::platform_runtime::sync_parent_directory(parent).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}
// Validate identities and opaque state without loading a plug-in or following
// any filesystem path. The offline and browser copies retain the JSON rows.
#[cfg(any(target_os="ios",target_os="wasi",test))]
fn validate_plugin_rows(rows:&[Value],s:&State)->Result<(),String>{
    const SAFE_ID:u64=9_007_199_254_740_991;
    if rows.len()>256{return Err("Project exceeds 256 plug-in inserts".into());}
    let mut ids=std::collections::BTreeSet::new();let mut total=0usize;
    for row in rows {
        let id=row["id"].as_u64().filter(|id|*id>0&&*id<=SAFE_ID).ok_or("Invalid plug-in identity")?;
        if !row.is_object()||!ids.insert(id){return Err("Duplicate or invalid plug-in identity".into());}
        let track=row["track"].as_str().filter(|v|!v.is_empty()&&v.len()<=128&&!v.chars().any(char::is_control)).ok_or("Invalid plug-in owner")?;
        if !s.tracks.contains_key(track)&&!s.buses.rows.iter().any(|b|b.id==track)&&!matches!(row["owner_kind"].as_str(),Some("audio"|"midi"|"cc"|"cc3d"|"matrix"|"mix"|"channel")){return Err("Plug-in owner is missing".into());}
        if row.get("chain").is_some_and(|v|!matches!(v.as_str(),Some("playback"|"preamp"))){return Err("Invalid plug-in chain".into());}
        let format=row["format"].as_str().ok_or("Missing plug-in format")?;
        if !matches!(format,"Stock"|"VST3"|"VST2"|"CLAP"|"Audio Unit"){return Err("Unsupported plug-in format".into());}
        let stock=row["stock"].as_bool().ok_or("Invalid stock plug-in flag")?;
        if stock!=(format=="Stock")||row["instrument"].as_bool().is_none()||row["bypassed"].as_bool().is_none(){return Err("Invalid plug-in metadata".into());}
        if !stock&&row["plugin_id"].as_str().is_none_or(|v|v.is_empty()||v.len()>1024||v.chars().any(char::is_control)){return Err("Invalid plug-in identifier".into());}
        if row["name"].as_str().is_none_or(|v|v.is_empty()||v.len()>1024||v.chars().any(char::is_control)){return Err("Invalid plug-in name".into());}
        let bytes=row["saved_state"].as_array().ok_or("Missing saved plug-in state")?;
        if bytes.len()>16*1024*1024||bytes.iter().any(|v|v.as_u64().is_none_or(|n|n>255)){return Err("Invalid saved plug-in state".into());}
        total=total.checked_add(serde_json::to_vec(row).map_err(|e|e.to_string())?.len()).ok_or("Plug-in state size overflow")?;
        if total>64*1024*1024{return Err("Project plug-in state exceeds 64 MiB".into());}
    }
    Ok(())
}
fn restore(p: Project, root: &str) -> Result<State, String> {
    let preserve = if cfg!(target_os="ios") {
        Some(PreservedPluginMode::OfflineDesktop)
    } else if cfg!(target_os="wasi") {
        Some(PreservedPluginMode::Browser)
    } else {
        None
    };
    restore_mode(p,root,preserve)
}

#[cfg(target_os="ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ww_ios_sync_project(
    input: *const u8, len: usize, source: *const u8, source_len: usize,
    destination: *const std::ffi::c_char,
) -> bool {
    if input.is_null() || len == 0 || len > 72 * 1024 * 1024 || destination.is_null()
        || source_len > 64 * 1024 * 1024 || (!source.is_null() && source_len == 0)
    { return false; }
    std::panic::catch_unwind(|| -> Result<(), String> {
        let bytes = unsafe { std::slice::from_raw_parts(input, len) };
        let (project, output) = if source.is_null() {
            #[derive(Deserialize)]
            struct Download { project: Project }
            let Download { project } = serde_json::from_slice(bytes).map_err(|e|e.to_string())?;
            let output = serde_json::to_vec(&project).map_err(|e|e.to_string())?;
            if output.len() > 64 * 1024 * 1024 { return Err("Project is too large".into()); }
            (project, output)
        } else {
            #[derive(Deserialize)]
            struct Base<'a> { session_id: &'a str, revision: u64 }
            #[derive(Serialize)]
            struct Upload<'a> { session_id: &'a str, revision: u64, project: &'a Project }
            let base: Base<'_> = serde_json::from_slice(bytes).map_err(|e|e.to_string())?;
            let project = serde_json::from_slice(unsafe { std::slice::from_raw_parts(source, source_len) })
                .map_err(|e|e.to_string())?;
            let output = serde_json::to_vec(&Upload { session_id: base.session_id, revision: base.revision, project: &project })
                .map_err(|e|e.to_string())?;
            if output.len() > 72 * 1024 * 1024 { return Err("Project is too large".into()); }
            (project, output)
        };
        // Foundation is used only for the revision metadata. The engine's
        // serializer retains the exact authored insert JSON on both transfers.
        restore(project, ".")?;
        let path = unsafe { std::ffi::CStr::from_ptr(destination) }.to_str().map_err(|e|e.to_string())?;
        std::fs::write(path, output).map_err(|e|e.to_string())
    }).is_ok_and(|result|result.is_ok())
}

#[cfg(target_os="ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ww_ios_plan_sync_review(
    ancestor: *const std::ffi::c_char, phone: *const std::ffi::c_char,
    desktop: *const std::ffi::c_char, request: *const u8, len: usize,
    directory: *const std::ffi::c_char,
) -> bool {
    if phone.is_null() || desktop.is_null() || request.is_null() || directory.is_null()
        || len == 0 || len > 512 * 1024 { return false; }
    let read = |path| -> Result<Vec<u8>, String> {
        use std::io::Read;
        let path = unsafe { std::ffi::CStr::from_ptr(path) }.to_str().map_err(|e|e.to_string())?;
        let mut bytes = Vec::new();
        const LIMIT: u64 = 64 * 1024 * 1024;
        std::fs::File::open(path).map_err(|_|"The saved project could not be opened.")?
            .take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_|"The saved project could not be read.")?;
        if bytes.len() as u64 > LIMIT { return Err("Project exceeds the sync size limit.".into()); }
        Ok(bytes)
    };
    std::panic::catch_unwind(|| -> Result<(), String> {
        let path = unsafe { std::ffi::CStr::from_ptr(directory) }.to_str().map_err(|e|e.to_string())?;
        let directory = Path::new(path);
        let result = (|| {
            let request = serde_json::from_slice(unsafe { std::slice::from_raw_parts(request, len) })
                .map_err(|_|"The review choices could not be read.")?;
            let ancestor = if ancestor.is_null() { None } else { read(ancestor).ok() };
            let phone = read(phone)?;
            let desktop = read(desktop)?;
            merge::plan(ancestor.as_deref(), &phone, &desktop, &request, |bytes| {
                serde_json::from_slice::<Project>(bytes).ok().is_some_and(|project| restore(project, ".").is_ok())
            })
        })().unwrap_or_else(merge::Plan::failure);
        if let Some(project) = &result.project {
            std::fs::write(directory.join("candidate.wormwood"), project).map_err(|e|e.to_string())?;
        }
        let json = serde_json::to_vec(&result).map_err(|e|e.to_string())?;
        std::fs::write(directory.join("plan.json"), json).map_err(|e|e.to_string())
    }).is_ok_and(|result| result.is_ok())
}
fn restore_mode(p: Project, root: &str, preserve_plugins:Option<PreservedPluginMode>) -> Result<State, String> {
    if p.version != 1 {
        return Err("Unsupported project version".into());
    }
    if !p.zero.is_finite()
        || !(0. ..=86400.).contains(&p.zero)
        || !p.timing.map.bpm.is_finite()
        || !(20. ..=400.).contains(&p.timing.map.bpm)
        || !p.timing.map.sample_rate.is_finite()
        || !(8000. ..=192000.).contains(&p.timing.map.sample_rate)
        || p.timing.map.regions.iter().any(|r| !r.valid())
        || p.buses
            .rows
            .iter()
            .any(|b| b.input > 3 || b.destination > 3 || !b.gain.is_finite())
        || !p.drum_bpm.is_finite() || !(1. ..=1000.).contains(&p.drum_bpm)
        || p.drums.len()>16 || p.drum_page.is_some_and(|page|page>=4)
        || p.drum_instances.values().any(|i| *i >= p.drums.len())
        || p.drum_instance_pages.iter().any(|(id,page)|*page>=4 || !p.drum_instances.contains_key(id))
        || p.drums.iter().any(|c|c.color>=8 || !c.volume.is_finite() || !(0. ..=1.).contains(&c.volume)
            || p.tracks.get(&c.track).is_some_and(|t|t.kind!="midi" && !p.frozen.contains_key(&c.track))
            || !c.sample_start.is_finite() || c.sample_start<0.
            || c.sample_end.is_some_and(|end|!end.is_finite()||end<=c.sample_start)
            || c.source.as_ref().is_some_and(|id|p.sources.get(id).is_none_or(|source|{
                let duration=source.samples.len()as f64/source.channels as f64/source.sample_rate as f64;
                c.sample_start>=duration || c.sample_end.is_some_and(|end|end>duration)
            })))
        || p.drums.iter().map(|c|&c.track).collect::<std::collections::BTreeSet<_>>().len()!=p.drums.len()
        || p.drum_instances.iter().any(|(id,index)|{
            let track=&p.drums[*index].track;
            !p.clips.get(id).is_some_and(|clip|&clip.track==track)
                && !p.frozen.get(track).is_some_and(|frozen|frozen.originals.iter().any(|clip|&clip.id==id && &clip.track==track))
        })
    {
        return Err("Invalid project timing, routing or drum data".into());
    }
    if p.tracks.len() > 256
        || p.clips.len() > 512
        || p.sources.len() > 256
        || p.track_order.len() != p.tracks.len()
        || p.clip_order.len() != p.clips.len()
    {
        return Err("Invalid project document size".into());
    }
    let mut s = State::default();
    s.tracks = p.tracks;
    s.track_order = p.track_order;
    s.clips = p.clips;
    s.clip_order = p.clip_order;
    s.sources = p.sources;
    s.buses = p.buses;
    s.timeline_summer=crate::timeline_summer::Summer::from_state(p.summer).into();
    s.audio_playlists = p.playlists;
    s.musical_time = p.timing;
    s.timeline_zero_seconds = p.zero;
    s.clip_treatments = p.treatments;
    s.warp.entries = p.warp;
    s.drum_rack.channels = p.drums;
    s.drum_rack.bpm = p.drum_bpm;
    s.drum_rack.instances = p.drum_instances;
    s.drum_rack.page = p.drum_page.unwrap_or(0);
    s.drum_rack.instance_pages = p.drum_instance_pages;
    for (index,channel) in s.drum_rack.channels.iter_mut().enumerate() {
        if p.drum_page.is_none() {channel.patterns[0]=channel.steps;channel.color=index%8;}
        channel.steps=channel.patterns[s.drum_rack.page];
    }
    s.freeze.frozen = p.frozen;
    if s.tracks.values().any(|t|t.color>0xffffff){return Err("Invalid project track color".into());}
    if s.track_order
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != s.tracks.len()
        || s.track_order
            .iter()
            .any(|k| s.tracks.get(k).is_none_or(|t| t.id != *k))
        || s.clip_order
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != s.clips.len()
        || s.clip_order
            .iter()
            .any(|k| s.clips.get(k).is_none_or(|c| c.id != *k))
    {
        return Err("Invalid project ordering".into());
    }
    for source in s.sources.values() {
        if !(8000..=192000).contains(&source.sample_rate)
            || !(1..=2).contains(&source.channels)
            || source.samples.len() % source.channels != 0
            || source.samples.iter().any(|v| !v.is_finite())
        {
            return Err("Invalid project audio source".into());
        }
    }
    for clip in s.clips.values_mut() {
        if let Some(w)=&clip.window{if !w.offset.is_finite()||!w.duration.is_finite()||w.offset<0.||w.duration<=0.||w.duration>86400.{return Err("Invalid project clip window".into())}}
        if let Some([a,b])=clip.loop_range{if !a.is_finite()||!b.is_finite()||a<0.||b<=a{return Err("Invalid project clip loop".into())}}

        if let super::document::Content::Meter{frames,rate,numerator,denominator}=&clip.content {
            if *frames==0 || !(8000..=192000).contains(rate) || !(1..=32).contains(numerator) || ![1,2,4,8,16,32].contains(denominator)
                || !s.tracks.get(&clip.track).is_some_and(|t|t.kind=="meter"){return Err("Invalid project meter ruler".into());}
        }

        if let super::document::Content::Cc3d {duration,generator}=&mut clip.content {
            *generator=super::automation_3d::parse(&generator.snapshot(),*duration)?;
            if !s.tracks.get(&clip.track).is_some_and(|track|track.kind=="cc3d"){return Err("3D CC clip requires a 3D CC track".into());}
        }
        if !clip.start.is_finite()
            || clip.start < 0.
            || !clip.duration().is_finite()
            || clip.duration() <= 0.
            || clip.start + clip.duration() > 86400.
            || (!clip.track.is_empty() && !s.tracks.contains_key(&clip.track))
        {
            return Err("Invalid project clip".into());
        }
        if let super::document::Content::Audio { source, .. } = &clip.content {
            if !s.sources.contains_key(source) {
                return Err("Missing project audio source".into());
            }
        }
    }
    // A saved manual edit can retain an old pattern association. Detach it
    // before any rack command can replace the user's MIDI with the page pattern.
    s.drum_rack.reconcile_instances(&s.clips,&s.freeze.frozen);
    s.audio_playlists.validate_project(&s)?;
    super::clip_treatment::rebind_project(&mut s)?;
    super::warp_timing::ensure(&mut s)?;
    super::warp_treatment::validate_project(&s)?;
    #[cfg(any(target_os="ios",target_os="wasi",test))]
    if let Some(mode)=preserve_plugins {
        validate_plugin_rows(&p.plugins,&s)?;
        #[cfg(target_os="ios")]
        if mode==PreservedPluginMode::OfflineDesktop{
            s.plugins.mobile.borrow_mut().load_project(p.plugins,s.musical_time.map.sample_rate as u32)?;
            return Ok(s);
        }
        s.plugins.restore_preserved_rows(p.plugins,mode);
        return Ok(s);
    }
    #[cfg(not(any(target_os="ios",target_os="wasi",test)))]let _=preserve_plugins;
    let catalog = if p.plugins.iter().any(|r| r["stock"] != true) {
        s.plugins.command(&json!({"op":"scan","root":root,"user_root":super::audio_library::user_root(Path::new(root))}))?
    } else {
        s.plugins.status()
    };
    for row in p.plugins {
        let track = row["track"].as_str().ok_or("Invalid plugin track")?;
        let kind = plugin_owner_kind(&s, track, &row);
        let mut q = json!({"op":"add","track":track,"track_kind":kind,"chain":row["chain"].as_str().unwrap_or("playback"),"sample_rate":s.musical_time.map.sample_rate as u32});
        if row["stock"] == true {
            q["stock"] = json!(row["plugin_id"].as_str().unwrap_or("LShaping"))
        } else {
            let found = catalog["catalog"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["plugin_id"] == row["plugin_id"] && r["format"] == row["format"])
                .ok_or("Project plugin unavailable; current session has been kept")?;
            q["index"] = found["index"].clone();
        }
        if let Some(id)=row["id"].as_u64(){q["restore_id"]=json!(id);}
        let added = s.plugins.command(&q)?;
        let id = added["inserts"]
            .as_array()
            .and_then(|a| if q["restore_id"].is_number(){a.iter().find(|r|r["id"]==q["restore_id"])}else{a.last()})
            .ok_or("Project plugin creation failed")?["id"]
            .clone();
        s.plugins
            .command(&json!({"op":"restore","id":id,"state":row["saved_state"]}))?;
        if row["stock"] != true {
            s.plugins
                .command(&json!({"op":"bypass","id":id,"value":row["bypassed"]}))?;
        }
    }
    Ok(s)
}
fn read_session(path: &Path, root: &str) -> Result<State, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if f.metadata().map_err(|e| e.to_string())?.len() > 2_147_483_648 {
        return Err("Project exceeds 2 GiB file limit".into());
    }
    let p: Project = serde_json::from_reader(std::io::BufReader::new(f))
        .map_err(|e| format!("Invalid project: {e}"))?;
    restore(p, root)
}

pub(crate) fn dispatch(s: &mut State, hook: &str, v: &Value) -> Result<Value, String> {
    idle(s)?;
    s.require_revision(v)?;
    let path = PathBuf::from(v["path"].as_str().ok_or("Project path required")?);
    if !path.is_absolute() {
        return Err("Project path must be absolute".into());
    }
    if hook == "ProjectSave" {
        atomic_write(&path, &capture(s)?)?;
        return Ok(json!({"path":path,"revision":s.revision,"saved":true}));
    }
    let mut next = read_session(&path, v["root"].as_str().unwrap_or("."))?;
    next.revision = s.revision.checked_add(1).ok_or("Revision exhausted")?;
    *s = next;
    Ok(json!({"path":path,"revision":s.revision,"opened":true}))
}

#[cfg(target_os="macos")]
pub(crate) fn shared_busy(state: &State) -> bool {
    idle(state).is_err() || state.undo.status()["transaction_depth"] != 0
}

#[cfg(target_os="macos")]
pub(crate) fn install_shared(
    owner: &super::Owner, project: &Value, expected: u64,
    commit: impl FnOnce() -> Result<u64,String>,
) -> Result<(u64,u64),String> {
    let mut incoming = Project::deserialize(project).map_err(|error| format!("Invalid shared project: {error}"))?;
    let plugins = std::mem::take(&mut incoming.plugins);
    let mut next = restore(incoming, ".")?;
    owner.with(|current| {
        if current.revision != expected || shared_busy(current) {
            return Err("The desktop started editing. Your changes are still on your device.".into());
        }
        if plugins != capture_plugins(current)? {
            return Err("Desktop plug-in settings changed. Your changes are still on your device.".into());
        }
        next.revision = expected.checked_add(1).ok_or("Revision exhausted")?;
        let revision = commit()?;
        // Keep the live native insert instances. Peer edits cannot replace
        // their metadata, state, editors or DSP from a shared document.
        next.plugins = std::mem::take(&mut current.plugins);
        *current = next;
        Ok((revision,current.revision))
    })
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn ww_project_choose(save: i32) -> *const std::ffi::c_char;
}
pub(crate) fn choose(save: bool) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        let p = unsafe { ww_project_choose(i32::from(save)) };
        if p.is_null() {
            return Ok(None);
        }
        return Ok(Some(PathBuf::from(
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned(),
        )));
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::native_services::choose_project(save)
    }
}
pub(crate) struct Runtime {
    checked: bool,
    session_path: Option<PathBuf>,
    enabled: bool,
    saved_revision: Option<u64>,
    worker: Option<std::thread::JoinHandle<Result<(), String>>>,
    pub error: Option<String>,
    load_failed: bool,
    #[cfg(target_os="wasi")]
    exact_browser_revision: Option<u64>,
    // Opening a world session is shared desktop behavior, even where the
    // platform has no relay adapter consuming this generation yet.
    opened: u64,
    session_lock: Option<std::fs::File>,
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            session_path:None, checked:false, enabled:!cfg!(test), saved_revision:None, worker:None, error:None, load_failed:false,
            #[cfg(target_os="wasi")]
            exact_browser_revision:None,
            opened:0,
            session_lock:None,
        }
    }
}
fn current_path(root:&Path)->PathBuf { root.join("Workstation").join("Current.wormwood") }
fn persistence_root(host:&crate::host::Host)->PathBuf {
    // iOS bundles are read-only. The app's Documents output is also visible in Files.
    #[cfg(target_os="ios")]
    {
        unsafe extern "C" {fn ww_ios_session_user_root() -> *const std::ffi::c_char;}
        let ptr = unsafe { ww_ios_session_user_root() };
        if !ptr.is_null() {
            if let Ok(value) = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_str() {
                let path = Path::new(value);
                if path.is_absolute() { return path.to_path_buf(); }
            }
        }
        host.output_root().join("USER")
    }
    #[cfg(not(target_os="ios"))]
    {super::audio_library::user_root(host.root())}
}
fn previous_path(root:&Path)->Option<PathBuf> {
    let current=current_path(root);
    if current.is_file() {return Some(current);}
    // Import the newest file made by the former recovery workflow once.
    // Preserve all originals, including files created by Keep Current.
    std::fs::read_dir(root.join("Recovery")).ok()?.filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|v|v=="wormwood"))
        .filter_map(|e|Some((e.metadata().ok()?.modified().ok()?,e.path())))
        .max_by_key(|(time,_)|*time).map(|(_,path)|path)
}
pub(crate) fn legacy_session(engine: &Path) -> Option<PathBuf> {
    previous_path(&super::audio_library::user_root(engine))
}
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ww_ios_create_world_session(path: *const std::ffi::c_char) -> bool {
    if path.is_null() { return false; }
    std::panic::catch_unwind(|| -> Result<(),String> {
        let path = Path::new(unsafe { std::ffi::CStr::from_ptr(path) }.to_str().map_err(|e|e.to_string())?);
        if !path.is_absolute() || path.exists() { return Err("Expected a new session path".into()); }
        std::fs::create_dir_all(path.parent().ok_or("Missing project directory")?).map_err(|e|e.to_string())?;
        create_world_session(path)
    }).is_ok_and(|r|r.is_ok())
}
pub(crate) fn create_world_session(path: &Path) -> Result<(), String> {
    atomic_write(path, &capture(&State::default())?)
}
pub(crate) fn lock_file(path: &Path, label: &str) -> Result<std::fs::File, String> {
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(path).map_err(|e| format!("Could not lock {label} at {}: {e}", path.display()))?;
    file.try_lock().map_err(|e| format!("{label} is unavailable or open in another Mirror window: {e}"))?;
    Ok(file)
}
impl Runtime {
    // Parse and instantiate the entire incoming project before changing either
    // the world manifest or the live audio document. Lock a sidecar because a
    // successful save atomically replaces the project inode itself.
    pub(crate) fn detach_unsaved(&mut self){self.session_lock=None;self.session_path=None;}
    pub(crate) fn selected_path(&self)->Option<&Path>{self.session_path.as_deref()}
    pub(crate) fn open_world_session(&mut self, host: &crate::host::Host, world: &crate::worlds::WorldLaunch, path: &Path) -> Result<(), String> {
        let path = path.canonicalize().map_err(|e| format!("Open {}: {e}", path.display()))?;
        if self.session_path.as_deref() == Some(&path) { return Ok(()); }
        let mut lock_name = std::ffi::OsString::from(".");
        lock_name.push(path.file_name().ok_or("Invalid project filename")?);
        lock_name.push(".mirror.lock");
        let lease = lock_file(&path.with_file_name(lock_name), "Session")?;
        let mut next = read_session(&path, &host.root().to_string_lossy())?;
        let revision = host.workstation.with(|current| {
            idle(current)?;
            next.revision = current.revision.checked_add(1).ok_or("Revision exhausted")?;
            if let Some(previous) = &self.session_path {
                atomic_write(previous, &capture(current)?)?;
            }
            world.remember_project(&path)?;
            let revision = next.revision;
            *current = next;
            Ok(revision)
        })?;
        self.session_lock = Some(lease);
        self.session_path = Some(path);
        self.saved_revision = Some(revision);
        self.opened = self.opened.wrapping_add(1);
        self.checked = true;
        self.load_failed = false;
        Ok(())
    }

    pub(crate) fn confirm_quit(&mut self,host:&mut crate::host::Host)->Result<bool,String> {
        if !self.enabled {return Ok(true);}
        #[cfg(target_os = "macos")]
        if self.session_lock.is_some() {
            let recording = host.workstation.with(|s|Ok(s.recording.status()["recording"]==true))?;
            if recording && host.system_enabled("EnvironmentAudioSystem") {
                host.invoke("EnvironmentAudioSystem.Transport", json!({"action":"pause"}))?;
            }
            // Keep the editor open if the selected session cannot be saved.
            self.flush(host)?;
            return Ok(true);
        }
        let revision=host.workstation.with(|s|Ok(s.revision))?;
        if self.saved_revision==Some(revision) {return Ok(true);}
        #[cfg(target_os="macos")]
        let decision={unsafe extern "C" {fn ww_project_confirm_quit()->i32;} unsafe {ww_project_confirm_quit()}};
        #[cfg(not(target_os="macos"))]
        let decision=crate::native_services::confirm_close()?;
        {
            match decision {
                1=>{
                    let path=match self.session_path.clone(){Some(path)=>path,None=>match choose(true)?{Some(path)=>path,None=>return Ok(false)}};
                    host.invoke("WorkstationDataSystem.ProjectSave",json!({"path":&path,"document_revision":revision}))?;
                    self.session_path=Some(path);self.saved_revision=Some(revision);Ok(true)
                },
                2=>Ok(true),
                _=>Ok(false),
            }
        }
    }
    pub(crate) fn set_enabled(&mut self,enabled:bool) {self.enabled=enabled;}
    fn join_writer(&mut self)->Result<(),String> {
        if let Some(worker)=self.worker.take() {
            if let Err(error)=worker.join().map_err(|_|"Workstation writer stopped unexpectedly".to_owned()).and_then(|r|r) {
                self.saved_revision=None;
                return Err(error);
            }
        }
        Ok(())
    }
    fn restore_once(&mut self,s:&mut State,root:&Path,engine:&Path)->Result<(),String> {
        if self.checked {return Ok(());}
        self.checked=true;
        #[cfg(target_os="macos")]
        { self.saved_revision=Some(s.revision); return Ok(()); }
        if let Some(path)=previous_path(root) {
            let result=dispatch(s,"ProjectOpen",&json!({"path":path,"document_revision":s.revision,"root":engine}));
            if let Err(error)=result {self.load_failed=true;return Err(format!("Could not reopen workstation: {error}"));}
            // A legacy import must be written to the new canonical location.
            if path==current_path(root) {
                self.saved_revision=Some(s.revision);
                #[cfg(target_os="wasi")]
                {self.exact_browser_revision=Some(s.revision);}
            }
        }
        Ok(())
    }
    pub(crate) fn action(&mut self,host:&mut crate::host::Host,save:bool)->Result<(),String> {
        #[cfg(target_os = "macos")]
        if host.world.is_some() {
            if save {
                let path=match self.session_path.clone(){Some(path)=>path,None=>match choose(true)?{Some(path)=>path,None=>return Ok(())}};
                let lease=if self.session_lock.is_none(){let mut name=std::ffi::OsString::from(".");name.push(path.file_name().ok_or("Invalid session path")?);name.push(".mirror.lock");Some(lock_file(&path.with_file_name(name),"Session")?)}else{None};
                let revision=host.workstation.with(|s|{idle(s)?;atomic_write(&path,&capture(s)?)?;Ok(s.revision)})?;
                host.world.as_ref().unwrap().remember_project(&path)?;
                if let Some(lease)=lease{self.session_lock=Some(lease);}
                self.session_path=Some(path);self.saved_revision=Some(revision);return Ok(());
            }
            if !self.confirm_quit(host)?{return Ok(());}
            let Some(path) = choose(false)? else { return Ok(()); };
            if host.system_enabled("EnvironmentAudioSystem") {
                host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"stop"}))?;
            }
            return self.open_world_session(host, host.world.as_ref().unwrap(), &path);
        }
        let Some(path)=choose(save)? else{return Ok(());};
        if !save && host.system_enabled("EnvironmentAudioSystem") {
            host.invoke("EnvironmentAudioSystem.Transport",json!({"action":"stop"}))?;
        }
        let revision=host.workstation.with(|s|Ok(s.revision))?;
        host.invoke(if save {"WorkstationDataSystem.ProjectSave"} else {"WorkstationDataSystem.ProjectOpen"},
            json!({"path":&path,"document_revision":revision,"root":host.root().to_string_lossy()}))?;
        self.session_path=Some(path);
        self.saved_revision=Some(host.workstation.with(|s|Ok(s.revision))?);
        if !save {
            self.load_failed=false;
            #[cfg(target_os="macos")]
            {self.opened=self.opened.wrapping_add(1);}
        }
        Ok(())
    }
    pub(crate) fn pump(&mut self,host:&mut crate::host::Host) {
        if !self.enabled {return;}
        if self.worker.as_ref().is_some_and(|w|w.is_finished()) {
            if let Err(error)=self.join_writer() {self.error=Some(error);}
        }
        let root=persistence_root(host);
        let engine=host.root().to_owned();
        let result=host.workstation.with(|s|self.restore_once(s,&root,&engine));
        if let Err(error)=result {self.error=Some(error);return;}
        #[cfg(target_os="macos")]
        { return; }
        if self.worker.is_some() || self.load_failed {return;}
        let captured=host.workstation.with(|s| {
            if self.saved_revision==Some(s.revision) {return Ok(None);}
            // Busy recordings/freezes are saved as soon as their commit finishes.
            if idle(s).is_err() {return Ok(None);}
            capture(s).map(|p|Some((s.revision,p)))
        });
        match captured {
            Ok(Some((rev,p)))=>{
                self.saved_revision=Some(rev);
                let path=current_path(&root);
                #[cfg(target_arch="wasm32")]
                {let result=std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string()).and_then(|_|atomic_write(&path,&p));if let Err(error)=result{self.saved_revision=None;self.error=Some(error);}}
                #[cfg(not(target_arch="wasm32"))]
                {self.worker=Some(std::thread::spawn(move || {
                    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;
                    atomic_write(&path,&p)
                }));}
            },
            Ok(None)=>{},
            Err(error)=>self.error=Some(format!("Workstation not saved: {error}")),
        }
    }
    pub(crate) fn flush(&mut self,host:&mut crate::host::Host)->Result<(),String> {
        #[cfg(target_os="macos")]
        {
            if self.enabled && self.checked && !self.load_failed && self.session_lock.is_some() {
                let path = self.session_path.as_ref().ok_or("World has no active session")?;
                // Native editor controls can change without a document revision.
                // Capture their live state even if no clip or track was edited.
                self.saved_revision = Some(host.workstation.with(|s| {
                    if self.saved_revision != Some(s.revision) || s.plugins.any() {
                        atomic_write(path, &capture(s)?)?;
                    }
                    Ok(s.revision)
                })?);
            }
            return Ok(());
        }
        if !self.enabled || !self.checked || self.load_failed {return Ok(());}
        self.join_writer()?;
        let path=current_path(&persistence_root(host));
        host.workstation.with(|s| {
            if self.saved_revision==Some(s.revision) {return Ok(());}
            let p=capture(s)?;
            std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;
            atomic_write(&path,&p)?;
            self.saved_revision=Some(s.revision);
            Ok(())
        })
    }
    #[cfg(target_os="macos")]
    pub(crate) fn current_host_path(&self,host:&crate::host::Host)->Result<PathBuf,String> {
        if !self.enabled || !self.checked || self.load_failed {
            return Err("Wait for this project to open successfully before hosting".into());
        }
        Ok(self.session_path.clone().unwrap_or_else(|| current_path(&persistence_root(host))))
    }
    #[cfg(target_os="macos")]
    pub(crate) fn opened_project(&self)->u64 { self.opened }
    #[cfg(target_os="macos")]
    pub(crate) fn completed_revision(&self)->Option<u64> {
        if self.worker.is_some() || self.load_failed || self.error.is_some() {return None;}
        self.saved_revision
    }
    #[cfg(any(target_os="wasi",test))]
    fn checkpoint_document(&mut self,state:&State,root:&Path)->Result<(),String> {
        if !self.enabled {return Err("Project saving is not enabled yet".into());}
        if !self.checked {return Err("Wait for the project to finish opening before syncing".into());}
        if self.load_failed {return Err("The project did not reopen successfully; preserve your existing copy before syncing".into());}
        if let Some(error)=&self.error {return Err(format!("The project could not be saved: {error}"));}
        // A matching revision does not make an in-progress take/export safe.
        // Always capture and write for an explicit checkpoint, even if the
        // automatic writer believes this revision was already saved.
        idle(state)?;
        self.join_writer()?;
        let project=capture(state)?;
        let path=current_path(root);
        std::fs::create_dir_all(path.parent().ok_or("Project needs a parent folder")?).map_err(|e|e.to_string())?;
        atomic_write(&path,&project)?;
        self.saved_revision=Some(state.revision);
        Ok(())
    }
    #[cfg(target_os="wasi")]
    pub(crate) fn checkpoint(&mut self,host:&mut crate::host::Host)->Result<u64,String> {
        let root=super::audio_library::user_root(host.root());
        host.workstation.with(|state|{
            // Until a real edit, preserve the last validated browser snapshot
            // byte for byte. Loading a legacy field's default is not an edit.
            // The worker owns this file while the browser holds its tab lease.
            if self.enabled&&self.checked&&!self.load_failed&&self.error.is_none()
                &&self.exact_browser_revision==Some(state.revision)&&self.saved_revision==Some(state.revision)
                &&current_path(&root).is_file() {
                idle(state)?;
                return Ok(state.revision);
            }
            self.checkpoint_document(state,&root)?;
            Ok(state.revision)
        })
    }

    #[cfg(any(target_os="wasi",test))]
    pub(crate) fn apply_browser_document(
        &mut self, state:&mut State, root:&str, expected:u64, bytes:&[u8],
        persist:impl FnOnce()->Result<(),BrowserApplyError>,
    )->Result<(),BrowserApplyError> {
        if state.revision!=expected {return Err(BrowserApplyError::Changed);}
        if !self.checked||!self.enabled||self.load_failed || self.saved_revision!=Some(expected) || idle(state).is_err() {
            return Err(BrowserApplyError::Busy);
        }
        let project=serde_json::from_slice(bytes).map_err(|e|BrowserApplyError::Failed(format!("Invalid desktop project: {e}")))?;
        let mut next=restore(project,root).map_err(BrowserApplyError::Failed)?;
        next.revision=state.revision.checked_add(1).ok_or_else(||BrowserApplyError::Failed("Project revision exhausted".into()))?;
        // Browser persistence writes Current and its desktop ancestor together.
        // A rejected save leaves both the live document and its revision intact.
        persist()?;
        *state=next;
        self.saved_revision=Some(state.revision);
        #[cfg(target_os="wasi")]
        {self.exact_browser_revision=Some(state.revision);}
        Ok(())
    }
}

#[cfg(any(target_os="wasi",test))]
#[derive(Debug,PartialEq,Eq)]
pub(crate) enum BrowserApplyError { Busy, Changed, Failed(String) }

#[cfg(target_os="wasi")]
pub(crate) fn apply_browser_project(
    runtime:&mut Runtime, host:&mut crate::host::Host, expected:u64, bytes:&[u8],
    persist:impl FnOnce()->Result<(),BrowserApplyError>,
)->Result<(),BrowserApplyError> {
    let root=host.root().to_string_lossy().into_owned();
    // Keep structured busy and stale outcomes across the workstation guard.
    host.workstation.with(|state|Ok(runtime.apply_browser_document(state,&root,expected,bytes,persist)))
        .map_err(BrowserApplyError::Failed)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn fresh_session_is_detached_from_temporary_world_storage(){
        let mut runtime=Runtime::default();runtime.checked=true;runtime.session_path=Some(std::env::temp_dir().join("scratch-session.wormwood"));runtime.saved_revision=Some(8);
        runtime.detach_unsaved();assert!(runtime.selected_path().is_none());assert!(runtime.session_lock.is_none());assert_eq!(runtime.saved_revision,Some(8));assert!(runtime.checked);
    }
    fn edit(s: &mut State, h: &str, mut v: Value) {
        v["document_revision"] = json!(s.revision);
        super::super::document::dispatch(s, h, &v).unwrap();
    }
    fn fixture() -> State {
        let mut s = State::default();
        edit(
            &mut s,
            "PutTrack",
            json!({"id":"audio","name":"Recorded","kind":"audio"}),
        );
        edit(
            &mut s,
            "PutSource",
            json!({"id":"pcm","sample_rate":8000,"channels":2,"samples":[0.25,-0.5,0.75,1.]}),
        );
        edit(
            &mut s,
            "PutClip",
            json!({"id":"clip","track":"audio","kind":"audio","source":"pcm","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":0.00025}),
        );
        s
    }
    #[test]
    fn project_round_trip_preserves_pcm_mix_and_edits() {
        let mut s = fixture();
        edit(&mut s, "SetTrackMix", json!({"id":"audio","gain":0.4}));
        let p = capture(&s).unwrap();
        let bytes = serde_json::to_vec(&p).unwrap();
        let t = restore(serde_json::from_slice(&bytes).unwrap(), ".").unwrap();
        assert_eq!(t.sources["pcm"].samples, s.sources["pcm"].samples);
        assert_eq!(t.tracks["audio"].gain, 0.4);
        assert_eq!(t.clip_order, s.clip_order);
        let q = json!({"sample_rate":8000,"start_frame":0,"frames":2});
        assert_eq!(
            super::super::playback::render(&s, &q).unwrap()["master_stereo"],
            super::super::playback::render(&t, &q).unwrap()["master_stereo"]
        );
    }
    #[test]
    fn drum_pages_round_trip_and_legacy_single_pattern_migrates_to_a() {
        let mut s=fixture();
        edit(&mut s,"DrumRack",json!({"action":"add","track":"pad","name":"Sample","source":"pcm"}));
        edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":5}));
        edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"a","start_seconds":0.}));
        edit(&mut s,"DrumRack",json!({"action":"page","page":3}));
        edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":128}));
        edit(&mut s,"DrumRack",json!({"action":"color","channel":0,"color":7}));
        edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"d","start_seconds":4.}));
        edit(&mut s,"DrumRack",json!({"action":"sample_range","channel":0,"start_seconds":0.,"end_seconds":0.000125}));
        let saved=serde_json::to_value(capture(&s).unwrap()).unwrap();
        let t=restore(serde_json::from_value(saved.clone()).unwrap(),".").unwrap();
        assert_eq!(t.drum_rack.channels[0].sample_end,Some(0.000125));
        assert_eq!(t.drum_rack.page,3);
        assert_eq!(t.drum_rack.channels[0].patterns,[5,0,0,128]);
        assert_eq!(t.drum_rack.channels[0].steps,128);
        assert_eq!(t.drum_rack.channels[0].color,7);
        assert_eq!(t.drum_rack.instance_pages["d"],3);
        let request=json!({"sample_rate":8000,"start_frame":0,"frames":2});
        assert_eq!(super::super::playback::render(&s,&request).unwrap()["master_stereo"],super::super::playback::render(&t,&request).unwrap()["master_stereo"]);
        let mut legacy=saved.clone();
        legacy.as_object_mut().unwrap().remove("drum_page");
        legacy.as_object_mut().unwrap().remove("drum_instance_pages");
        legacy["drums"][0].as_object_mut().unwrap().remove("patterns");
        legacy["drums"][0].as_object_mut().unwrap().remove("color");
        legacy["drums"][0].as_object_mut().unwrap().remove("sample_start");
        legacy["drums"][0].as_object_mut().unwrap().remove("sample_end");
        let old=restore(serde_json::from_value(legacy).unwrap(),".").unwrap();
        assert_eq!(old.drum_rack.channels[0].sample_start,0.);
        assert_eq!(old.drum_rack.channels[0].sample_end,None);
        assert_eq!(old.drum_rack.page,0);
        assert_eq!(old.drum_rack.channels[0].patterns,[128,0,0,0]);
        let mut invalid=saved;invalid["drum_instance_pages"]["d"]=json!(4);
        assert!(restore(serde_json::from_value(invalid).unwrap(),".").is_err());
    }
    #[test]
    fn drum_frozen_link_survives_project_round_trip() {
        let mut s=fixture();
        edit(&mut s,"DrumRack",json!({"action":"add","track":"pad","name":"Sample","source":"pcm"}));
        edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":1}));
        edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"pattern","start_seconds":0.}));
        let revision=s.revision;
        let job=super::super::document::dispatch(&mut s,"TrackFreezeBegin",&json!({"document_revision":revision,"id":"pad","sample_rate":8000})).unwrap();
        let request=json!({"job_id":job["job_id"]});let mut finished=false;
        for _ in 0..16 {let result=super::super::document::dispatch(&mut s,"TrackFreezeStep",&request).unwrap();if result["phase"]=="finished"{finished=true;break;}}
        assert!(finished);super::super::document::dispatch(&mut s,"TrackFreezeAccept",&request).unwrap();
        let restored=restore(capture(&s).unwrap(),".").unwrap();
        assert!(restored.freeze.frozen("pad"));assert_eq!(restored.drum_rack.instances["pattern"],0);
    }
    #[test]
    fn drum_manual_edits_unlink_both_maps_and_undo_restores_saved_page() {
        for action in ["remove","replace","clear","move","trim","tempo","track"] {
            let mut s=fixture();
            edit(&mut s,"DrumRack",json!({"action":"add","track":"pad","name":"Sample","source":"pcm"}));
            edit(&mut s,"DrumRack",json!({"action":"page","page":2}));
            edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":5}));
            edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"pattern","start_seconds":0.}));
            edit(&mut s,"PutTrack",json!({"id":"other","name":"Other","kind":"midi"}));
            match action {
                "remove"=>edit(&mut s,"RemoveClip",json!({"id":"pattern"})),
                "replace"=>edit(&mut s,"PutClip",json!({"id":"pattern","track":"pad","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":4.,"notes":[]})),
                "clear"=>edit(&mut s,"SetTrackMix",json!({"id":"pad","clear_midi_contents":true})),
                "move"=>edit(&mut s,"MoveClip",json!({"id":"pattern","track":"other","start_seconds":0.})),
                "trim"=>edit(&mut s,"TrimClip",json!({"id":"pattern","start_fraction":0.25,"end_fraction":0.75})),
                "tempo"=>edit(&mut s,"SetMidiTempo",json!({"id":"pattern","bpm":130.})),
                "track"=>edit(&mut s,"RemoveTrack",json!({"id":"pad"})),
                _=>unreachable!(),
            }
            assert!(!s.drum_rack.instances.contains_key("pattern"),"{action}");
            assert!(!s.drum_rack.instance_pages.contains_key("pattern"),"{action}");
            let saved=restore(capture(&s).unwrap(),".").unwrap();
            assert!(!saved.drum_rack.instances.contains_key("pattern"));
            edit(&mut s,"Undo",json!({}));
            assert_eq!(s.drum_rack.instances["pattern"],0,"{action}");
            assert_eq!(s.drum_rack.instance_pages["pattern"],2,"{action}");
            let saved=restore(capture(&s).unwrap(),".").unwrap();
            assert_eq!(saved.drum_rack.instance_pages["pattern"],2);
            edit(&mut s,"MoveClip",json!({"id":"pattern","start_seconds":1.}));
            assert_eq!(s.drum_rack.instance_pages["pattern"],2);
        }
    }
    #[test]
    fn drum_midi_punch_unlinks_retained_clip_identity_and_can_undo() {
        let mut s=fixture();
        edit(&mut s,"DrumRack",json!({"action":"add","track":"pad","name":"Sample","source":"pcm"}));
        edit(&mut s,"DrumRack",json!({"action":"page","page":1}));
        edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":5}));
        edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"pattern","start_seconds":0.}));
        edit(&mut s,"SetTrackMix",json!({"id":"pad","arm_mode":1}));
        edit(&mut s,"CaptureInput",json!({"sample_rate":8000,"capture_start_frame":0,"timeline_start_frame":800,"frames":8,"playing":true,"recording":true,"live_inputs":{"physical":[]},"midi_events":[{"capture_frame":0,"track":"pad","pitch":48,"velocity":0.5}]}));
        edit(&mut s,"CaptureInput",json!({"sample_rate":8000,"capture_start_frame":8,"timeline_start_frame":808,"frames":0,"playing":false,"recording":false,"live_inputs":{"physical":[]},"midi_events":[]}));
        assert!(s.clips.contains_key("pattern"));
        assert!(s.clips["pattern"].duration()<2.);
        assert!(!s.drum_rack.instances.contains_key("pattern"));
        assert!(!s.drum_rack.instance_pages.contains_key("pattern"));
        assert!(restore(capture(&s).unwrap(),".").is_ok());
        edit(&mut s,"Undo",json!({}));
        assert_eq!(s.drum_rack.instance_pages["pattern"],1);
        assert_eq!(s.clips["pattern"].duration(),2.);
        assert!(restore(capture(&s).unwrap(),".").is_ok());
    }
    #[test]
    fn drum_restore_preserves_manual_midi_and_detaches_stale_page_links() {
        let mut s=fixture();
        edit(&mut s,"DrumRack",json!({"action":"add","track":"pad","name":"Sample","source":"pcm"}));
        edit(&mut s,"DrumRack",json!({"action":"steps","channel":0,"steps":1}));
        edit(&mut s,"DrumRack",json!({"action":"place","channel":0,"id":"pattern","start_seconds":0.}));
        let saved=serde_json::to_value(capture(&s).unwrap()).unwrap();
        for legacy in [false,true] {
            let mut value=saved.clone();
            if legacy {
                value.as_object_mut().unwrap().remove("drum_page");
                value.as_object_mut().unwrap().remove("drum_instance_pages");
                value["drums"][0].as_object_mut().unwrap().remove("patterns");
            }
            let mut project:Project=serde_json::from_value(value).unwrap();
            let super::super::document::Content::Midi{notes,..}=&mut project.clips.get_mut("pattern").unwrap().content else{panic!()};
            notes[0].pitch=49;
            let mut restored=restore(project,".").unwrap();
            assert!(!restored.drum_rack.instances.contains_key("pattern"));
            assert!(!restored.drum_rack.instance_pages.contains_key("pattern"));
            edit(&mut restored,"DrumRack",json!({"action":"steps","channel":0,"steps":2}));
            let super::super::document::Content::Midi{notes,..}=&restored.clips["pattern"].content else{panic!()};
            assert_eq!(notes[0].pitch,49);
        }
    }
    #[test]
    fn track_color_round_trip_legacy_default_and_render_are_stable() {
        let mut s=fixture();
        let q=json!({"sample_rate":8000,"start_frame":0,"frames":2});
        let audio=super::super::playback::render(&s,&q).unwrap();
        edit(&mut s,"PutTrack",json!({"id":"audio","name":"Recorded","kind":"audio","color":"#329B9C"}));
        let recolored=super::super::playback::render(&s,&q).unwrap();
        assert_eq!(recolored["lsffr"],audio["lsffr"]);
        assert_eq!(recolored["master_stereo"],audio["master_stereo"]);
        let mut saved=serde_json::to_value(capture(&s).unwrap()).unwrap();
        let restored=restore(serde_json::from_value(saved.clone()).unwrap(),".").unwrap();
        assert_eq!(restored.tracks["audio"].color,0x329b9c);
        saved["tracks"]["audio"].as_object_mut().unwrap().remove("color");
        let old=restore(serde_json::from_value(saved.clone()).unwrap(),".").unwrap();
        assert_eq!(old.tracks["audio"].color,super::super::track_color::DEFAULT);
        saved["tracks"]["audio"]["color"]=json!(0x1000000u32);
        assert!(restore(serde_json::from_value(saved).unwrap(),".").is_err());
    }
    #[test]
    fn project_failed_open_keeps_current_session() {
        let mut s = fixture();
        let path = std::env::temp_dir().join(format!("ww-invalid-{}.wormwood", crate::platform_runtime::process_id()));
        std::fs::write(&path, b"not a project").unwrap();
        let revision = s.revision;
        assert!(
            dispatch(
                &mut s,
                "ProjectOpen",
                &json!({"path":path,"document_revision":revision})
            )
            .is_err()
        );
        assert_eq!(s.revision, revision);
        assert!(s.clips.contains_key("clip"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn project_current_reopens_and_empty_edits_replace_previous_content() {
        let root=std::env::temp_dir().join(format!("ww-current-{}",crate::platform_runtime::process_id()));
        std::fs::create_dir_all(root.join("Recovery")).unwrap();
        let legacy=root.join("Recovery/Last session.wormwood");
        atomic_write(&legacy,&capture(&fixture()).unwrap()).unwrap();
        let mut s=State::default();let mut runtime=Runtime::default();
        runtime.restore_once(&mut s,&root,Path::new(".")).unwrap();
        assert!(s.clips.contains_key("clip"));assert!(runtime.saved_revision.is_none());
        let current=current_path(&root);std::fs::create_dir_all(current.parent().unwrap()).unwrap();
        atomic_write(&current,&capture(&State::default()).unwrap()).unwrap();
        let mut reopened=fixture();let mut runtime=Runtime::default();
        runtime.restore_once(&mut reopened,&root,Path::new(".")).unwrap();
        assert!(reopened.tracks.is_empty());assert!(reopened.clips.is_empty());assert!(legacy.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn project_invalid_current_is_preserved_without_legacy_fallback() {
        let root=std::env::temp_dir().join(format!("ww-current-invalid-{}",crate::platform_runtime::process_id()));
        std::fs::create_dir_all(root.join("Workstation")).unwrap();
        std::fs::write(current_path(&root),b"invalid").unwrap();
        let mut s=fixture();let mut runtime=Runtime::default();
        assert!(runtime.restore_once(&mut s,&root,Path::new(".")).is_err());
        assert!(runtime.load_failed);assert!(s.clips.contains_key("clip"));
        assert_eq!(std::fs::read(current_path(&root)).unwrap(),b"invalid");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn project_atomic_save_and_reopen() {
        let mut s = fixture();
        let path =
            std::env::temp_dir().join(format!("ww-roundtrip-{}.wormwood", crate::platform_runtime::process_id()));
        let revision = s.revision;
        dispatch(
            &mut s,
            "ProjectSave",
            &json!({"path":path,"document_revision":revision}),
        )
        .unwrap();
        edit(&mut s, "RemoveClip", json!({"id":"clip"}));
        let revision = s.revision;
        dispatch(
            &mut s,
            "ProjectOpen",
            &json!({"path":path,"document_revision":revision}),
        )
        .unwrap();
        assert!(s.clips.contains_key("clip"));
        assert!(s.revision > revision);
        std::fs::remove_file(path).unwrap();
    }
    fn checkpoint_root(name:&str)->PathBuf {
        let root=std::env::temp_dir().join(format!("ww-checkpoint-{name}-{}-{}",crate::platform_runtime::process_id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();root
    }
    fn checkpoint_runtime()->Runtime {
        Runtime {enabled:true,checked:true,..Runtime::default()}
    }
    #[test]
    fn incoming_browser_project_preserves_the_document_until_a_matching_commit() {
        let mut state=fixture();
        let mut runtime=checkpoint_runtime();
        let expected=state.revision;
        runtime.saved_revision=Some(expected);
        let mut incoming=fixture();
        edit(&mut incoming,"SetTrackMix",json!({"id":"audio","gain":0.37}));
        let bytes=serde_json::to_vec(&capture(&incoming).unwrap()).unwrap();
        let stale=runtime.apply_browser_document(&mut state,".",expected-1,&bytes,||panic!("stale update attempted to persist"));
        assert_eq!(stale,Err(BrowserApplyError::Changed));
        let invalid=runtime.apply_browser_document(&mut state,".",expected,b"{}",||panic!("invalid update attempted to persist"));
        assert!(matches!(invalid,Err(BrowserApplyError::Failed(_))));
        let failed=runtime.apply_browser_document(&mut state,".",expected,&bytes,||Err(BrowserApplyError::Failed("disk full".into())));
        assert_eq!(failed,Err(BrowserApplyError::Failed("disk full".into())));
        assert_eq!(state.revision,expected);
        assert_eq!(state.tracks["audio"].gain,1.0);
        runtime.apply_browser_document(&mut state,".",expected,&bytes,||Ok(())).unwrap();
        assert_eq!(state.revision,expected+1);
        assert_eq!(state.tracks["audio"].gain,0.37);
        assert_eq!(runtime.saved_revision,Some(state.revision));
    }
    #[test]
    fn browser_checkpoint_rewrites_current_document_even_when_revision_was_saved() {
        let root=checkpoint_root("fresh");let mut state=fixture();let mut runtime=checkpoint_runtime();
        runtime.checkpoint_document(&state,&root).unwrap();
        assert_eq!(runtime.saved_revision,Some(state.revision));
        std::fs::write(current_path(&root),b"stale external file").unwrap();
        runtime.checkpoint_document(&state,&root).unwrap();
        let project:Value=serde_json::from_slice(&std::fs::read(current_path(&root)).unwrap()).unwrap();
        assert_eq!(project["tracks"]["audio"]["id"],"audio");
        edit(&mut state,"SetTrackMix",json!({"id":"audio","gain":0.37}));
        runtime.checkpoint_document(&state,&root).unwrap();
        let project:Value=serde_json::from_slice(&std::fs::read(current_path(&root)).unwrap()).unwrap();
        assert!((project["tracks"]["audio"]["gain"].as_f64().unwrap()-0.37).abs()<0.0001);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn browser_checkpoint_rejects_busy_recording_without_replacing_saved_file() {
        let root=checkpoint_root("busy");let mut state=fixture();let mut runtime=checkpoint_runtime();
        runtime.checkpoint_document(&state,&root).unwrap();let saved=std::fs::read(current_path(&root)).unwrap();
        super::super::recording::capture(&mut state,&json!({"sample_rate":8000,"capture_start_frame":0,
            "timeline_start_frame":0,"frames":0,"playing":true,"recording":true})).unwrap();
        assert!(runtime.checkpoint_document(&state,&root).unwrap_err().contains("Stop recording"));
        assert_eq!(std::fs::read(current_path(&root)).unwrap(),saved);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn browser_checkpoint_rejects_unready_failed_and_unwritable_projects() {
        let root=checkpoint_root("errors");let state=fixture();let mut runtime=Runtime::default();
        assert!(runtime.checkpoint_document(&state,&root).is_err());runtime.enabled=true;
        assert!(runtime.checkpoint_document(&state,&root).is_err());runtime.checked=true;runtime.load_failed=true;
        assert!(runtime.checkpoint_document(&state,&root).is_err());runtime.load_failed=false;runtime.error=Some("disk full".into());
        assert!(runtime.checkpoint_document(&state,&root).unwrap_err().contains("disk full"));runtime.error=None;
        std::fs::write(root.join("Workstation"),b"not a directory").unwrap();
        assert!(runtime.checkpoint_document(&state,&root).is_err());assert!(runtime.saved_revision.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
#[cfg(test)]
mod extra_tests {
    use super::*;
    #[test]
    fn project_stock_plugin_state_round_trip() {
        #[cfg(target_os = "macos")]
        {
            let mut s = State::default();
            super::super::document::dispatch(
                &mut s,
                "PutTrack",
                &json!({"document_revision":0,"id":"a","name":"a","kind":"audio"}),
            )
            .unwrap();
            let added=s.plugins.command(&json!({"op":"add","stock":"LShaping","track":"a","track_kind":"audio","sample_rate":48000})).unwrap();
            let id = added["inserts"][0]["id"].clone();
            s.plugins
                .command(&json!({"op":"bypass","id":id,"value":true}))
                .unwrap();
            let p = capture(&s).unwrap();
            let restored = restore(
                serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap(),
                ".",
            )
            .unwrap();
            assert_eq!(
                restored.plugins.status()["inserts"][0]["state"],
                s.plugins.status()["inserts"][0]["state"]
            );
        }
    }
    #[test]
    fn project_rejects_duplicate_order_and_missing_source() {
        let mut p = capture(&State::default()).unwrap();
        p.track_order.push("missing".into());
        assert!(restore(p, ".").is_err());
    }
}

#[cfg(test)]
mod remote_preservation_tests {
    use super::*;
    fn row()->Value{json!({"id":9,"track":"audio","chain":"playback","name":"Desktop synth","plugin_id":"test.synth","format":"VST3","instrument":true,"bypassed":false,"stock":false,"owner_kind":"audio","saved_state":[0,255,7,1],"vendor_extension":{"opaque":[3,2,1],"version":4}})}
    fn project()->Project{
        let mut state=State::default();
        super::super::document::dispatch(&mut state,"PutTrack",&json!({"document_revision":0,"id":"audio","name":"Audio","kind":"audio"})).unwrap();
        let mut project=capture(&state).unwrap();project.plugins.push(row());project
    }
    #[test]
    fn project_remote_plugin_round_trip_preserves_exact_rows_without_native_loading(){
        for mode in [PreservedPluginMode::Browser,PreservedPluginMode::OfflineDesktop] {
            let p=project();let original=p.plugins.clone();let mut restored=restore_mode(p,".",Some(mode)).unwrap();
            assert_eq!(restored.plugins.remote_rows().unwrap(),original);
            assert_eq!(restored.plugins.has_unavailable_desktop_inserts("audio","playback"),mode==PreservedPluginMode::OfflineDesktop);
            let status=restored.plugins.status();
            assert_eq!(status["desktop_host_required"]==true,mode==PreservedPluginMode::OfflineDesktop);
            assert!(status["inserts"][0].get("saved_state").is_none());
            let revision=restored.revision;
            super::super::document::dispatch(&mut restored,"SetTrackMix",&json!({"document_revision":revision,"id":"audio","gain":0.4})).unwrap();
            let saved=capture(&restored).unwrap();assert_eq!(saved.plugins,original);assert_eq!(saved.tracks["audio"].gain,0.4);
            let second=restore_mode(serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap(),".",Some(mode)).unwrap();
            assert_eq!(capture(&second).unwrap().plugins,original);
            let revision=restored.revision;super::super::document::dispatch(&mut restored,"RemoveTrack",&json!({"document_revision":revision,"id":"audio"})).unwrap();
            let deleted=capture(&restored).unwrap();assert_eq!(deleted.plugins,original);
            assert_eq!(plugin_owner_kind(&restored,"audio",&deleted.plugins[0]),"midi");
            assert!(restore_mode(deleted,".",Some(mode)).is_ok());
        }
    }
    #[test]
    fn project_remote_plugin_validation_rejects_bad_identity_owner_and_bytes(){
        for invalid in [json!({"id":0}),json!({"track":"gone","owner_kind":null}),json!({"saved_state":[256]}),json!({"saved_state":"path"}),json!({"format":"unknown"}),json!({"stock":true})]{
            let mut p=project();p.plugins[0].as_object_mut().unwrap().extend(invalid.as_object().unwrap().clone());
            assert!(restore_mode(p,".",Some(PreservedPluginMode::Browser)).is_err());
        }
        let mut p=project();p.plugins.push(row());assert!(restore_mode(p,".",Some(PreservedPluginMode::OfflineDesktop)).is_err());
    }
    #[test]
    fn project_frozen_desktop_instrument_retains_its_midi_owner_kind() {
        let mut state = restore_mode(project(), ".", Some(PreservedPluginMode::OfflineDesktop)).unwrap();
        state.freeze.frozen.insert("audio".into(), serde_json::from_value(json!({
            "originals":[], "source":"rendered-source", "clip":"rendered-clip"
        })).unwrap());
        assert_eq!(state.tracks["audio"].kind, "audio");
        assert_eq!(plugin_owner_kind(&state, "audio", &row()), "midi");
    }
}

#[cfg(all(test,target_os="macos"))]
mod remote_native_fixture_tests {
    use super::*;
    fn edit(state:&mut State,hook:&str,mut input:Value){input["document_revision"]=json!(state.revision);super::super::document::dispatch(state,hook,&input).unwrap();}
    #[test]
    fn project_remote_plugin_native_eq_browser_fixture(){
        let mut state=State::default();
        edit(&mut state,"PutTrack",json!({"id":"audio","name":"Remote EQ tone","kind":"audio"}));
        edit(&mut state,"PutTrack",json!({"id":"midi","name":"Local MIDI","kind":"midi"}));
        let samples=(0..48_000).flat_map(|frame|{let sample=(frame as f64*220.*std::f64::consts::TAU/48_000.).sin()as f32*0.05;[sample,sample]}).collect::<Vec<_>>();
        edit(&mut state,"PutSource",json!({"id":"tone","sample_rate":48000,"channels":2,"samples":samples}));
        edit(&mut state,"PutClip",json!({"id":"audio-clip","track":"audio","kind":"audio","source":"tone","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":1.}));
        edit(&mut state,"PutClip",json!({"id":"midi-clip","track":"midi","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":2.,"notes":[{"id":"note","quarter":0.,"length_quarters":1.,"pitch":60,"velocity":0.25}]}));
        let added=state.plugins.command(&json!({"op":"add","stock":"LShaping","track":"audio","track_kind":"audio","sample_rate":48000})).unwrap();
        let id=added["inserts"][0]["id"].clone();
        state.plugins.command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":12.})).unwrap();
        let original=capture(&state).unwrap();let saved=original.plugins[0]["saved_state"].clone();
        assert!(!saved.as_array().unwrap().is_empty());
        let restored=restore(serde_json::from_slice(&serde_json::to_vec(&original).unwrap()).unwrap(),".").unwrap();
        let again=capture(&restored).unwrap();assert_eq!(again.plugins.len(),1);assert_eq!(again.plugins[0]["saved_state"],saved);assert_eq!(again.plugins[0]["track"],"audio");
        assert_eq!(again.plugins[0]["format"],"Stock");assert_eq!(again.sources["tone"].samples.len(),96_000);assert_eq!(again.clips.len(),2);
        // An automated bypass appears in the native status but is not authored.
        state.plugins.automate(id.as_u64().unwrap(), 5, 1.).unwrap();
        assert_eq!(state.plugins.command(&json!({"op":"status"})).unwrap()["inserts"][0]["bypassed"],true);
        let automated = capture(&state).unwrap();
        assert_eq!(automated.plugins[0]["saved_state"], saved);
        let mut phone = restore_mode(
            serde_json::from_slice(&serde_json::to_vec(&automated).unwrap()).unwrap(),
            ".",
            Some(PreservedPluginMode::OfflineDesktop),
        ).unwrap();
        assert_eq!(phone.plugins.status()["inserts"][0]["bypassed"], false);
        assert!(phone.plugins.has_unavailable_desktop_inserts("audio", "playback"));
        edit(&mut phone, "SetTrackMix", json!({"id":"midi","gain":0.5}));
        let edited = capture(&phone).unwrap();
        assert_eq!(edited.plugins, automated.plugins);
        let desktop = restore(edited, ".").unwrap();
        assert_eq!(capture(&desktop).unwrap().plugins[0]["saved_state"], saved);
        assert_eq!(desktop.plugins.status()["inserts"][0]["bypassed"], false);
        assert_eq!(desktop.tracks["midi"].gain, 0.5);
        if let Some(path)=std::env::var_os("MIRROR_PLUGIN_FIXTURE_OUT"){
            let path=PathBuf::from(path);assert!(path.is_absolute(),"fixture output must be absolute");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();atomic_write(&path,&original).unwrap();
        }
    }
}

#[cfg(test)]mod cc3d_project_tests {
 use super::*;
 fn edit(s:&mut State,hook:&str,mut v:Value){v["document_revision"]=json!(s.revision);super::super::document::dispatch(s,hook,&v).unwrap();}
 #[test]fn cc3d_project_roundtrip_retains_turns_and_control_curves(){
  let mut s=State::default();edit(&mut s,"PutTrack",json!({"id":"space","name":"3D CC","kind":"cc3d"}));
  edit(&mut s,"PutClip",json!({"id":"spiral","track":"space","kind":"cc3d","start_seconds":2.,"duration_seconds":4.,"generator":{"position_turns":12.,"output":"continuous","controls":{"speed_turns_per_second":[{"offset_seconds":0.,"value":-1.},{"offset_seconds":4.,"value":2.}]}}}));
  let original=s.clips["spiral"].snapshot();let saved=serde_json::to_vec(&capture(&s).unwrap()).unwrap();
  let restored=restore_mode(serde_json::from_slice(&saved).unwrap(),"",Some(PreservedPluginMode::OfflineDesktop)).unwrap();
  assert_eq!(restored.clips["spiral"].snapshot(),original);
  let super::super::document::Content::Cc3d{generator,..}=&restored.clips["spiral"].content else{panic!()};
  assert!((generator.evaluate(4.).phase_turns-14.).abs()<1e-12);
  let mut broken:Value=serde_json::from_slice(&saved).unwrap();broken["clips"]["spiral"]["content"]["Cc3d"]["generator"]["speed_turns_per_second"]=json!(100000.);
  assert!(restore_mode(serde_json::from_value(broken).unwrap(),"",Some(PreservedPluginMode::OfflineDesktop)).is_err());
 }
}

#[cfg(test)]mod meter_track_project_tests{
    use super::*;
    #[test]fn meter_track_project_roundtrip_keeps_sample_span_and_signature(){
        let mut s=State::default();
        let mut edit=|hook,v:Value|{let mut v=v;v["document_revision"]=json!(s.revision);super::super::document::dispatch(&mut s,hook,&v).unwrap();};
        edit("PutTrack",json!({"id":"m","kind":"meter","name":"Tempo ruler"}));
        edit("PutClip",json!({"id":"r","track":"m","kind":"meter","start_seconds":0.25,"duration_seconds":381237./48000.,"meter":{"numerator":7,"denominator":8}}));
        let before=s.clips["r"].snapshot();let captured=capture(&s).unwrap();
        let restored=restore(serde_json::from_slice(&serde_json::to_vec(&captured).unwrap()).unwrap(),".").unwrap();
        assert_eq!(restored.tracks["m"].kind,"meter");assert_eq!(restored.clips["r"].snapshot(),before);
        assert!(restored.plugins.status()["inserts"].as_array().unwrap().is_empty());
    }
}
