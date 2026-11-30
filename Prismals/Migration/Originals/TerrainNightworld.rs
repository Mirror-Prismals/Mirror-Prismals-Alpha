//! Reflected radial coordinate chart for Nightworld. X/Z survive the floor
//! crossing; radial up reverses. No Cardinal world IDs or voxel data are used.
use crate::audio::{V, unit};
pub(crate) const FLOOR:f64 = -96.;
pub(crate) const PORTAL:f64 = -94.6;
pub(crate) fn enabled()->bool{crate::modding::provides("nightworld")}
pub(crate) fn active(p:V)->bool {enabled() && p[1]<0.}
pub(crate) fn world(p:V)->V {let mut p=super::underground::world(p);p[1]= -p[1];p}
pub(crate) fn local(p:V)->V {super::underground::local(p)}
/// Asymmetric transverse ridges: 78% stoss, 22% slip face. The dominant
/// 34 m / 264 m profile has a 30.3 degree lee slope. Crosswind warping makes
/// long crests meander without an isotropic mountain-noise silhouette.
pub(crate) fn height(n:V)->f64 {
 let n=unit(n);let x=n[0]*super::RADIUS;let z=n[2]*super::RADIUS;
 let along=0.8*x+0.6*z;let across= -0.6*x+0.8*z;
 let ridge=|spacing:f64,amplitude:f64,warp:f64| {
  let t=((across+warp*(along/410.).sin()+warp*0.3*(along/137.).sin())/spacing).rem_euclid(1.);
  amplitude*if t<0.78 {t/0.78}else{(1.-t)/0.22}
 };
 12.+ridge(264.,34.,24.)+ridge(61.,3.2,7.)+0.035*(across*11.+0.3*(along/2.).sin()).sin()
}
/// The waterpark portal and the spiral shaft share one surveyed X/Z anchor.
pub(crate) fn shaft()->V {
 static CENTER:std::sync::OnceLock<V>=std::sync::OnceLock::new();
 *CENTER.get_or_init(|| {
  let origin=crate::theatre::waterpark::theatre_origin();
  let offset=crate::theatre::waterpark::site_offset(origin);
  [origin[0]+offset[0]+44.,FLOOR,origin[2]+offset[2]-108.]
 })
}
pub(crate) fn shaft_radius(p:V)->f64 {let c=shaft();(p[0]-c[0]).hypot(p[2]-c[2])}
/// Positive air. A continuous five-metre bottom gallery allows arrivals at
/// every X/Z; everywhere outside the authored shaft still has to be mined up.
pub(crate) fn distance(p:V,h:f64)->f64 {
 let q=local(p);let surface=q[1]-h;
 let gallery=(q[1]-FLOOR).min(-90.-q[1]);
 let shaft=(6.2-shaft_radius(q)).min(q[1]-FLOOR);
 surface.max(gallery).max(shaft).min(q[1]-FLOOR)
}
pub(crate) fn color(p:V)->[f32;3] {
 let q=local(p);let ripple=(q[0]*6.6+q[2]*8.8+0.5*(q[0]/1.7).sin()).sin();
 let grain=((q[0]*179.3+q[2]*237.1).sin()*43758.5453).fract().abs();
 let v=(ripple*0.025+(grain-0.5)*0.004) as f32;
 [0.72+v,0.53+v,0.30+v]
}
pub(crate) fn mesh(field:&super::underground::Field,center:V,edits:&[serde_json::Value])->Result<Vec<super::underground::Triangle>,String>{
 let q=local(center);let step=1.5;
 let origin=[(q[0]/3.).floor()*3.-21.,(q[1]/3.).floor()*3.-18.,(q[2]/3.).floor()*3.-21.];
 let surface=super::surface_net::extract(origin,[28,24,28],step,|p|{
  let w=world(p);let n=unit(w);field.distance(w,super::tool_cut::height(n,super::height(n),edits,true))
 })?;
 let mut out=Vec::with_capacity(surface.triangles.len());
 for t in surface.triangles {out.push(t.map(|i| {let p=world(surface.vertices[i as usize]);let c=color(p);[p[0],p[1],p[2],c[0] as f64,c[1] as f64,c[2] as f64]}));}
 if out.len()>16000{return Err("Nightworld cave mesh budget".into());}Ok(out)
}
#[cfg(test)] mod tests {
 use super::*;
 #[test] fn surveyed_portal_datum(){let o=crate::theatre::waterpark::theatre_origin();let k=crate::theatre::waterpark::site_offset(o);println!("NIGHTWORLD_DATUM {}",o[1]-super::super::RADIUS+k[1]);}
 #[test] fn reflected_chart_preserves_horizontal_coordinates_and_depth(){for p in [[44.,-94.,-343.],[-400.,-30.,500.]]{let w=world(p);assert!(active(w));let q=local(w);for i in 0..3{assert!((p[i]-q[i]).abs()<1e-7);}assert!(unit(w)[1]< -0.99);}}
 #[test] fn bottom_arrival_is_air_with_mineable_roof(){let p=world([900.,-93.,900.]);let h=height(unit(p));assert!(distance(p,h)>0.);assert!(distance(world([900.,-89.,900.]),h)<0.);assert!(distance(world([900.,-97.,900.]),h)<0.);}
 #[test] fn dunes_are_deterministic_and_have_asymmetric_slopes(){let point=|v|unit([0.,-super::super::RADIUS,v]);let a=height(point(20.));assert_eq!(a,height(point(20.)));assert!((12. ..55.).contains(&a));let mut rise=0f64;let mut fall=0f64;for z in 0..1000 {let slope=height(point(z as f64+0.1))-height(point(z as f64));rise=rise.max(slope);fall=fall.min(slope);}assert!(fall.abs()>rise*1.4);}
}
