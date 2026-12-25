//! AUTHOR POLICY, 2026-11-08: the DAW is an image compositor.
//! Gem lighting is immutable artwork built OFFLINE by bake_daw_art.py. Never
//! invalidate it for movement, pressure, text, meters, clips, zoom, lighting or
//! settling. Slightly stale reflections/refraction are explicitly accepted.
//! Do not restore a live optical fallback to improve screenshot equivalence.
//! July is the original red 3D gem default; themes may mix 2D and 3D elements.
//! The old optical renderer is retained only as an explicit research alternative.
#[cfg(not(target_arch="wasm32"))]
use super::*;
#[cfg(target_arch="wasm32")]
use {std::path::Path,serde_json::{Value,json}};
#[cfg(not(target_arch="wasm32"))]
type UploadQueue = WGPUQueue;
#[cfg(target_arch="wasm32")]
type UploadQueue = ();
use std::collections::BTreeMap;
#[path="BubbleArt.rs"]
mod bubble_art;
#[path="CardinalThemeAtlas.rs"]
mod cardinal_atlas;
#[path="ClipArt.rs"]
mod clip_art;
#[path="WorkflowArt.rs"]
mod workflow_art;
#[path="DrumPadArt.rs"]
mod drum_pad_art;
#[cfg(not(target_arch="wasm32"))]
#[path="CustomBackground.rs"] mod custom_background;
struct Animation{row:usize,family:usize,age:f64,updated:f64,born:Option<f64>,phase:f64}
const STRIDE:usize=8;
const MAX:usize=8192;
// Mixer mute uses the original red/white ruby when no finish is selected.
// Keep this role separate from generic themed buttons and transport IDs.
const MIXER_MUTE_ID:usize=940000;
fn fixed_mixer_mute(kind:f32,id:f32)->bool{kind==1.&&id==MIXER_MUTE_ID as f32}
// Page navigation reuses the same immutable red/white mini-gem images.
// A dedicated role lets the theme address page selectors independently.
const PAGE_SELECTOR_ID:usize=940001;
fn fixed_page_selector(kind:f32,id:f32)->bool{kind==1.&&id==PAGE_SELECTOR_ID as f32}
const PAGE_SELECTOR_ART_ROOT:i64=-24;
const THEME_BASE:usize=MAX*STRIDE+4;
// Independent compositor ownership: four sprite flags per metadata row.
// Keep artwork, animated bubble rows and theme slots unchanged.
const TIMELINE_LAYER_BASE:usize=THEME_BASE+MAX*8+32;
const PANEL_LIGHT_BASE:usize=TIMELINE_LAYER_BASE+MAX/4;
const PANEL_LIGHT_ROWS:usize=1+crate::workstation::theme_studio::MAX_STAGE_LIGHTS*5;
const MATERIAL_BASE:usize=PANEL_LIGHT_BASE+PANEL_LIGHT_ROWS;
const METADATA_ROWS:usize=MATERIAL_BASE+MAX;
fn stage_light_header(design:&crate::workstation::theme_studio::Design,count:usize)->[f32;4]{
 [if design.stage_enabled{count.min(crate::workstation::theme_studio::MAX_STAGE_LIGHTS)as f32}else{0.},
 if design.stage_enabled{design.stage_ambient}else{design.stage_ambient.max(1.)},
 if design.baked_shading{1.}else{0.},1.]
}
fn timeline_layer_flags(count:usize,ranges:&[(usize,usize)],enabled:bool)->Vec<[f32;4]>{
 let mut flags=vec![[0.;4];count.div_ceil(4)];
 if enabled {for &(start,end) in ranges {for sprite in start/STRIDE..(end/STRIDE).min(count){flags[sprite/4][sprite%4]=1.;}}}
 flags
}
pub(super) fn enabled()->bool{cfg!(any(target_os="macos",target_os="linux",target_os="windows"))&&std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref()!=Ok("1")}
#[derive(Clone)]
struct Art{offset:usize,edge:usize,lo:[f32;3],hi:[f32;3],tint:bool,display_encoded:bool}
fn number(v:&Value,k:&str)->Result<usize,String>{v[k].as_u64().and_then(|n|usize::try_from(n).ok()).ok_or_else(||format!("invalid baked art {k}"))}
fn replace_body(s:&mut String,name:&str,body:&str)->Result<(),String>{
 let start=s.find(&format!("fn {name}(" )).ok_or_else(||format!("baked shader missing {name}"))?;
 let a=start+s[start..].find('{').ok_or("baked shader function body")?;let mut depth=1;let mut end=a+1;
 for (i,c) in s[a+1..].char_indices(){if c=='{'{depth+=1;}if c=='}'{depth-=1;}if depth==0{end=a+1+i;break;}}
 if depth!=0{return Err("baked shader unbalanced function".into());}s.replace_range(a+1..end,body);Ok(())
}
// The base draw covers camera geometry only; the compositor owns the final
// fullscreen quad. Preserve table/theatre shading while removing the unused
// fullscreen optical branch before the native driver compiles the pipeline.
pub(super) fn base_source(original:&str)->Result<String,String>{
 let mut s=original.to_owned();
 replace_body(&mut s,"workstationShade","return vec4<f32>(0.0);")?;
 // This coverage query belongs to the old fullscreen optical quad, not the
 // camera-material branches that return above it. The baked pass owns coverage.
 replace_body(&mut s,"gemBackdropVisible","return true;")?;
 Ok(s)
}
fn source(original:&str)->Result<String,String>{
 let mut s=original.to_owned();
 // Hard guard: even an accidental use of the old entry cannot trace optics
 // inside this module. Canonical optical source remains available to the
 // separately invoked offline baker, never the interactive compositor.
 replace_body(&mut s,"gemTrace","return vec3<f32>(0.0);")?;
 for name in ["gemEngravingLight","gemControlEngravingLight","gemBarEngravingLight","gemMixerEngravingLight","gemTimelineEngravingLight"]{
  replace_body(&mut s,name,"return gemRow(214).xyz*2.0;")?;
 }
 // The draggable handle is an unlit white chevron below.
 // Keep the line and loop guides, but suppress their old yellow box handle.
 s=s.replace("if(gemRow(barBase+8).y>0.5&&control.z>0.0){", "if(false){");
 s.push_str(include_str!("WorkstationBaked.wgsl"));
 s.push_str(include_str!("CardinalTheme.wgsl"));
 s.push_str(include_str!("CardinalClassicGlyph.wgsl"));
 s.push_str(include_str!("PianoNoteStyles.wgsl"));
 Ok(s)
}
pub(super) struct Pipeline{
 #[cfg(not(target_arch="wasm32"))] custom_background:custom_background::Background,
 #[cfg(not(target_arch="wasm32"))] piano_background:custom_background::Background,
 piano_active:bool,piano_inherit:bool,
 #[cfg(not(target_arch="wasm32"))] api:&'static Api,
 #[cfg(not(target_arch="wasm32"))] device:WGPUDevice,
 #[cfg(not(target_arch="wasm32"))] shader:WGPUShaderModule,
 #[cfg(not(target_arch="wasm32"))] layout:WGPUBindGroupLayout,
 #[cfg(not(target_arch="wasm32"))] pipeline_layout:WGPUPipelineLayout,
 #[cfg(not(target_arch="wasm32"))] render:WGPURenderPipeline,
 #[cfg(not(target_arch="wasm32"))] overlay:WGPURenderPipeline,
 #[cfg(not(target_arch="wasm32"))] backdrop:WGPURenderPipeline,
 #[cfg(not(target_arch="wasm32"))] camera_feed:WGPUBuffer,
 #[cfg(not(target_arch="wasm32"))] group:WGPUBindGroup,
 #[cfg(not(target_arch="wasm32"))] images:WGPUBuffer,
 #[cfg(not(target_arch="wasm32"))] metadata:WGPUBuffer,
 plain_screen:bool,
 bubble_bank:bubble_art::Bank,
 #[cfg(not(target_arch="wasm32"))] rgba_images:[WGPUBuffer;2],
 animations:Vec<Animation>,births:BTreeMap<u64,Option<f64>>,started:std::time::Instant,last_animation:std::time::Instant,animation_uploads:u64,fixed_time:Option<f64>,
 cardinal_atlas:Option<cardinal_atlas::Atlas>,
 theme_offsets:[f32;2],
 theme:Option<std::sync::Arc<crate::workstation::cardinal_theme::Theme>>,
 theme_selection:String,
 has_3d_art:bool,
 studio:[f32;4],
 mini:(i64,usize),
 clip_art:clip_art::Bank,
 workflow_art:workflow_art::Bank,
 edison_art:[[f32;4];2],
 drum_pad_art:drum_pad_art::Bank,
 scrollbar:[[f32;4];2],
 art:BTreeMap<(i64,usize),Art>,rows:Vec<[f32;4]>,count:u32,uploads:u64,draws:std::cell::Cell<u64>,missing:std::collections::BTreeSet<(i64,usize)>,bytes:usize,image_buffer_bytes:usize,auxiliary_buffer_bytes:usize,
}
// Index zero is zoom in both the timeline and waveform editor packets.
fn timeline_bar_art(_index:usize)->(i64,usize){(-1,32)}
// Author-selected Ruby Tips default is independent of the underlying panel gem.
// Explicit theme material choices, including Original ivory, still win.
fn default_sprite_material(sprite:&[[f32;4]],theme:Option<&Value>)->(u8,u8){
 if sprite[3][0]==0.{crate::workstation::theme_studio::panel_surface(theme,sprite[3][1] as usize)}
 else if sprite[3][0]==4.&&matches!(sprite[3][1] as u32,0|1){(0,12)}else{(0,0)}
}
fn r(frame:&[[f32;4]],at:usize)->[f32;4]{frame.get(at).copied().unwrap_or([0.;4])}
fn studio_row(mut art:[f32;4],frame:&[[f32;4]])->[f32;4]{
 art[3]*=if r(frame,11)[3]>0.5&&r(frame,9)[2]<0.5&&r(frame,9)[0]>=0.{1.}else{0.};art
}
fn image_address(words:usize)->Result<f32,String>{
 let encoded=words as f32;
 if words>u32::MAX as usize||encoded as usize!=words{return Err("theme image address is not exactly representable".into());}
 Ok(encoded)
}
// Independent of panel materials. Reuse the unlit RGBA8 image path for the
// original two-dimensional outlet. The only extra work at interaction time
// is choosing the empty or connected image and applying its pose.
fn install_edison_art(root:&Path,pixels:&mut Vec<u8>)->Result<[[f32;4];2],String>{
 use std::io::Read;
 const SIZE:usize=(256*256+448*768)*4;
 let file=std::fs::File::open(root.join("Art/AudioWorkstation/Baked/Edison2D.rgba8"))
    .map_err(|e|format!("Missing baked Edison sockets: {e}"))?;
 pixels.resize(pixels.len().next_multiple_of(1024),0);
 let base=pixels.len()/4;
 if file.take((SIZE+1) as u64).read_to_end(pixels).map_err(|e|e.to_string())?!=SIZE{
    return Err("Invalid 2D Edison artwork size".into());
 }
 Ok([[image_address(base)?,256.,256.,0.],[image_address(base+256*256)?,448.,768.,0.]])
}
fn socket_variant(index:usize,material:usize)->Option<usize>{
 use crate::workstation::edison_demo::{BASE,PLUG_BASE};
 if !(13..29).contains(&index){return None;}
 // Inline stock instruments share instance numbers with sockets.
 match material { BASE=>Some(0), PLUG_BASE=>Some(1), _=>None }
}
fn flat_socket(mut image:[f32;4],pose:[f32;4],clip:[f32;4],index:usize,flags:f32)->[[f32;4];STRIDE]{
 // The full molded face spans the upper-left 256 px in either bake. Use
 // that anchor even for the longer plugged-in cable. Never resize the chain.
 let side=pose[3]*0.056;
 let w=side*image[1]/256.;
 let h=side*image[2]/256.;
 image[3]=flags;
 [[pose[0]+(w-side)*0.5,pose[1]-(h-side)*0.5,w*0.5,h*0.5],
  [pose[2],0.,0.,0.],clip,[19.,(4+index*256)as f32,0.,0.],
  [0.;4],[0.;4],image,[0.;4]]
}
// A modeled outlet remains real hardware even in a theme that maps
// every generic button to a flat rectangle. See image() for the tag.
fn modeled_socket(s:&[[f32;4]])->bool{
 s[3][0]==1. && (3332. ..7428.).contains(&s[3][1]) && s[7][2]==1.
}
// CandyShell's two historical entries contain identical colored artwork.
// Page selectors always use the original ruby/white pair, under private keys,
// without replacing the surrounding bank or its existing control materials.
fn install_page_selector_art(root:&Path,candy:bool,mini:(i64,usize),pixels:&mut Vec<u8>,art:&mut BTreeMap<(i64,usize),Art>)->Result<(),String>{
 const LIMIT:usize=128*1024*1024;
 if !candy {
  for variant in 0..2 {
   let key=if variant==0{mini}else{(mini.0,12704)};
   let mut image=art.get(&key).cloned().ok_or("missing original page-selector artwork")?;
   image.tint=false;
   art.insert((PAGE_SELECTOR_ART_ROOT,variant),image);
  }
  return Ok(());
 }
 use std::io::{Read,Seek,SeekFrom};
 let path=root.join("Art/AudioWorkstation/Baked");
 let mut manifest_bytes=Vec::new();
 std::fs::File::open(path.join("manifest.json")).map_err(|e|e.to_string())?
  .take(1_048_577).read_to_end(&mut manifest_bytes).map_err(|e|e.to_string())?;
 if manifest_bytes.len()>1_048_576{return Err("page-selector manifest exceeds limit".into());}
 let manifest:Value=serde_json::from_slice(&manifest_bytes).map_err(|e|e.to_string())?;
 if manifest["schema"]!=1{return Err("unsupported page-selector artwork schema".into());}
 let entries=manifest["entries"].as_array().ok_or("missing page-selector artwork entries")?;
 let mut file=std::fs::File::open(path.join("images.rgba32f")).map_err(|e|e.to_string())?;
 let source_bytes=usize::try_from(file.metadata().map_err(|e|e.to_string())?.len()).map_err(|_|"page-selector image storage overflow")?;
 if source_bytes>LIMIT{return Err("original page-selector image storage exceeds limit".into());}
 let mut planned=Vec::new();let mut total=pixels.len();
 for name in ["GemButton_Mini","MuteIvory"] {
  let entry=entries.iter().find(|e|e["name"]==name).ok_or_else(||format!("missing original {name}"))?;
  let edge=number(entry,"edge")?;let offset=number(entry,"offset")?;
  let lo:[f32;3]=serde_json::from_value(entry["min"].clone()).map_err(|e|e.to_string())?;
  let hi:[f32;3]=serde_json::from_value(entry["max"].clone()).map_err(|e|e.to_string())?;
  if edge==0||edge>2048||lo.iter().zip(hi).any(|(a,b)|!a.is_finite()||!b.is_finite()||*a>=b){return Err("invalid page-selector image bounds".into());}
  let length=edge.checked_mul(edge).and_then(|n|n.checked_mul(32)).ok_or("page-selector image size overflow")?;
  let start=offset.checked_mul(16).ok_or("page-selector image offset overflow")?;
  if start.checked_add(length).is_none_or(|end|end>source_bytes){return Err("page-selector artwork exceeds its source storage".into());}
  total=total.checked_add(length).filter(|n|*n<=LIMIT).ok_or("page-selector artwork exceeds the 128 MiB storage-buffer limit")?;
  planned.push((start,length,Art{offset:0,edge,lo,hi,tint:false,display_encoded:entry["display_encoded"].as_bool().unwrap_or(false)}));
 }
 if pixels.len()%16!=0{return Err("unaligned page-selector image storage".into());}
 pixels.reserve_exact(total-pixels.len());
 for (variant,(start,length,mut image)) in planned.into_iter().enumerate() {
  image.offset=pixels.len()/16;
  file.seek(SeekFrom::Start(start as u64)).map_err(|e|e.to_string())?;
  let at=pixels.len();pixels.resize(at+length,0);
  file.read_exact(&mut pixels[at..]).map_err(|e|e.to_string())?;
  art.insert((PAGE_SELECTOR_ART_ROOT,variant),image);
 }
 Ok(())
}
// Each WebGPU storage binding has its own 128 MiB budget. Keep the large
// note flipbooks in their own binding so adding new finishes cannot push
// the arrangement over the limit. Both atlases use local pixel offsets.
// This is the same immutable artwork on every host, uploaded once at startup.
struct StaticArtwork {
 pixels: Vec<u8>,
 theme_offsets: [f32;2],
 studio: [f32;4],
 clip_art: clip_art::Bank,
 workflow_art: workflow_art::Bank,
 edison_art:[[f32;4];2],
 drum_pad_art: drum_pad_art::Bank,
 scrollbar: [[f32;4];2],
}
fn static_artwork(root:&Path,cardinal_pixels:Option<&[u8]>)->Result<StaticArtwork,String>{
  let mut pixels=Vec::new();
  let mut theme_offsets=[0.;2];
  if let Some(cardinal_pixels)=cardinal_pixels{
   let grain=std::fs::read(root.join("Art/AudioWorkstation/CardinalThemes/grain.rgba8")).map_err(|e|format!("Cardinal grain artwork missing: {e}"))?;
   if grain.len()!=1024*1024*4{return Err("invalid Cardinal grain image size".into());}
   theme_offsets[0]=image_address(pixels.len()/4)?;pixels.extend_from_slice(&grain);
   theme_offsets[1]=image_address(pixels.len()/4)?;pixels.extend_from_slice(cardinal_pixels);
   if pixels.len()/4>u32::MAX as usize{return Err("mixed theme artwork exceeds image addressing".into());}
  }
  // The background is a separate offline Cycles image, never live lighting.
  let studio;
  {
   let image=std::fs::read(root.join("Art/AudioWorkstation/StudioBackdrop/studio.rgba8")).map_err(|e|format!("Baked studio background missing: {e}"))?;
   if image.len()!=1024*768*4{return Err("invalid baked studio background size".into());}
   studio=[image_address(pixels.len()/4)?,1024.,768.,1.];pixels.extend_from_slice(&image);
  }
  let (clip_art,clip_pixels)=clip_art::Bank::load(root,pixels.len()/4)?;
  pixels.extend_from_slice(&clip_pixels);
  // Offline transparent glass sprites: pointer movement only transforms these pixels.
  let glass=std::fs::read(root.join("Art/AudioWorkstation/Baked/Scrollbar/images.rgba8")).map_err(|e|format!("Missing baked scrollbar artwork: {e}"))?;
  if glass.len()!=1024*64*4*2{return Err("invalid scrollbar artwork size".into());}
  let scrollbar=std::array::from_fn(|i|[(pixels.len()/4+i*1024*64)as f32,1024.,64.,if i==0{0.035}else{0.065}]);
  pixels.extend_from_slice(&glass);
  // Align RGBA8 addresses so f32 metadata preserves exact offsets.
  pixels.resize(pixels.len().next_multiple_of(1024),0);
  let (workflow_art,workflow_pixels)=workflow_art::Bank::load(root,pixels.len()/4)?;
  pixels.extend_from_slice(&workflow_pixels);
  let edison_art=install_edison_art(root,&mut pixels)?;
  // A tile-aligned address remains exact in f32 metadata even past 2^24 pixels.
  // The complete silicone material and LED illumination were baked in Blender.
  pixels.resize(pixels.len().next_multiple_of(256*256*4),0);
  let (drum_pad_art,drum_pad_pixels)=drum_pad_art::Bank::load(root,pixels.len()/4)?;
  pixels.extend_from_slice(&drum_pad_pixels);
  if pixels.len()>128*1024*1024{return Err("static theme artwork exceeds the 128 MiB storage-buffer limit".into());}
  Ok(StaticArtwork{pixels,theme_offsets,studio,clip_art,workflow_art,edison_art,drum_pad_art,scrollbar})
}
fn control_row(f:&[[f32;4]],i:usize)->usize{if i>=125{r(f,44592)[0]as usize+5*(i-125)}else if i>=65{r(f,44288)[0]as usize+5*(i-65)}else if i>=61{r(f,232)[0]as usize+32+2*(i-61)}else if i>=29{r(f,247)[0]as usize+2*(i-29)}else if i>=13{r(f,232)[0]as usize+2*(i-13)}else if i>=10{226+2*(i-10)}else{192+2*i}}
impl Pipeline{
 pub(super) unsafe fn new(#[cfg(not(target_arch="wasm32"))] c:&Client,root:&Path,original:&str)->Result<Self,String>{
  let theme=crate::workstation::cardinal_theme::selected(root)?;
  let candy=theme.as_ref().is_some_and(|t|t.document["artwork_bank"]=="CandyShell");
  let path=root.join(if candy{"Art/AudioWorkstation/CandyShell/Baked"}else{"Art/AudioWorkstation/Baked"});let manifest:Value=serde_json::from_slice(&std::fs::read(path.join("manifest.json")).map_err(|e|format!("Baked DAW artwork missing; run offline bake: {e}"))?).map_err(|e|e.to_string())?;
  if manifest["schema"]!=1{return Err("unsupported baked DAW artwork schema".into());}
  // Piano Gem and Bubble choices remain available under every surrounding theme.
  let needs_3d=true;
  let (cardinal_atlas,cardinal_pixels)=if let Some(t)=&theme{let (a,p)=cardinal_atlas::Atlas::load(root,t)?;(Some(a),p)}else{(None,vec![])};
  let mut pixels=if needs_3d{std::fs::read(path.join("images.rgba32f")).map_err(|e|format!("{}: {e}",path.join("images.rgba32f").display()))?}else{vec![0u8;16]};
  if pixels.is_empty()||pixels.len()%4!=0||pixels.len()>128*1024*1024{return Err("invalid baked DAW image storage".into());}
  let mut art=BTreeMap::new();
  for entry in manifest["entries"].as_array().ok_or("baked DAW entries missing")?{
   let key=entry["root"].as_i64().ok_or("baked art root")?;let material=number(entry,"material")?;let offset=number(entry,"offset")?;let edge=number(entry,"edge")?;
   let lo:[f32;3]=serde_json::from_value(entry["min"].clone()).map_err(|e|e.to_string())?;let hi:[f32;3]=serde_json::from_value(entry["max"].clone()).map_err(|e|e.to_string())?;
   if edge==0||edge>2048||(needs_3d&&offset.checked_add(edge*edge*2).is_none_or(|n|n>pixels.len()/16))||lo.iter().zip(hi).any(|(a,b)|!a.is_finite()||!b.is_finite()||*a>=b){return Err("invalid baked DAW image bounds".into());}
   let name=entry["name"].as_str().unwrap_or("");
   let tint=name.starts_with("Panel")||name.starts_with("GemButton_")||name.starts_with("StockEQ");
   art.insert((key,material),Art{offset,edge,lo,hi,tint,display_encoded:entry["display_encoded"].as_bool().unwrap_or(false)});
  }
  let mini_entry=manifest["entries"].as_array().unwrap().iter().find(|e|e["name"]=="GemButton_Mini").ok_or("missing baked mini button")?;
  let mini=(mini_entry["root"].as_i64().unwrap(),number(mini_entry,"material")?);
  install_page_selector_art(root,candy,mini,&mut pixels,&mut art)?;
  let (bubble_bank,film_pixels)=bubble_art::Bank::load_mode(root,needs_3d)?;
  let StaticArtwork{pixels:static_pixels,theme_offsets,studio,clip_art,workflow_art,edison_art,drum_pad_art,scrollbar}=
      static_artwork(root,theme.as_ref().map(|_|cardinal_pixels.as_slice()))?;
  let fixed_time=std::env::var("WORMWOOD_BUBBLE_ART_TIME").ok().and_then(|v|v.parse::<f64>().ok()).filter(|v|v.is_finite()&&(0. ..=1e9).contains(v));
  let disk_bytes=pixels.len()+cardinal_pixels.len();
  let image_pixels=pixels;
  #[cfg(not(target_arch="wasm32"))] let a=c.api;
  let mut p=Self{#[cfg(not(target_arch="wasm32"))] custom_background:custom_background::Background::new(a,c.device,c.format),#[cfg(not(target_arch="wasm32"))] piano_background:custom_background::Background::new(a,c.device,c.format),piano_active:false,piano_inherit:false,mini,clip_art,workflow_art,edison_art,drum_pad_art,scrollbar,cardinal_atlas,theme_offsets,theme_selection:crate::workstation::cardinal_theme::label(root),has_3d_art:needs_3d,theme,studio,bubble_bank,#[cfg(not(target_arch="wasm32"))] rgba_images:[ptr::null_mut();2],animations:Vec::new(),births:BTreeMap::new(),started:std::time::Instant::now(),last_animation:std::time::Instant::now(),animation_uploads:0,fixed_time,#[cfg(not(target_arch="wasm32"))] api:a,#[cfg(not(target_arch="wasm32"))] device:c.device,#[cfg(not(target_arch="wasm32"))] shader:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] layout:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] pipeline_layout:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] render:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] overlay:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] backdrop:ptr::null_mut(),plain_screen:false,#[cfg(not(target_arch="wasm32"))] camera_feed:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] group:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] images:ptr::null_mut(),#[cfg(not(target_arch="wasm32"))] metadata:ptr::null_mut(),art,rows:vec![],count:0,uploads:0,draws:std::cell::Cell::new(0),missing:Default::default(),bytes:disk_bytes,image_buffer_bytes:image_pixels.len(),auxiliary_buffer_bytes:static_pixels.len()};
  #[cfg(not(target_arch="wasm32"))] {
  p.images=(a.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{label:view("Immutable offline DAW artwork"),size:image_pixels.len()as u64,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
  p.metadata=(a.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{label:view("Live sprite transforms, never lighting"),size:(METADATA_ROWS*16)as u64,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
  if p.images.is_null()||p.metadata.is_null(){return Err("baked DAW buffer allocation failed".into());}
  (a.wgpuQueueWriteBuffer)(c.queue,p.images,0,image_pixels.as_ptr().cast(),image_pixels.len());
  for (buffer,(label,bytes)) in p.rgba_images.iter_mut().zip([
   ("Static theme and workflow artwork",&static_pixels),
   ("Offline Cycles translucent bubble frames",&film_pixels),
  ]){
   *buffer=(a.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{label:view(label),size:bytes.len()as u64,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
   if buffer.is_null(){return Err(format!("{label} buffer allocation failed"));}
   (a.wgpuQueueWriteBuffer)(c.queue,*buffer,0,bytes.as_ptr().cast(),bytes.len());
  }
  p.camera_feed=(a.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{label:view("Retained security camera display"),size:crate::scene_assets::SCREEN_BYTES as u64,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
  if p.camera_feed.is_null(){return Err("camera display allocation failed".into());}
  let buffers=[c.vertex_buffer,c.texture_buffer,p.images,p.metadata,p.rgba_images[0],p.camera_feed,p.rgba_images[1]];let sizes=[crate::scene_limits::SCENE_BUFFER_BYTES,c.texture_capacity as u64,image_pixels.len()as u64,(METADATA_ROWS*16)as u64,static_pixels.len()as u64,crate::scene_assets::SCREEN_BYTES as u64,film_pixels.len()as u64];
  let entries:Vec<_>=(0..buffers.len()).map(|i|WGPUBindGroupEntry{binding:i as u32,buffer:buffers[i],size:sizes[i],..Default::default()}).collect();
  let layouts:Vec<_>=(0..buffers.len()).map(|i|WGPUBindGroupLayoutEntry{binding:i as u32,visibility:WGPUShaderStage_Vertex|WGPUShaderStage_Fragment,buffer:WGPUBufferBindingLayout{type_:WGPUBufferBindingType_ReadOnlyStorage,minBindingSize:sizes[i],..Default::default()},..Default::default()}).collect();
  p.layout=(a.wgpuDeviceCreateBindGroupLayout)(c.device,&WGPUBindGroupLayoutDescriptor{entryCount:layouts.len(),entries:layouts.as_ptr(),..Default::default()});
  p.pipeline_layout=(a.wgpuDeviceCreatePipelineLayout)(c.device,&WGPUPipelineLayoutDescriptor{bindGroupLayoutCount:1,bindGroupLayouts:&p.layout,..Default::default()});
  p.group=(a.wgpuDeviceCreateBindGroup)(c.device,&WGPUBindGroupDescriptor{layout:p.layout,entryCount:entries.len(),entries:entries.as_ptr(),..Default::default()});
  let mut s=source(original)?;
  if p.theme.is_some(){s=s.replace("const THEME_ENABLED:bool=false;","const THEME_ENABLED:bool=true;");}let wgsl=WGPUShaderSourceWGSL{chain:WGPUChainedStruct{next:ptr::null(),sType:WGPUSType_ShaderSourceWGSL},code:view(&s)};
  p.shader=(a.wgpuDeviceCreateShaderModule)(c.device,&WGPUShaderModuleDescriptor{nextInChain:&wgsl.chain,label:view("DAW sprite compositor: NO live gem lighting")});
  let blend=WGPUBlendState{color:WGPUBlendComponent{operation:WGPUBlendOperation_Add,srcFactor:WGPUBlendFactor_One,dstFactor:WGPUBlendFactor_OneMinusSrcAlpha},alpha:WGPUBlendComponent{operation:WGPUBlendOperation_Add,srcFactor:WGPUBlendFactor_One,dstFactor:WGPUBlendFactor_OneMinusSrcAlpha}};
  let target=WGPUColorTargetState{format:c.format,blend:&blend,writeMask:WGPUColorWriteMask_All,..Default::default()};
  let depth=WGPUDepthStencilState{format:WGPUTextureFormat_Depth32Float,depthWriteEnabled:WGPUOptionalBool_True,depthCompare:WGPUCompareFunction_LessEqual,..Default::default()};
  for mode in 0..3{
   let overlay=mode!=0;
   let fragment=WGPUFragmentState{module:p.shader,entryPoint:view(if mode==2{"fs_baked_backdrop"}else if overlay{"fs_baked_overlay"}else{"fs_baked"}),targetCount:1,targets:&target,..Default::default()};
   let pipeline=(a.wgpuDeviceCreateRenderPipeline)(c.device,&WGPURenderPipelineDescriptor{label:view("Baked DAW image composition"),layout:p.pipeline_layout,vertex:WGPUVertexState{module:p.shader,entryPoint:view(if overlay{"vs_baked_overlay"}else{"vs_baked"}),..Default::default()},fragment:&fragment,depthStencil:&depth,primitive:WGPUPrimitiveState{topology:WGPUPrimitiveTopology_TriangleList,frontFace:WGPUFrontFace_CCW,cullMode:WGPUCullMode_None,..Default::default()},multisample:WGPUMultisampleState{count:1,mask:u32::MAX,..Default::default()},..Default::default()});
   if pipeline.is_null(){return Err("baked DAW pipeline creation failed".into());}if mode==2{p.backdrop=pipeline;}else if overlay{p.overlay=pipeline;}else{p.render=pipeline;}
  }
  check_errors()?;
  }
  #[cfg(target_arch="wasm32")] {
   super::request(20,json!({"shader":source(original)?,"image_bytes":image_pixels.len(),"aux_bytes":static_pixels.len(),"film_bytes":film_pixels.len(),"metadata_bytes":METADATA_ROWS*16}))?;
   super::upload_bytes(20,0,&image_pixels)?;
   super::upload_bytes(21,0,&static_pixels)?;
   super::upload_bytes(23,0,&film_pixels)?;
  }
  Ok(p)
 }
 #[cfg(not(target_arch="wasm32"))]
 pub(super) unsafe fn set_camera_feed(&mut self,queue:WGPUQueue,image:&[u8])->Result<(),String>{
  if image.len()!=crate::scene_assets::SCREEN_BYTES{return Err("invalid camera display size".into());}
  (self.api.wgpuQueueWriteBuffer)(queue,self.camera_feed,0,image.as_ptr().cast(),image.len());Ok(())
 }
 pub(super) fn reuse_theme(&mut self,root:&Path)->Result<bool,String>{
  let next=crate::workstation::cardinal_theme::selected(root)?;
  let Some(theme)=&next else{return Ok(false);};
  let same_bank=theme.document["artwork_bank"]==self.theme.as_ref().map(|t|t.document["artwork_bank"].clone()).unwrap_or(Value::Null);
  // Plain 2D themes, including Classic Minimal, use the already compiled
  // theme shader and existing clip/glyph buffers. Never reopen asset files.
  if same_bank&&!theme.needs_crystal_artwork()&&(!theme.needs_3d()||self.has_3d_art){
   self.theme_selection=crate::workstation::cardinal_theme::label(root);
   self.theme=next;return Ok(true);
  }
  Ok(false)
 }
 pub(super) fn reject_theme(&self,error:String){
  crate::workstation::cardinal_theme::reject_preview(self.theme.clone(),self.theme_selection.clone(),error);
 }
 fn image(&mut self,key:(i64,usize),pose:[f32;3],scale:[f32;3],clip:[f32;4],kind:f32,id:f32,pressure:f32){
  if scale.iter().any(|v|!v.is_finite()||*v<=0.)||self.rows.len()/STRIDE>=MAX{return;}
  let Some(a)=self.art.get(&key).cloned().or_else(||self.art.iter().find(|((root,_),_)|*root==key.0).map(|(_,a)|a.clone()))else{self.missing.insert(key);return;};
  let low=std::array::from_fn::<_,3,_>(|i|pose[i]+a.lo[i]*scale[i]);let high=std::array::from_fn::<_,3,_>(|i|pose[i]+a.hi[i]*scale[i]);
  if high[0]<clip[0]||high[1]<clip[1]||low[0]>clip[2]||low[1]>clip[3]{return;}
  // Material paint replaces the original red/white pixels. Keep the latch
  // independent from pressure so the selected page and mute remain visible.
  // Edison packs outlet flags where the transport sends pressure. Flags
  // must never feed a press displacement, bevel height or brightness.
  let (pressure,outlet_flags)=if kind==1. && (3332. ..7428.).contains(&id){(0.,pressure)}else{(pressure,0.)};
  let socket=kind==1. && socket_variant((id as usize)/256,key.1).is_some();
  let latched=kind==1. && (key.1==12704 || key==(PAGE_SELECTOR_ART_ROOT,1));
  self.rows.extend_from_slice(&[
   [(low[0]+high[0])*0.5,(low[1]+high[1])*0.5,(high[0]-low[0])*0.5,(high[1]-low[1])*0.5],
   [pose[2],scale[2],a.offset as f32,a.edge as f32],clip,[kind,id,pressure,if latched{1.}else{0.}],
   [a.lo[0],a.lo[1],a.hi[0],a.hi[1]],[pose[0],pose[1],scale[0],scale[1]],[0.,0.,0.,outlet_flags],[if a.tint&&!fixed_mixer_mute(kind,id)&&!fixed_page_selector(kind,id){1.}else{0.},if a.display_encoded{1.}else{0.},if socket{1.}else{0.},0.]]);
 }
 fn glyph(&mut self,position:[f32;3],font:f32,glyph:f32,clip:[f32;4]){
  if font<=0.||!(0. ..95.).contains(&glyph)||self.rows.len()/STRIDE>=MAX{return;}
  self.rows.extend_from_slice(&[[position[0]+0.48*font,position[1]+0.36*font,0.66*font,0.68*font],
   [position[2],font,glyph,0.],clip,[5.,0.,0.,0.],[0.;4],[position[0],position[1],font,font],[0.;4],[0.;4]]);
 }
 fn text(&mut self,f:&[[f32;4]],base:usize,max:usize,pose:[f32;3],font:f32,clip:[f32;4]){
  let codes:Vec<f32>=(0..max).map(|i|r(f,base+i/4)[i%4]).take_while(|c|*c>=32.).collect();
  for(i,c)in codes.iter().enumerate(){self.glyph([pose[0]+(i as f32-codes.len()as f32*0.5)*0.55*font,pose[1]-0.28*font,pose[2]],font,*c-32.,clip);}
 }
 pub(super) unsafe fn update(&mut self,queue:UploadQueue,f:&[[f32;4]])->Result<(),String>{
  if f.len()!=crate::workstation::routing_rack::END{return Ok(());}
  // Plain also owns the standalone studio background, where no world is drawn.
  self.plain_screen=r(f,9)[2]<0.5;
  self.piano_active=r(f,4041216)[0]>0.5;
  #[cfg(not(target_arch="wasm32"))]{
   let (revision,source,inherit,parameters)=crate::workstation::piano_appearance::frame();self.piano_inherit=inherit;
   if !self.piano_active||inherit{self.custom_background.update(queue,[r(f,8)[0],r(f,8)[1]],[0.;2],crate::workstation::background::revision(),crate::workstation::background::source(),crate::workstation::background::parameters());}
   if self.piano_active{self.piano_background.update(queue,[r(f,8)[0],r(f,8)[1]],[0.;2],revision,source,parameters);}
  }
  self.rows.clear();let mut timeline_ranges=Vec::new();let unclip=[-1e10,-1e10,1e10,1e10];
  // All runtime changes below are transforms, clipping and live display data.
  // No cache key, recapture request, optical plan, or settle generation exists.
  for i in 0..4{let b=32+i*40;let c=r(f,b+2);let h=r(f,b+3);if r(f,b)[0]<=0.||h[0]<=0.||h[1]<=0.{continue;}
   if let Some(a)=self.art.get(&(-(i as i64)-1,b)).cloned(){let scale=[2.*h[0]/(a.hi[0]-a.lo[0]),2.*h[1]/(a.hi[1]-a.lo[1]),2.*h[2]/(a.hi[2]-a.lo[2])];let pose=std::array::from_fn(|j|c[j]-(a.lo[j]+a.hi[j])*0.5*scale[j]);self.image((-(i as i64)-1,b),pose,scale,unclip,0.,i as f32,if i==2{r(f,116)[3]}else{0.});}}
  {
   let pixels=[r(f,8)[0],r(f,8)[1]];let mpp=1.3/pixels[1].max(1.);
   let bounds=std::array::from_fn(|i|{let b=32+i*40;let c=r(f,b+2);let h=r(f,b+3);if r(f,b)[0]<=0.{return [0.;4];}[(c[0]-h[0])/mpp+pixels[0]*0.5,pixels[1]*0.5-(c[1]+h[1])/mpp,2.*h[0]/mpp,2.*h[1]/mpp]});
   crate::workstation::theme_studio::publish_bounds(bounds);
   for sprite in crate::workstation::theme_studio::compose(bounds,pixels,self.theme.as_ref().map(|t|&t.document)){if self.rows.len()/STRIDE>=MAX{break;}self.rows.extend_from_slice(&sprite);}
  }
  // The input chain shares the bottom housing; mark its right edge with a
  // cheap unlit vertical divider instead of another baked panel image.
  let pre=r(f,r(f,232)[0]as usize+60);
  if pre[2]>0.&&pre[3]>0. {
   let c=r(f,74);
   let inset=(pre[3]*0.15).min(0.025);
   self.rows.extend_from_slice(&[
    [pre[0]+pre[2],pre[1],0.001, (pre[3]-inset).max(0.)],
    [c[2]+0.01,1.,0.,0.],unclip,[13.,0.,0.,0.],
    [0.15,0.15,0.15,1.],[0.;4],[0.;4],[0.;4]]);
  }
  let ordinary=r(f,12)[0]as usize;let nav=r(f,232)[2]as usize;let meters=r(f,247)[1]as usize;let io=r(f,44288)[1]as usize;let keyboard=r(f,44592)[1]as usize;
  for i in 0..132{
   let active=if i>=125{i-125<keyboard.min(7)}else if i>=65{i-65<io.min(60)}else if i>=61{i-61<nav.min(4)}else if i>=29{i-29<meters.min(32)}else{i<ordinary.min(29)};if !active{continue;}
   let at=control_row(f,i);let p=r(f,at);if p[3]<=0.{continue;}let tree=r(f,at+1);let mat=if tree[3]>0.5{tree[3]as usize}else{r(f,12)[1]as usize};
   let clip=if (13..29).contains(&i)&&r(f,r(f,232)[0]as usize+44+i-13)[2]>r(f,r(f,232)[0]as usize+44+i-13)[0]{r(f,r(f,232)[0]as usize+44+i-13)}else{unclip};
   if r(f,232)[3]>0.5 && let Some(variant)=socket_variant(i,mat) {
    if self.rows.len()/STRIDE<MAX {
     self.rows.extend_from_slice(&flat_socket(self.edison_art[variant],p,clip,i,tree[2]));
    }
    continue;
   }
   // Page-two objects are immutable Blender sprites. Keep the same hit
   // rectangles, labels, pointer ownership and control actions.
   if i>=65 && (i>=125 || r(f,crate::workstation::track_io_scene::HEADER)[2]>0.5) {
    let label:String=(0..12).map(|n|r(f,at+2+n/4)[n%4] as u8).take_while(|c|*c>=32).map(char::from).collect();
    if let Some(image)=self.workflow_art.image(&label) {
     if let Some(a)=self.art.get(&(tree[0]as i64,mat)).cloned() {
      let width=(a.hi[0]-a.lo[0])*p[3];let height=(a.hi[1]-a.lo[1])*p[3];
      let side=width.min(height)*0.78;
      let depth=r(f,154)[2]+r(f,155)[2]+0.095;
      self.rows.extend_from_slice(&[
       [p[0],p[1]+height*0.1,side*0.5,side*0.5],[depth,0.,0.,0.],clip,[19.,0.,0.,0.],
       [0.;4],[0.;4],image,[0.;4]]);
      let letters=label.len().max(1) as f32;
      let font=(height*0.21).min(width/(letters*0.6));
      let before=self.rows.len();self.text(f,at+2,12,[p[0],p[1]-height*0.46,depth+0.001],font,clip);
      for row in (before..self.rows.len()).step_by(STRIDE){self.rows[row+3][1]=1.;}
      if mat==12704 {
       let radius=height*0.055;
       self.rows.extend_from_slice(&[[p[0]+side*0.48,p[1]+side*0.4,radius,radius],
        [depth+0.002,0.,0.,0.],clip,[14.,0.,0.,0.],[0.12,0.9,0.48,1.],[0.;4],[0.;4],[0.;4]]);
      }
      continue;
     }
    }
   }
   let mut depth=p[2];
   if i<4 && crate::workstation::panel_pages::enabled(){
    let edge=crate::workstation::panel_pages::config().location[0];
    if edge!=0{if let Some(a)=self.art.get(&(tree[0]as i64,mat)){depth=depth.max(r(f,34+40*edge)[2]+r(f,35+40*edge)[2]+0.002-a.lo[2]*p[3]);}}
   }
   self.image((tree[0]as i64,mat),[p[0],p[1],depth],[p[3];3],clip,1.,(4+i*256)as f32,if i<4{r(f,45730)[i]}else if (13..29).contains(&i){tree[2]}else{0.});
   if i>=65 {
    let mut font=tree[2]*p[3];let mut y=p[1];
    {
     let letters=(0..12).map(|n|r(f,at+2+n/4)[n%4]).take_while(|c|*c>=32.).count().max(1) as f32;
     if let Some(a)=self.art.get(&(tree[0]as i64,mat)){font=(crate::workstation::settings::font_size() as f32*r(f,r(f,255)[0]as usize+2)[0]).min((a.hi[0]-a.lo[0])*p[3]/(letters*0.55));y+=(a.hi[1]-a.lo[1])*p[3]*0.5+font*0.85;}
    }
    let before=self.rows.len();self.text(f,at+2,12,[p[0],y,p[2]+0.035*p[3]],font,unclip);
    for row in (before..self.rows.len()).step_by(STRIDE){self.rows[row+3][1]=1.;}
   }
   // Page gems are intentionally unnumbered.
  }
  // The hover overlay sits on the existing top bevel, without changing its artwork.
  let scroll=crate::workstation::bottom_panel_scene::SCROLLBAR;
  if r(f,scroll+2)[0]>0.5 {
   for i in 0..2 {
    let b=r(f,scroll+i);let w=b[2]-b[0];let h=b[3]-b[1];
    if w>0.&&h>0. {self.rows.extend_from_slice(&[
     [(b[0]+b[2])*0.5,(b[1]+b[3])*0.5,w*0.5,h*0.5],
     [r(f,scroll+2)[1]+i as f32*0.0001,1.,0.,0.],r(f,crate::workstation::bottom_panel_scene::BASE),[18.,0.,0.,0.],
     [0.;4],[0.;4],self.scrollbar[i],[0.;4]]);}
   }
  }
  // Mixer components are independent images, including the moving fader cap.
  for i in 0..(r(f,43152)[0]as usize).min(70){let at=43160+i*6;let clip=r(f,at+4);let pose=r(f,at+3);
   for part in 0..3{if part==0&&r(f,43158)[3]>0.5{continue;}let rect=r(f,at+part);if rect[2]<=0.||rect[3]<=0.{continue;}let root=if part==0{r(f,43153)[0]}else if part==1{r(f,43153)[2]}else{r(f,43154)[0]}as i64;
    let nominal=if part==0{[0.04,0.18]}else if part==1{[0.025,0.025]}else{[0.01,0.156]};
    let horizontal=r(f,at+5)[3]>0.5;
    let scale=[if horizontal{rect[3]}else{rect[2]}/nominal[0],if horizontal{rect[2]}else{rect[3]}/nominal[1],pose[1]];let low=if part==2{r(f,43154)[3]}else{r(f,43152)[2]};
    let pos=[rect[0],rect[1]-if part==1{r(f,43154)[2]*scale[1]}else{0.},pose[0]-low*scale[2]];
    let first=self.rows.len();
    self.image((root,12544),pos,scale,if horizontal{unclip}else{clip},3.,(800000+(i*3+part)*256)as f32,0.);
    if part==2&&self.rows.len()>first{
     // LED extent owns the height. Compress only the baked end rims from
     // 12 mm to 2 mm; keep the aperture and live spectrum transform intact.
     self.rows[first][3]=0.080*scale[1];
    }
    if horizontal&&self.rows.len()>first{
     let b=self.rows[first];let dx=b[0]-rect[0];let dy=b[1]-rect[1];
     self.rows[first]=[rect[0]+dy,rect[1]-dx,b[3],b[2]];
     self.rows[first+2]=clip;self.rows[first+6]=[rect[0],rect[1],1.,part as f32];
     self.rows[first+7][2]=pose[2];self.rows[first+7][3]=pose[3];
    }
   }
  }
  // Timeline copies use their own bounded packet; bottom-panel visibility and
  // horizontal scrolling cannot hide them or consume their record capacity.
  let timeline_start=self.rows.len();
  let lane=crate::workstation::timeline_controls::BASE;
  for i in 0..(r(f,lane)[0]as usize).min(32){let at=lane+8+i*6;let clip=r(f,at+4);let pose=r(f,at+3);
   for part in 0..3{if part==0&&r(f,43158)[3]>0.5{continue;}let rect=r(f,at+part);if rect[2]<=0.||rect[3]<=0.{continue;}
    let root=if part==0{r(f,lane+1)[0]}else if part==1{r(f,lane+1)[2]}else{r(f,lane+2)[0]}as i64;
    let nominal=if part==0{[0.04,0.18]}else if part==1{[0.025,0.025]}else{[0.01,0.156]};
    let scale=[rect[2]/nominal[0],rect[3]/nominal[1],pose[1]];let low=if part==2{r(f,lane+2)[3]}else{r(f,lane)[2]};
    let pos=[rect[0],rect[1]-if part==1{r(f,lane+2)[2]*scale[1]}else{0.},pose[0]-low*scale[2]];
    let first=self.rows.len();self.image((root,12544),pos,scale,clip,if part==2{8.}else{3.},0.,0.);
    if part==2&&self.rows.len()>first{self.rows[first][3]=0.080*scale[1];self.rows[first+3][2]=pose[2];self.rows[first+3][3]=pose[3];self.rows[first+6][3]=r(f,lane+6)[2];}
   }
  }
  let lane_io=crate::workstation::timeline_controls::IO;
  for i in 0..(r(f,lane_io)[1]as usize).min(32){let at=lane_io+4+i*5;let p=r(f,at);let tree=r(f,at+1);
   self.image((tree[0]as i64,tree[3]as usize),[p[0],p[1],p[2]],[p[3];3],r(f,lane_io+3),1.,0.,0.);
  }
  timeline_ranges.push((timeline_start,self.rows.len()));
  // Timeline objects own images, so clip/zoom/pan never touches panel artwork.
  let drum_workspace=r(f,crate::workstation::piano_scene::BASE)[3]>0.5;
  let drum_start=self.rows.len();
  let header=r(f,248);let bottom=r(f,255);
  for i in 0..(header[0]as usize).min(256)+if drum_workspace{0}else{(bottom[2]as usize).min(crate::workstation::bottom_panel_scene::CONTROLS)}{
   let (instance,at)=if i<(header[0]as usize).min(256){(i,header[1]as usize+i*3)}else{let j=i-(header[0]as usize).min(256);(192+j,bottom[0]as usize+12+j*3)};
   let timeline_start=self.rows.len();
   let track_color=if instance<192{r(f,header[2]as usize+instance*2)[0].min(0.)}else{0.};
   let p=r(f,at);let tree=r(f,at+1);let size=r(f,at+2);let selected=if instance<192 && (tree[3]== -2. || tree[3]==2.){1.}else{0.};if p[3]<=0.{continue;}let clip=if instance>=192{r(f,bottom[0]as usize)}else if tree[3]== -6.||tree[3]== -5.{r(f,crate::workstation::timeline_scene::WAVE_BASE+instance*crate::workstation::timeline_scene::WAVE_STRIDE)}else{r(f,249)};
   if instance<192 && tree[3]== -4. {
    // One independent, persistent Blender image per pad. The same packet
    // rectangle drives its pointer target; resizing changes placement only.
    let image=self.drum_pad_art.image(tree[0]as usize,tree[1]as usize);
    let pad_clip=r(f,crate::workstation::timeline_scene::WAVE_BASE+instance*crate::workstation::timeline_scene::WAVE_STRIDE);
    self.rows.extend_from_slice(&[
     [p[0],p[1],size[0]*0.5,size[1]*0.5],[p[2],0.,0.,0.],pad_clip,[20.,0.,0.,0.],
     [0.;4],[0.;4],image,[0.;4]]);
    continue;
   }
   if instance<192 && tree[3]== -6. {
    let surface=r(f,crate::workstation::timeline_scene::WAVE_BASE+instance*crate::workstation::timeline_scene::WAVE_STRIDE+1);
    let tint=crate::workstation::cardinal_theme::indicator_color(2).unwrap_or([0.9,0.06,0.06,1.]);
    self.rows.extend_from_slice(&[[p[0],p[1],surface[0]*0.5,surface[1]*0.5],[p[2],1.,0.,0.],clip,
     [16.,1.,0.,0.],[tint[0],tint[1],tint[2],-5.-surface[2]],[0.;4],[0.;4],[0.;4]]);
   }else if instance<192 && tree[3]== -5. {
    // Pad labels are live display content and have no control body.
   }else if instance>=192 && r(f,bottom[0]as usize+2)[1]==3. {
    // Bottom controls reuse the transport mini-button artwork. Disabled controls
    // keep readable labels; active tabs/toggles select the white ruby image.
    let key=(2911427,if tree[2]==12704.{12704}else{2911387});
    if let Some(a)=self.art.get(&key).cloned(){
     let scale=[size[0]*p[3]/(a.hi[0]-a.lo[0]),size[1]*p[3]/(a.hi[1]-a.lo[1]),size[1]*p[3]/(a.hi[1]-a.lo[1])];
     let pos=[p[0]-(a.lo[0]+a.hi[0])*0.5*scale[0],p[1]-(a.lo[1]+a.hi[1])*0.5*scale[1],p[2]-a.hi[2]*scale[2]];
     self.image(key,pos,scale,clip,1.,(700000+instance*16)as f32,0.);
    }
   }else if tree[3]>0.5 {
    let tape_clip=[clip[0].max(p[0]),clip[1].max(p[1]-size[1]*p[3]*0.5),clip[2].min(p[0]+size[0]*p[3]),clip[3].min(p[1]+size[1]*p[3]*0.5)];
    // Draw the face once across the clip, repeating only the narrow hole rail.
    // This avoids lighting/edge seams through the brushed face of long clips.
    let (artwork,detail,finish)=self.clip_art.finish(r(f,253)[1]);
    if self.rows.len()/STRIDE<MAX{
     self.rows.extend_from_slice(&[
      [p[0]+size[0]*p[3]*0.5,p[1],size[0]*p[3]*0.5,0.018*p[3]],
      [p[2],p[3],size[3],track_color],tape_clip,[12.,(700000+instance*16)as f32,selected,if finish<0.5&&std::env::var("WORMWOOD_STAINED_GLASS_PREVIEW").as_deref()==Ok("1"){1.}else{finish}],
      [0.,-0.018,size[0],0.018],[p[0],p[1],p[3],p[3]],artwork,detail]);
    }
   }else if tree[3]>= -0.5{self.image((tree[0]as i64,tree[2]as usize),[p[0],p[1],p[2]],[p[3];3],clip,2.,(700000+instance*16)as f32,0.);}else{
    // Parametric tape uses the same baked tape image, stretched in XY.
    let key=if tree[2]==12704.{(-7,12704)}else{(-1,32)};
    if let Some(a)=self.art.get(&key).cloned(){let scale=[2.*size[0]*p[3]/(a.hi[0]-a.lo[0]),2.*size[1]*p[3]/(a.hi[1]-a.lo[1]),1.15*p[3]/(a.hi[2]-a.lo[2])];let pos=[p[0]-(a.lo[0]+a.hi[0])*0.5*scale[0],p[1]-(a.lo[1]+a.hi[1])*0.5*scale[1],p[2]+0.3*p[3]-a.hi[2]*scale[2]];let first=self.rows.len();self.image(key,pos,scale,clip,4.,(700000+instance*16)as f32,selected);if self.rows.len()>first{self.rows[first+3][3]=track_color;}}
   }
   if tree[3]>0.5 && instance<192 {
    let wave_at=crate::workstation::timeline_scene::WAVE_BASE+instance*crate::workstation::timeline_scene::WAVE_STRIDE;
    let mapping=r(f,wave_at);
    if mapping[0]==9. && mapping[2]>0. {
     let bounds=[clip[0].max(p[0]),clip[1].max(p[1]-0.015*p[3]),
                 clip[2].min(p[0]+size[0]*p[3]),clip[3].min(p[1]+0.011*p[3])];
     for n in 0..(mapping[3]as usize).min(512) {
      if self.rows.len()/STRIDE>=MAX {break;}
      let note=r(f,wave_at+1+n*2);let detail=r(f,wave_at+2+n*2);
      let x=p[0]+(note[0]-mapping[1])/mapping[2]*size[0]*p[3];
      let width=note[2]/mapping[2]*size[0]*p[3];
      let face_height=0.026*p[3];let height=note[3]*face_height;
      let y=p[1]-0.015*p[3]+note[1]*face_height;
      let bend=detail[1]*face_height;
      let family=self.bubble_bank.family(width,height);let art=&self.bubble_bank.families[family];
      let scale=height/0.018;
      let low=[x-art.pad*scale,y+art.low_y*scale+bend.min(0.)];
      let high=[x+width+art.pad*scale,y+art.high_y*scale+bend.max(0.)];
      let (images,weights)=if self.theme.as_ref().is_none_or(|t|t.dimension("surface","midi_note")==crate::workstation::cardinal_theme::Dimension::Three){self.bubble_bank.frames(family,1.35,0.)}
          else{([0.;4],[detail[0],0.,0.,0.])};
      self.rows.extend_from_slice(&[
       [(low[0]+high[0])*0.5,(low[1]+high[1])*0.5,(high[0]-low[0])*0.5,(high[1]-low[1])*0.5],
       [p[2]+0.00045*p[3],scale,family as f32,1.35],bounds,[7.,bend,0.,1.],
       [art.length,art.pad,art.low_y,art.high_y],[x,y,width,height],images,weights]);
     }
    }
   }
   let letters=if instance>=192{bottom[0]as usize+51+(instance-192)*4}else{header[2]as usize+instance*2};
   let mut font=size[3];let mut y=p[1];let before=self.rows.len();
   if instance>=192{let count=(0..16).map(|n|r(f,letters+n/4)[n%4]).take_while(|c|*c>=32.).count().max(1) as f32;font=(crate::workstation::settings::font_size() as f32*r(f,bottom[0]as usize+2)[0]).min(size[0]*p[3]/(count*0.55));y+=size[1]*p[3]*0.5+font*0.85;}
   self.text(f,letters,if instance>=192{16}else{8},[p[0],y,p[2]+0.001],font,clip);
   if tree[3]== -6. {for row in (before..self.rows.len()).step_by(STRIDE){self.rows[row+3][1]=2.;self.rows[row+4]=[0.95,0.93,0.90,1.];}}
   else if tree[3]== -5. {
    // Pale silicone needs dark ink regardless of the surrounding theme.
    // Glyph ID two keeps opacity and color independent of theme text styling.
    for row in (before..self.rows.len()).step_by(STRIDE){
     self.rows[row+3][1]=2.;self.rows[row+4]=[0.055,0.065,0.075,1.];
    }
   }else if instance>=192{for row in (before..self.rows.len()).step_by(STRIDE){self.rows[row+3][1]=1.;}}
   if instance<192 && tree[3]!= -6. && tree[3]!= -5. {timeline_ranges.push((timeline_start,self.rows.len()));}
  }
  let drum_end=self.rows.len();
  // Rulers use fixed ruby art; only rectangles and depth vary.

  let base=bottom[0] as usize;
  let preview=r(f,base+5);
  if bottom[1]>0.5 && preview[3]<0. {
    let v=r(f,base+1);
    self.rows.extend_from_slice(&[[(v[0]+v[2])*0.5,(v[1]+v[3])*0.5,(v[2]-v[0])*0.5,(v[3]-v[1])*0.5],
        [r(f,base+2)[3]+0.001,1.,0.,0.],r(f,base),[31.,preview[0]+240.,-preview[3],0.],[0.;4],[0.;4],[0.;4],[0.;4]]);
  }
  // Actual Cycles source-material frames: placement and film clocks are
  // separate. Pixel alpha transmits the retained world, never a fixed matte.
  let timeline_start=self.rows.len();
  let piano_palette=crate::workstation::piano_appearance::config();
  let bubble=r(f,234);let addresses=r(f,237);let clip=r(f,235);let mut pitch=0;
  for i in 0..(bubble[0]as usize).min(2048){let note=r(f,addresses[0]as usize+i);let mut height=bubble[1];
   while pitch<127 {let low=r(f,addresses[1]as usize+pitch*2);let high=r(f,addresses[1]as usize+pitch*2+1);if i>=low[3]as usize&&i<(low[3]+high[3])as usize{break;}pitch+=1;}
   if addresses[3]>1.5{let low=r(f,addresses[1]as usize+pitch*2);let high=r(f,addresses[1]as usize+pitch*2+1);height=(high[1]-low[1])/1.2;}
   if note[2]<=0.||height<=0.||self.rows.len()/STRIDE>=MAX{continue;}
   let muted=note[3]>=8.;
   let (age,selected)=bubble_art::placement_age(if muted{note[3]-8.}else{note[3]});
   let family=self.bubble_bank.family(note[2],height);let art=&self.bubble_bank.families[family];let scale=height/0.018;
   let bend=r(f,crate::workstation::bubble_notes::BEND_BASE+i);
   let bend_end=bend.iter().sum::<f32>();
   let low=[note[0]-art.pad*scale,note[1]+art.low_y*scale+bend[0].min(bend_end)];let high=[note[0]+note[2]+art.pad*scale,note[1]+art.high_y*scale+bend[0].max(bend_end)];
   if high[0]<clip[0]||high[1]<clip[1]||low[0]>clip[2]||low[1]>clip[3]{continue;}
   let z=bubble[3]+if selected{height*0.15}else{0.};
   self.rows.extend_from_slice(&[
    [(low[0]+high[0])*0.5,(low[1]+high[1])*0.5,(high[0]-low[0])*0.5,(high[1]-low[1])*0.5],
    [z,scale,family as f32,age],clip,[7.,(crate::workstation::bubble_notes::BEND_GPU_BASE+i)as f32,if selected{1.}else{0.},if muted{-1.}else{0.}],
    [art.length,art.pad,art.low_y,art.high_y],[note[0],note[1],note[2],height],
    r(f,crate::workstation::bubble_notes::IDENTITY_BASE+i),[pitch as f32,r(f,crate::workstation::piano_scene::BASE+2)[2],if piano_palette.note_rgb{1.}else{0.},0.]]);
  }
  let spheres=r(f,240);let clip=r(f,241);
  for i in 0..(spheres[0]as usize).min(64){let at=spheres[1]as usize+i*spheres[2]as usize;let p=r(f,at);let radii=r(f,at+1);let before=self.rows.len();self.image((-6,0),[p[0],p[1],p[2]],[radii[0],radii[1],radii[2]],clip,6.,0.,0.);if self.rows.len()>before{self.rows[before+6]=r(f,at+2);}}
  timeline_ranges.push((timeline_start,self.rows.len()));
  // Settings-page buttons use the same line bounds as the engraved labels.
  // Reuse persistent mini-ruby artwork; this adds no lighting or baking work.
  let lines=r(f,222);
  for i in 0..(lines[1]as usize).min(64){
   let at=lines[0]as usize+i*3;let center=r(f,at);let half=r(f,at+1);let info=r(f,at+2);
   if info[0]!=3.{continue;}
   let key=(2911427,2911387);
   if let Some(a)=self.art.get(&key).cloned(){
    let pad=info[1]*(6./21.6);let width=2.*(half[0]+pad);let height=2.*(half[1]+pad);
    let scale=[width/(a.hi[0]-a.lo[0]),height/(a.hi[1]-a.lo[1]),height/(a.hi[1]-a.lo[1])];
    let c=r(f,154);let h=r(f,155);let z=c[2]+h[2];
    let pose=[center[0]-(a.lo[0]+a.hi[0])*0.5*scale[0],center[1]-(a.lo[1]+a.hi[1])*0.5*scale[1],z-a.hi[2]*scale[2]];
    self.image(key,pose,scale,unclip,1.,0.,0.);
   }
  }
  // Browser glyphs are separate sprites; moving/changing a word never bakes a gem.
  let count=(r(f,212)[2]as usize).min(1536);let gpu=r(f,212)[1]as usize;let base=if gpu==crate::workstation::piano_scene::GPU_END{crate::workstation::piano_scene::END}else{gpu};
  for i in 0..count{let p=r(f,base+i*2);let d=r(f,base+i*2+1);let panel=d[1]as usize;if panel>3 || (cfg!(target_arch="wasm32") && panel==2){continue;}let c=r(f,34+40*panel);let h=r(f,35+40*panel);let clip=if crate::workstation::panel_pages::enabled(){unclip}else{[c[0]-h[0],c[1]-h[1],c[0]+h[0],c[1]+h[1]]};let before=self.rows.len();self.glyph([p[0],p[1],if crate::workstation::panel_pages::enabled(){0.06}else{c[2]+h[2]+0.0001}],p[3],d[0],clip);
   // All panels share the same authored Audio Track density and ink.
   if (panel==2 || panel==3) && self.rows.len()>before{self.rows[before+3][1]=1.;}
  }
  // Session patch rack and mixer mute are inexpensive unlit display content.
  let rack=crate::workstation::routing_rack::BASE;
  let rack_depth=r(f,154)[2]+r(f,155)[2]+0.09;
  for i in 0..(r(f,rack)[0]as usize).min(1800){let at=rack+1+i*5;let rect=r(f,at);let color=r(f,at+1);let clip=r(f,at+2);
   if color[3]>=0.{if cfg!(target_arch="wasm32") && r(f,at+4)[1]<0.5{continue;}let before=self.rows.len();self.glyph([rect[0]-rect[2],rect[1]-rect[3]*0.5,rack_depth+0.001],rect[3]*2.,color[3],clip);if self.rows.len()>before{self.rows[before+3][1]=1.;self.rows[before+4]=[color[0],color[1],color[2],1.];}}
   else if color[3]== -2.{
    let page=r(f,at+4)[1]>0.5;
    let key=if page{(PAGE_SELECTOR_ART_ROOT,usize::from(color[0]>0.5))}else{(self.mini.0,if color[0]>0.5{12704}else{self.mini.1})};
    if let Some(a)=self.art.get(&key).cloned(){let scale=(rect[2]*2./(a.hi[0]-a.lo[0])).min(rect[3]*2./(a.hi[1]-a.lo[1]));let role=if page{PAGE_SELECTOR_ID}else{MIXER_MUTE_ID};self.image(key,[rect[0]-(a.lo[0]+a.hi[0])*0.5*scale,rect[1]-(a.lo[1]+a.hi[1])*0.5*scale,rack_depth-a.hi[2]*scale],[scale;3],clip,1.,role as f32,0.);}
   }
   else if self.rows.len()/STRIDE<MAX{
    self.rows.extend_from_slice(&[rect,[rack_depth,0.,0.,0.],clip,
     [if color[3]<= -5.{16.}else if color[3]== -4.{15.}else if color[3]== -3.{14.}else{13.},0.,0.,0.],
     color,r(f,at+3),[0.;4],[0.;4]]);
   }
  }
  // The piano editor owns its full-screen presentation just as in the
  // original application. Do not leave DAW panel/control images over its keys.
  if r(f,crate::workstation::piano_scene::BASE)[0]>0.5{
   self.rows=self.rows.chunks_exact(STRIDE).filter(|sprite|sprite[3][0]==7.).flat_map(|sprite|sprite.iter().copied()).collect();
   // Piano toolbar uses its independently modeled, offline Blender controls.
   // Only placement and image selection change; never refresh lighting.
   let base=crate::workstation::piano_scene::BASE;
   let room=r(f,base);let mpp=1.3/room[2];let selected=r(f,base+6)[0]as usize;
   let count=(r(f,base+8)[0]as usize).min(19);
   if r(f,base+8)[1]>0.5 && !crate::platform_profile::CURRENT.native_desktop() {
    let field=r(f,base+1);let clip=[(field[0]-room[1]*0.5)*mpp,(room[2]*0.5-field[1]-field[3])*mpp,(field[0]+field[2]-room[1]*0.5)*mpp,(room[2]*0.5-field[1])*mpp];
    let n=(r(f,base+8)[2] as usize).min(4096);
    for i in 0..n {
     let p=r(f,crate::workstation::piano_scene::SPECTRAL+i);
     if i+1<n {let q=r(f,crate::workstation::piano_scene::SPECTRAL+i+1);let start=p[0].max(clip[0]);let end=q[0].min(clip[2]);let steps=(((end-start).max(0.)/mpp).ceil()as usize).min(2048);
      for j in 0..steps {let t=((start+(end-start)*j as f32/steps as f32-p[0])/(q[0]-p[0]).max(1e-12)).clamp(0.,1.);let x=p[0]+(q[0]-p[0])*t;let y=p[1]+(q[1]-p[1])*t;
       self.rows.extend_from_slice(&[[x,y,mpp*0.8,mpp*1.2],[0.02,1.,0.,0.],clip,[13.,0.,0.,0.],[0.95,0.55,0.15,1.],[0.;4],[0.;4],[0.;4]]);if self.rows.len()/STRIDE>=MAX-32{break;}
      }
     }
     self.rows.extend_from_slice(&[[p[0],p[1],mpp*3.5,mpp*3.5],[0.025,1.,0.,0.],clip,[13.,0.,0.,0.],[1.,0.82,0.45,1.],[0.;4],[0.;4],[0.;4]]);
     if self.rows.len()/STRIDE>=MAX-32{break;}
    }
   }
   for i in 0..count {
    let bounds=r(f,base+1980+i);let width=bounds[2];let height=bounds[3];
    let latched=i==selected;
    let center=[(bounds[0]+width*0.5-room[1]*0.5)*mpp,(room[2]*0.5-bounds[1]-height*0.5)*mpp];
    let z=if latched{0.009}else{0.012};
    let action=crate::workstation::piano_workspace::toolbar_action(r(f,base+8)[1]>0.5,i);
    if action==9 || action==10 {
     // Selection corners and a blade crossing a note, in the toolbar's local coordinates.
     let pieces:&[[f32;4]]=if action==9 {
      &[[-9.,9.,5.,1.],[-13.,5.,1.,5.],[9.,9.,5.,1.],[13.,5.,1.,5.],
        [-9.,-9.,5.,1.],[-13.,-5.,1.,5.],[9.,-9.,5.,1.],[13.,-5.,1.,5.]]
     }else{
      &[[-8.,0.,6.,3.],[8.,0.,6.,3.],[0.,0.,0.8,13.],[0.,12.,3.,1.],[0.,-12.,3.,1.]]
     };
     let scale=width.min(height)*mpp/44.;
     for &[x,y,w,h] in pieces {
      self.rows.extend_from_slice(&[
       [center[0]+x*scale,center[1]+y*scale,w*scale,h*scale],[z,0.,0.,0.],unclip,[13.,0.,0.,0.],
       [0.95,0.87,0.73,1.],[0.;4],[0.;4],[0.;4]]);
     }
    }else if let Some(image)=self.workflow_art.piano(match action{20=>3,21=>11,index=>index}){
     self.rows.extend_from_slice(&[
      [center[0],center[1],width*mpp*0.5,height*mpp*0.5],[z,0.,0.,0.],unclip,[19.,0.,0.,0.],
      [0.;4],[0.;4],image,[0.;4]]);
    }
    if latched {
     self.rows.extend_from_slice(&[
      [center[0],center[1]-height*mpp*0.39,width*mpp*0.25,height*mpp*0.025],
      [z+0.001,1.,0.,0.],unclip,[13.,0.,0.,0.],
      [0.95,0.25,0.06,1.],[0.;4],[0.;4],[0.;4]]);
    }
    for row in [i,count+i] {
     let text=base+512+row*18;let label=r(f,text);
     for j in 0..label[3]as usize {
      let code=r(f,text+2+j/4)[j%4];let at=self.rows.len();
      self.glyph([label[0]+j as f32*0.55*label[2],label[1],z+0.001],label[2],code-32.,unclip);
      if self.rows.len()>at{self.rows[at+3][1]=1.;}
     }
    }
   }

  }
  let timeline_start=self.rows.len();
  let bars = crate::workstation::timeline_bar_scene::BASE;
  for i in 0..3 {
   let p = r(f, bars+i);
   let size = r(f, bars+3+i);
   if size[3] <= 0. || p[3] <= 0. { continue; }
   let half = [size[0]*p[3], size[1]*p[3]];
   // Defaults share the panel gem cut; theme geometry/material overrides
   // are applied independently in the common sprite material pass.
   let key = timeline_bar_art(i);
   if let Some(a) = self.art.get(&key).cloned() {
    let scale = [2.*half[0]/(a.hi[0]-a.lo[0]),2.*half[1]/(a.hi[1]-a.lo[1]),p[3]];
    let pos = [p[0]-(a.lo[0]+a.hi[0])*0.5*scale[0],p[1]-(a.lo[1]+a.hi[1])*0.5*scale[1],p[2]-a.hi[2]*scale[2]];
    self.image(key,pos,scale,unclip,4.,i as f32,0.);
   }
  }
  let ruler=r(f,bars);let timing=r(f,bars+3);
  if ruler[3]==0. && timing[3]>0. {
   for (fraction,text) in crate::workstation::clip_overview::time_labels(timing[0]as f64,timing[1]as f64,timing[2]as f64) {
    let width=text.len()as f32*0.55*timing[3];
    let left=(ruler[0]+fraction as f32*ruler[2]-width*0.5).clamp(ruler[0],(ruler[0]+ruler[2]-width).max(ruler[0]));
    for (i,code) in text.bytes().enumerate(){self.glyph([left+i as f32*0.55*timing[3],ruler[1],0.03],timing[3],code as f32-32.,unclip);}
   }
  }
  // Match the editor point chevron, in white, inside the existing drag target.
  // This unlit stroke only follows the transport; no artwork or optical work.
  let handle=r(f,45751);let handle_state=r(f,45752);
  if !drum_workspace && handle_state[2]==10532. && handle_state[3]>0.5 && handle_state[1]>0.5 && handle[2]>0. {
   self.rows.extend_from_slice(&[
    [handle[3],handle[1],handle[2],handle[2]],
    [0.022,0.,0.,0.],unclip,[17.,0.,0.,0.],
    [0.;4],[0.;4],[0.;4],[0.;4]]);
  }
  timeline_ranges.push((timeline_start,self.rows.len()));
  if drum_workspace {
   // Keep the rack's controls, text and independently baked drum-pad images.
   // This is image selection, never runtime optical work or a panel backdrop.
   self.rows=self.rows.chunks_exact(STRIDE).enumerate()
    .filter(|(i,sprite)| (*i*STRIDE>=drum_start && *i*STRIDE<drum_end) || sprite[3][0]==7.)
    .flat_map(|(_,sprite)|sprite.iter().copied()).collect();
  }
  self.animations.clear();let now=self.clock();let mut births=BTreeMap::new();
  for row in (0..self.rows.len()).step_by(STRIDE){
   if self.rows[row+3][0]!=7.||self.rows[row+3][3]>0.5||self.theme.as_ref().is_some_and(|t|sprite_is_2d(t,&self.rows[row..row+STRIDE])){continue;}
   let words=self.rows[row+6];let mut id=0u64;
   for(i,word)in words.iter().enumerate(){id|=((*word as u64)&0xffff)<<(i*16);}
   if id==0{id=(1u64<<63)|(row/STRIDE+1)as u64;}
   let age=self.rows[row+1][3]as f64;
   let born=if age<1.35{Some(now-age)}else{self.births.remove(&id).flatten()};
   births.insert(id,born);
   self.animations.push(Animation{row,family:self.rows[row+1][2]as usize,age,updated:now,born,phase:(id%1_000_003)as f64/1_000_003.*10.});
  }
  self.births=births;let _=self.frame_rows(now);
  if self.rows.iter().flatten().any(|v|!v.is_finite()){return Err("nonfinite baked DAW sprite transform".into());}
  self.count=(self.rows.len()/STRIDE)as u32;self.uploads+=1;
  let mut materials=Vec::new();
  for sprite in self.rows.chunks_exact(STRIDE){
   // Artwork, masks and glyphs own their pixels. A surface wildcard (or
   // the fallback housing target) must never repaint workflow icons.
   if modeled_socket(sprite)||!matches!(sprite[3][0] as u32,0..=4|6..=8|12){materials.push([0.;4]);continue;}
   let (geometry,surface)=default_sprite_material(sprite,self.theme.as_ref().map(|t|&t.document));
   let (kind,target,_)=sprite_theme_target(sprite);
   let (geometry,surface)=if let Some(t)=self.theme.as_ref(){
    let (shape,paint)=sprite_overrides(t,sprite,kind,&target);
    (shape.unwrap_or(geometry),paint.unwrap_or(surface))
   }else{(geometry,surface)};
   // Independent metal finishes use the same base and grain as the original
   // flat metal controls, without replacing the chosen geometry.
   if let Some(t)=self.theme.as_ref() {
       let finish=match t.surface_id(kind,&target) {
           Some(4)=>Some(0),
           Some(13)=>Some(1),
           _=>None
       };
       if let Some(index)=finish {
           let base=self.clip_art.panel_base[index];
           materials.push([(13+geometry as u16*16) as f32,base[0],base[1],base[2]]);
           continue;
       }
   }
   let image=match surface {2=>self.clip_art.gem_surface[if sprite[0][2]/sprite[0][3]<0.5 {0}else if sprite[0][2]/sprite[0][3]>2. {2}else{1}],3|5|6|12=>self.clip_art.liquid,4=>self.clip_art.panel_base[0],_=>[0.;4]};
   let geo=if geometry==1 {if kind=="button" {"classic-native-button"}else{"classic-native"}}else if geometry==2 {"porcelain"}else{"gem"};
   let mat=match surface {2=>"gem",3=>"ink",4=>"metal",5=>"porcelain",7=>"matte-plum",8=>"porcelain-colored",10=>"ink-black",11=>"classic-painted",_=>""};
   let aspect=(sprite[0][2]/sprite[0][3]).max(0.001);
   // Some finishes exist only as baked pairs. Prefer an exact geometry
   // match, then sample that finish on the independently chosen shape.
   let closest=|exact:bool|self.clip_art.pairs.iter().filter(|p|(!exact||p.0==geo)&&p.1==mat).min_by(|a,b|(a.2/aspect).ln().abs().total_cmp(&(b.2/aspect).ln().abs()));
   let pair=closest(true).or_else(||if matches!(surface,5|7|8|10|11){closest(false)}else{None});
   if let Some(pair)=pair{let image=pair.3;materials.push([((if surface==11 {11}else if pair.0.starts_with("classic-native") {9}else{7})+geometry as u16*16)as f32,image[0],image[1],image[2]]);}else{materials.push([(surface as u16+geometry as u16*16) as f32,image[0],image[1],image[2]]);}
  }
  if !materials.is_empty(){self.write_metadata(queue,(MATERIAL_BASE*16)as u64,materials.as_ptr().cast(),materials.len()*16);}

  let timeline_layers=timeline_layer_flags(self.count as usize,&timeline_ranges,
      !drum_workspace && r(f,crate::workstation::piano_scene::BASE)[0]<0.5);
  if !timeline_layers.is_empty(){self.write_metadata(queue,(TIMELINE_LAYER_BASE*16)as u64,timeline_layers.as_ptr().cast(),timeline_layers.len()*16);}
  let projection=if r(f,9)[0]<0.{[r(f,16),r(f,17),r(f,18)]}else{[[0.;4];3]};
  self.write_metadata(queue,(MAX*STRIDE*16)as u64,projection.as_ptr().cast(),48);
  let studio=studio_row(self.studio,f);
  self.write_metadata(queue,((MAX*STRIDE+3)*16)as u64,studio.as_ptr().cast(),16);
  if let Some(theme)=&self.theme {
   let mut styles=Vec::with_capacity(self.count as usize*8);
   for sprite in self.rows.chunks_exact(STRIDE){
    let mut style=cardinal_style(theme,self.cardinal_atlas.as_ref(),sprite)?;
    let(kind,target,_)=sprite_theme_target(sprite);
    if style[6][1]>0.5 && theme.surface_id(kind,&target).is_none() {
        if let Some(finish)=theme.metal_finish(kind,&target){
            style[7]=self.clip_art.panel_base[finish];
            style[7][3]=-1.;
            style[3]=self.clip_art.panel_grain[finish];
            style[6][1]=1.;
        }
    }
    if let Some(index)=match theme.surface_id(kind,&target) {
        Some(4)=>Some(0),Some(13)=>Some(1),_=>None
    } {
        style[7]=self.clip_art.panel_grain[index];
    }
    styles.extend_from_slice(&style);
   }
   self.write_metadata(queue,(THEME_BASE*16)as u64,styles.as_ptr().cast(),styles.len()*16);
   let mut globals=vec![theme.color("background",[0.,0.5,0.5,1.]),theme.color("piano_roll",[0.,0.12,0.12,1.]),theme.color("piano_roll_accent",[0.,0.2,0.2,1.]),theme.surface("timeline_grid",[1.;4])];
   for family in 0..3{for i in 0..6{globals.push(theme.meter(family,i));}}
   globals.push([theme.document["background_grain"].as_f64().unwrap_or(0.)as f32,0.,0.,0.]);
   use crate::workstation::cardinal_theme::Dimension;
   globals.push([if theme.dimension("surface","background")==Dimension::Two{1.}else{0.},if theme.dimension("surface","piano_roll")==Dimension::Two{1.}else{0.},self.theme_offsets[0],self.theme_offsets[1]]);
   globals.push(theme.gem_color().unwrap_or([0.;4]));
   // Theme geometry uses logical pixels, independent of Retina render scale.
   globals.push([r(f,11)[2],0.,0.,0.]);
   globals.push(self.clip_art.ink_response);
   let clip_color=theme.document["clip_color"].as_str().and_then(|s|crate::workstation::cardinal_theme::color_hex(s).ok());
   let packed=clip_color.map(|c|((c[0]*255.).round()as u32)<<16|((c[1]*255.).round()as u32)<<8|(c[2]*255.).round()as u32).unwrap_or(0);
   globals.push([packed as f32,if clip_color.is_some(){1.}else{0.},0.,0.]);
   globals.push([if crate::workstation::background::selected()=="plain"{1.}else{0.},0.,0.,0.]);
   globals.push([0.;4]); // Piano globals are written for every theme below.
   if let Some(a)=self.art.get(&self.mini){globals.push([a.offset as f32,a.edge as f32,if a.display_encoded{1.}else{0.},0.]);}else{globals.push([0.;4]);}
   // Two packed RGB values fit exactly in f32 and use the last reserved global row.
   let pack=|c:[f32;4]|->f32{let b=c.map(|v|(v.clamp(0.,1.)*255.).round()as u32);((b[0]<<16)|(b[1]<<8)|b[2])as f32};
   globals.push([pack(crate::workstation::theme_studio::preview_indicator(0).unwrap_or_else(||theme.color("playhead_laser",[1.,0.,0.,1.]))),pack(theme.color("playhead_chevron",[1.;4])),if theme.document["artwork_bank"]=="CandyShell"{1.}else{0.},0.]);
   let mut lights=[[0f32;4];PANEL_LIGHT_ROWS];
   let design=crate::workstation::theme_studio::current(Some(&theme.document));
   for (panel,name)in ["panel_top","panel_bottom","panel_left","panel_right"].iter().enumerate(){
    let edited:Vec<_>=design.panels[panel].paint_lights.iter().map(|l|{let mut v=l.clone();let hex=|key:&str| (l[key].as_f64().unwrap_or(1.).clamp(0.,1.)*255.).round()as u8;v["color"]=json!(format!("{:02X}{:02X}{:02X}FF",hex("red"),hex("green"),hex("blue")));v["position"]=json!([l["aim_x"],l["aim_y"]]);v["size"]=json!([l["width"],l["height"]]);v["gobo"]=json!(["open","stripes","dots","window"][l["gobo"].as_u64().unwrap_or(0).min(3)as usize]);if l["enabled"]==false{v["strength"]=json!(0.);}v}).collect();
    let items=if edited.is_empty(){theme.document["panel_paint_lights"][*name].as_array()}else{Some(&edited)};
    if let Some(items)=items{lights[panel*16][0]=items.len().min(4)as f32;
     for(i,l)in items.iter().take(4).enumerate(){let at=panel*16+1+i*3;let n=|key:&str,j:usize,default:f32|l[key][j].as_f64().filter(|v|v.is_finite()).map(|v|v.clamp(0.,1.)as f32).unwrap_or(default);
      lights[at]=[n("position",0,0.5),n("position",1,0.5),n("size",0,0.5).max(0.03),n("size",1,0.5).max(0.03)];
      let c=l["color"].as_str().and_then(|s|crate::workstation::cardinal_theme::color_hex(s).ok()).unwrap_or([1.;4]);lights[at+1]=[c[0],c[1],c[2],l["strength"].as_f64().filter(|v|v.is_finite()).unwrap_or(0.5).clamp(0.,1.)as f32];lights[at+2][0]=if l["shape"]=="rectangle"{1.}else{0.};
      lights[at+2][1]=l["rotation"].as_f64().filter(|v|v.is_finite()).unwrap_or(0.).to_radians()as f32;
      lights[at+2][2]=match l["gobo"].as_str(){Some("stripes")=>1.,Some("dots")=>2.,Some("window")=>3.,_=>0.};
      lights[at+2][3]=l["gobo_scale"].as_f64().filter(|v|v.is_finite()).unwrap_or(8.).clamp(1.,32.)as f32;
      let direction=panel*16+13+i/2;let slot=(i%2)*2;
      lights[direction][slot]=l["azimuth"].as_f64().filter(|v|v.is_finite()).unwrap_or(315.).to_radians()as f32;
      lights[direction][slot+1]=l["elevation"].as_f64().filter(|v|v.is_finite()).unwrap_or(45.).clamp(0.,90.).to_radians()as f32;
     }
    }
   }
   let edited_rig:Vec<_>=design.lightbox.iter().map(|l|{let mut v=l.clone();v["position"]=json!([l["x"],l["y"],l["z"]]);v["target"]=json!([l["target_x"],l["target_y"],l["target_z"]]);let channel=|k:&str|(l[k].as_f64().unwrap_or(1.).clamp(0.,1.)*255.).round()as u8;v["color"]=json!(format!("{:02X}{:02X}{:02X}FF",channel("red"),channel("green"),channel("blue")));v}).collect();
   let empty_rig=Vec::new();
   let rig=if edited_rig.is_empty(){theme.document["painted_lightbox"]["lights"].as_array()}else{Some(&edited_rig)};
   if let Some(rig)=rig.or_else(||if !design.baked_shading||!design.stage_enabled||design.stage_ambient!=0.16{Some(&empty_rig)}else{None}){
    lights=[[0.;4];PANEL_LIGHT_ROWS];lights[0]=stage_light_header(&design,rig.len());
    for(i,l)in rig.iter().take(crate::workstation::theme_studio::MAX_STAGE_LIGHTS).enumerate(){let at=1+i*5;let number=|key:&str,default:f32|l[key].as_f64().filter(|v|v.is_finite()).unwrap_or(default as f64)as f32;
     let vector=|key:&str,default:[f32;3]|std::array::from_fn::<_,3,_>(|j|l[key][j].as_f64().filter(|v|v.is_finite()).unwrap_or(default[j]as f64)as f32);
     let p=vector("position",[0.,0.,1.]);let aim=vector("target",[0.,0.,0.]);let c=l["color"].as_str().and_then(|s|crate::workstation::cardinal_theme::color_hex(s).ok()).unwrap_or([1.;4]);
     lights[at]=[p[0],p[1],p[2],if l["enabled"]==false{0.}else{number("intensity",2.).clamp(0.,20.)}];lights[at+1]=[aim[0],aim[1],aim[2],number("beam_angle",90.).clamp(5.,175.).to_radians()];
     lights[at+2]=[c[0],c[1],c[2],number("edge",number("softness",0.4)).clamp(0.001,1.)];lights[at+3]=[number("rotation",0.).to_radians(),number("gobo",0.).clamp(0.,3.),number("gobo_scale",4.).clamp(1.,32.),number("focus",0.).clamp(0.,1.)];
    }
   }
   self.write_metadata(queue,(PANEL_LIGHT_BASE*16)as u64,lights.as_ptr().cast(),lights.len()*16);
   self.write_metadata(queue,((THEME_BASE+MAX*8)*16)as u64,globals.as_ptr().cast(),globals.len()*16);
  }
  // The original theme has no global color block. Let it preview the
  // same live picker, and clear the override when the editor closes.
  if self.theme.is_none() {
   let c=crate::workstation::theme_studio::preview_indicator(0);
   let rgb=c.map(|c|c.map(|v|(v*255.).round()as u32)).unwrap_or_default();
   let override_row=[((rgb[0]<<16)|(rgb[1]<<8)|rgb[2]) as f32,16777215.,0.,if c.is_some(){1.}else{0.}];
   self.write_metadata(queue,((THEME_BASE+MAX*8+31)*16)as u64,override_row.as_ptr().cast(),16);
  }
  // Plain is an explicit background choice, including the original Ruby path
  // which has no optional theme object or theme-global upload.
  let plain_color=self.theme.as_ref().and_then(|t|t.document["plain_background_color"].as_str()).and_then(|s|crate::workstation::cardinal_theme::color_hex(s).ok());
  let packed_plain=plain_color.map(|c|{let b=c.map(|v|(v.clamp(0.,1.)*255.).round()as u32);((b[0]<<16)|(b[1]<<8)|b[2])as f32}).unwrap_or(0.);
  let (_,piano_source,piano_inherit,_)=crate::workstation::piano_appearance::frame();
  let custom_piano=piano_source.is_some()||crate::workstation::piano_appearance::editor_passthrough(r(f,crate::workstation::piano_scene::BASE+8)[1]>0.5)||
      (piano_inherit&&crate::workstation::background::source().is_some());
  let piano=[crate::workstation::piano_appearance::style_code()as f32,if custom_piano{1.}else{0.},if piano_inherit{1.}else{0.},0.];
  self.write_metadata(queue,((THEME_BASE+MAX*8+29)*16)as u64,piano.as_ptr().cast(),16);
  let plain=[if crate::workstation::background::selected()=="plain"{1f32}else{0.},packed_plain,if plain_color.is_some(){1.}else{0.},0.];
  self.write_metadata(queue,((THEME_BASE+MAX*8+28)*16)as u64,plain.as_ptr().cast(),16);
  if !self.rows.is_empty(){self.write_metadata(queue,0,self.rows.as_ptr().cast(),self.rows.len()*16);}Ok(())
 }
 unsafe fn write_metadata(&self,queue:UploadQueue,offset:u64,data:*const std::ffi::c_void,length:usize){
  #[cfg(not(target_arch="wasm32"))] (self.api.wgpuQueueWriteBuffer)(queue,self.metadata,offset,data,length);
  #[cfg(target_arch="wasm32")] {
   let _=queue;
   let bytes=unsafe{std::slice::from_raw_parts(data.cast::<u8>(),length)};
   // Record upload failure in the host; the next Pump reports it.
   let _=super::upload_bytes(22,offset as usize,bytes);
  }
 }
 #[cfg(target_arch="wasm32")]
 pub(super) fn frame_info(&self)->Value{json!({"sprites":self.count,"plain":self.plain_screen})}
 fn clock(&self)->f64{self.fixed_time.unwrap_or_else(||self.started.elapsed().as_secs_f64())}
 // On animation-only ticks upload a single span covering just the changed
 // frame pairs. A full scene refresh below still writes every sprite.
 fn frame_rows(&mut self,now:f64)->Option<std::ops::Range<usize>>{
  let mut first=self.rows.len();let mut end=0;
  for animation in &self.animations{
   let age=animation.age+(now-animation.updated).max(0.);
   let clock=self.fixed_time.map_or_else(||animation.born.map_or(now+animation.phase,|born|(now-born-1.35).max(0.)),|time|time+animation.phase);
   let (images,weights)=self.bubble_bank.frames(animation.family,age,clock);
   let row=animation.row+6;
   if self.rows[row]==images && self.rows[row+1]==weights{continue;}
   self.rows[row]=images;self.rows[row+1]=weights;
   first=first.min(row);end=end.max(row+2);
  }
  (first<end).then_some(first..end)
 }
 pub(super) fn needs_redraw(&self)->bool{
  #[cfg(not(target_arch="wasm32"))] if (self.piano_active&&(self.piano_background.active()||(self.piano_inherit&&self.custom_background.active())))||(!self.piano_active&&self.plain_screen&&self.custom_background.active()){return self.last_animation.elapsed().as_secs_f64()>=1./30.;}
  !self.animations.is_empty()&&self.fixed_time.is_none()&&self.last_animation.elapsed().as_secs_f64()>=1./60.}
 pub(super) unsafe fn animate(&mut self,queue:UploadQueue){
  #[cfg(not(target_arch="wasm32"))] if self.piano_active&&self.piano_background.active(){self.piano_background.set_parameters(crate::workstation::piano_appearance::parameters());self.piano_background.tick(queue);self.last_animation=std::time::Instant::now();}
  #[cfg(not(target_arch="wasm32"))] if ((!self.piano_active&&self.plain_screen)||self.piano_inherit)&&self.custom_background.active(){self.custom_background.set_parameters(crate::workstation::background::parameters());self.custom_background.tick(queue);self.last_animation=std::time::Instant::now();}
  if self.animations.is_empty(){return;}
  let changed=self.frame_rows(self.clock());self.last_animation=std::time::Instant::now();
  if let Some(span)=changed{
   self.write_metadata(queue,(span.start*16)as u64,self.rows[span.clone()].as_ptr().cast(),span.len()*16);
   self.animation_uploads+=1;
  }
 }
 #[cfg(not(target_arch="wasm32"))]
 pub(super) unsafe fn draw(&self,pass:WGPURenderPassEncoder,fullscreen_first:u32,galaxy:Option<(&super::sample_galaxy::Renderer,[u32;2],[f32;4])>){let a=self.api;
  {
  if self.piano_active&&self.piano_background.active(){self.piano_background.draw(pass);}else if self.piano_active&&!self.piano_inherit&&self.plain_screen{(a.wgpuRenderPassEncoderSetPipeline)(pass,self.backdrop);(a.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());(a.wgpuRenderPassEncoderDraw)(pass,6,1,fullscreen_first,0);}else if self.plain_screen&&self.custom_background.active(){self.custom_background.draw(pass);}else if self.plain_screen{(a.wgpuRenderPassEncoderSetPipeline)(pass,self.backdrop);(a.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());(a.wgpuRenderPassEncoderDraw)(pass,6,1,fullscreen_first,0);}
  }
  (a.wgpuRenderPassEncoderSetPipeline)(pass,self.render);(a.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());(a.wgpuRenderPassEncoderDraw)(pass,6,self.count,0,0);
  (a.wgpuRenderPassEncoderSetPipeline)(pass,self.overlay);(a.wgpuRenderPassEncoderDraw)(pass,6,1,fullscreen_first,0);self.draws.set(self.draws.get()+1);
  if let Some((renderer,output,clip))=galaxy {renderer.draw_clipped(pass,output,clip);}
 }
 pub(super) fn info(&self)->Value{json!({"enabled":true,"policy":"offline immutable lighting; independent image composition","theme":self.theme.as_ref().map(|t|t.summary()).unwrap_or(json!({"name":"July","gem_name":"Ruby","main":true})),"disk_image_bytes":self.bytes,"gpu_image_buffer_bytes":self.image_buffer_bytes,"gpu_auxiliary_image_buffer_bytes":self.auxiliary_buffer_bytes,"art_variants":self.art.len(),"aluminum_clip_sprites":self.rows.chunks_exact(STRIDE).filter(|s|s[3][0]==12.).count(),"clip_finish":if self.rows.chunks_exact(STRIDE).any(|s|s[3][0]==12.&&s[3][3]>1.5){"liquid-ink"}else if self.rows.chunks_exact(STRIDE).any(|s|s[3][0]==12.&&s[6][0]==self.clip_art.images[1][0]){"black-aluminum"}else{"aluminum"},"sprite_count":self.count,"transform_uploads":self.uploads,"draws":self.draws.get(),"bubble_image_bytes":self.bubble_bank.bytes,"timeline_midi_bubble_count":self.rows.chunks_exact(STRIDE).filter(|s|s[3][0]==7.&&s[3][3]>0.5).count(),"animated_bubble_count":self.animations.len(),"bubble_frame_uploads":self.animation_uploads,"runtime_optical_bakes":0,"runtime_optical_resolves":0,"missing_art":self.missing.iter().collect::<Vec<_>>()})}
}
#[cfg(not(target_arch="wasm32"))]
impl Drop for Pipeline{fn drop(&mut self){unsafe{let a=self.api;for p in [self.render,self.overlay,self.backdrop]{if !p.is_null(){(a.wgpuRenderPipelineRelease)(p);}}if !self.group.is_null(){(a.wgpuBindGroupRelease)(self.group);}if !self.shader.is_null(){(a.wgpuShaderModuleRelease)(self.shader);}if !self.pipeline_layout.is_null(){(a.wgpuPipelineLayoutRelease)(self.pipeline_layout);}if !self.layout.is_null(){(a.wgpuBindGroupLayoutRelease)(self.layout);}for b in [self.images,self.metadata,self.rgba_images[0],self.rgba_images[1],self.camera_feed]{if !b.is_null(){(a.wgpuBufferRelease)(b);}}}}}

#[cfg(test)]mod tests{
 #[test]fn timeline_ownership_excludes_panels_and_bottom_controls(){
  // Mixed draw list: panel, two clips, bottom controls, lane fader, zoom bar.
  let ranges=[(STRIDE,3*STRIDE),(4*STRIDE,6*STRIDE)];
  assert_eq!(timeline_layer_flags(6,&ranges,true),vec![[0.,1.,1.,0.],[1.,1.,0.,0.]]);
  assert_eq!(timeline_layer_flags(6,&ranges,false),vec![[0.;4];2]);
  assert_eq!(timeline_layer_flags(3,&ranges,true),vec![[0.,1.,1.,0.]]);
  assert!(timeline_layer_flags(0,&ranges,true).is_empty());
 }
 #[test]fn stage_light_switches_keep_ambient_and_baked_relief_independent(){
  let mut d=crate::workstation::theme_studio::Design::default();
  assert_eq!(stage_light_header(&d,16),[16.,0.16,1.,1.]);
  d.baked_shading=false;assert_eq!(stage_light_header(&d,16),[16.,0.16,0.,1.]);
  d.stage_enabled=false;assert_eq!(stage_light_header(&d,16),[0.,1.,0.,1.]);
  d.stage_enabled=true;d.stage_ambient=0.8;assert_eq!(stage_light_header(&d,32),[16.,0.8,0.,1.]);
 }
 #[test]fn timeline_bars_share_original_ruby_art_with_independent_theme_materials(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let manifest:Value=serde_json::from_slice(&std::fs::read(root.join("Art/AudioWorkstation/Baked/manifest.json")).unwrap()).unwrap();
  let entries=manifest["entries"].as_array().unwrap();
  let panel=entries.iter().find(|e|e["name"]=="Panel0").unwrap();
  let zoom=entries.iter().find(|e|e["name"]=="TimelineZoomIvory").unwrap();
  for field in ["root","end","min","max","kind","panel","edge"]{assert_eq!(zoom[field],panel[field],"same gem geometry: {field}");}
  assert_eq!(timeline_bar_art(0),(-1,32));assert_eq!(timeline_bar_art(1),(-1,32));
  let mut sprite=[[0.;4];STRIDE];sprite[3]=[4.,0.,0.,0.];
  assert_eq!(sprite_theme_target(&sprite),("surface","timeline_zoom".into(),-1.));
  let mut document:Value=serde_json::from_slice(&std::fs::read(root.join("Art/AudioWorkstation/CardinalThemes/Default.json")).unwrap()).unwrap();
  document["element_geometry"]["surface:timeline_zoom"]=json!("porcelain");
  document["element_materials"]["surface:timeline_zoom"]=json!("liquid-ink");
  let theme=crate::workstation::cardinal_theme::Theme::parse(document).unwrap();
  assert_eq!(theme.geometry_id("surface","timeline_zoom"),Some(2));
  assert_eq!(theme.surface_id("surface","timeline_zoom"),Some(3));
  assert_eq!(timeline_bar_art(0).0,timeline_bar_art(1).0);
 }
 #[test]fn ruby_tips_default_keeps_loop_and_explicit_theme_choices_independent(){
  let mut sprite=[[0.;4];STRIDE];sprite[3]=[4.,0.,0.,0.];
  assert_eq!(default_sprite_material(&sprite,None),(0,12));
  sprite[3][1]=1.;assert_eq!(default_sprite_material(&sprite,None),(0,12));
  sprite[3][1]=2.;assert_eq!(default_sprite_material(&sprite,None),(0,0));
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut doc:Value=serde_json::from_slice(&std::fs::read(root.join("Art/AudioWorkstation/CardinalThemes/Default.json")).unwrap()).unwrap();
  doc["element_materials"]["surface:timeline_zoom"]=json!("original");
  let theme=crate::workstation::cardinal_theme::Theme::parse(doc).unwrap();
  assert_eq!(theme.surface_id("surface","timeline_zoom"),Some(0));
 }
 #[test]fn parsed_ruby_tips_shader_is_valid(){
  let text=source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap();
  let module=naga::front::wgsl::parse_str(&text).unwrap_or_else(|e|panic!("{}",e.emit_to_string(&text)));
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
  assert!(module.functions.iter().any(|(_,f)|f.name.as_deref()==Some("rubyTipPaint")));
  // The temporary GPU swatch additionally checks rendered left/right samples.
 }
 #[test]fn timeline_layer_metadata_is_separate_from_artwork_and_theme_slots(){
  assert_eq!(TIMELINE_LAYER_BASE,131108);
  assert_eq!(PANEL_LIGHT_BASE-TIMELINE_LAYER_BASE,MAX/4);
  assert_eq!(PANEL_LIGHT_ROWS,81);
  assert_eq!(MATERIAL_BASE,133237);
  assert!(include_str!("WorkstationBaked.wgsl").contains("133237u+input.sprite"));
  assert!(include_str!("CardinalTheme.wgsl").contains("min(u32(bakedSprites.rows[133156u].x),16u)"));
  assert!(include_str!("WorkstationBaked.wgsl").contains("const TIMELINE_LAYER_BASE:u32=131108u;"));
 }

 #[test]fn timeline_header_ownership_keeps_each_sprite_behind_panel_controls(){
  // A header run contains the loop/vertical bars, seconds glyphs and chevron.
  // Check every packed lane, including the partial final metadata row, while
  // neighboring panel controls retain their independent foreground ownership.
  let first=3;let end=first+7;let count=end+3;
  let flags=timeline_layer_flags(count,&[(first*STRIDE,end*STRIDE)],true);
  for sprite in 0..count {
   assert_eq!(flags[sprite/4][sprite%4],if (first..end).contains(&sprite){1.}else{0.},"header sprite {sprite}");
  }
  assert_eq!(flags.last().unwrap()[count%4],0.,"unused metadata lane");
  assert!(timeline_layer_flags(count,&[(first*STRIDE,end*STRIDE)],false).iter().flatten().all(|flag|*flag==0.),"dedicated piano/drum rooms retain their own depth");
 }

 // Evaluate the parsed production scalar functions, so changing their WGSL
 // constants or arithmetic changes the tested result. This deliberately
 // supports only the arithmetic used by the two depth functions.
 fn scalar_value(function:&naga::Function,argument:f32)->f32 {
  fn evaluate(function:&naga::Function,handle:naga::Handle<naga::Expression>,argument:f32)->f32 {
   use naga::{BinaryOperator as B,Expression as E,Literal as L,MathFunction as M};
   let value=|h|evaluate(function,h,argument);
   match &function.expressions[handle] {
    E::Literal(L::F32(n))=>*n,
    E::Literal(L::F64(n)|L::AbstractFloat(n))=>*n as f32,
    E::FunctionArgument(0)=>argument,
    E::Binary{op,left,right}=>match op {
     B::Add=>value(*left)+value(*right),B::Subtract=>value(*left)-value(*right),
     B::Multiply=>value(*left)*value(*right),B::Divide=>value(*left)/value(*right),
     _=>panic!("unexpected scalar arithmetic {op:?}"),
    },
    E::Math{fun:M::Clamp,arg,arg1,arg2,..}=>value(*arg).clamp(value(arg1.unwrap()),value(arg2.unwrap())),
    E::As{expr,..}=>value(*expr),
    expression=>panic!("unexpected scalar expression {expression:?}"),
   }
  }
  let result=function.body.iter().find_map(|statement|match statement {
   naga::Statement::Return{value}=>*value,_=>None,
  }).expect("scalar function return");
  evaluate(function,result,argument)
 }

 #[test]fn laser_brightness_and_position_hold_between_pixel_centers(){
  let text=source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap();
  let module=naga::front::wgsl::parse_str(&text).unwrap();
  let (_,weight)=module.functions.iter().find(|(_,f)|f.name.as_deref()==Some("bakedLaserWeight")).unwrap();
  for step in 0..=1024{
   let x=step as f32/1024.;
   let mut energy=0.;
   let mut center=0.;
   for column in -2..=3{
    let offset=column as f32-x;
    let w=scalar_value(weight,offset.abs());
    assert!((0.0..=1.0).contains(&w));
    energy+=w;
    center+=w*column as f32;
   }
   assert!((energy-1.).abs()<1e-5 && (center-x).abs()<1e-5,"{x}: {energy}, {center}");
  }
 }

 #[test]fn parsed_timeline_depth_stays_behind_panels_and_ahead_of_background(){
  let text=source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap();
  let module=naga::front::wgsl::parse_str(&text).unwrap_or_else(|error|panic!("{}",error.emit_to_string(&text)));
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
  let (timeline_handle,timeline)=module.functions.iter().find(|(_,f)|f.name.as_deref()==Some("bakedTimelineDepth")).unwrap();
  let (_,ordinary)=module.functions.iter().find(|(_,f)|f.name.as_deref()==Some("bakedDepth")).unwrap();
  let entry=&module.entry_points.iter().find(|entry|entry.name=="fs_baked").unwrap().function;
  let mut calls=Vec::new();called(&entry.body,&mut calls);
  assert!(calls.contains(&timeline_handle),"sprite entry must apply the timeline depth band");
  let mut overlay_calls=Vec::new();called(&module.entry_points.iter().find(|entry|entry.name=="fs_baked_overlay").unwrap().function.body,&mut overlay_calls);
  assert!(overlay_calls.contains(&timeline_handle),"playhead overlay must share timeline depth");
  let panel_back=scalar_value(ordinary,-0.25);
  let background=0.4999;
  let mut previous=0.;
  for sample in 0..=1024 {
   let depth=scalar_value(timeline,sample as f32/1024.*background);
   assert!(depth>panel_back && depth<background,"depth {depth} must be occluded by panel {panel_back} and visible over backdrop {background}");
   assert!(depth>=previous,"timeline ordering must stay monotonic");previous=depth;
  }
  for z in [0.,0.0157,0.022,0.03,0.25] {
   assert!(scalar_value(timeline,scalar_value(ordinary,z))>panel_back,"ruler/playhead depth {z} escaped behind-panel band");
  }
 }

 use super::*;
 #[test]fn drum_pad_images_keep_their_authored_material_in_flat_themes(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let theme=crate::workstation::cardinal_theme::Theme::load(&root.join("Art/AudioWorkstation/CardinalThemes/Default.json")).unwrap();
  let mut sprite=[[0.;4];8];sprite[3]=[20.,0.,0.,0.];
  assert!(!sprite_is_2d(&theme,&sprite));
  assert_eq!(cardinal_style(&theme,None,&sprite).unwrap(),[[0.;4];8]);
  sprite[3]=[5.,2.,0.,0.];
  assert!(!sprite_is_2d(&theme,&sprite),"pad labels retain dark opaque ink");
  assert_eq!(cardinal_style(&theme,None,&sprite).unwrap(),[[0.;4];8]);
 }
 #[test]fn routing_hologram_and_playhead_use_distinct_shader_modes(){
  let shader=include_str!("WorkstationBaked.wgsl");
  assert!(shader.contains("if(mode.x==16.0){\n  let rect=bakedSprites.rows[at];let state="));
  assert_eq!(shader.matches("if(mode.x==17.0){").count(),1);
 }
 #[test]fn illuminated_studio_is_only_used_for_standalone_plain_view(){
  let art=[1234.,1024.,768.,1.];let mut frame=vec![[0.;4];12];
  assert_eq!(studio_row(art,&frame)[3],0.);
  frame[11][3]=1.;assert_eq!(studio_row(art,&frame),art);
  frame[9][2]=1.;assert_eq!(studio_row(art,&frame)[3],0.);
  frame[9][2]=0.;frame[9][0]=-1.;assert_eq!(studio_row(art,&frame)[3],0.);
 }
 fn called(block:&naga::Block,out:&mut Vec<naga::Handle<naga::Function>>){for statement in block.iter(){match statement{
  naga::Statement::Call{function,..}=>out.push(*function),
  naga::Statement::Block(b)=>called(b,out),
  naga::Statement::If{accept,reject,..}=>{called(accept,out);called(reject,out);},
  naga::Statement::Switch{cases,..}=>for c in cases{called(&c.body,out);},
  naga::Statement::Loop{body,continuing,..}=>{called(body,out);called(continuing,out);},_=>{}
 }}}
 #[test]fn candy_shell_bank_preserves_keys_and_bounded_pixels(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("Art/AudioWorkstation");
  let original:Value=serde_json::from_slice(&std::fs::read(root.join("Baked/manifest.json")).unwrap()).unwrap();
  let candy:Value=serde_json::from_slice(&std::fs::read(root.join("CandyShell/Baked/manifest.json")).unwrap()).unwrap();
  let bytes=std::fs::read(root.join("CandyShell/Baked/images.rgba32f")).unwrap();
  assert!(bytes.len()<=128*1024*1024);
  // The original bank also ships an unused alternate ivory zoom panel.
  // CandyShell uses Panel0 for both bars and reserves space for the two
  // original selector images that install_page_selector_art adds at load.
  let entries=candy["entries"].as_array().unwrap();
  let original=original["entries"].as_array().unwrap();
  let shared:Vec<_>=original.iter().filter(|e|e["name"]!="TimelineZoomIvory").collect();
  assert_eq!(entries.len(),shared.len());
  let selectors:usize=original.iter().filter(|e|e["name"]=="GemButton_Mini"||e["name"]=="MuteIvory")
      .map(|e|number(e,"bytes").unwrap()).sum();
  assert!(selectors>0 && bytes.len()+selectors<=128*1024*1024);
  for bar in 0..2 {
   let (root,material)=timeline_bar_art(bar);
   assert!(entries.iter().any(|e|e["root"]==root && e["material"]==material));
  }
  for(a,b)in entries.iter().zip(shared){
   for key in ["name","root","material","min","max"]{assert_eq!(a[key],b[key]);}
   assert!(a["offset"].as_u64().unwrap()*16+a["bytes"].as_u64().unwrap()<=bytes.len()as u64);
   if a["name"].as_str().unwrap().starts_with("Panel"){assert_eq!(a["display_encoded"],true);}
  }
  assert!(bytes.chunks_exact(4).all(|v|f32::from_le_bytes(v.try_into().unwrap()).is_finite()));
 }
 #[test]fn interactive_sprite_entries_cannot_reach_optical_lighting(){
  let source=source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap();
  let module=naga::front::wgsl::parse_str(&source).unwrap_or_else(|e|panic!("{}",e.emit_to_string(&source)));
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
  for name in ["vs_baked","fs_baked","fs_baked_overlay","fs_baked_backdrop"]{
   let entry=module.entry_points.iter().find(|e|e.name==name).unwrap();let mut pending=vec![];called(&entry.function.body,&mut pending);let mut seen=std::collections::HashSet::new();
   while let Some(h)=pending.pop(){if !seen.insert(h){continue;}let f=&module.functions[h];let name=f.name.as_deref().unwrap_or("");
    assert!(!["gemTrace","gemNearest","gemAny","gemOpaque","gemOpaqueSurface","gemFresnel","gemVisibility","gemShadow","gemFilmReflectance","gemAudioSphereShade"].contains(&name),"live lighting reachable: {name}");called(&f.body,&mut pending);
   }
  }
 }
 #[test]fn baked_camera_entry_cannot_reach_fullscreen_optics(){
  let text=base_source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap();
  let module=naga::front::wgsl::parse_str(&text).unwrap_or_else(|e|panic!("{}",e.emit_to_string(&text)));
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
  let entry=module.entry_points.iter().find(|e|e.name=="fs_main").unwrap();
  let mut pending=vec![];called(&entry.function.body,&mut pending);let mut seen=std::collections::HashSet::new();
  while let Some(h)=pending.pop(){if !seen.insert(h){continue;}let f=&module.functions[h];
   assert!(!["gemTrace","gemNearest","gemVisibility","gemShadow"].contains(&f.name.as_deref().unwrap_or("")),"camera draw reached optical tracing");
   called(&f.body,&mut pending);
  }
 }
 #[test]fn cardinal_2d_shader_and_transport_targets_are_valid(){
  let s=source(include_str!("../Procedures/Shaders/workstation.wgsl")).unwrap().replace("const THEME_ENABLED:bool=false;","const THEME_ENABLED:bool=true;");
  let m=naga::front::wgsl::parse_str(&s).unwrap_or_else(|e|panic!("{}",e.emit_to_string(&s)));
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&m).unwrap();
  let mut d:Value=serde_json::from_str(include_str!("../Art/AudioWorkstation/CardinalThemes/Default.json")).unwrap();
  d["transport_play_button"]=json!("123456FF");let t=crate::workstation::cardinal_theme::Theme::parse(d).unwrap();
  let mut sprite=[[0.;4];8];sprite[3]=[1.,772.,0.,0.];let style=cardinal_style(&t,None,&sprite).unwrap();
  assert_eq!(style[0],crate::workstation::cardinal_theme::color_hex("123456FF").unwrap());assert_eq!(style[6][0],3.);
 }
 #[test]fn monthly_and_mixed_elements_choose_independent_render_paths(){
  use crate::workstation::cardinal_theme::Theme;
  let mut d:Value=serde_json::from_str(include_str!("../Art/AudioWorkstation/CardinalThemes/July.json")).unwrap();
  let mut panel=[[0.;4];8];panel[0]=[0.,0.,1.,1.];panel[3]=[0.,0.,0.,0.];
  let mut play=panel;play[3]=[1.,772.,0.,0.];
  let mut note=panel;note[3]=[7.,0.,0.,0.];
  let mut clip=panel;clip[3]=[12.,700000.,0.,0.];
  let july=Theme::parse(d.clone()).unwrap();
  for s in [&panel,&play,&note,&clip]{assert!(!sprite_is_2d(&july,s));}
  let mut handle=panel;handle[3]=[4.,700000.,0.,0.];
  // July uses the baked gem shader, which tints the handle with mode.w.
  // A user can still switch back to classic without losing the pigment.
  assert!(!sprite_is_2d(&july,&handle));
  let mut classic=d.clone();
  classic["element_dimensions"]=json!({"surface:track:*":"2d"});
  classic["element_shapes"]=json!({"surface:track:*":"classic"});
  let custom=Theme::parse(classic).unwrap();
  for color in [0xff0000u32,0x00ff80,0x8080ff] {
   handle[3][3]=-((color+1)as f32);
   let style=cardinal_style(&custom,None,&handle).unwrap();
   assert!(sprite_is_2d(&custom,&handle));
   let rgb=crate::workstation::track_color::rgb(color);
   assert_eq!(style[0],[rgb[0]as f32,rgb[1]as f32,rgb[2]as f32,1.]);
   assert_eq!(style[6][1],2.,"custom handles use classic faces");
   assert_eq!(style[7],[0.;4],"classic handles need no gem image");
  }
  handle[3]=[4.,700000.,1.,-((0x123456u32+1)as f32)];
  let selected=cardinal_style(&custom,None,&handle).unwrap();
  handle[3][2]=0.;let idle=cardinal_style(&custom,None,&handle).unwrap();
  for channel in 0..3 {assert!((selected[0][channel]-idle[0][channel]*1.2).abs()<0.00001);}
  d["element_dimensions"]=json!({"panel:panel_top":"2d","button:transport_play":"2d","surface:clip:audio:*":"2d"});
  d["panel_top"]=json!("2468ACFF");
  let mixed=Theme::parse(d).unwrap();
  assert_eq!(cardinal_style(&mixed,None,&panel).unwrap()[0],crate::workstation::cardinal_theme::color_hex("2468ACFF").unwrap());
  assert_eq!(cardinal_style(&mixed,None,&play).unwrap()[6][1],1.);
  assert!(sprite_is_2d(&mixed,&clip));assert!(!sprite_is_2d(&mixed,&note));
  assert_eq!(cardinal_style(&mixed,None,&note).unwrap(),[[0.;4];8]);
  assert!(mixed.needs_2d()&&mixed.needs_3d());
 }
 #[test]fn mixer_mutes_follow_flat_themes(){
  use crate::workstation::cardinal_theme::{Dimension,Theme};
  let manifest:Value=serde_json::from_str(include_str!("../Art/AudioWorkstation/Baked/manifest.json")).unwrap();
  let entries=manifest["entries"].as_array().unwrap();
  let ruby=entries.iter().find(|e|e["name"]=="GemButton_Mini").unwrap();
  let white=entries.iter().find(|e|e["name"]=="MuteIvory").unwrap();
  for field in ["root","min","max"]{assert_eq!(ruby[field],white[field]);}
  assert_ne!(ruby["offset"],white["offset"]);
  assert_eq!(white["material"],12704);
  for document in [include_str!("../Art/AudioWorkstation/CardinalThemes/Default.json"),include_str!("../Art/AudioWorkstation/CardinalThemes/July.json"),include_str!("../Art/AudioWorkstation/CardinalThemes/CandyShell.json")]{
   let mut d:Value=serde_json::from_str(document).unwrap();
   d["version"]=json!(6);d["element_dimensions"]=json!({"button:*":"2d"});
   d["gem_color"]=json!("00FF00FF");
   let theme=Theme::parse(d).unwrap();
   assert_eq!(theme.dimension("button","mixer_mute"),Dimension::Two);
   for art in [ruby,white]{
    let mut sprite=[[0.;4];8];sprite[0]=[0.,0.,1.,1.];
    sprite[1][2]=art["offset"].as_u64().unwrap() as f32;
    sprite[3]=[1.,MIXER_MUTE_ID as f32,0.,0.];
    assert!(fixed_mixer_mute(sprite[3][0],sprite[3][1]));
    assert_eq!(sprite_theme_target(&sprite),("button","mixer_mute".into(),-1.));
    assert!(sprite_is_2d(&theme,&sprite));
    assert_ne!(cardinal_style(&theme,None,&sprite).unwrap(),[[0.;4];8]);
    // Ordinary buttons retain the selected theme's presentation.
    sprite[3][1]=0.;assert!(!fixed_mixer_mute(sprite[3][0],sprite[3][1]));
    assert!(sprite_is_2d(&theme,&sprite));
   }
  }
 }
 #[test]fn page_selectors_follow_flat_themes(){
  use crate::workstation::cardinal_theme::{Dimension,Theme};
  for document in [include_str!("../Art/AudioWorkstation/CardinalThemes/Default.json"),include_str!("../Art/AudioWorkstation/CardinalThemes/July.json"),include_str!("../Art/AudioWorkstation/CardinalThemes/CandyShell.json")]{
   let mut d:Value=serde_json::from_str(document).unwrap();
   d["version"]=json!(6);d["element_dimensions"]=json!({"button:*":"2d"});d["gem_color"]=json!("00FF00FF");
   let theme=Theme::parse(d).unwrap();
   let mut sprite=[[0.;4];8];sprite[0]=[0.,0.,1.,1.];sprite[3]=[1.,PAGE_SELECTOR_ID as f32,0.,0.];
   assert_eq!(theme.dimension("button","page_selector"),Dimension::Two);
   assert!(fixed_page_selector(sprite[3][0],sprite[3][1]));
   assert!(!fixed_mixer_mute(sprite[3][0],sprite[3][1]));
   assert_eq!(sprite_theme_target(&sprite),("button","page_selector".into(),-1.));
   assert!(sprite_is_2d(&theme,&sprite));
   assert_ne!(cardinal_style(&theme,None,&sprite).unwrap(),[[0.;4];8]);
   sprite[3][1]=0.;assert!(sprite_is_2d(&theme,&sprite));
  }
 }
 #[test]fn page_selector_art_keeps_distinct_original_images_in_every_bank(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let mini=(2911427,2911387);
  let original=Art{offset:1,edge:1,lo:[0.;3],hi:[1.;3],tint:true,display_encoded:false};
  let mut art=BTreeMap::from([(mini,original.clone()),((mini.0,12704),Art{offset:2,..original.clone()})]);
  let mut pixels=vec![0u8;64];
  install_page_selector_art(root,false,mini,&mut pixels,&mut art).unwrap();
  assert_eq!(pixels.len(),64);
  assert_eq!(art[&(PAGE_SELECTOR_ART_ROOT,0)].offset,1);
  assert_eq!(art[&(PAGE_SELECTOR_ART_ROOT,1)].offset,2);
  install_page_selector_art(root,true,mini,&mut pixels,&mut art).unwrap();
  // Appending page-only copies must not retarget the surrounding bank's art.
  assert_eq!(art[&mini].offset,1);assert_eq!(art[&(mini.0,12704)].offset,2);
  let ruby=&art[&(PAGE_SELECTOR_ART_ROOT,0)];let white=&art[&(PAGE_SELECTOR_ART_ROOT,1)];
  let ruby_bytes=ruby.edge*ruby.edge*32;let white_bytes=white.edge*white.edge*32;
  assert_eq!(ruby.offset*16,64);
  assert_eq!(white.offset*16,64+ruby_bytes);
  assert_eq!(pixels.len(),64+ruby_bytes+white_bytes);
  assert_eq!((ruby.edge,ruby.lo,ruby.hi),(white.edge,white.lo,white.hi));
  assert!(!ruby.tint&&!white.tint&&!ruby.display_encoded&&!white.display_encoded);
  assert_ne!(&pixels[ruby.offset*16..ruby.offset*16+ruby_bytes],&pixels[white.offset*16..white.offset*16+white_bytes]);
  assert!(pixels.chunks_exact(4).all(|v|f32::from_le_bytes(v.try_into().unwrap()).is_finite()));
  assert!(pixels.len()<128*1024*1024);
 }
 #[test]
 fn shipped_artwork_fits_independent_gpu_bindings(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let (_,film)=bubble_art::Bank::load(root).unwrap();
  let largest=std::fs::read_dir(root.join("Art/AudioWorkstation/CardinalThemes/Baked")).unwrap()
   .filter_map(|entry|std::fs::metadata(entry.unwrap().path().join("images.rgba8")).ok())
   .map(|file|file.len() as usize).max().unwrap();
  let atlas=vec![0;largest];
  for theme in [None,Some(atlas.as_slice())] {
   let bank=static_artwork(root,theme).unwrap();
   let limit=128*1024*1024;
   assert!(film.len()<=limit && bank.pixels.len()<=limit);
   assert_eq!(bank.studio[0] as usize,theme.map_or(0,|a|1024*1024+a.len()/4));
   let fit=bank.workflow_art.image("FIT PANELS").unwrap();
   assert!((fit[0]+fit[1]*fit[2]) as usize<=bank.pixels.len()/4);
  }
 }
 #[test]
 fn edison_hardware_keeps_the_same_anchor_clip_and_state() {
  use crate::workstation::{edison_demo,stock_eq_gems};
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut data=vec![0;36];
  let bank=install_edison_art(root,&mut data).unwrap();
  assert_eq!(socket_variant(13,edison_demo::BASE),Some(0));
  assert_eq!(socket_variant(28,edison_demo::PLUG_BASE),Some(1));
  assert_eq!(socket_variant(13,stock_eq_gems::BASE),None);
  assert_eq!(socket_variant(29,edison_demo::BASE),None);
  let pose=[0.35,-0.22,0.13,1.5];
  let clip=[0.1,-0.4,0.6,-0.1];
  let mut centers=Vec::new();
  for image in bank {
   let [base,w,h,_]=image.map(|v|v as usize);
   assert!((base+w*h)*4<=data.len());
   let center=(base+128*w+128)*4;
   assert_eq!(data[center+3],255);
   centers.push(data[center]);
   let s=flat_socket(image,pose,clip,13,6.);
   let [x,y,hw,hh]=s[0];
   assert!((x-hw-(pose[0]-0.042)).abs()<1e-6);
   assert!((y+hh-(pose[1]+0.042)).abs()<1e-6);
   assert_eq!(s[2],clip);
   assert_eq!(s[3],[19.,3332.,0.,0.]);
   assert_eq!(s[6][3],6.);
  }
  assert!(centers[0]>200&&centers[1]<100);
  let theme=crate::workstation::cardinal_theme::load_choice(root,"cardinal").unwrap();
  let mut socket=[[0.;4];STRIDE];
  socket[3]=[1.,3332.,0.,0.]; socket[7][2]=1.;
  assert_eq!(cardinal_style(&theme,None,&socket).unwrap(),[[0.;4];8]);
 }
 #[test]fn mixed_theme_offsets_preserve_large_existing_bubble_bank_addresses(){
  // The shipped bubble bank is larger than 2^24 pixels; aligned offsets are
  // still exact. Reject rounded addresses, not every large image bank.
  assert_eq!(image_address(20_275_200).unwrap()as usize,20_275_200);
  assert_eq!(image_address(20_275_200+1_048_576).unwrap()as usize,21_323_776);
  assert!(image_address(16_777_217).is_err());
 }
 #[test]fn baked_art_is_complete_bounded_and_saved_on_disk(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("Art/AudioWorkstation/Baked");let d:Value=serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();let size=std::fs::metadata(root.join("images.rgba32f")).unwrap().len()as usize;
  let entries=d["entries"].as_array().unwrap();assert!(entries.len()>=23);assert!(size>0&&size<=128*1024*1024);
  for e in entries{let offset=number(e,"offset").unwrap();let edge=number(e,"edge").unwrap();assert!(offset+edge*edge*2<=size/16);}
 }
 #[test]fn stock_eq_baked_art_covers_all_five_surfaces_at_logical_depth(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("Art/AudioWorkstation/Baked");
  let manifest:Value=serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
  let pixels=std::fs::read(root.join("images.rgba32f")).unwrap();
  let value=|row:usize,c:usize|f32::from_le_bytes(pixels[row*16+c*4..row*16+c*4+4].try_into().unwrap());
  // The old unit-scale bake put the camera inside the body and below the
  // switches. Check actual disk coverage/depth, not just manifest entries.
  for flags in 0..16 {
   let name=format!("StockEQ{flags}");
   let e=manifest["entries"].as_array().unwrap().iter().find(|e|e["name"]==name).unwrap();
   assert_eq!(e["authoring_metres_per_unit"],0.004);
   let edge=number(e,"edge").unwrap();let offset=number(e,"offset").unwrap();
   let lo:[f64;3]=serde_json::from_value(e["min"].clone()).unwrap();
   let hi:[f64;3]=serde_json::from_value(e["max"].clone()).unwrap();
   for (part,x,y,z) in [(0,0.,0.,0.),(1,-53.5,-51.,10.85),(2,53.5,-51.,10.85),
      (3,-17.,88.,if flags&4!=0{12.575}else{16.6}),
      (4,17.,88.,if flags&8!=0{12.575}else{16.6})] {
    let px=((x-lo[0])/(hi[0]-lo[0])*edge as f64) as usize;
    let py=((y-lo[1])/(hi[1]-lo[1])*edge as f64) as usize;
    let row=offset+py*edge*2+edge+px;
    assert_eq!(value(row,3),1.,"{name} part {part} is missing");
    assert!((value(row,0)as f64-z).abs()<0.002,"{name} part {part} depth {} != {z}",value(row,0));
   }
  }
 }
 #[test]fn panel_cut_corners_are_transparent_and_centers_covered(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("Art/AudioWorkstation/Baked");
  let manifest:Value=serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
  let pixels=std::fs::read(root.join("images.rgba32f")).unwrap();
  let value=|row:usize,c:usize|f32::from_le_bytes(pixels[row*16+c*4..row*16+c*4+4].try_into().unwrap());
  let mut panels=0;
  for e in manifest["entries"].as_array().unwrap().iter().filter(|e|e["kind"]==0){
   panels+=1;let edge=number(e,"edge").unwrap();let offset=number(e,"offset").unwrap();
   for(x,y)in [(0,0),(edge-1,0),(0,edge-1),(edge-1,edge-1)]{
    for row in [offset+y*edge*2+x,offset+y*edge*2+edge+x]{
     for c in 0..4{assert_eq!(value(row,c),0.,"opaque miss in {} corner ({x},{y})",e["name"]);}
    }
   }
   let mut misses=0;
   for y in 0..edge{for x in 0..edge{
    let color=offset+y*edge*2+x;let aux=color+edge;
    if value(aux,3)==0.{misses+=1;for c in 0..4{assert_eq!(value(color,c),0.,"miss radiance/matte must be zero");}}
    else{assert_eq!(value(aux,3),1.);assert!((e["min"][2].as_f64().unwrap()as f32-0.001..=e["max"][2].as_f64().unwrap()as f32+0.001).contains(&value(aux,0)),"invalid hit distance baked as coverage");}
   }}
   assert!(misses>0&&misses<edge*edge/2,"faceted silhouette must retain transparent cut corners and solid interior");
   let center=offset+(edge/2)*edge*2+edge+edge/2;
   assert_eq!(value(center,3),1.,"panel interior must remain covered");
   assert!(value(center,0)>=e["min"][2].as_f64().unwrap()as f32-0.001);
   assert!(value(center,0)<=e["max"][2].as_f64().unwrap()as f32+0.001);
  }
  // Validate every silhouette, including the ivory fader and zoom artwork.
  let mut names:Vec<_>=manifest["entries"].as_array().unwrap().iter()
   .filter(|e|e["kind"]==0).map(|e|e["name"].as_str().unwrap()).collect();
  names.sort_unstable();
  assert_eq!(panels,names.len());
  assert_eq!(names,["CompLaneIvory","Panel0","Panel1","Panel2","Panel3","TimelineZoomIvory"]);
 }
 #[test]#[ignore="explicit offline artwork metadata export"]
 fn export_stock_art_definitions(){
  let kit=crate::workstation::stock_eq_gems::Kit::load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let variants:Vec<_>=kit.variants.iter().enumerate().map(|(i,v)|json!({"name":format!("StockEQ{i}"),"root":v.root,"end":v.end,"min":v.min,"max":v.max,"material":v.base})).collect();
  let path=std::env::var_os("WORMWOOD_BAKED_DEFINITIONS").expect("explicit metadata destination");std::fs::write(path,serde_json::to_vec_pretty(&variants).unwrap()).unwrap();
 }
}

// Map rendering roles to Cardinal's stable theme target names. Keep this
// translation here: no Cardinal System, timeline model or audio code is imported.
fn cardinal_style(t:&crate::workstation::cardinal_theme::Theme,atlas:Option<&cardinal_atlas::Atlas>,s:&[[f32;4]])->Result<[[f32;4];8],String>{
 if modeled_socket(s){return Ok([[0.;4];8]);}
 let mode=s[3];let id=mode[1]as usize;
 let (kind,target,icon)=sprite_theme_target(s);
 let is_2d=sprite_is_2d(t,s);
 if !is_2d && !matches!(mode[0] as u32,0|1|3|4|8){return Ok([[0.;4];8]);}
 if !is_2d {let m=t.material(kind,&target);return Ok([m.color,m.a,m.b,m.gradient,m.effects,m.glyph,[icon,0.,0.,0.],[0.;4]]);}
 let m=t.material(kind,&target);let mut color=m.color;
 if mode[0]==7.{color=t.palette("midi_pitch_palette",s[7][0]as usize%12,color);
  if mode[3]<0.5 && s[7][2]>0.5 {let rgb=crate::workstation::piano_appearance::config().rgb(s[7][0]as u8,s[7][1].max(1.)as u16);color[..3].copy_from_slice(&rgb.map(|v|v as f32));}
 }
 let meter=mode[0]==8.||(mode[0]==3.&&id>=800000&&(id-800000)/256%3==2);
 let image=if m.gem{atlas.map(|a|a.image(&format!("{kind}:{target}"),(s[0][2]/s[0][3]).max(0.001))).unwrap_or([0.;4])}else{[0.;4]};
 if m.gem&&image[3]<0.5{return Err(format!("Cardinal crystal atlas is missing {kind}:{target}"));}
 let control_classic=matches!(mode[0] as u32,0|1|4) && sprite_overrides(t,s,kind,&target).0==Some(1);
 let classic=(control_classic || t.shape(kind,&target)=="classic" || (mode[0]==0. && crate::workstation::theme_studio::panel_surface(Some(&t.document),id).0>0))&&!m.gem&&!m.jelly
  && ((mode[0]==0.&&id<4)||kind=="button"||mode[0]==4.);
 // Classic handles use the saved track pigment directly. Their front/top/side
 // faces remain cheap display polygons, independent of the baked gem artwork.
 if classic && mode[0]==4. && id>=3 && mode[3]<0. {
  let rgb=crate::workstation::track_color::rgb((-mode[3]-1.)as u32);
  color=[rgb[0]as f32,rgb[1]as f32,rgb[2]as f32,1.];
  if mode[2]>0.5 {for channel in &mut color[..3]{*channel=(*channel*1.2).min(1.);}}
 }
 Ok([color,m.a,m.b,m.gradient,m.effects,m.glyph,[icon,if classic{2.}else{1.},if mode[0]==5.&&t.document["text_style"]=="outline"{2.}else if meter{1.}else{0.},if m.jelly||mode[0]==7.{1.}else{0.}],image])
}

fn sprite_theme_target(s:&[[f32;4]])->(&'static str,String,f32){
 let mode=s[3];let id=mode[1]as usize;
 match mode[0]as i32{
  0=>("panel",["panel_top","panel_bottom","panel_left","panel_right","panel_bottom"][id.min(4)].to_owned(),-1.),
  1 if id>=4&&id<1028&&(id-4)%256==0=>("button",["transport_rewind","transport_stop","transport_record","transport_play"][(id-4)/256].to_owned(),((id-4)/256)as f32),
  1 if id==MIXER_MUTE_ID=>("button","mixer_mute".into(),-1.),
  1 if id==PAGE_SELECTOR_ID=>("button","page_selector".into(),-1.),
  1=>("button",format!("control:{id}"),-1.),
  2=>("surface",format!("clip:midi:{}",id.saturating_sub(700000)/16),-1.),
  8=>("surface","meter:timeline".into(),-1.),
  6=>("surface","audio_sphere".into(),-1.),
  12=>("surface",format!("clip:audio:{}",id.saturating_sub(700000)/16),-1.),
  3=>{let part=id.saturating_sub(800000)/256%3;("surface",format!("{}:audio:{}",["fader_housing","fader_knob","meter"][part],id.saturating_sub(800000)/768),-1.)},
  4=>("surface",if id<3{["timeline_zoom","timeline_loop","timeline_zoom"][id].into()}else{format!("track:audio:{id}")},-1.),
  5=>("text","text".into(),-1.),
  7=>("surface","midi_note".into(),-1.),
  _=>("surface","fader_housing_default".into(),-1.)
 }
}
// Both the shape pass and the finish pass must agree about inheritance.
// Never let a panel choice mask an explicit per-control override.
fn sprite_owner(mode:[f32;4])->Option<usize>{
 match mode[0] as u32{
  4 if mode[1]<3.=>Some(0),
  1 if (4. ..1028.).contains(&mode[1])=>Some(0),
  1|3|8=>Some(1),
  _=>None,
 }
}
fn sprite_overrides(t:&crate::workstation::cardinal_theme::Theme,s:&[[f32;4]],kind:&str,target:&str)->(Option<u8>,Option<u8>){
 let mut geometry=t.geometry_id(kind,target);
 let mut surface=t.surface_id(kind,target);
 if let Some(panel)=sprite_owner(s[3]){
  let key=if panel==0{"panel_top"}else{"panel_bottom"};
  let (g,m)=crate::workstation::theme_studio::panel_surface(Some(&t.document),panel);
  geometry=geometry.or_else(||t.geometry_id("panel",key)).or((g!=0).then_some(g));
  surface=surface.or_else(||t.surface_id("panel",key)).or((m!=0).then_some(m));
 }
 (geometry,surface)
}
fn sprite_is_2d(t:&crate::workstation::cardinal_theme::Theme,s:&[[f32;4]])->bool{
 let(kind,target,_)=sprite_theme_target(s);
 if matches!(s[3][0] as u32,1|4) && sprite_overrides(t,s,kind,&target).0.is_some_and(|g|g>0){return true;}
 // Flat themes use their button palette on mute and page tabs as well.
 if fixed_mixer_mute(s[3][0],s[3][1])||fixed_page_selector(s[3][0],s[3][1]){
    return t.dimension(kind,&target)==crate::workstation::cardinal_theme::Dimension::Two;
 }
 if s[3][0]==5.&&s[3][1]==2.{return false;}
 if s[3][0]==18. || s[3][0]==19. || s[3][0]==20. || s[3][0]==21.{return false;}
 if s[3][0]==7.&&s[3][3]<0.5{let style=crate::workstation::piano_appearance::style_code();return style>0;}
 if s[3][0]==5.{return matches!(t.document["text_style"].as_str(),Some("flat"|"outline"))||t.dimension("text","text")==crate::workstation::cardinal_theme::Dimension::Two;}
 if s[3][0]==12.&&t.document["version"].as_u64().unwrap_or(0)<6{return false;}
 if s[3][0]==0. && crate::workstation::theme_studio::panel_surface(Some(&t.document),s[3][1] as usize).0>0{return true;}
 let(kind,target,_)=sprite_theme_target(s);
 t.dimension(kind,&target)==crate::workstation::cardinal_theme::Dimension::Two
}
