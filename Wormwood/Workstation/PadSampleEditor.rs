//! Pad-owned waveform context. Never inserts or edits a timeline clip.
use serde_json::{Value,json};
use super::bottom_panel::{AudioClip,Context};
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct Target{pub track:String,pub source:String,pub channel:usize,pub name:String,pub range:[f64;2],pub duration:f64}
pub(crate) fn apply(context:&mut Context,snapshot:&Value,track:Option<&str>){
 let Some(track)=track else{return;};
 context.selected_audio=None;context.pad_sample=None;
 let Some((channel,pad))=snapshot["drum_rack"]["channels"].as_array().into_iter().flatten().enumerate().find(|(_,p)|p["track"]==track)else{return;};
 let Some(source)=pad["source"].as_str()else{return;};
 let Some(pcm)=snapshot["sources"].as_array().into_iter().flatten().find(|s|s["id"]==source)else{return;};
 let rate=pcm["sample_rate"].as_u64().unwrap_or(0);let frames=pcm["frames"].as_u64().unwrap_or_else(||(pad["sample_duration"].as_f64().unwrap_or(0.)*rate as f64).round()as u64);
 if rate==0||frames==0{return;}
 let duration=frames as f64/rate as f64;
 let range=[pad["sample_start"].as_f64().unwrap_or(0.),pad["sample_end"].as_f64().unwrap_or(duration)];
 context.pad_sample=Some(Target{track:track.into(),source:source.into(),channel,name:pad["name"].as_str().unwrap_or("Sample").into(),range,duration});
 context.selected_audio=Some(AudioClip{loop_range:Some(range),trackless:false,output:String::new(),id:format!("pad:{track}:{source}"),source_offset:0,frames,sample_rate:rate as u32,gain:1.,start_seconds:0.,warp:Value::Null,warp_enabled:false,spectral_masks:0});
}
pub(crate) fn range_request(target:&Target,revision:u64,start:f64,end:f64)->Value{
 json!({"document_revision":revision,"action":"sample_range","channel":target.channel,"expected_track":target.track,"expected_source":target.source,"start_seconds":start,"end_seconds":end})
}

#[cfg(test)] mod tests{
 use super::*;use crate::workstation::document::{State,dispatch};
 fn call(s:&mut State,hook:&str,mut v:Value)->Result<Value,String>{v["document_revision"]=json!(s.revision);dispatch(s,hook,&v)}
 fn snap(s:&mut State)->Value{dispatch(s,"Snapshot",&Value::Null).unwrap()}
 fn fixture()->State{let mut s=State::default();call(&mut s,"PutSource",json!({"id":"pcm","sample_rate":8000,"channels":1,"samples":[0.,0.2,0.4,0.6,0.8,0.6,0.4,0.2]})).unwrap();for track in ["a","b"]{call(&mut s,"DrumRack",json!({"action":"add","track":track,"name":track,"source":"pcm"})).unwrap();}s}
 #[test]fn pad_preview_and_context_do_not_create_timeline_clips(){let mut s=fixture();let before=snap(&mut s);let rev=s.revision;
  let out=call(&mut s,"ClipEditorPreview",json!({"pad_track":"a","columns":4})).unwrap();assert_eq!(out["frames"],8);assert_eq!(out["waveform"].as_array().unwrap().len(),4);assert_eq!(s.revision,rev);assert_eq!(snap(&mut s),before);
  let mut c=Context::default();apply(&mut c,&before,Some("a"));assert_eq!(c.pad_sample.as_ref().unwrap().source,"pcm");assert_eq!(c.selected_audio.as_ref().unwrap().frames,8);assert!(before["clips"].as_array().unwrap().is_empty());
 }
 #[test]fn ranges_are_pad_owned_undoable_and_reject_replaced_sources(){let mut s=fixture();let mut c=Context::default();apply(&mut c,&snap(&mut s),Some("a"));let t=c.pad_sample.unwrap();
  let r=range_request(&t,s.revision,0.00013,0.00075);dispatch(&mut s,"DrumRack",&r).unwrap();let doc=snap(&mut s);assert_eq!(doc["drum_rack"]["channels"][0]["sample_start"],0.000125);assert_eq!(doc["drum_rack"]["channels"][1]["sample_start"],0.);assert_eq!(doc["sources"][0]["frames"],8);
  let mut stale=range_request(&t,s.revision,0.,0.0005);stale["expected_source"]=json!("different");assert!(dispatch(&mut s,"DrumRack",&stale).is_err());assert_eq!(snap(&mut s),doc);
  call(&mut s,"Undo",json!({})).unwrap();assert_eq!(snap(&mut s)["drum_rack"]["channels"][0]["sample_start"],0.);
 }
 #[test]fn replaced_and_removed_pads_cannot_keep_a_stale_editor_target(){let mut s=fixture();let mut c=Context::default();apply(&mut c,&snap(&mut s),Some("a"));let old=c.selected_audio.clone();let mut snap=snap(&mut s);snap["drum_rack"]["channels"][0]["source"]=json!("missing");apply(&mut c,&snap,Some("a"));assert!(c.pad_sample.is_none()&&c.selected_audio.is_none());assert!(old.is_some());}
}
