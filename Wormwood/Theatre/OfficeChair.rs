//! Independent rolling furniture on the bounded, level front-of-house deck.
use super::*;
#[derive(Clone)]
pub(crate) struct Chair { pub position:V, pub height:f64, pub vertices:Vec<[f32;7]>, wheel_angle:f64 }
impl Default for Chair {
 fn default()->Self {let mut c=Self{position:[0.,6.,-48.65],height:1.18,vertices:Vec::new(),wheel_angle:0.};c.rebuild();c}
}
impl Chair {
 pub fn adjust(&mut self,delta:f64){if delta.is_finite(){self.height=(self.height+delta.clamp(-10.,10.)*0.04).clamp(0.65,1.45);self.rebuild();}}
 pub fn targeted(&self,eye:V,direction:V,venue:&Venue)->bool {
  let b=Solid{center:add(self.position,[0.,self.height+0.25,0.]),size:[0.95,1.25,0.95],yaw:0.};
  b.interval(eye,direction,3.).is_some_and(|(d,_)|venue.trace_local(eye,direction,d).is_none())
 }
 /// Walking pushes the casters. Swept steps and the deck boundary prevent tunnelling/falling.
 pub fn push(&mut self,previous:V,desired:V,eye:f64,venue:&Venue)->V {
  if previous.iter().chain(&desired).any(|v|!v.is_finite()) {return previous;}
  let delta=sub(desired,previous);let steps=(length(delta)/0.08).ceil().clamp(1.,512.)as usize;
  let mut p=previous;let old=self.position;
  for _ in 0..steps {
   p=add(p,mul(delta,1./steps as f64));
   if p[1]-eye>self.position[1]+self.height+0.85 || p[1]<self.position[1]{continue;}
   let d=[p[0]-self.position[0],0.,p[2]-self.position[2]];let distance=length(d);
   if distance>=0.82 {continue;}
   let n=if distance>1e-8 {mul(d,1./distance)}else{[0.,0.,-1.]};
   let shift=mul(n,-(0.82-distance));let candidate=add(self.position,shift);
   self.try_move(candidate,venue);
   let d=sub(p,self.position);let horizontal=[d[0],0.,d[2]];let distance=length(horizontal);
   if distance<0.82 {let normal=if distance>1e-8{mul(horizontal,1./distance)}else{n};p[0]=self.position[0]+normal[0]*0.82;p[2]=self.position[2]+normal[2]*0.82;}
  }
  let travel=length(sub(self.position,old));if travel>0. {self.wheel_angle+=travel/0.09;self.rebuild();}p
 }
 /// Start on the deck under the chair and sweep a standing body toward
 /// the boarding side. A blocked side must not strand the player in a desk.
 pub fn standing_exit(&self, preferred:V, eye:f64, venue:&Venue)->Option<V> {
  let base=add(self.position,[0.,eye,0.]);
  let delta=sub(preferred,base);
  let direction=unit([delta[0],0.,delta[2]]);
  for side in [direction,[0.,0.,-1.],[1.,0.,0.],[-1.,0.,0.],[0.,0.,1.]] {
   let desired=add(base,mul(side,0.95));
   let (spot,_)=venue.resolve_body(base,desired,eye);
   let distance=(spot[0]-base[0]).hypot(spot[2]-base[2]);
   // Walking contact pushes the casters inside 0.82 m.
   if (0.83..=1.05).contains(&distance) && (spot[1]-base[1]).abs()<0.1 {
    return Some(spot);
   }
  }
  None
 }
 /// Seated propulsion uses the same swept footprint and deck limits as pushing.
 pub fn wheel(&mut self,direction:V,dt:f64,venue:&Venue) {
  if !dt.is_finite() || direction.iter().any(|v|!v.is_finite()){return;}
  let horizontal=[direction[0],0.,direction[2]];
  let distance=length(horizontal);
  if distance<1e-9{return;}
  let delta=mul(horizontal,dt.clamp(0.,0.05)*1.6/distance.max(1.));
  let old=self.position;let steps=(length(delta)/0.04).ceil().max(1.) as usize;
  for _ in 0..steps {self.try_move(add(self.position,mul(delta,1./steps as f64)),venue);}
  let travel=length(sub(self.position,old));
  if travel>0. {self.wheel_angle+=travel/0.09;self.rebuild();}
 }
 fn try_move(&mut self,candidate:V,venue:&Venue) {
  if candidate[0].abs()>6.25 || !(-54.1..=-44.8).contains(&candidate[2]){return;}
  let probe=add(self.position,[0.,self.height+0.7,0.]);
  let wanted=add(candidate,[0.,self.height+0.7,0.]);
  let clear=[[-0.23,0.,-0.23],[-0.23,0.,0.23],[0.23,0.,-0.23],[0.23,0.,0.23]].iter().all(|offset|{
   let wanted=add(wanted,*offset);let(resolved,_)=venue.resolve_body(add(probe,*offset),wanted,self.height+0.7);
   length(sub(resolved,wanted))<0.025
  });
  if clear{self.position=candidate;}
 }
 fn rebuild(&mut self){
  let model=authored_model();
  self.vertices.clear();self.vertices.reserve(model.vertices.len());
  for part in &model.parts {
   for v in &model.vertices[part.start..part.start+part.count] {
    let mut p=[v[0]as f64,v[1]as f64,v[2]as f64];
    match part.attachment {
     Attachment::Upper=>p[1]+=self.height-model.reference_height,
     Attachment::Lift=>p[1]=0.28+(p[1]-0.28)*(self.height-0.38)/(model.reference_height-0.38),
     Attachment::Wheel(i)=>{
      let (pivot,axis)=model.wheels[i];let q=sub(p,pivot);let(s,c)=self.wheel_angle.sin_cos();
      p=add(pivot,add(add(mul(q,c),mul(crate::audio::cross(axis,q),s)),mul(axis,dot(axis,q)*(1.-c))));
     },
     Attachment::Fixed=>{},
    }
    p=add(p,self.position);
    let surface=model.surfaces[self.vertices.len()];
    self.vertices.push([p[0]as f32,p[1]as f32,p[2]as f32,surface[0],surface[1],1.,surface[2]]);
   }
  }
 }

}

// The evaluated mesh and persistent image coordinates come from the editable Blender
// master. Runtime only transforms the upper assembly, lift and five wheel pairs.
#[derive(Clone,Copy)]
enum Attachment{Fixed,Upper,Lift,Wheel(usize)}
struct Part{start:usize,count:usize,attachment:Attachment}
struct AuthoredModel{surfaces:Vec<[f32;3]>,vertices:Vec<[f32;6]>,parts:Vec<Part>,wheels:Vec<(V,V)>,reference_height:f64}
fn authored_model()->&'static AuthoredModel {
 static MODEL:std::sync::OnceLock<AuthoredModel>=std::sync::OnceLock::new();
 MODEL.get_or_init(||{
  let data:Value=serde_json::from_str(include_str!("../Procedures/Assets/Theatre/office_chair.json")).expect("authored chair JSON");
  assert_eq!(data["schema_version"],1);
  let vertices:Vec<[f32;6]>=serde_json::from_value(data["vertices"].clone()).expect("authored chair vertices");
  assert!(!vertices.is_empty()&&vertices.len()<=48000&&vertices.len()%3==0);
  assert!(vertices.iter().flatten().all(|x|x.is_finite()));
  let surfaces:Vec<[f32;3]>=serde_json::from_value(data["object_surfaces"].clone()).expect("authored chair image coordinates");
  assert_eq!(surfaces.len(),vertices.len());
  assert!(surfaces.iter().all(|v|v.iter().all(|x|x.is_finite())&&crate::scene_assets::is_object_surface(v[2])));
  let wheels=data["wheels"].as_array().unwrap().iter().map(|w|(crate::audio::vector(&w["pivot"]).unwrap(),crate::audio::vector(&w["axis"]).unwrap())).collect::<Vec<_>>();
  assert_eq!(wheels.len(),5);
  let mut next=0;
  let parts=data["parts"].as_array().unwrap().iter().map(|p|{
   let start=p["start"].as_u64().unwrap() as usize;let count=p["count"].as_u64().unwrap() as usize;
   assert_eq!(start,next);assert!(count>0&&count%3==0);next+=count;
   let attachment=match p["attachment"].as_str().unwrap(){"fixed"=>Attachment::Fixed,"upper"=>Attachment::Upper,"lift"=>Attachment::Lift,name=>{
    let i=name.strip_prefix("wheel").unwrap().parse::<usize>().unwrap();assert!(i<5);Attachment::Wheel(i)
   }};
   Part{start,count,attachment}
  }).collect();
  assert_eq!(next,vertices.len());
  AuthoredModel{surfaces,vertices,parts,wheels,reference_height:data["reference_height"].as_f64().unwrap()}
 })
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]fn office_chair_authored_lift_preserves_caster_floor_and_upper_shape(){
  let mut c=Chair::default();let before=c.vertices.clone();let old=c.height;c.adjust(-10.);let model=authored_model();
  for part in &model.parts {for i in part.start..part.start+part.count {
   match part.attachment {Attachment::Fixed|Attachment::Wheel(_)=>assert_eq!(before[i],c.vertices[i]),Attachment::Upper=>{
    assert!(((c.vertices[i][1]-before[i][1])as f64-(c.height-old)).abs()<1e-5);
    assert_eq!(before[i][0],c.vertices[i][0]);assert_eq!(before[i][2],c.vertices[i][2]);
   },Attachment::Lift=>{}}
  }}
  assert!(c.vertices.iter().map(|v|v[1]).fold(f32::INFINITY,f32::min)>=c.position[1]as f32-1e-5);
 }
 #[test]fn office_chair_height_and_mesh_stay_bounded(){let mut c=Chair::default();let n=c.vertices.len();for _ in 0..100{c.adjust(10.);}assert_eq!(c.height,1.45);for _ in 0..100{c.adjust(-10.);}assert_eq!(c.height,0.65);assert_eq!(n,c.vertices.len());assert!(c.vertices.iter().all(|p|p.iter().all(|v|v.is_finite())));}
 #[test]fn rolling_chair_dismount_stays_near_the_current_seat(){
  let venue=load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let mut chair=Chair::default();
  for position in [chair.position,[6.25,6.,-51.],[-6.25,6.,-51.],[0.,6.,-54.1]] {
   chair.position=position;
   let exit=chair.standing_exit([0.,7.7,-52.],1.7,&venue).unwrap();
   assert!((0.83..=1.05).contains(&length(sub(exit,add(position,[0.,1.7,0.])))));
  }
 }
 #[test]fn seated_propulsion_moves_wheels_and_respects_platform(){
  let venue=load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
  let mut chair=Chair::default();chair.position=[0.,6.,-51.];chair.rebuild();
  let before=chair.position;chair.wheel([1.,0.,1.],0.05,&venue);
  assert!((length(sub(chair.position,before))-0.08).abs()<1e-9);
  assert!(chair.wheel_angle>0.);
  chair.position=[6.25,6.,-51.];let before=chair.position;
  chair.wheel([1.,0.,0.],0.05,&venue);assert_eq!(chair.position,before);
 }
 #[test]fn office_chair_rolls_and_stops_at_deck_edge(){let v=load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();let mut c=Chair::default();let before=c.position;let p=add(c.position,[0.,2.,-0.9]);c.push(p,add(p,[0.,0.,0.25]),2.,&v);assert!(c.position[2]>before[2]);c.position=[6.25,6.,-51.];c.rebuild();let p=add(c.position,[-0.9,2.,0.]);let q=c.push(p,add(p,[0.3,0.,0.]),2.,&v);assert_eq!(c.position[0],6.25);assert!(q[0]<=c.position[0]-0.819);}
}
