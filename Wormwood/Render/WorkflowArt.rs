//! Persistent, offline Blender artwork for right-panel workflow controls.
use std::{collections::BTreeMap, io::Read, path::Path};
use serde_json::Value;
pub(super) struct Bank { images:BTreeMap<String,[f32;4]> }
impl Bank {
 pub fn load(root:&Path,base:usize)->Result<(Self,Vec<u8>),String>{
  let dir=root.join("Art/AudioWorkstation/Baked/WorkflowIcons");
  let mut manifest=Vec::new();std::fs::File::open(dir.join("manifest.json")).map_err(|e|e.to_string())?.take(16385).read_to_end(&mut manifest).map_err(|e|e.to_string())?;
  if manifest.len()>16384{return Err("Workflow artwork manifest too large".into());}
  let value:Value=serde_json::from_slice(&manifest).map_err(|e|e.to_string())?;
  if value["schema"]!=1{return Err("Invalid workflow artwork schema".into());}
  let mut pixels=Vec::new();std::fs::File::open(dir.join("images.rgba8")).map_err(|e|e.to_string())?.take(16*1024*1024+1).read_to_end(&mut pixels).map_err(|e|e.to_string())?;
  if pixels.is_empty()||pixels.len()%4!=0||pixels.len()>16*1024*1024{return Err("Invalid workflow image storage".into());}
  let entries=value["entries"].as_array().filter(|a|a.len()==35).ok_or("Expected 35 workflow objects")?;
  let mut images=BTreeMap::new();
  for e in entries {
   let name=e["name"].as_str().ok_or("Missing workflow name")?;
   let n=|k:&str|e[k].as_u64().and_then(|v|usize::try_from(v).ok()).ok_or("Invalid workflow image dimensions");
   let (offset,w,h)=(n("offset")?,n("width")?,n("height")?);
   let address=base.checked_add(offset).ok_or("Workflow address overflow")?;
   if w!=256||h!=256||offset.checked_add(w*h).is_none_or(|end|end>pixels.len()/4)||address>u32::MAX as usize||address as f32 as usize!=address{return Err("Invalid workflow image bounds".into());}
   if images.insert(name.to_owned(),[address as f32,w as f32,h as f32,0.]).is_some(){return Err("Duplicate workflow image".into());}
  }
  for name in ["follow","learn","loop","drum_rack","audio_rays","keyboard","input_monitoring","meters","faders","arming","theatre","headset_view","settings","load","save","origami","noise_canceling"]{if !images.contains_key(name){return Err(format!("Missing workflow image: {name}"));}}
  Ok((Self{images},pixels))
 }
 pub fn piano(&self,index:usize)->Option<[f32;4]>{
  let names=["timeline","draw","paint","snap","tempo","meter","tuning","scale","root","arp","direction","count","harmony","play","spectrum_source","spectrum_type","default_sound","piano_loop"];
  self.images.get(&format!("piano_{}",names.get(index)?)).copied()
 }
 pub fn image(&self,label:&str)->Option<[f32;4]>{
  let name=match label {
   "LEARN"=>"learn","LOOP"=>"loop","DRUM RACK"=>"drum_rack","KEYBOARD"|"PIANO"|"CHORDS"=>"keyboard",
   "LANE METERS"=>"meters","LANE FADERS"=>"faders","LANE ARMING"=>"arming",
   "CAMERAS"|"PLAYER VIEW"=>"headset_view","SETTINGS"=>"settings","LOAD"=>"load","SAVE"=>"save",s if s.starts_with("ORIGAMI")=>"origami",
   s if s.starts_with("FOLLOW ")=>"follow",s if s.starts_with("RAYS ")=>"audio_rays",
   s if s.starts_with("INPUT ")=>"input_monitoring",s if s.starts_with("SPEAKERS ")=>"theatre",
   s if s.starts_with("NOISE CANCEL")=>"noise_canceling",_=>return None,
  };self.images.get(name).copied()
 }
}
