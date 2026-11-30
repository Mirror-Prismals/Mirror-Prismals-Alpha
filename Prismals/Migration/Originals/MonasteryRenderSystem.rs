//! Bounded incense geometry and depth-tested, translucent smoke billboards.
use crate::{audio::*,host::Host,base_system::layer_five::monastery_system::{State,STICK_LENGTH}};
use serde_json::{json,Value};
fn box_mesh(out:&mut Vec<[f32;6]>,p:V,s:V,c:[f32;3]) {
 let v:[V;8]=std::array::from_fn(|i|std::array::from_fn(|k|p[k]+if i&(1<<k)==0{-s[k]/2.}else{s[k]/2.}));
 for f in [[0,4,6,2],[1,3,7,5],[0,1,5,4],[2,6,7,3],[0,2,3,1],[4,5,7,6]] {for t in [[0,1,2],[0,2,3]] {for i in t {let q=v[f[i]];out.push([q[0]as f32,q[1]as f32,q[2]as f32,c[0],c[1],c[2]]);}}}
}
pub(crate) fn geometry(state:&State,base:V,lighter:V,view:&Value,now:f64)->Result<Vec<[f32;24]>,String> {
 // Subtract the planetary camera in f64 before packing small props into f32.
 // A 3 mm incense stick is below f32 precision at the planet's world-space Y.
 let world_eye=vector(&view["position"])?;let base=sub(base,world_eye);let lighter=sub(lighter,world_eye);
 let mut local_view=view.clone();local_view["position"]=json!([0.,0.,0.]);
 let mut vertices=Vec::new();let remain=STICK_LENGTH*state.remaining(now);let tip=state.tip(base,now);
 if remain>0. {box_mesh(&mut vertices,add(base,[0.,remain/2.,0.]),[0.0028,remain,0.0028],[0.35,0.22,0.10]);}
 if remain<STICK_LENGTH {let r=(1.-state.remaining(now)).sqrt();box_mesh(&mut vertices,add(base,[0.03,0.002,0.]),[0.045*r,0.004,0.025*r],[0.57,0.56,0.51]);}
 let eye=[0.;3];let forward=unit(vector(&view["forward"])?);
 let right=unit(cross(forward,[0.,1.,0.]));let up=unit(cross(right,forward));
 let lp=if state.lighter {if state.ignition.is_some(){add(tip,[0.025,-0.025,0.])}else{add(eye,add(mul(forward,0.4),add(mul(right,0.17),mul(up,-0.16))))}}else{lighter};
 box_mesh(&mut vertices,lp,[0.024,0.055,0.014],[0.26,0.39,0.32]);box_mesh(&mut vertices,add(lp,[0.,0.03,0.]),[0.025,0.012,0.016],[0.65,0.67,0.66]);
 if state.ignition.is_some(){let flicker=1.+0.12*(now*37.).sin();box_mesh(&mut vertices,add(lp,[0.,0.048,0.]),[0.009,0.027*flicker,0.009],[1.,0.61,0.13]);}
 if state.lit.is_some(){box_mesh(&mut vertices,tip,[0.004,0.004,0.004],[1.,0.22+0.07*(now*3.).sin()as f32,0.035]);}
 let mut out=super::appearance_system::projection::project(&vertices,&local_view);
 // Every puff is reconstructed analytically: fixed memory, no per-frame accumulation.
 // Material 121 blends soft coverage; sort far-to-near to retain actual scene depth.
 let mut puffs=Vec::new();
 if let Some(start)=state.lit.or(state.smoke_end.map(|e|e-5.-crate::base_system::layer_five::monastery_system::BURN_SECONDS)) {
  for i in 0..24 {let born=start+i as f64*0.21+((now-start-i as f64*0.21)/5.04).floor().max(0.)*5.04;
   let age=now-born;if !(0. ..5.04).contains(&age)||state.smoke_end.is_some_and(|end|born>end-5.){continue;}
   let h=0.12*age;let p=add(tip,[0.015*(age*3.+born).sin()+0.025*age,h,0.02*(age*2.+born).cos()]);
   let r=0.009+age*0.013;let alpha=0.28*(1.-age/5.04);let mut rows=Vec::new();
   for (x,y) in [(-1.,-1.),(1.,-1.),(1.,1.),(-1.,-1.),(1.,1.),(-1.,1.)] {let q=add(p,add(mul(right,r*x),mul(up,r*y)));rows.push([q[0]as f32,q[1]as f32,q[2]as f32,x as f32,y as f32,alpha as f32]);}
   let mut smoke=super::appearance_system::projection::project(&rows,&local_view);for t in &mut smoke {for k in [15,19,23]{t[k]=121.;}}puffs.push((length(sub(p,eye)),smoke));
  }
 }
 puffs.sort_by(|a,b|b.0.total_cmp(&a.0));for (_,puff) in puffs {out.extend(puff);}
 Ok(out)
}
pub(crate) fn frame(host:&Host,view:&Value)->Result<Vec<[f32;24]>,String>{
 let Some(site)=host.theatre.venue.as_ref().and_then(|v|v.monastery)else{return Ok(Vec::new());};
 let base=host.theatre.world(site.incense());if length(sub(vector(&view["position"])?,base))>100.||crate::terrain::nightworld::active(vector(&view["position"])?){return Ok(Vec::new());}
 geometry(&host.monastery,base,host.theatre.world(site.lighter()),view,host.monastery.now())
}
pub(crate) fn dispatch(host:&mut Host,hook:&str,input:&Value)->Result<Value,String>{if hook=="Frame"{Ok(json!({"triangles":frame(host,input)?}))}else{Err("unknown monastery render hook".into())}}
#[cfg(test)]mod tests {
 use super::*;
 #[test]fn monastery_small_props_preserve_precision_at_planet_scale(){
  let state=State::default();
  let view=|y|json!({"position":[0.,y,0.],"forward":[0.,0.,-1.],"right":[1.,0.,0.],"up":[0.,1.,0.],"yaw":0.,"pitch":0.,"aspect":1.5,"two_sided":true});
  let local=geometry(&state,[0.,-0.1,-0.5],[0.24,-0.1,-0.5],&view(0.),0.).unwrap();
  let world=geometry(&state,[0.,6_371_000.-0.1,-0.5],[0.24,6_371_000.-0.1,-0.5],&view(6_371_000.),0.).unwrap();
  assert_eq!(local.len(),world.len());assert!(local.len()>=24);
  for (a,b) in local.iter().flatten().zip(world.iter().flatten()){assert!((a-b).abs()<0.00001,"planetary precision changed small prop: {a} != {b}");}
 }
 #[test]fn monastery_smoke_is_bounded_and_stops(){
  let mut state=State::default();state.lit=Some(0.);
  let v=json!({"position":[0.,0.,1.],"forward":[0.,0.,-1.],"right":[1.,0.,0.],"up":[0.,1.,0.],"yaw":0.,"pitch":0.,"aspect":1.5,"two_sided":true});
  let count=|s:&State,t|geometry(s,[0.;3],[0.24,0.,0.],&v,t).unwrap().iter().filter(|r|r[15]==121.).count();
  assert!(count(&state,10.)>0);assert!(count(&state,1000.)<=48);
  state.lit=None;state.spent=true;state.smoke_end=Some(1805.);assert!(count(&state,1801.)>0);assert_eq!(count(&state,1806.),0);
 }
}
