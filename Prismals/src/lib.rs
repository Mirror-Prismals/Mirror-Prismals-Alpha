mod host;
#[path="gameplay/SilverSpiderCrabSystem.rs"]pub(crate) mod silver_spider_crab_system;
#[path="render/SilverSpiderCrabRig.rs"]pub(crate) mod silver_spider_crab_rig;
mod base_system {
 pub(crate) mod layer_five {
  pub(crate) use crate::laboratory_system;
  pub(crate) use crate::monastery_system;
 }
 pub(crate) mod layer_four {
  pub(crate) use crate::npc_appearance;
  pub(crate) mod appearance_system {pub(crate) use mirror_mod_api::projection;}
 }
}
#[path="gameplay/LaboratorySystem.rs"]pub(crate) mod laboratory_system;
#[path="gameplay/MonasterySystem.rs"]pub(crate) mod monastery_system;
#[path="gameplay/NpcSystem.rs"]pub(crate) mod npc_system;
#[path="render/NpcAppearance.rs"]pub(crate) mod npc_appearance;
#[path="render/LaboratoryAppearance.rs"]pub(crate) mod laboratory_appearance;
#[path="render/MonasteryRenderSystem.rs"]pub(crate) mod monastery_render_system;
mod realm;mod bridge;mod audio;mod terrain;#[path="world/mod.rs"]mod theatre;
// Prismals is an independently built native Mirror mod.
use mirror_mod_api::{Api,Buffer,HostApi,Slice};
use std::{ffi::c_void,path::PathBuf};
use serde_json::{json,Value};
struct Mod {crab:silver_spider_crab_system::State,root:PathBuf,world:Option<std::sync::Arc<theatre::Venue>>,laboratory:laboratory_system::State,monastery:monastery_system::State,npcs:npc_system::State}
unsafe extern "C" fn create(root:Slice,error:*mut Buffer)->*mut c_void{
 let result=std::panic::catch_unwind(||->Result<Mod,String>{
  let path=std::str::from_utf8(unsafe{root.bytes()}).map_err(|e|e.to_string())?;
  Ok(Mod{crab:Default::default(),root:PathBuf::from(path),world:None,laboratory:Default::default(),monastery:Default::default(),npcs:Default::default()})
 });
 match result {Ok(Ok(state))=>Box::into_raw(Box::new(state)).cast(),other=>{let message=match other{Ok(Err(e))=>e,_=>"Prismals initialization panicked".into()};if !error.is_null(){unsafe{*error=Buffer::new(message.into_bytes());}}std::ptr::null_mut()}}
}
unsafe extern "C" fn call(state:*mut c_void,_host:*const HostApi,_context:*mut c_void,hook:Slice,input:Slice,out:*mut Buffer)->i32{
 let result=std::panic::catch_unwind(||->Result<Value,String>{
  let state=unsafe{(state as *mut Mod).as_mut()}.ok_or("Prismals is not initialized")?;
  let hook=std::str::from_utf8(unsafe{hook.bytes()}).map_err(|e|e.to_string())?;
  let input:Value=serde_json::from_slice(unsafe{input.bytes()}).map_err(|e|e.to_string())?;
  bridge::enter(_host,_context,||match hook {
   "Prismals.Describe"|"PrismalsSystem.Describe"=>Ok(json!({"id":"prismals","name":"Prismals","version":env!("CARGO_PKG_VERSION"),"package_root":state.root,"features":["town","waterpark","regional_cities","nightworld","laboratory","monastery","town_npcs","silver_spider_crab"]})),
   "Mod.Activate"=>{realm::initialize();Ok(Value::Null)},
   "Prismals.CaveProfile"=>theatre::cave_profile(&state.root.join("Assets"),input),
   "Prismals.ParkOffset"=>Ok(json!(theatre::waterpark::site_offset(crate::audio::vector(&input)?))),
   "Prismals.BuildCities"=>Ok(theatre::cities_packet()),
   "Prismals.BuildStage"=>theatre::stage(&state.root.join("Assets"),&input),
   "Prismals.BuildWorld"=>{let (packet,world)=theatre::build(&state.root.join("Assets"),&input)?;state.world=Some(world);Ok(packet)},
   "Prismals.AnimateSilverSpiderCrab"=>{
    let mut vertices=serde_json::from_value::<Vec<[f32;6]>>(input["vertices"].clone()).map_err(|e|e.to_string())?;
    silver_spider_crab_rig::animate(&mut vertices,&input["instance"])?;Ok(json!(vertices))
   },
   hook if hook.starts_with("SilverSpiderCrabSystem.")=>{
    let mut model=std::mem::take(&mut state.crab);let mut host=host::Host::new(state.root.join("Assets"),&input["context"],state.world.clone(),&state.monastery)?;
    let result=model.dispatch(&mut host,hook.split('.').nth(1).unwrap(),&input["input"]);state.crab=model;result
   },
   "Prismals.NpcSpec"=>Ok(npc_appearance::spec(serde_json::from_value(input).map_err(|e|e.to_string())?)),
   "Prismals.ShadeMouse"=>{let mut vertices=serde_json::from_value::<Vec<[f32;6]>>(input["vertices"].clone()).map_err(|e|e.to_string())?;laboratory_appearance::shade_mouse(&mut vertices,&input["instance"],&input["view"])?;Ok(json!(vertices))},
   "Prismals.PortalView"=>{
    let site=state.world.as_ref().and_then(|v|v.laboratory.as_ref()).ok_or("Prismals laboratory is not configured")?;
    let entities=serde_json::from_value(input["entities"].clone()).map_err(|e|e.to_string())?;
    Ok(json!(laboratory_appearance::portal_view(site,crate::audio::vector(&input["origin"])?,&input["view"],&entities)?))
   },
   "Prismals.IncenseGeometry"=>{
    let mut model=monastery_system::State::default();model.lit=input["state"]["lit"].as_f64();model.ignition=input["state"]["ignition"].as_f64();model.spent=input["state"]["spent"]==true;model.lighter=input["state"]["lighter"]==true;
    Ok(json!(monastery_render_system::geometry(&model,crate::audio::vector(&input["base"])?,crate::audio::vector(&input["lighter"])?,&input["view"],input["now"].as_f64().unwrap_or(0.))?))
   },
   hook if hook.starts_with("LaboratorySystem.")=>{
    let mut model=std::mem::take(&mut state.laboratory);let mut host=host::Host::new(state.root.join("Assets"),&input["context"],state.world.clone(),&state.monastery)?;
    let result=model.dispatch(&mut host,hook.split('.').nth(1).unwrap(),&input["input"]);state.laboratory=model;result
   },
   hook if hook.starts_with("NpcSystem.")=>{
    let mut model=std::mem::take(&mut state.npcs);let mut host=host::Host::new(state.root.join("Assets"),&input["context"],state.world.clone(),&state.monastery)?;
    let result=model.dispatch(&mut host,hook.split('.').nth(1).unwrap(),&input["input"]);state.npcs=model;result
   },
   hook if hook.starts_with("MonasterySystem.")=>{
    let mut model=std::mem::take(&mut state.monastery);let mut host=host::Host::new(state.root.join("Assets"),&input["context"],state.world.clone(),&state.monastery)?;
    let result=model.dispatch(&mut host,hook.split('.').nth(1).unwrap(),&input["input"]);state.monastery=model;result
   },
   "MonasteryRenderSystem.Frame"=>{
    let host=host::Host::new(state.root.join("Assets"),&input["context"],state.world.clone(),&state.monastery)?;
    Ok(json!({"triangles":monastery_render_system::frame(&host,&input["input"])?}))
   },
   _=>Err(format!("Prismals has no hook {hook}"))
  })
 });
 let (status,bytes)=match result{Ok(Ok(v))=>(0,serde_json::to_vec(&v).unwrap()),Ok(Err(e))=>(1,e.into_bytes()),Err(_)=>(1,b"Prismals hook panicked".to_vec())};
 if !out.is_null(){unsafe{*out=Buffer::new(bytes);}}status
}
unsafe extern "C" fn destroy(state:*mut c_void){if !state.is_null(){unsafe{drop(Box::from_raw(state as *mut Mod));}}}
unsafe extern "C" fn query(kind:u32,input:*const f64,output:*mut f64)->bool{
 if input.is_null()||output.is_null(){return false;}
 let a=unsafe{std::slice::from_raw_parts(input,4)};let p=[a[0],a[1],a[2]];
 let v=match kind{0=>[f64::from(realm::active(p)),0.,0.,0.],1=>[realm::height(p),0.,0.,0.],2=>[realm::distance(p,a[3]),0.,0.,0.],3=>{let c=realm::color(p);[c[0]as f64,c[1]as f64,c[2]as f64,0.]},4=>{let c=realm::shaft();[c[0],c[1],c[2],0.]},5=>[realm::PORTAL,realm::FLOOR,0.,0.],_=>return false};
 unsafe{std::ptr::copy_nonoverlapping(v.as_ptr(),output,4);}true
}
static API:Api=Api{abi:mirror_mod_api::ABI_VERSION,query:Some(query),create,call,destroy,free_buffer:mirror_mod_api::free_buffer};
#[unsafe(no_mangle)]
pub extern "C" fn mirror_mod_v1()->*const Api{&API}
