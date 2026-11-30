//! Fixed Cardinal cone/range attenuation, evaluated once for authored stage vertices.
//! RGB/intensity are cheap control-side coefficients, never audio callback work.
use crate::audio::{sub,unit,dot,length};
use serde_json::{Value,json};
use std::sync::OnceLock;
pub(crate) const COUNT:usize=6;
pub(crate) type Levels=[[f64;4];COUNT]; // RGB and normalized intensity.
#[derive(Debug)]
pub(crate) struct Fixture {pub id:u64,pub label:String,pub kind:String,pub position:[f64;3],pub direction:[f64;3],pub color:[f64;3],pub intensity:f64,pub range:f64,pub inner:f64,pub outer:f64}
pub(crate) fn fixtures()->&'static [Fixture] {
 static DATA:OnceLock<Vec<Fixture>>=OnceLock::new();DATA.get_or_init(||{
  let v:Value=serde_json::from_str(include_str!("../Procedures/theatre_lighting.json")).expect("authored lighting JSON");
  v["fixtures"].as_array().unwrap().iter().map(|f|{
   let position=crate::audio::vector(&f["position"]).unwrap();
   Fixture{id:f["id"].as_u64().unwrap(),label:f["label"].as_str().unwrap().into(),kind:f["kind"].as_str().unwrap().into(),position,
    direction:unit(sub(crate::audio::vector(&f["target"]).unwrap(),position)),color:crate::audio::vector(&f["color"]).unwrap(),intensity:f["intensity"].as_f64().unwrap(),range:f["range"].as_f64().unwrap(),
    inner:f["inner_degrees"].as_f64().unwrap().to_radians().cos(),outer:f["outer_degrees"].as_f64().unwrap().to_radians().cos()}
  }).collect()
 })
}
pub(crate) fn defaults()->Levels {std::array::from_fn(|i|{let f=&fixtures()[i];[f.color[0],f.color[1],f.color[2],f.intensity]})}
pub(crate) fn levels(view:&Value)->Levels {
 if blackout(){return [[0.;4];COUNT];}
 serde_json::from_value::<Levels>(view["stage_lighting"].clone()).ok().filter(|v|v.iter().flatten().all(|n|n.is_finite()&&(0.0..=1.).contains(n))).unwrap_or_else(manual_defaults)
}
pub(crate) fn catalog()->&'static Value {
 static C:OnceLock<Value>=OnceLock::new();C.get_or_init(||json!({"devices":fixtures().iter().map(|f|json!({"id":f.id,"label":format!("LIGHT {} {}",f.id,f.label),"workspace":true,
 "parameters":[{"id":0,"label":"INTENSITY","writable":true},{"id":1,"label":"RED","writable":true},{"id":2,"label":"GREEN","writable":true},{"id":3,"label":"BLUE","writable":true},{"id":4,"label":"HUE","writable":true,"cyclic":true,"unit":"turns"}]})).collect::<Vec<_>>()}))
}
/// Native cyclic destination. Accept any finite number of turns; wrap inside
/// the color wheel rather than interpolate a normalized scalar across its seam.
/// Hue owns RGB at full saturation; the separate intensity control is preserved.
pub(crate) fn hue_rgb(turns:f64)->[f64;3] {
 if !turns.is_finite(){return [1.,0.,0.];}
 let h=turns.rem_euclid(1.)*6.;let x=1.-(h.rem_euclid(2.)-1.).abs();
 match h.floor() as u8 {0=>[1.,x,0.],1=>[x,1.,0.],2=>[0.,1.,x],3=>[0.,x,1.],4=>[x,0.,1.],_=>[1.,0.,x]}
}
/// Fixtures are aimed at the unobstructed stage deck/backing. Limit their
/// receiving volume explicitly; no fictitious light transmission through walls.
pub(crate) fn weights(p:[f64;3],n:[f64;3])->[f64;COUNT] {
 if p[0].abs()>34.||p[2]<19.8||p[2]>50.1||p[1]<3.||p[1]>17. {return [0.;COUNT];}
 std::array::from_fn(|i|{
  let f=&fixtures()[i];let d=sub(p,f.position);let distance=length(d);
  if distance<0.05||distance>=f.range{return 0.;}
  let ray=unit(d);let cos=dot(ray,f.direction);
  let edge=((cos-f.outer)/(f.inner-f.outer)).clamp(0.,1.);let cone=edge*edge*(3.-2.*edge);
  let fade=(1.-distance/f.range).max(0.);let diffuse=(-dot(n,ray)).abs();
  cone*fade*fade*diffuse*6./(1.+distance*distance/250.)
 })
}
pub(crate) fn shade(weights:[f64;COUNT],levels:&Levels)->[f64;3] {
 std::array::from_fn(|c|(0..COUNT).map(|i|weights[i]*levels[i][c]*levels[i][3]).sum())
}
#[cfg(test)]mod tests {
 use super::*;
 #[test]fn fixed_cones_are_bounded_and_leave_the_room_outside_the_stage_dark(){
  assert_eq!(fixtures().len(),COUNT);assert_eq!(weights([0.,0.,-40.],[0.,1.,0.]),[0.;COUNT]);
  let f=&fixtures()[0];let p=std::array::from_fn(|j|f.position[j]+f.direction[j]*15.);
  assert!(weights(p,[0.,1.,0.])[0]>0.);assert_eq!(shade(weights(p,[0.,1.,0.]),&[[0.;4];COUNT]),[0.;3]);
  assert_eq!(levels(&json!({"stage_lighting":[[999]]})),defaults());
 }
}

/// Add authored fixed fixtures and refine only the stage deck's top surface.
/// This is decorative optical geometry, not extra collision/acoustic facets.
pub(crate) fn install(root:&std::path::Path,vertices:&mut Vec<[f32;7]>)->Result<(),String> {
 let packet=super::read(root,"Procedures/Assets/Theatre/stage_lighting_mesh.json")?;
 if packet["schema_version"]!=1||packet["coordinate_system"]!="metres_x_right_y_up_z_front"{return Err("invalid lighting mesh schema".into());}
 let rows=packet["vertices"].as_array().filter(|a|!a.is_empty()&&a.len()%3==0&&a.len()<=78_000).ok_or("invalid lighting mesh budget")?;
 let mut mesh=Vec::with_capacity(rows.len());
 for row in rows {
  let v:[f32;7]=serde_json::from_value(row.clone()).map_err(|_|"invalid lighting vertex")?;
  if !v.iter().all(|v|v.is_finite())||v[0].abs()>35.||!(2.0..=18.).contains(&v[1])||!(15.0..=50.).contains(&v[2])||v[3..6].iter().any(|n|!(0.0..=1.).contains(n))||!(v[6]==0.||(201.0..=206.).contains(&v[6])&&v[6].fract()==0.){return Err("unbounded lighting mesh vertex".into());}
  mesh.push(v);
 }
 // Actual deck top consists of 64 separate boards. Preserve its exact extents,
 // gaps and colors, adding shared vertices every half metre along the boards.
 let mut retained=Vec::with_capacity(vertices.len()+24_000);
 let mut boards=std::collections::BTreeMap::<i32,([f32;3],[f32;3],[[f32;7];3])>::new();
 for tri in vertices.chunks_exact(3) {
  let deck=tri.iter().all(|v|(v[1]-3.036).abs()<0.001&&v[0].abs()<24.&&v[2]>20.&&v[2]<50.&&(v[6]==0.||v[6]==106.)&&v[6]==tri[0][6]);
  if !deck{retained.extend_from_slice(tri);continue;}
  let key=((tri.iter().map(|v|v[0]).sum::<f32>()/3.+24.)/0.75).floor() as i32;
  let entry=boards.entry(key).or_insert(([f32::INFINITY;3],[f32::NEG_INFINITY;3],[tri[0],tri[1],tri[2]]));
  for v in tri{for j in 0..3{entry.0[j]=entry.0[j].min(v[j]);entry.1[j]=entry.1[j].max(v[j]);}}
 }
 if boards.len()!=64{return Err(format!("stage lighting expects 64 authored stage boards, found {}",boards.len()));}
 for (_,(a,b,source)) in boards {
  // The authored walnut top stores affine UV/height coordinates in columns
  // 3..5. Interpolate those payloads from its original triangle, retaining its
  // material tag, rather than interpreting texture coordinates as RGB.
  let dx1=source[1][0]-source[0][0];let dz1=source[1][2]-source[0][2];
  let dx2=source[2][0]-source[0][0];let dz2=source[2][2]-source[0][2];
  let determinant=dx1*dz2-dx2*dz1;
  if determinant.abs()<1e-8{return Err("degenerate authored stage board".into());}
  let steps=((b[2]-a[2])/0.5).ceil() as usize;
  for step in 0..steps {
   let z0=a[2]+(b[2]-a[2])*step as f32/steps as f32;let z1=a[2]+(b[2]-a[2])*(step+1) as f32/steps as f32;
   for p in [[a[0],a[1],z0],[a[0],a[1],z1],[b[0],a[1],z1],[a[0],a[1],z0],[b[0],a[1],z1],[b[0],a[1],z0]] {
    let x=p[0]-source[0][0];let z=p[2]-source[0][2];
    let u=(x*dz2-z*dx2)/determinant;let v=(dx1*z-dz1*x)/determinant;
    let payload:[f32;3]=std::array::from_fn(|k|source[0][k+3]+u*(source[1][k+3]-source[0][k+3])+v*(source[2][k+3]-source[0][k+3]));
    retained.push([p[0],p[1],p[2],payload[0],payload[1],payload[2],source[0][6]]);
   }
  }
 }
 retained.extend(mesh);
 // Recessed warm-white ceiling panels at the actual house-light positions.
 for (positions,tag) in [(&HOUSE_LAMPS[..],207.),(&WORK_LAMPS[..],208.)] {
 for &[x,y,z] in positions {
  for [dx,dz] in [[-0.65,-0.45],[0.65,-0.45],[0.65,0.45],[-0.65,-0.45],[0.65,0.45],[-0.65,0.45]] {
   retained.push([(x+dx) as f32,(y-0.05) as f32,(z+dz) as f32,1.,0.86,0.68,tag]);
  }
 }
 }
 *vertices=retained;Ok(())
}

#[cfg(test)]
mod textured_stage_tests {
    use super::*;
    #[test]
    fn stage_subdivision_retains_authored_walnut_uvs_and_material() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let packet=super::super::read(root,"Procedures/Assets/Theatre/venue_mesh.json").unwrap();
        let mut vertices:Vec<[f32;7]>=packet["meshes"]["architecture"]["vertices"].as_array().unwrap().iter().map(|row| {
            let values=row.as_array().unwrap();
            std::array::from_fn(|i|values.get(i).and_then(Value::as_f64).unwrap_or(0.) as f32)
        }).collect();
        let is_top=|p:&&[f32;7]| (p[1]-3.036).abs()<0.001 && p[0].abs()<24. && p[2]>20. && p[2]<50. && p[6]==106.;
        let original=vertices.iter().filter(is_top).count();
        install(root,&mut vertices).unwrap();
        let tops:Vec<_>=vertices.iter().filter(is_top).collect();
        assert!(tops.len()>original*10,"subdivision adds real stage sampling positions");
        for p in tops {
            assert!((p[3]-p[0]*0.5).abs()<1e-4,"walnut U must retain authored metre scaling: {p:?}");
            assert!((p[4]+p[2]/0.65).abs()<1e-4,"walnut V must retain authored metre scaling: {p:?}");
            assert!((p[5]-p[1]).abs()<1e-5,"walnut height coordinate changed: {p:?}");
        }
    }
}

/// Shared control-side settings. Automation reads these as its fallback only.
fn controls()->&'static std::sync::RwLock<(f64,Levels,f64,bool)> {
 static STATE:OnceLock<std::sync::RwLock<(f64,Levels,f64,bool)>>=OnceLock::new();
 STATE.get_or_init(||std::sync::RwLock::new((0.75,defaults(),0.,false)))
}
pub(crate) fn manual_defaults()->Levels {controls().read().unwrap().1}
pub(crate) fn house_level()->f64 {controls().read().unwrap().0}
pub(crate) fn settings()->Value {json!({"house":house_level(),"stage":manual_defaults(),"work":work_level(),"blackout":controls().read().unwrap().3})}
pub(crate) fn restore_settings(value:&Value)->Result<(),String> {
 let house=value["house"].as_f64().filter(|v|v.is_finite()&&(0.0..=1.).contains(v)).ok_or("invalid house level")?;
 let stage:Levels=serde_json::from_value(value["stage"].clone()).map_err(|_|"invalid stage defaults")?;
 if stage.iter().flatten().any(|v|!v.is_finite()||!(0.0..=1.).contains(v)){return Err("invalid stage level".into());}
 let work=value["work"].as_f64().unwrap_or(0.);
 if !work.is_finite()||!(0.0..=1.).contains(&work){return Err("invalid work level".into());}
 *controls().write().unwrap()=(house,stage,work,value["blackout"].as_bool().unwrap_or(false));Ok(())
}
pub(crate) fn set_control(fixture:usize,channel:usize,value:f64) {
 if !value.is_finite(){return;}
 let mut state=controls().write().unwrap();
 if fixture==COUNT {state.0=value.clamp(0.,1.);state.3=false;}
 else if fixture<COUNT&&channel<4 {state.1[fixture][channel]=value.clamp(0.,1.);}
}
pub(crate) const HOUSE_LAMPS:[[f64;3];8]=[
 [-23.,15.,-38.],[23.,15.,-38.],[-23.,15.,-16.],[23.,15.,-16.],
 [-23.,15.,6.],[23.,15.,6.],[-23.,15.,18.],[23.,15.,18.]];

pub(crate) fn work_level()->f64 {controls().read().unwrap().2}
pub(crate) fn blackout()->bool {controls().read().unwrap().3}
pub(crate) fn preset(index:usize) {
 let mut s=controls().write().unwrap();s.3=false;
 match index {0=>{s.0=1.;s.2=1.;},1=>{s.0=0.;s.2=0.;s.3=true;},2=>s.0=1.,3=>s.0=0.5,4=>s.0=0.1,5=>s.0=0.,6=>s.2=1.-s.2,_=>{}}
}
pub(crate) const WORK_LAMPS:[[f64;3];4]=[[-16.,16.,27.],[16.,16.,27.],[-16.,16.,42.],[16.,16.,42.]];

#[cfg(test)] mod control_tests {
 use super::*;
 #[test] fn preset_payload_validates_work_and_blackout_without_mutation() {
  let saved=settings();let mut invalid=saved.clone();invalid["work"]=json!(-1.);
  assert!(restore_settings(&invalid).is_err());assert_eq!(settings(),saved);
 }
}

#[cfg(test)] mod hue_tests {
 use super::*;
 fn near(a:[f64;3],b:[f64;3]) {for i in 0..3{assert!((a[i]-b[i]).abs()<1e-10);}}
 #[test] fn native_hue_accepts_negative_and_multiple_turns_without_boundary_jump(){
  near(hue_rgb(-0.25),hue_rgb(5.75));near(hue_rgb(0.),hue_rgb(10.));
  let a=hue_rgb(1.-1e-8);let b=hue_rgb(1.+1e-8);
  assert!(a.iter().zip(b).all(|(a,b)|(a-b).abs()<1e-6));
  assert_eq!(hue_rgb(0.),[1.,0.,0.]);assert_eq!(hue_rgb(0.5),[0.,1.,1.]);
 }
}
