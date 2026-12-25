//! Browser implementation of the existing GraphicsConnectionSystem session.
//! All device work crosses an explicit host ABI; failed or missing operations
//! are errors, never a successful no-op. The game owns scene construction.
use crate::base_entity::Entity;
#[path="../../Render/WorkstationBaked.rs"]
mod baked;
#[path="../../Render/Workstation.rs"]
mod workstation_storage;
#[path="../../Render/Water/mod.rs"] mod water;
#[path="../../Render/Scene.rs"] mod scene;
use serde_json::{Value,json};
use std::path::Path;
#[link(wasm_import_module="mirror_browser")]
unsafe extern "C" {
 fn graphics_request(op:u32,data:*const u8,len:usize)->i32;
 fn graphics_reply(out:*mut u8,capacity:usize)->usize;
 fn graphics_bytes(op:u32,offset:usize,data:*const u8,len:usize)->i32;
 fn graphics_upload(op:u32,data:*const f32,rows:usize,stride:usize)->i32;
}
fn upload_bytes(op:u32,offset:usize,bytes:&[u8])->Result<(),String>{
 if unsafe{graphics_bytes(op,offset,bytes.as_ptr(),bytes.len())}<0{return Err(format!("browser buffer upload {op} failed"));}Ok(())
}
fn request(op:u32,value:Value)->Result<Value,String>{
 let bytes=serde_json::to_vec(&value).map_err(|e|e.to_string())?;
 let size=unsafe{graphics_request(op,bytes.as_ptr(),bytes.len())};
 if size<0{return Err(format!("browser graphics operation {op} failed"));}
 if size as usize>1024*1024{return Err("browser graphics reply exceeds limit".into());}
 let mut reply=vec![0;size as usize];let written=unsafe{graphics_reply(reply.as_mut_ptr(),reply.len())};
 if written!=reply.len(){return Err("browser graphics reply length changed".into());}
 let result:Value=serde_json::from_slice(&reply).map_err(|e|e.to_string())?;
 if let Some(error)=result["error"].as_str(){Err(error.into())}else{Ok(result)}
}
fn upload<const N:usize>(op:u32,rows:&[[f32;N]])->Result<(),String>{
 if rows.iter().flatten().any(|v|!v.is_finite()){return Err("nonfinite browser geometry".into());}
 if unsafe{graphics_upload(op,rows.as_ptr().cast(),rows.len(),N)}<0{return Err(format!("browser graphics upload {op} failed"));}Ok(())
}
pub(super) fn validate_workstation_frame(rows:&[[f32;4]])->Result<(),String>{
 if rows.len()!=crate::workstation::routing_rack::END||rows.iter().flatten().any(|v|!v.is_finite()){Err("invalid workstation frame".into())}else{Ok(())}
}
pub(super) struct Session{info:Value,draws:u64,baked:Option<baked::Pipeline>,vegetation_ready:bool,workstation:bool,pause:crate::pause_menu::Menu}
impl Session {
 pub(super) fn prepare(_root:&Path,_output:&Path,backend:&str,entity:&Entity)->Result<Self,String>{
  if backend!="WebGPU"{return Err("browser graphics requires WebGPU".into());}
  if entity.shader()==Some("workstation_panel"){return Self::workstation(_root,_output);}
  let info=request(0,json!({"backend":backend,"entity":entity.id,"texture_bytes":crate::scene_assets::SCENE_BYTES}))?;
  Ok(Self{info,draws:0,baked:None,vegetation_ready:false,workstation:false,pause:crate::pause_menu::Menu::default()})
 }
 fn workstation(root:&Path,_output:&Path)->Result<Self,String>{
  let capacity=crate::scene_assets::SCENE_BYTES.max(workstation_storage::STORAGE_BYTES+crate::scene_assets::TABLE.len()+crate::scene_assets::FINISHES.len());
  let info=request(0,json!({"backend":"WebGPU","workstation":true,"texture_bytes":capacity}))?;
  let initial=workstation_storage::initial(root)?;
  upload_bytes(0,0,unsafe{std::slice::from_raw_parts(initial.as_ptr().cast(),initial.len()*16)})?;
  upload_bytes(0,capacity-crate::scene_assets::FINISHES.len()-crate::scene_assets::TABLE.len(),crate::scene_assets::TABLE)?;
  upload_bytes(0,capacity-crate::scene_assets::FINISHES.len(),crate::scene_assets::FINISHES)?;
  Ok(Self{info,draws:0,baked:None,vegetation_ready:false,workstation:true,pause:crate::pause_menu::Menu::default()})
 }
 pub(super) fn prewarm_workstation(root:&Path,output:&Path)->Result<Self,String>{Self::workstation(root,output)}
 pub(super) fn info(&self)->Value{self.info.clone()}
 /// Same observational startup query as native Session::viewport. Do not pump
 /// input, submit a frame, or change canvas dimensions just to read its size.
 pub(super) fn viewport(&self)->Result<Value,String>{request(32,Value::Null)}
 pub(super) fn environment(&mut self,shader:&str){self.info["shader"]=json!(shader);}
 pub(super) fn pause_menu(&mut self,visible:bool,state:&Value)->Result<(),String>{
  self.pause.show(visible,state);let v=self.viewport()?;
  let size=[v["logical_width"].as_f64().unwrap_or(1.),v["logical_height"].as_f64().unwrap_or(1.)];
  request(16,json!({"visible":visible,"frame":self.pause.frame(size,&crate::pause_menu::Services::default())})).map(|_|())
 }
 // Browser overlays use the same canvas bridge for diagnostics and live UI.
 pub(super) fn portable_workstation_surface(&mut self,value:&Value){
     if let Err(error)=request(17,value.clone()){eprintln!("Browser overlay: {error}");}
 }
 pub(super) fn plugin_surface(&mut self,value:&Value,_font:&Path)->Result<(),String>{request(17,value.clone()).map(|_|())}
 pub(super) fn cursor_label(&mut self,value:&Value,_font:&Path)->Result<(),String>{request(18,value.clone()).map(|_|())}
 pub(super) fn selection_range(&mut self,value:&Value)->Result<(),String>{request(19,value.clone()).map(|_|())}
 pub(super) fn cc_parameter_picker(&mut self,value:&Value)->Result<(),String>{request(22,value.clone()).map(|_|())}
 pub(super) fn title(&mut self,name:&str,_hud:bool)->Result<(),String>{request(1,json!({"title":name})).map(|_|())}
 pub(super) fn input_mode(&mut self,pointer:bool)->Result<(),String>{request(2,json!({"pointer":pointer})).map(|_|())}
 pub(super) fn texture(&mut self,bytes:&[u8])->Result<(),String>{let packed=crate::scene_assets::scene_bytes(bytes)?;upload_bytes(0,0,&packed)}
 pub(super) fn monitor_image(&mut self,bytes:&[u8])->Result<(),String>{upload_bytes(1,crate::scene_assets::SCREEN_OFFSET,bytes)}
 pub(super) fn table_eye(&mut self,view:&Value)->Result<(),String>{
  // Camera material updates belong to a game scene. A standalone workstation
  // has no scene material buffer or world camera to update.
  if self.workstation{return Ok(());}
  let eye=crate::scene_assets::table_eye(view)?;let light=crate::scene_assets::exterior_light(view);
  upload_bytes(1,crate::scene_assets::TABLE_OFFSET,unsafe{std::slice::from_raw_parts(eye.as_ptr().cast(),16)})?;
  upload_bytes(1,crate::scene_assets::TABLE_OFFSET+crate::scene_assets::EXTERIOR_OFFSET,unsafe{std::slice::from_raw_parts(light.as_ptr().cast(),32)})
 }
 pub(super) fn set_batch(&mut self,rows:&[[f32;24]])->Result<(),String>{upload(0,rows)}
 pub(super) fn set_world_batch(&mut self,world:&[[f32;24]],overlay:&[[f32;24]],tail:&[[f32;24]])->Result<(),String>{upload(0,world)?;upload(1,overlay)?;upload(2,tail)}
 pub(super) fn set_audio_overlay(&mut self,rows:&[[f32;24]])->Result<bool,String>{upload(1,rows)?;Ok(true)}
 pub(super) fn set_workstation(&mut self,rows:&[[f32;4]])->Result<(),String>{
  validate_workstation_frame(rows)?;
  if self.baked.is_none(){self.baked=Some(unsafe{baked::Pipeline::new(Path::new("/assets"),include_str!("../../Procedures/Shaders/workstation.wgsl"))?});}
  unsafe{self.baked.as_mut().unwrap().update((),rows)?;}
  for(offset,span)in workstation_storage::upload_ranges(rows){upload_bytes(0,offset*16,unsafe{std::slice::from_raw_parts(span.as_ptr().cast(),std::mem::size_of_val(span))})?;}
  let mut packet=self.baked.as_ref().unwrap().frame_info();
  packet["sample_galaxy"]=json!(crate::workstation::sample_galaxy::presented());
  request(21,packet).map(|_|())
 }
 pub(super) fn set_validated_workstation(&mut self,rows:&[[f32;4]])->Result<(),String>{self.set_workstation(rows)}
 pub(super) fn set_world_backdrop(&mut self,_root:&Path,enabled:bool)->Result<bool,String>{request(6,json!({"enabled":enabled})).map(|v|v["changed"]==true)}
 pub(super) fn require_world_backdrop(&self)->Result<(),String>{request(7,Value::Null).map(|_|())}
 pub(super) fn set_water_numeric(&mut self,_root:&Path,packets:&[crate::water::presentation::Packet],view:&Value,triangles:&[[f32;24]])->Result<(),String>{
  self.table_eye(view)?;
  upload_bytes(1,crate::scene_assets::CLOUD_FRAME_OFFSET,&crate::scene_assets::camera_light_bytes(view)?)?;
  request(8,json!({"count":packets.len()}))?;
  let camera=scene::camera(view,self.info["width"].as_u64().unwrap_or(1280)as u32,self.info["height"].as_u64().unwrap_or(720)as u32,false)?;
  for (i,packet)in packets.iter().enumerate(){
   let draw=water::data::draw_numeric(packet,camera.clone())?;
   let uniforms=water::uniform_bytes(&draw,-1.)?;
   request(30,json!({"slot":i,"vertices":draw.vertices.len(),"indices":draw.indices.len()}))?;
   upload_bytes(30,i,&draw.vertex_bytes())?;upload_bytes(31,i,&draw.index_bytes())?;upload_bytes(32,i,&uniforms)?;
   if draw.reflection_plane.is_some() {
    let reflected=scene::reflected_batch(triangles,&draw)?;
    upload(4,&reflected)?;
   }
  }
  Ok(())
 }
 pub(super) fn set_water(&mut self,root:&Path,packets:&Value,view:&Value,triangles:&[[f32;24]])->Result<(),String>{let parsed=crate::water::presentation::parse_collection(packets)?;self.set_water_numeric(root,&parsed,view,triangles)}
 pub(super) fn set_vegetation(&mut self,_root:&Path,packet:Option<crate::vegetation::packet::Packet>)->Result<(),String>{
  if let Some(packet)=packet {
   if !self.vegetation_ready {let trees=crate::vegetation::surface_materials::tree_upload_bytes();request(31,json!({"tree_bytes":trees.len()}))?;upload_bytes(40,0,&trees)?;self.vegetation_ready=true;}
   upload_bytes(41,0,&packet.scene.bytes()?)?;
   upload_bytes(42,0,packet.vertex_data())?;upload_bytes(43,0,packet.index_data())?;
   request(9,json!({"indices":packet.indices.len(),"present":true}))?;
  }else{request(9,json!({"present":false}))?;}
  Ok(())
 }
 pub(super) fn pump(&mut self,force:bool,capture:bool)->Result<Value,String>{
  let capture=capture||self.info["capture_requested"]==true;
  if let Some(baked)=self.baked.as_mut(){if baked.needs_redraw(){unsafe{baked.animate(());} }}
  let mut v=request(10,json!({"force":force,"capture":capture,"shader":self.info["shader"]}))?;
  if self.pause.visible {
   let events:Vec<crate::pause_menu::Input>=serde_json::from_value(v["pause_events"].take()).map_err(|e|e.to_string())?;
   if events.len()>32{return Err("Browser pause event queue exceeds bound".into());}
   let size=[v["logical_width"].as_f64().unwrap_or(1.),v["logical_height"].as_f64().unwrap_or(1.)];
   let services=crate::pause_menu::Services::default();
   for event in events{self.pause.input(event,size,&services);}
   if !self.pause.take_services().is_empty(){self.pause.service_failed();}
   v["flight"]["pause_menu"]=self.pause.packet();
   request(16,json!({"visible":true,"frame":self.pause.frame(size,&services)}))?;
  }
  if v["drawn"]==true{self.draws+=1;self.info["capture_requested"]=json!(false);}
  Ok(v)
 }
 pub(super) fn present(&mut self,_limit:Option<u32>,_period:u64,_close:Option<u32>,_record:impl FnMut(u64)->Result<(),String>)->Result<Value,String>{Err("browser requires frame-driven ApplicationSystem, not blocking present".into())}
 pub(super) fn request_close(&self)->Result<(),String>{request(11,Value::Null).map(|_|())}
 pub(super) fn capture_next(&mut self){self.info["capture_requested"]=json!(true);}
 pub(super) fn capture_exit_frame(&mut self)->Result<(Value,Vec<u8>),String>{Err("browser readback is asynchronous; capture adapter not connected".into())}
 pub(super) fn poll_background(&mut self)->Result<Option<Vec<u8>>,String>{Ok(None)}
 pub(super) fn background_capture(&mut self,_parked:bool)->Result<Option<Vec<u8>>,String>{Err("browser retained background readback adapter not connected".into())}
 pub(super) fn capture_camera_feed(&mut self)->Result<(),String>{request(12,Value::Null).map(|_|())}
 pub(super) fn hidden_scene(&mut self)->Result<(),String>{request(13,Value::Null).map(|_|())}
 pub(super) fn park(&mut self)->Result<(),String>{request(14,Value::Null).map(|_|())}
 pub(super) fn finish(&mut self)->Result<(),String>{request(15,Value::Null).map(|_|())}
 pub(super) fn gpu_draw_count(&self)->u64{self.draws}
}
impl Drop for Session {
 fn drop(&mut self){
  // A closed workstation must not leave a modal surface covering the page.
  // The graphics host is retained for subsequent sessions; release only ours.
  if self.pause.visible {let _=request(16,json!({"visible":false,"frame":Value::Null}));}
 }
}
pub(super) fn check_theatre_exterior(_r:&Path,_o:&Path,_b:&str)->Result<(),String>{Err("use browser frame-driven game validation".into())}
pub(super) fn check_flashlight(_r:&Path,_o:&Path,_b:&str)->Result<(),String>{Err("use browser frame-driven game validation".into())}
pub(super) fn check_trees(_r:&Path,_o:&Path,_b:&str)->Result<(),String>{Err("use browser frame-driven game validation".into())}
