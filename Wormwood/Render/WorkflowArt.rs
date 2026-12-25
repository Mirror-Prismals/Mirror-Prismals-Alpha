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
  // New artwork travels in a separate bank. A client opening an older
  // installed art pack can still draw each control with its original sprites.
  const PANEL: [(&str, &str); 6] = [
      ("fit_panels", "settings"), ("animation", "piano_play"),
      ("track_top", "piano_direction"), ("track_bottom", "piano_direction"),
      ("track_free", "piano_direction"), ("edge_hover","settings"),
  ];
  const TILE: usize = 192;
  let byte_count = PANEL.len() * TILE * TILE * 4;
  let first = pixels.len() / 4;
  match std::fs::File::open(dir.join("panel-controls.rgba8")) {
      Ok(file) => {
          let read = file.take(byte_count as u64 + 1).read_to_end(&mut pixels).map_err(|e|e.to_string())?;
          if read != byte_count && read != byte_count - TILE*TILE*4 {return Err("Invalid panel image storage".into());}
          for (i,(name,fallback)) in PANEL.into_iter().enumerate() {
              if i*TILE*TILE*4 == read {
                  images.insert(name.to_owned(),images[fallback]);
                  continue;
              }
              let address=base.checked_add(first+i*TILE*TILE).ok_or("Panel address overflow")?;
              if address>u32::MAX as usize || address as f32 as usize!=address {
                  return Err("Invalid panel image address".into());
              }
              images.insert(name.to_owned(),[address as f32,TILE as f32,TILE as f32,0.]);
          }
      }
      Err(e) if e.kind()==std::io::ErrorKind::NotFound => {
          for (name,existing) in PANEL {
              let image=*images.get(existing).ok_or("Missing fallback panel artwork")?;
              images.insert(name.to_owned(),image);
          }
      }
      Err(e)=>return Err(e.to_string()),
  }
  Ok((Self{images},pixels))
 }
 pub fn piano(&self,index:usize)->Option<[f32;4]>{
  let names=["timeline","draw","paint","snap","tempo","meter","tuning","scale","root","arp","direction","count","harmony","play","spectrum_source","spectrum_type","default_sound","piano_loop"];
  self.images.get(&format!("piano_{}",names.get(index)?)).copied()
 }
 pub fn image(&self,label:&str)->Option<[f32;4]>{
  let name=match label {
   "LEARN"=>"learn","LOOP"=>"loop","DRUM RACK"=>"drum_rack","KEYBOARD"|"PIANO"|"CHORDS"=>"keyboard",
   "EDGE HOVER"=>"edge_hover","FIT PANELS"=>"fit_panels","ANIMATE ON"|"ANIMATE OFF"=>"animation",
   "TRACK TOP"=>"track_top","TRACK BOTTOM"=>"track_bottom","TRACK FREE"=>"track_free",
   "LANE METERS"=>"meters","LANE FADERS"=>"faders","LANE ARMING"=>"arming",
   "CAMERAS"|"PLAYER VIEW"=>"headset_view","SETTINGS"=>"settings","LOAD"=>"load","SAVE"=>"save",s if s.starts_with("ORIGAMI")=>"origami",
   s if s.starts_with("FOLLOW ")=>"follow",s if s.starts_with("RAYS ")=>"audio_rays",
   s if s.starts_with("INPUT ")=>"input_monitoring",s if s.starts_with("SPEAKERS ")=>"theatre",
   s if s.starts_with("NOISE CANCEL")=>"noise_canceling",_=>return None,
  };self.images.get(name).copied()
 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workflow_art_covers_page_two_control_states() {
        let base=1<<25; // large enough to test exact floating-point tile offsets
        let (bank,pixels)=Bank::load(Path::new(env!("CARGO_MANIFEST_DIR")),base).unwrap();
        for label in ["FOLLOW ON","FOLLOW OFF","LEARN","LOOP","DRUM RACK","RAYS OFF","RAYS ON",
                      "KEYBOARD","INPUT ON","INPUT OFF","LANE METERS","LANE FADERS","LANE ARMING",
                      "SPEAKERS ON","SPEAKERS OFF","CAMERAS","PLAYER VIEW","LOAD","SAVE",
                      "ORIGAMI: FIX","EDGE HOVER","FIT PANELS","NOISE CANCEL","ANIMATE ON","ANIMATE OFF",
                      "TRACK TOP","TRACK BOTTOM","TRACK FREE"] {
            let [address,w,h,_]=bank.image(label).unwrap_or_else(||panic!("No icon for {label}"));
            let first=(address as usize-base)*4;
            let bytes=&pixels[first..first+(w*h) as usize*4];
            assert!(bytes.chunks_exact(4).any(|p| p[3]>128),"{label} is empty");
        }
        assert_eq!(bank.image("ANIMATE ON"),bank.image("ANIMATE OFF"));
        assert_ne!(bank.image("TRACK TOP"),bank.image("TRACK BOTTOM"));
        assert_ne!(bank.image("TRACK BOTTOM"),bank.image("TRACK FREE"));
        assert!(bank.piano(17).is_some());
    }
}
