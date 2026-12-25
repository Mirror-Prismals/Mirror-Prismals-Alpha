//! Immutable Blender render/collision asset, shared with scene workers.
use crate::audio::{V,sub};
use crate::terrain::{nightworld as realm, RADIUS};
use serde_json::{Value,json};
use std::path::Path;
pub(crate) struct Site {
 pub over:Vec<[f32;7]>,pub night:Vec<[f32;7]>,portal:Vec<[f32;7]>,
 night_surfaces:Vec<[f32;3]>,night_surface_gains:Vec<f32>,
 over_collision:super::waterpark::Park,night_collision:super::waterpark::Park,
 night_bounds:[f64;4],interior_bounds:Vec<[[f64;3];2]>,
}
impl Site {
 pub(crate) fn load(root:&Path)->Result<Self,String>{
  let bytes=std::fs::read(root.join("Procedures/Assets/Nightworld/site.json")).map_err(|e|format!("Nightworld asset: {e}"))?;
  if bytes.len()>32*1024*1024{return Err("Nightworld asset byte budget".into());}
  let mut data:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
  if data["schema_version"]!=1{return Err("unsupported Nightworld asset".into());}
  // These optional authored interiors belong to the selected mod package.
  // Base Mirror neither supplies them nor loads a Nightworld Site without its
  // capability. Keep file selection bounded and inside this asset directory.
  let mut interior_bounds=Vec::new();
  let mut night_surfaces=crate::base_system::layer_four::object_surface::parse(&data["night_surfaces"],data["night"].as_array().ok_or("Site geometry required")?.len())?;
  let mut material_atlas=load_material_atlas(root,&data)?;
  let mut night_surface_gains=surface_gains(&data,night_surfaces.len())?;
  if let Some(interiors)=data.get("interiors"){
   let interiors=interiors.as_array().ok_or("Interior asset list required")?.clone();
   if interiors.len()>8{return Err("Interior asset count budget".into());}
   for name in interiors{
    let name=name.as_str().ok_or("Interior filename required")?;
    if name.is_empty()||name.len()>128||!name.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_.".contains(&c))||name.starts_with('.')||!name.ends_with(".json"){return Err("Interior asset must be a local JSON filename".into());}
    let bytes=std::fs::read(root.join("Procedures/Assets/Nightworld").join(name)).map_err(|e|format!("Interior asset: {e}"))?;
    if bytes.len()>32*1024*1024{return Err("Interior asset byte budget".into());}
    let extra:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    if extra["schema_version"]!=1{return Err("Unsupported interior asset".into());}
    let bounds:[[f64;3];2]=serde_json::from_value(extra["bounds"].clone()).map_err(|e|e.to_string())?;
    if bounds.iter().flatten().any(|x|!x.is_finite())||(0..3).any(|i|bounds[0][i]>bounds[1][i]){return Err("Invalid interior bounds".into());}
    interior_bounds.push(bounds);
    let count=extra["night"].as_array().ok_or("Interior geometry required")?.len();
    night_surfaces.extend(crate::base_system::layer_four::object_surface::parse(&extra["night_surfaces"],count)?);
    night_surface_gains.extend(surface_gains(&extra,count)?);
    if let Some(atlas)=load_material_atlas(root,&extra)? {
     if material_atlas.as_ref().is_some_and(|existing|*existing!=atlas){return Err("Interior image atlases disagree".into());}
     material_atlas=Some(atlas);
    }
    for key in ["night","collision_night"]{
     let rows=extra[key].as_array().ok_or("Interior geometry required")?;
     let all=data[key].as_array_mut().ok_or("Site geometry required")?;
     let limit=if key=="night"{180000}else{60000};
     if all.len()+rows.len()>limit{return Err("Combined interior geometry budget".into());}
     all.extend(rows.iter().cloned());
    }
   }
  }
  let origin=super::waterpark::theatre_origin();let offset=super::waterpark::site_offset(origin);
  let datum=origin[1]-RADIUS+offset[1];
  if (data["datum"].as_f64().ok_or("Nightworld datum required")?-datum).abs()>0.02{return Err("Nightworld tunnel must be rebuilt for the current waterpark datum".into());}
  let vertices=|key:&str|->Result<Vec<[f32;7]>,String>{let rows:Vec<[f32;7]>=serde_json::from_value(data[key].clone()).map_err(|e|e.to_string())?;if rows.len()%3!=0||rows.len()>180000||rows.iter().flatten().any(|v|!v.is_finite()){return Err("Nightworld vertex budget".into());}Ok(rows)};
  let collision=|key:&str|->Result<super::waterpark::Park,String>{let rows:Vec<[V;3]>=serde_json::from_value(data[key].clone()).map_err(|e|e.to_string())?;if rows.len()>60000||rows.iter().flatten().flatten().any(|v|!v.is_finite()){return Err("Nightworld collision budget".into());}Ok(super::waterpark::Park::collision_mesh(rows))};
  let night=vertices("night")?;
  let mut night_bounds=[f64::INFINITY,f64::NEG_INFINITY,f64::INFINITY,f64::NEG_INFINITY];
  for v in &night{night_bounds[0]=night_bounds[0].min(v[0]as f64);night_bounds[1]=night_bounds[1].max(v[0]as f64);night_bounds[2]=night_bounds[2].min(v[2]as f64);night_bounds[3]=night_bounds[3].max(v[2]as f64);}
  if night_surfaces.iter().any(|s|s[2]>=316.)&&material_atlas.is_none(){return Err("Interior image surfaces require a mod atlas".into());}
  let over=vertices("overworld")?;let portal=vertices("portal")?;
  let over_collision=collision("collision_overworld")?;let night_collision=collision("collision_night")?;
  crate::scene_assets::install_mod_surfaces(material_atlas)?;
  Ok(Self{over,night,night_surfaces,night_surface_gains,portal,over_collision,night_collision,night_bounds,interior_bounds})
 }
 pub(crate) fn resolve(&self,previous:V,desired:V,eye:f64)->(V,Vec<V>){
  if realm::active(previous)!=realm::active(desired){return(desired,Vec::new());}
  let night=realm::active(desired);let c=realm::shaft();
  let convert=|p:V|{let mut q=realm::local(p);q[0]-=c[0];q[2]-=c[2];q};
  let a=convert(previous);let b=convert(desired);
  let bounds=if night{self.night_bounds}else{[-10.,10.,-10.,36.]};
  if b[0]<bounds[0]-2.||b[0]>bounds[1]+2.||b[2]<bounds[2]-2.||b[2]>bounds[3]+2.{return(desired,Vec::new());}
  let (mut q,normals)=if night{self.night_collision.resolve(a,b,eye)}else{self.over_collision.resolve(a,b,eye)};
  q[0]+=c[0];q[2]+=c[2];let position=if night{realm::world(q)}else{crate::terrain::underground::world(q)};
  (position,normals.into_iter().map(|n|if night{[n[0],-n[1],n[2]]}else{n}).collect())
 }
 pub(crate) fn collision_vertices(&self,focus:V)->Vec<V>{self.collision_vertices_radius(focus,24.)}
 pub(crate) fn collision_vertices_radius(&self,focus:V,radius:f64)->Vec<V>{
  let c=realm::shaft();let mut q=realm::local(focus);q[0]-=c[0];q[2]-=c[2];
  let night=realm::active(focus);let park=if night{&self.night_collision}else{&self.over_collision};
  park.collision_vertices_radius(q,[0.;3],radius).into_iter().map(|mut p|{p[0]+=c[0];p[2]+=c[2];if night{realm::world(p)}else{crate::terrain::underground::world(p)}}).collect()
 }
 /// Subtract the world origin in f64 before packing graphics vertices.
 pub(crate) fn geometry(&self,view:&Value)->Result<(Vec<[f32;6]>,Vec<[f32;4]>,Value),String>{
  let eye=crate::audio::vector(&view["position"])?;
  self.geometry_in_chart(view,eye,realm::active(eye),realm::shaft())
 }
 fn geometry_in_chart(&self,view:&Value,eye:V,night:bool,c:V)->Result<(Vec<[f32;6]>,Vec<[f32;4]>,Value),String>{
  let origin=[c[0],if night{-RADIUS}else{RADIUS},c[2]];
  let local_eye=sub(eye,origin);
  let mut extra=Vec::new();
  let q=realm::local(eye);
  let local=[q[0]-c[0],q[1],q[2]-c[2]];
  let in_interior=self.interior_bounds.iter().any(|b|(0..3).all(|i|local[i]>=b[0][i]&&local[i]<=b[1][i]));
  if q[1]< -85. && realm::shaft_radius(q)>8. && !in_interior {
   let x=(eye[0]/8.).round()*8.-c[0];let z=(eye[2]/8.).round()*8.-c[2];
   extra.extend(self.portal.iter().map(|v|{let mut v=*v;v[0]+=x as f32;v[2]+=z as f32;v}));
  }
  let rows=if night{&self.night}else{&self.over};
  let light=crate::base_system::layer_four::atmosphere::Lighting::from_view(view);
  let mut vertices=Vec::new();let mut surfaces=Vec::new();
  for (index,t) in rows.chunks_exact(3).chain(extra.chunks_exact(3)).enumerate(){
   let p:[V;3]=std::array::from_fn(|i|[t[i][0] as f64,if night{-(t[i][1] as f64)}else{t[i][1] as f64},t[i][2] as f64]);
   if crate::audio::length(sub(p[0],local_eye))>=200.{continue;}
   let normal=crate::audio::unit(crate::audio::cross(sub(p[1],p[0]),sub(p[2],p[0])));
   let brightness=0.32+0.45*crate::audio::dot(normal,light.primary).abs()*light.daylight;
   for i in 0..3 {
    let baked=t[i][6].clamp(0.,1.);let gain=brightness as f32*(1.-baked)+baked;
    vertices.push([p[i][0] as f32,p[i][1] as f32,p[i][2] as f32,t[i][3]*gain,t[i][4]*gain,t[i][5]*gain]);
    let s=if night&&index*3+i<rows.len(){self.night_surfaces[index*3+i]}else{[0.;3]};
    let surface_gain=if s[2]>=300.{self.night_surface_gains[index*3+i]}else{gain};
    surfaces.push([s[0],s[1],surface_gain,s[2]]);
   }
  }
  let mut v=view.clone();v["position"]=json!(local_eye);v["two_sided"]=json!(true);v["far"]=json!(2000.);
  Ok((vertices,surfaces,v))
 }
}

fn surface_gains(data:&Value,count:usize)->Result<Vec<f32>,String>{
 if data["night_surface_gains"].is_null(){return Ok(vec![1.;count]);}
 let gains:Vec<f32>=serde_json::from_value(data["night_surface_gains"].clone()).map_err(|e|format!("Interior image gains: {e}"))?;
 if gains.len()!=count||gains.iter().any(|v|!v.is_finite()||!(0. ..=4.).contains(v)){return Err("Invalid interior image gain count or value".into());}
 Ok(gains)
}
/// Bounded, package-relative RGBA8 bank. No base product path or fallback is read.
fn load_material_atlas(root:&Path,data:&Value)->Result<Option<Vec<u8>>,String>{
 let Some(name)=data.get("material_atlas")else{return Ok(None)};
 let name=name.as_str().ok_or("Interior image atlas filename required")?;
 let path=Path::new(name);
 if name.is_empty()||name.len()>256||!name.ends_with(".rgba")||path.components().any(|c|match c{std::path::Component::Normal(s)=>s.to_str().is_none_or(|s|s.starts_with('.')||!s.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_ .".contains(&c))),_=>true}){return Err("Interior image atlas must be a package-relative RGBA filename".into());}
 let directory=root.join("Procedures/Assets/Nightworld").canonicalize().map_err(|e|format!("Interior image directory: {e}"))?;
 let path=directory.join(path).canonicalize().map_err(|e|format!("Interior image atlas: {e}"))?;
 if !path.starts_with(&directory){return Err("Interior image atlas escapes its asset directory".into());}
 if std::fs::metadata(&path).map_err(|e|e.to_string())?.len()!=crate::scene_assets::MOD_SURFACE_BYTES as u64{return Err("Interior image atlas byte budget".into());}
 let bytes=std::fs::read(&path).map_err(|e|format!("Interior image atlas: {e}"))?;
 if bytes.len()!=crate::scene_assets::MOD_SURFACE_BYTES{return Err("Interior image atlas must contain eight 512 by 512 RGBA8 images with all ten mip levels".into());}
 Ok(Some(bytes))
}

// The authored site lives in the sibling mod checkout. Tests pass its asset
// root just as TheatreSystem passes the selected package's root at runtime.
// Never populate the base game or consult a player's installed mods here.
#[cfg(test)]
pub(crate) fn test_assets() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root")
        .join("Prismals").join("Assets")
}

#[cfg(test)] mod tests {
 use super::*;
 fn site()->Site{Site::load(&test_assets()).unwrap()}
 #[test] fn nightworld_blender_platforms_support_landings_without_auto_climbing(){
  let site=site();let c=realm::shaft();let eye=1.84;
  let place=|x,y,z|realm::world([c[0]+x,y,c[2]+z]);
  // First platform top is -93.84. Fall onto its center and recover a real
  // support normal in the inverted world chart.
  let (p,n)=site.resolve(place(4.1,-93.84+eye+0.3,0.),place(4.1,-93.84+eye-0.15,0.),eye);
  assert!((realm::local(p)[1]-(-93.84+eye)).abs()<0.04,"{:?}",realm::local(p));
  assert!(n.iter().any(|v|v[1]< -0.9));
  // 0.72 m rise cannot be consumed by the 0.205 m step helper.
  let a=0.37f64;let (_,normals)=site.resolve(place(4.1,-93.84+eye,0.),place(4.1*a.cos(),-93.84+eye,4.1*a.sin()),eye);
  assert!(normals.iter().any(|n|n[1].abs()<0.8));
 }
 #[test] fn nightworld_secret_passage_and_arrival_have_geological_clearance(){
  let data:Value=serde_json::from_str(include_str!("../Terrain/Fixtures/caves.json")).unwrap();
  let f=crate::terrain::underground::Field::parse(&data).unwrap().unwrap();let c=realm::shaft();
  let origin=super::super::waterpark::theatre_origin();let off=super::super::waterpark::site_offset(origin);
  let top=origin[1]-RADIUS+off[1]-86.;
  for i in 0..=32 {let t=i as f64/32.;let p=crate::terrain::underground::world([c[0],top+(-94.45-top)*t+1.5,c[2]+33.*(1.-t)]);assert!(f.distance(p,crate::terrain::height(crate::audio::unit(p)))>0.3,"blocked tunnel {i}");}
  for y in [-94.,-60.,-25.,0.,30.] {let p=realm::world([c[0],y,c[2]]);assert!(f.distance(p,crate::terrain::height(crate::audio::unit(p)))>0.);}
 }
 #[test] fn nightworld_asset_projection_is_finite_and_relative_to_eye(){
  let s=site();let c=realm::shaft();let v=json!({"entity":1,"position":realm::world([c[0],-92.,c[2]]),"forward":[0.,0.,-1.],"up":[0.,-1.,0.],"right":[-1.,0.,0.],"yaw":0.,"pitch":0.,"aspect":1.6,"day_night":{"fraction":0.5}});
  let (vertices,surfaces,view)=s.geometry(&v).unwrap();assert_eq!(surfaces.len(),vertices.len());assert!(vertices.len()>1000);assert!(vertices.iter().flatten().all(|v|v.is_finite()));assert!(view["position"][1].as_f64().unwrap().abs()<100.);
 }
}

#[cfg(test)] mod nightworld_route_tests {
 use super::*;
 #[test] fn nightworld_parkour_route_reaches_above_the_tube_rim(){
  let root=test_assets();
  let data:Value=serde_json::from_slice(&std::fs::read(root.join("Procedures/Assets/Nightworld/site.json")).unwrap()).unwrap();
  let blocks:Vec<_>=data["boxes"].as_array().unwrap().iter().filter(|b|b["name"].as_str().is_some_and(|s|s.starts_with("Suspended parkour block"))).collect();
  assert_eq!(blocks.len(),222);
  let center=|b:&Value|->V{std::array::from_fn(|i|(b["min"][i].as_f64().unwrap()+b["max"][i].as_f64().unwrap())*0.5)};
  let controls:Value=serde_json::from_str(include_str!("../Procedures/player_controls.json")).unwrap();
  let jump=controls["jump_speed"].as_f64().unwrap();let gravity=controls["gravity"].as_f64().unwrap();
  for pair in blocks.windows(2){let a=center(pair[0]);let b=center(pair[1]);let rise=b[1]-a[1];assert!((0.70..0.74).contains(&rise));
   let (mut v,mut y,mut fall,mut flight)=(jump,0.,0_f64,0.);
   while v>0. || y>rise {
    if v < -0.25 {fall=(fall+1./60.).min(1.35);}
    v=(v-gravity*(1.+1.6*(fall/1.35).powi(2))/60.).max(-60.);
    y+=v/60.;flight+=1./60.;
   }
   assert!(flight>0.5);
   assert!((b[0]-a[0]).hypot(b[2]-a[2])<5.04*flight,"platform must be reachable at ordinary walking speed");
  }
  assert!(blocks.last().unwrap()["max"][1].as_f64().unwrap()>65.,"the final platforms must clear the solid tube rim");
 }
}

#[cfg(test)] mod surface_tests {
 use super::*;
 #[test] fn authored_uvs_and_neutral_gain_survive_distance_culling_and_projection(){
  let mut night=Vec::new();
  for x in [1000.,0.] {night.extend([[x-1.,-91.,-4.,0.1,0.8,0.1,1.],[x+1.,-91.,-4.,0.1,0.8,0.1,1.],[x,-89.,-4.,0.1,0.8,0.1,1.]]);}
  let site=Site{over:vec![],night,portal:vec![],night_surfaces:vec![[0.,0.,316.],[1.,0.,316.],[0.5,1.,316.],[0.,0.,317.],[2.,0.,317.],[1.,-1.,317.]],night_surface_gains:vec![0.2,0.2,0.2,0.75,0.75,0.75],over_collision:super::super::waterpark::Park::collision_mesh(vec![]),night_collision:super::super::waterpark::Park::collision_mesh(vec![]),night_bounds:[-1.,1.,-4.,-4.],interior_bounds:vec![]};
  let c=[0.;3];let view=json!({"position":realm::world([c[0],-90.,c[2]]),"forward":[0.,0.,-1.],"up":[0.,-1.,0.],"right":[-1.,0.,0.],"two_sided":true,"yaw":0.,"pitch":0.});
  let (vertices,surfaces,view)=site.geometry_in_chart(&view,crate::audio::vector(&view["position"]).unwrap(),true,c).unwrap();
  assert_eq!(vertices.len(),3);assert_eq!(surfaces,vec![[0.,0.,0.75,317.],[2.,0.,0.75,317.],[1.,-1.,0.75,317.]]);
  let triangles=crate::base_system::layer_four::object_surface::project(&vertices,&surfaces,&view);
  assert_eq!(triangles.len(),1);for k in 0..3{assert_eq!(&triangles[0][12+k*4..16+k*4],&surfaces[k]);}
 }
 #[test] fn image_gain_validation_rejects_bad_counts_and_range(){
  assert_eq!(surface_gains(&json!({}),3).unwrap(),vec![1.;3]);
  for gains in [json!([1.]),json!([-0.1,1.,1.]),json!([1.,4.1,1.]),json!([1.,null,1.])]{assert!(surface_gains(&json!({"night_surface_gains":gains}),3).is_err());}
 }
 #[test] fn image_bank_is_bounded_and_package_relative(){
  assert!(load_material_atlas(Path::new("/missing-nightworld-assets"),&json!({})).unwrap().is_none());
  let root=std::env::temp_dir().join(format!("mirror-nightworld-atlas-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
  let dir=root.join("Procedures/Assets/Nightworld/Images");std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(dir.join("surface.rgba"),vec![17u8;crate::scene_assets::MOD_SURFACE_BYTES]).unwrap();
  assert_eq!(load_material_atlas(&root,&json!({"material_atlas":"Images/surface.rgba"})).unwrap().unwrap().len(),crate::scene_assets::MOD_SURFACE_BYTES);
  for path in ["../Images/surface.rgba","/Images/surface.rgba","Images/surface.png"]{assert!(load_material_atlas(&root,&json!({"material_atlas":path})).is_err());}
  // Reject the retired pixel bank, missing mip levels and oversized payloads.
  for bytes in [4,8*24*24*4,8*512*512*4,crate::scene_assets::MOD_SURFACE_BYTES+4] {
   std::fs::write(dir.join("surface.rgba"),vec![0u8;bytes]).unwrap();
   assert!(load_material_atlas(&root,&json!({"material_atlas":"Images/surface.rgba"})).is_err());
  }
  std::fs::remove_dir_all(root).unwrap();
 }
}
