//! Image UV/tag payload shared by lightweight authored props.
use serde_json::Value;
pub(crate) type Surface=[f32;3]; // u, v, tag (zero retains RGB)
pub(crate) fn parse(value:&Value,count:usize)->Result<Vec<Surface>,String>{
 if value.is_null(){return Ok(vec![[0.;3];count]);}
 let rows:Vec<Surface>=serde_json::from_value(value.clone()).map_err(|e|format!("object surface UVs: {e}"))?;
 validate(&rows,count)?;
 Ok(rows)
}
pub(crate) fn validate(rows:&[Surface],count:usize)->Result<(),String>{
 if rows.len()!=count || rows.iter().any(|v|v.iter().any(|x|!x.is_finite()) || !(v[2]==0. || (300.0..324.0).contains(&v[2]))) {return Err("invalid object surface count, UV or image tag".into());}
 for t in rows.chunks_exact(3){if t.iter().any(|v|v[2]!=t[0][2]){return Err("object image tag must be constant on a triangle".into());}}
 Ok(())
}
pub(crate) fn project(vertices:&[[f32;6]],surfaces:&[[f32;4]],view:&Value)->Vec<[f32;24]>{
 debug_assert_eq!(vertices.len(),surfaces.len());
 let projector=super::appearance_system::projection::Projector::new(view);
 vertices.chunks_exact(3).zip(surfaces.chunks_exact(3)).filter_map(|(tri,s)|{
  let mut face=projector.triangle(tri)?;
  if (300.0..324.0).contains(&s[0][3]){for k in 0..3{face[12+k*4..16+k*4].copy_from_slice(&s[k]);}}
  Some(face)
 }).collect()
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn uv_payload_is_sampled_without_reinterpreting_positions(){
  let v=[[-1.,-1.,-4.,0.8,0.4,0.2],[1.,-1.,-4.,0.8,0.4,0.2],[0.,1.,-4.,0.8,0.4,0.2]];
  let uv=[[0.,0.,0.5,301.],[1.,0.,0.5,301.],[0.5,1.,0.5,301.]];
  let view=serde_json::json!({"position":[0,0,0],"yaw":0.,"pitch":0.,"two_sided":true});
  let original=super::super::appearance_system::projection::project(&v,&view);let mapped=project(&v,&uv,&view);
  assert_eq!(original[0][..12],mapped[0][..12]);assert_eq!(mapped[0][12..16],uv[0]);
 }
 #[test]fn malformed_uv_payload_is_rejected(){
  assert!(parse(&serde_json::json!([[0,0,999]]),1).is_err());
  assert!(parse(&serde_json::json!([[0,0,301],[1,0,302],[0,1,301]]),3).is_err());
 }
}

/// Rest-space UVs remain attached to the skinned body as animation moves it.
pub(crate) fn animal_surfaces(vertices:&[[f32;6]],cardinal:bool)->Vec<Surface>{
 let mut result=Vec::with_capacity(vertices.len());
 let period=if cardinal{0.035}else{0.18};
 for tri in vertices.chunks_exact(3){
  let rgb=[tri[0][3],tri[0][4],tri[0][5]];
  let textured=if cardinal{rgb[0]>0.2&&rgb[1]<0.08&&rgb[0]>rgb[1]*3.0}else{rgb[0]>0.1};
  let slot=if !cardinal&&rgb[0]>0.65&&rgb[1]>0.5 {13}else{14};
  let tint=rgb.map(|v|(v.clamp(0.,1.)*31.).round()as u32);
  let packed=(tint[0]<<10)|(tint[1]<<5)|tint[2];
  let tag=if textured&&slot==13{313.}else if textured&&packed>0{314.+packed as f32/32768.}else{0.};
  let a=[tri[1][0]-tri[0][0],tri[1][1]-tri[0][1],tri[1][2]-tri[0][2]];
  let b=[tri[2][0]-tri[0][0],tri[2][1]-tri[0][1],tri[2][2]-tri[0][2]];
  let n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
  let axis=(0..3).max_by(|a,b|n[*a].abs().total_cmp(&n[*b].abs())).unwrap();
  let u=(axis+1)%3;let v=(axis+2)%3;
  result.extend(tri.iter().map(|p|[p[u]/period,p[v]/period,tag]));
 }
 result
}

#[cfg(test)]mod image_contract_tests{
 use super::*;
 #[test]fn entity_retains_uv_cache_separate_from_rgb_geometry(){
  let spec=serde_json::json!({"kind":"visual","shader":"material_surface","vertices":[[-1,0,0,0.8,0.4,0.2],[1,0,0,0.8,0.4,0.2],[0,1,0,0.8,0.4,0.2]],"procedural":{"object_surfaces":[[0,0,301],[1,0,301],[0.5,1,301]]}});
  let e=crate::base_entity::Entity::from_spec(1,&spec).unwrap();
  assert_eq!(e.object_surfaces.as_ref().unwrap().len(),3);
  let actual:Vec<[f32;6]>=serde_json::from_value(e.data()["vertices"].clone()).unwrap();
  let expected:Vec<[f32;6]>=serde_json::from_value(spec["vertices"].clone()).unwrap();assert_eq!(actual,expected);
  assert_eq!(e.data()["procedural"],spec["procedural"]);
 }
 #[test]fn animal_uvs_keep_each_faces_pigment_tag_constant(){
  let v=[[0.,0.,0.,0.6,0.02,0.03],[1.,0.,0.,0.6,0.02,0.03],[0.,1.,0.,0.6,0.02,0.03]];
  let s=animal_surfaces(&v,true);assert_eq!(s.len(),3);assert!((314.0..315.0).contains(&s[0][2]));assert_eq!(s[0][2],s[1][2]);assert_eq!(s[1][2],s[2][2]);
 }
}
