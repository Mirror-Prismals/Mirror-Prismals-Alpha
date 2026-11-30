//! Small, metric Zen compound beside the western residential lane.
use super::*;
#[derive(Clone,Copy,Debug)]
pub(crate) struct Site { pub center:V, pub road:V }
impl Site {
 pub fn incense(&self)->V {add(self.center,[-10.,0.94,-8.])}
 pub fn lighter(&self)->V {add(self.incense(),[0.24,0.,0.])}
}
impl Venue {
 pub(crate) fn add_monastery(&mut self,origin:V)->Result<(),String> {
  let mut c=[130.,0.,-470.];
  let ground=|x:f64,z:f64|{let n=unit(add(origin,[x,0.,z]));n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]};
  let road=self.vertices.chunks_exact(3).filter(|t|(t[0][3]-0.105).abs()<0.001&&(t[0][4]-0.12).abs()<0.001)
   .map(|t|std::array::from_fn(|i|(t[0][i]as f64+t[1][i]as f64+t[2][i]as f64)/3.))
   .filter(|p:&V|p[0]>190.&&p[0]<215.&&p[2]>-480.&&p[2]< -440.)
   .min_by(|a,b|((a[0]-c[0]).hypot(a[2]-c[2]-24.)).total_cmp(&((b[0]-c[0]).hypot(b[2]-c[2]-24.))))
   .ok_or("monastery requires western town lane")?;
  let mut low=f64::INFINITY;let mut high=road[1];
  for x in 0..=12 {for z in 0..=12 {let h=ground(c[0]-30.+x as f64*5.,c[2]-24.+z as f64*4.);low=low.min(h);high=high.max(h+0.3);}}
  c[1]=high;
  let stone=[0.46,0.47,0.42];let timber=[0.27,0.16,0.09];let plaster=[0.82,0.79,0.66];let roof=[0.18,0.23,0.22];
  self.box_mesh([c[0],(low-1.+high-0.06)/2.,c[2]],[60.,high-low+0.94,48.],stone,0.,true);
  // Enclosure with a generous open gate; no invisible solid across the entrance.
  for x in [-29.7,29.7] {self.box_mesh(add(c,[x,0.65,0.]),[0.45,1.3,48.],plaster,0.,true);}
  self.box_mesh(add(c,[0.,0.65,-23.7]),[59.,1.3,0.45],plaster,0.,true);
  for x in [-17.,17.] {self.box_mesh(add(c,[x,0.65,23.7]),[25.,1.3,0.45],plaster,0.,true);}
  // Hall floor is flush with the garden paths, with open shoji bays on its front.
  self.box_mesh(add(c,[-10.,-0.04,-8.]),[26.,0.08,22.],timber,0.,true);
  for x in [-23.,3.] {self.box_mesh(add(c,[x,2.1,-8.]),[0.22,4.2,22.],plaster,0.,true);}
  self.box_mesh(add(c,[-10.,2.1,-19.]),[26.,4.2,0.22],plaster,0.,true);
  for x in [-23.,-17.,-3.,3.] {self.box_mesh(add(c,[x,2.1,3.]),[0.25,4.2,0.25],timber,0.,true);}
  for x in [-20.,0.] {
   self.box_mesh(add(c,[x,2.,3.]),[5.8,3.9,0.10],plaster,0.,true);
   for z in [0.,1.,2.,3.] {self.box_mesh(add(c,[x,0.45+z,3.07]),[5.8,0.035,0.035],timber,0.,false);}
  }
  // Two pitched planes, generous eaves and a ridge beam.
  for side in [-1.,1.] {
   let p=[add(c,[-25.,4.3,-8.+side*13.]),add(c,[5.,4.3,-8.+side*13.]),add(c,[5.,6.5,-8.]),add(c,[-25.,6.5,-8.])];
   self.triangle([p[0],p[1],p[2]],roof,true);self.triangle([p[0],p[2],p[3]],roof,true);
   self.box_mesh(add(c,[-10.,4.27,-8.+side*13.]),[30.,0.16,0.2],timber,0.,false);
  }
  self.box_mesh(add(c,[-10.,6.5,-8.]),[30.,0.18,0.22],roof,0.,false);
  for x in [-23.,3.] {self.triangle([add(c,[x,4.2,-19.]),add(c,[x,4.2,3.]),add(c,[x,6.5,-8.])],plaster,true);}
  self.box_mesh(add(c,[-10.,-0.025,6.]),[29.,0.05,6.],timber,0.,true);
  // Altar, separate bench, meditation cushions and the ceramic incense tray.
  self.box_mesh(add(c,[-10.,0.43,-8.]),[3.,0.86,0.9],timber,0.,true);
  self.box_mesh(add(c,[-10.,0.9,-8.]),[0.65,0.08,0.30],[0.3,0.39,0.36],0.,false);
  for x in [-19.,-13.,-7.,-1.] {self.box_mesh(add(c,[x,0.09,-2.]),[0.8,0.18,0.8],[0.22,0.23,0.25],0.,false);}
  self.box_mesh(add(c,[-20.,0.4,7.]),[4.,0.8,0.7],timber,0.,true);
  // Dry landscape garden: raked gravel, grouped stones and clipped moss islands.
  self.box_mesh(add(c,[17.,0.015,-4.]),[20.,0.03,29.],[0.71,0.70,0.61],0.,false);
  for i in 0..30 {let x=7.4+i as f64*0.64;let p=[add(c,[x-0.011,0.042,-18.]),add(c,[x+0.011,0.042,-18.]),add(c,[x+0.011,0.042,10.]),add(c,[x-0.011,0.042,10.])];self.triangle([p[0],p[1],p[2]],[0.56,0.55,0.48],false);self.triangle([p[0],p[2],p[3]],[0.56,0.55,0.48],false);}
  for (x,z,s) in [(13.,-12.,1.4),(16.,-10.,0.9),(22.,2.,1.2)] {
   self.box_mesh(add(c,[x,0.07,z]),[s*3.3,0.1,s*2.8],[0.27,0.38,0.18],15.,false);
   let point=|row:usize,col:usize| {let t=std::f64::consts::PI*row as f64/4.;let a=std::f64::consts::TAU*col as f64/8.;let rough=1.+0.08*(a*3.+row as f64).sin();add(c,[x+s*0.75*t.sin()*a.cos()*rough,s*0.45*(1.+t.cos()),z+s*0.6*t.sin()*a.sin()*rough])};
   for row in 0..4 {for col in 0..8 {let p=[point(row,col),point(row,col+1),point(row+1,col+1),point(row+1,col)];if row>0 {self.triangle([p[0],p[1],p[2]],stone,false);}if row<3 {self.triangle([p[0],p[2],p[3]],stone,false);}}}
   self.solids.push(Solid{center:add(c,[x,s*0.45,z]),size:[s*1.35,s*0.9,s],yaw:0.});
  }
  // Gate and stone lanterns frame an unobstructed central walking path.
  for x in [-4.,4.] {self.box_mesh(add(c,[x,1.65,23.5]),[0.28,3.3,0.28],timber,0.,true);}
  self.box_mesh(add(c,[0.,3.4,23.5]),[10.,0.32,1.6],roof,0.,false);
  for (x,z) in [(-25.,18.),(25.,18.),(25.,-20.)] {
   self.box_mesh(add(c,[x,0.55,z]),[0.25,1.1,0.25],stone,0.,true);
   self.box_mesh(add(c,[x,1.25,z]),[0.6,0.35,0.6],[0.64,0.59,0.43],0.,false);
   self.box_mesh(add(c,[x,1.5,z]),[0.9,0.14,0.9],stone,0.,false);
  }
  for z in [12.,16.,20.] {self.box_mesh(add(c,[0.,0.025,z]),[3.,0.05,2.8],stone,0.,true);}
  // Terrain-supported connection to the existing lane, with bounded grades.
  let entry=add(c,[0.,0.02,24.]);let mut path=Vec::new();
  for i in 0..=32 {let t=i as f64/32.;let mut p=add(mul(road,1.-t),mul(entry,t));p[1]=p[1].max(ground(p[0],p[2])+0.04);path.push(p);}
  let mut collision=Vec::new();
  for pair in path.windows(2) {
   let d=unit(sub(pair[1],pair[0]));let r=mul(unit([d[2],0.,-d[0]]),1.6);
   let p=[sub(pair[0],r),add(pair[0],r),add(pair[1],r),sub(pair[1],r)];
   for t in [[p[0],p[2],p[1]],[p[0],p[3],p[2]]] {self.triangle(t,stone,false);collision.push(t);}
   for (a,b) in [(p[0],p[3]),(p[1],p[2])] {let e=[a[0],ground(a[0],a[2])-0.2,a[2]];let f=[b[0],ground(b[0],b[2])-0.2,b[2]];self.triangle([a,b,f],stone,false);self.triangle([a,f,e],stone,false);}
  }
  if let Some(park)=&mut self.park {park.extend_collision(collision);}
  self.monastery=Some(Site{center:c,road});self.revision=self.revision.wrapping_add(1);
  self.acoustic=Snapshot::parse(&self.geometry_snapshot([0.;3]))?;
  if self.vertices.len()/3>MAX_TRIANGLES{return Err(format!("monastery exceeds venue budget: {}",self.vertices.len()/3));}Ok(())
 }
}
#[cfg(test)]mod tests {
 use super::*;
 pub(crate) fn full()->Venue {
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));let origin=waterpark::theatre_origin();let mut v=load(root).unwrap();
  let n=unit([0.,crate::terrain::RADIUS,-94.]);let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
  v.add_approach(outside).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();v.add_town(root,origin).unwrap();
  let y=v.add_civic_buildings(root,origin,outside).unwrap();v.add_marsh(root,origin,y).unwrap();v.add_plan(root,origin,y).unwrap();v.add_laboratory(root,origin).unwrap();v.add_monastery(origin).unwrap();v
 }
 #[test]fn monastery_complete_budget_and_walkable_hall(){
  let v=full();let site=v.monastery.unwrap();println!("monastery complete venue: {} / {} triangles; site {:?}",v.vertices.len()/3,MAX_TRIANGLES,site);
  assert!(v.vertices.len()/3<=MAX_TRIANGLES);assert!(v.vertices.iter().flatten().all(|x|x.is_finite()));
  let mut p=add(site.center,[-10.,1.7,10.]);for _ in 0..90 {p=v.resolve_body(p,add(p,[0.,-0.03,-0.1]),1.7).0;}
  assert!(p[2]<site.center[2]+2.,"hall entrance blocked: {p:?}");assert!((p[1]-site.center[1]-1.7).abs()<0.12,"unsupported hall floor");
  let p=add(site.center,[17.,1.7,8.]);let q=v.resolve_body(p,add(p,[0.,-0.1,0.]),1.7).0;assert!((q[1]-p[1]).abs()<0.12,"garden unsupported");
  let p=add(site.center,[-10.,1.5,-6.5]);let target=site.incense();assert!(v.trace_local(p,unit(sub(target,p)),length(sub(target,p))-0.03).is_none(),"incense target occluded");
  assert!((site.road[0]-205.).abs()<15.);
 }
 #[test]fn monastery_does_not_overlap_authored_parcels(){
  let d=read(Path::new(env!("CARGO_MANIFEST_DIR")),"Procedures/Assets/Town/plan.json").unwrap();
  for s in d["sites"].as_array().unwrap(){let p=vector(&s["center"]).unwrap();let w=s["size"][0].as_f64().unwrap();let h=s["size"][1].as_f64().unwrap();assert!((p[0]-130.).abs()>=w/2.+30.||(p[2]+470.).abs()>=h/2.+24.,"overlapping {}",s["name"]);}
 }
}
