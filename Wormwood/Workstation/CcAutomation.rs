//! Playback automation targets: fader, instrument, and inserts.
use super::{document::{Content,State,Track},track_io::CcLane};
use serde_json::{Value,json};

pub(super) fn devices(track:&Track,catalog:&Value)->Vec<Value>{
    if track.cc_lane==CcLane::Varispeed{return vec![json!({"id":"varispeed","label":"VARISPEED","parameters":[{"id":0,"label":"0.25× / 1× / 4×","writable":true}]})];}
    if track.cc_lane==CcLane::Workspace{return crate::theatre::lighting::catalog()["devices"].as_array().unwrap().iter().cloned().collect();}
    let CcLane::Track(id)=&track.cc_lane else{return Vec::new();};
    let mut result=catalog["devices"].as_array().map_or_else(Vec::new,|rows|rows.iter()
        .filter(|device|device["track"]==*id&&device["chain"].as_str().unwrap_or("playback")=="playback").cloned().collect::<Vec<_>>());
    // Stable sort retains the real effect order, including after reordering.
    result.sort_by_key(|device|device["instrument"]!=true);
    result.insert(0,json!({"id":"fader","label":"FADER","parameters":[{"id":0,"label":"GAIN","writable":true}]}));result
}
pub(super) fn resolved(track:&Track,catalog:&Value)->Value{
    let devices=devices(track,catalog);
    let device_slot=track.cc_device_slot.min(devices.len().saturating_sub(1));
    let device=devices.get(device_slot).unwrap_or(&Value::Null);
    let parameters=device["parameters"].as_array().cloned().unwrap_or_default();
    let parameter_slot=track.cc_parameter_slot.min(parameters.len().saturating_sub(1));
    let parameter=parameters.get(parameter_slot).unwrap_or(&Value::Null);
    let mut target=json!({"cc_target_device":device["id"],"cc_target_device_label":device["label"].as_str().unwrap_or("NONE"),
        "cc_target_device_slot":device_slot,"cc_parameter_slot":parameter_slot,"cc_parameter_id":parameter["id"],
        "cc_target_parameter_label":parameter["label"].as_str().unwrap_or("NONE"),"cc_parameter_writable":parameter["writable"].as_bool().unwrap_or(true),"cc_parameters":parameters,
        "cc_devices":devices,"cc_workspace_available":true});
    if track.kind=="cc3d" {
        // The current native plugin and fixture contracts consume normalized
        // scalar values. Preserve the generator's winding in the document,
        // but never send arbitrary turns through a normalized parameter API.
        let continuous=track.cc_lane==CcLane::Workspace && parameter["cyclic"]==true && parameter["id"]==4;
        target["cc_output_adapter"]=json!(if continuous{"cyclic"}else{"wrapped"});
        target["cc_continuous_supported"]=json!(continuous);
    }
    target
}
pub(super) fn apply(state:&State,destination:&str,seconds:f64)->Result<(),String>{
    apply_with(state,destination,|_,_|Some(seconds))
}

/// Each destination follows the audio at its own position in the insert chain.
/// The graph delay is before the entire node; the insert delay is before this
/// particular effect. Quantization remains anchored to that historical clock.
pub(super) fn apply_compensated(state:&State,destination:&str,clock:&super::render_clock::Clock,offset:usize,rate:u32,input_latency:usize)->Result<(),String>{
    apply_with(state,destination,|device,track|{
        let delay=input_latency.saturating_add(state.plugins.latency_before_insert(device));
        let at=super::plugin_render::delayed_frame(clock,offset,delay)?;
        let step=(rate as u64/1000).max(1);let grid=at/step*step;
        let edge=state.clip_order.iter().filter_map(|id|{
            let clip=&state.clips[id];if clip.track!=track.id{return None;}
            let duration=match &clip.content{Content::Cc{duration,..}|Content::Cc3d{duration,..}=>*duration,_=>return None};
            Some([clip.start,clip.start+duration])
        }).flatten().map(|s|(s*rate as f64).ceil().max(0.)as u64).filter(|v|*v<=at).max().unwrap_or(0);
        Some(grid.max(edge)as f64/rate as f64)
    })
}

/// Control grids and exact clip edges shifted to each effect's incoming audio.
pub(super) fn latency_schedules(state:&State,destination:&str,input_latency:usize,rate:u32)->Result<Vec<(usize,Vec<u64>)>,String>{
    if !state.tracks.values().any(|track|matches!(track.kind.as_str(),"cc"|"cc3d")&&track.cc_lane==CcLane::Track(destination.into())){return Ok(Vec::new());}
    let catalog=state.plugins.automation_catalog_cached()?;let mut schedules=Vec::new();
    for track in state.tracks.values(){
        if !matches!(track.kind.as_str(),"cc"|"cc3d")||track.cc_lane!=CcLane::Track(destination.into()){continue;}
        let Some(device)=resolved(track,&catalog)["cc_target_device"].as_u64()else{continue;};
        let delay=input_latency.checked_add(state.plugins.latency_before_insert(device)).ok_or("Automation latency overflow")?;
        let mut edges=Vec::new();
        for clip in state.clips.values().filter(|clip|clip.track==track.id){
            if let Content::Cc{duration,..}|Content::Cc3d{duration,..}=&clip.content{
                edges.extend([clip.start,clip.start+duration].map(|s|(s*rate as f64).ceil().max(0.)as u64));
            }
        }
        edges.sort_unstable();edges.dedup();schedules.push((delay,edges));
    }
    Ok(schedules)
}

fn apply_with(state:&State,destination:&str,mut seconds:impl FnMut(u64,&Track)->Option<f64>)->Result<(),String>{
    state.plugins.reset_stock_automation(destination)?;
    if !state.tracks.values().any(|track|matches!(track.kind.as_str(),"cc"|"cc3d")&&track.cc_lane==CcLane::Track(destination.into())){return Ok(());}
    let catalog=state.plugins.automation_catalog_cached()?;
    for id in &state.track_order {
        let track=&state.tracks[id];
        if !matches!(track.kind.as_str(),"cc"|"cc3d")||track.cc_lane!=CcLane::Track(destination.into()){continue;}
        let target=resolved(track,&catalog);
        if target["cc_parameter_writable"]!=true{continue;}
        let(Some(device),Some(parameter))=(target["cc_target_device"].as_u64(),target["cc_parameter_id"].as_u64())else{continue;};
        let Some(seconds)=seconds(device,track)else{continue;};
        for clip_id in &state.clip_order {
            let clip=&state.clips[clip_id];if clip.track!=*id{continue;}
            if let Some(value)=normalized_value(&clip.content,seconds-clip.start,track.cc_mod) {
                state.plugins.automate(device,u32::try_from(parameter).map_err(|_|"Plugin parameter id exceeds u32")?,value)?;
                break;
            }
        }
    }
    Ok(())
}

/// Adapter for legacy normalized plugin/fader/fixture destinations. The 3D
/// generator retains continuous turns; wrapping happens only at this boundary.
pub(super) fn normalized_value(content:&Content,seconds:f64,cc_mod:bool)->Option<f64>{
    value_for_target(content,seconds,cc_mod,false)
}
/// Only a destination whose native contract explicitly accepts unwrapped turns
/// may receive the continuous representation. Current plugin APIs are normalized.
pub(super) fn value_for_target(content:&Content,seconds:f64,cc_mod:bool,cyclic:bool)->Option<f64>{
    if !seconds.is_finite(){return None;}
    match content {
        Content::Cc{duration,points} if seconds>=0. && seconds<*duration=>Some(super::automation::evaluate_mode(points,seconds,cc_mod)),
        Content::Cc3d{duration,generator} if seconds>=0. && seconds<*duration=>Some(if cyclic{generator.output_value(seconds)}else{generator.evaluate(seconds).wrapped}),
        _=>None,
    }
}

#[cfg(test)] mod tests {
 use super::*;use super::super::document::dispatch;
 fn edit(s:&mut State,hook:&str,mut v:Value)->Value{v["document_revision"]=json!(s.revision);dispatch(s,hook,&v).unwrap()}
 #[test]fn dropdown_fader_selection_drives_rendered_gain_and_disconnects(){
  let mut s=State::default();
  for (id,kind) in [("a","audio"),("cc","cc")]{edit(&mut s,"PutTrack",json!({"id":id,"name":id,"kind":kind}));}
  edit(&mut s,"SetTrackMix",json!({"id":"cc","cc_action":"target_lane_pick","cc_lane":{"track":"a"}}));
  assert_eq!(s.tracks["cc"].gain_target.as_deref(),Some("a"));
  let snapshot=dispatch(&mut s,"Snapshot",&Value::Null).unwrap();let cc=&snapshot["tracks"][1];assert_eq!(cc["cc_devices"][0]["label"],"FADER");
  edit(&mut s,"PutClip",json!({"id":"curve","track":"cc","kind":"cc","start_seconds":0.,"duration_seconds":1.,"points":[{"offset_seconds":0.,"value":0.}]}));
  let rendered=edit(&mut s,"RenderRange",json!({"sample_rate":8000,"start_frame":0,"frames":8}));
  assert_eq!(rendered["track_mix"][0]["gain"],json!([0.,0.,0.,0.,0.,0.,0.,0.]));
  edit(&mut s,"SetTrackMix",json!({"id":"cc","cc_action":"target_lane_pick","cc_lane":null}));assert!(s.tracks["cc"].gain_target.is_none());
 }
 #[test]fn stock_eq_is_available_after_fader_and_preamp_is_excluded(){
  let mut s=State::default();edit(&mut s,"PutTrack",json!({"id":"cc","name":"CC","kind":"cc"}));
  let mut track=s.tracks["cc"].clone();track.cc_lane=CcLane::Track("a".into());
  let catalog=json!({"devices":[{"id":7,"track":"a","stock":true,"label":"EQ","parameters":[{"id":0,"label":"GAIN"}]},{"id":8,"track":"a","chain":"preamp"}]});
  let rows=devices(&track,&catalog);assert_eq!(rows.len(),2);assert_eq!(rows[1]["id"],7);
  track.cc_device_slot=1;assert_eq!(resolved(&track,&catalog)["cc_parameter_id"],0);
 }
}

#[cfg(test)] mod cyclic_adapter_tests {
    use super::*;
    use super::super::document::dispatch;
    fn edit(s:&mut State,hook:&str,mut value:Value)->Value {value["document_revision"]=json!(s.revision);dispatch(s,hook,&value).unwrap()}
    #[test]
    fn cc3d_normalized_adapter_wraps_only_at_destination_boundary(){
        let generator=super::super::automation_3d::parse(&json!({"position_turns":2.9,"speed_turns_per_second":1.,"output":"continuous"}),2.).unwrap();
        let content=Content::Cc3d{duration:2.,generator:generator.clone()};
        assert!((generator.evaluate(0.2).continuous-3.1).abs()<1e-12);
        assert!((normalized_value(&content,0.2,false).unwrap()-0.1).abs()<1e-12);
        assert!((normalized_value(&content,0.099,false).unwrap()-0.999).abs()<1e-12);
        assert!((normalized_value(&content,0.101,false).unwrap()-0.001).abs()<1e-12);
        assert_eq!(normalized_value(&content,-0.1,false),None);
        assert_eq!(normalized_value(&content,2.,false),None);
        assert_eq!(normalized_value(&content,f64::NAN,false),None);
    }
    #[test]
    fn cc3d_target_metadata_does_not_promise_native_continuous_support(){
        let mut s=State::default();edit(&mut s,"PutTrack",json!({"id":"cycle","name":"3D CC","kind":"cc3d"}));
        let target=resolved(&s.tracks["cycle"],&json!({"devices":[]}));
        assert_eq!(target["cc_output_adapter"],"wrapped");
        assert_eq!(target["cc_continuous_supported"],false);
    }
    #[test]
    fn cc3d_native_hue_accepts_continuous_negative_and_multiple_turns(){
        let mut s=State::default();
        edit(&mut s,"PutTrack",json!({"id":"cycle","name":"3D CC","kind":"cc3d"}));
        edit(&mut s,"SetTrackMix",json!({"id":"cycle","cc_action":"target_lane_pick","cc_lane":{"kind":"workspace"}}));
        edit(&mut s,"SetTrackMix",json!({"id":"cycle","cc_action":"target_param_pick","cc_parameter_slot":4}));
        edit(&mut s,"PutClip",json!({"id":"spiral","track":"cycle","kind":"cc3d","start_seconds":0.,"duration_seconds":8.,"generator":{"position_turns":-0.25,"speed_turns_per_second":1.,"output":"continuous"}}));
        let target=resolved(&s.tracks["cycle"],crate::theatre::lighting::catalog());
        assert_eq!(target["cc_target_parameter_label"],"HUE");assert_eq!(target["cc_continuous_supported"],true);
        assert_eq!(value_for_target(&s.clips["spiral"].content,3.,false,true),Some(2.75));
        let first=super::super::stage_lighting::evaluate(&s,0.);
        assert_eq!(super::super::stage_lighting::evaluate(&s,3.),first);
        let a=super::super::stage_lighting::evaluate(&s,0.25-1e-8);
        let b=super::super::stage_lighting::evaluate(&s,0.25+1e-8);
        assert!(a[0].iter().zip(b[0]).all(|(a,b)|(a-b).abs()<1e-6));
    }
    #[test]
    fn cc3d_workspace_seeks_use_wrapped_generator_without_altering_original_cc(){
        let mut s=State::default();
        edit(&mut s,"PutTrack",json!({"id":"cycle","name":"3D CC","kind":"cc3d"}));
        edit(&mut s,"SetTrackMix",json!({"id":"cycle","cc_action":"target_lane_pick","cc_lane":{"kind":"workspace"}}));
        edit(&mut s,"PutClip",json!({"id":"spiral","track":"cycle","kind":"cc3d","start_seconds":2.,"duration_seconds":4.,"generator":{"position_turns":0.25,"speed_turns_per_second":1.,"output":"continuous"}}));
        let at=super::super::stage_lighting::evaluate(&s,3.);
        assert!((at[0][3]-0.25).abs()<1e-12);
        assert_eq!(super::super::stage_lighting::evaluate(&s,5.),at);
        assert_eq!(super::super::stage_lighting::evaluate(&s,1.),crate::theatre::lighting::manual_defaults());
    }
}
