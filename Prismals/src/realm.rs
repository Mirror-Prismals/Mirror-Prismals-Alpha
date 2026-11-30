//! Reflected radial coordinate chart for Nightworld. X/Z survive the floor
//! crossing; radial up reverses. No Cardinal world IDs or voxel data are used.
use crate::audio::{V, unit};
pub(crate) const FLOOR:f64 = -96.;
pub(crate) const PORTAL:f64 = -94.6;
pub(crate) fn enabled()->bool{true}
pub(crate) fn active(p:V)->bool {enabled() && p[1]<0.}
pub(crate) fn world(p:V)->V {let mut p=base_world(p);p[1]= -p[1];p}
pub(crate) fn local(p:V)->V {base_local(p)}
/// Asymmetric transverse ridges: 78% stoss, 22% slip face. The dominant
/// 34 m / 264 m profile has a 30.3 degree lee slope. Crosswind warping makes
/// long crests meander without an isotropic mountain-noise silhouette.
pub(crate) fn height(n:V)->f64 {
 let n=unit(n);let x=n[0]*crate::terrain::RADIUS;let z=n[2]*crate::terrain::RADIUS;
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

fn base_world(p:V)->V{[p[0],((crate::terrain::RADIUS+p[1]).powi(2)-p[0].powi(2)-p[2].powi(2)).max(0.).sqrt(),p[2]]}
fn base_local(p:V)->V{[p[0],crate::audio::length(p)-crate::terrain::RADIUS,p[2]]}
pub(crate) fn initialize(){let _=shaft();}
