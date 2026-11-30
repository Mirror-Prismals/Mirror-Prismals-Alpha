//! Authored town plan with terrain-supported sites and curved, graded roads.
use super::*;
use std::collections::BTreeMap;
fn ground(origin:V,x:f64,z:f64)->f64 {
 let n=unit(add(origin,[x,0.,z]));n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]
}
fn ribbon(venue:&mut Venue,collision:&mut Vec<[V;3]>,p:[V;4],c:[f32;3]) {
 for ids in [[0,1,2],[0,2,3]] {
  let t=ids.map(|i|p[i]);
  for v in t {venue.vertices.push([v[0] as f32,v[1] as f32,v[2] as f32,c[0],c[1],c[2],0.]);}
  if length(crate::audio::cross(sub(t[1],t[0]),sub(t[2],t[0])))>1e-9 {collision.push(t);}
 }
}
fn curve(points:&[V])->Vec<V> {
 let mut out=Vec::new();
 for i in 0..points.len()-1 {
  let a=points[i.saturating_sub(1)];let b=points[i];let c=points[i+1];let d=points[(i+2).min(points.len()-1)];
  // Six-metre curve tessellation keeps the expanded district within the shared scene budget.
  let n=(length(sub(c,b))/6.).ceil().max(1.) as usize;
  for j in 0..n {let t=j as f64/n as f64;out.push(std::array::from_fn(|k|0.5*(2.*b[k]+(-a[k]+c[k])*t+(2.*a[k]-5.*b[k]+4.*c[k]-d[k])*t*t+(-a[k]+3.*b[k]-3.*c[k]+d[k])*t*t*t)));}
 }
 out.push(*points.last().unwrap());out
}
impl Venue {
 pub(crate) fn add_plan(&mut self,root:&Path,origin:V,civic:f64)->Result<(),String> {
  let data=read(root,"Procedures/Assets/Town/plan.json")?;
  if data["schema_version"]!=1{return Err("unsupported town plan".into());}
  let mut collision=Vec::new();let mut sites=Vec::<(V,V)>::new();
  for site in data["sites"].as_array().filter(|a|a.len()<=64).ok_or("bounded town sites required")? {
   let mut center=vector(&site["center"])?;let w=site["size"][0].as_f64().filter(|n|*n>0.&&*n<=300.).ok_or("site width")?;
   let d=site["size"][1].as_f64().filter(|n|*n>0.&&*n<=300.).ok_or("site depth")?;
   let mut high=f64::NEG_INFINITY;let mut low=f64::INFINITY;
   for x in 0..=12 {for z in 0..=12 {let h=ground(origin,center[0]+w*(x as f64/12.-0.5),center[2]+d*(z as f64/12.-0.5));high=high.max(h);low=low.min(h);}}
   center[1]=high+0.4;sites.push((center,[w,0.,d]));
   // Foundations reach actual ground; landscaped skirts soften their perimeter.
   self.box_mesh([center[0],(center[1]-0.04+low-1.)/2.,center[2]],[w,center[1]-0.04-low+1.,d],[0.29,0.28,0.20],0.,true);
   for side in 0..4 {
    let (a,b)=match side {0=>([-w/2.,0.,-d/2.],[w/2.,0.,-d/2.]),1=>([w/2.,0.,-d/2.],[w/2.,0.,d/2.]),2=>([w/2.,0.,d/2.],[-w/2.,0.,d/2.]),_=>([-w/2.,0.,d/2.],[-w/2.,0.,-d/2.])};
    let a=add(center,a);let b=add(center,b);let outward=unit(crate::audio::cross([0.,1.,0.],sub(b,a)));
    let mut c=add(b,mul(outward,5.));let mut e=add(a,mul(outward,5.));c[1]=ground(origin,c[0],c[2])-0.2;e[1]=ground(origin,e[0],e[2])-0.2;
    ribbon(self,&mut collision,[a,b,c,e],[0.24,0.34,0.13]);
   }
   let rows:Vec<[f32;7]>=serde_json::from_value(site["vertices"].clone()).map_err(|e|e.to_string())?;
   if rows.len()%3!=0||rows.len()>90_000||rows.iter().flatten().any(|v|!v.is_finite()){return Err("invalid plan mesh".into());}
   for v in rows {self.vertices.push([v[0]+center[0]as f32,v[1]+center[1]as f32,v[2]+center[2]as f32,v[3],v[4],v[5],v[6]]);}
   for row in site["solids"].as_array().filter(|a|a.len()<2048).ok_or("site solids")? {
    let p=add(center,vector(&row["center"])?);let size=vector(&row["size"])?;
    if size.iter().any(|n|*n<=0.||*n>300.) {return Err("invalid plan solid".into());}
    self.solids.push(Solid{center:p,size,yaw:0.});
   }
  }
  let mut nodes=BTreeMap::<String,V>::new();
  for (name,p) in data["nodes"].as_object().ok_or("road graph nodes")? {
   let x=p[0].as_f64().ok_or("road node x")?;let z=p[1].as_f64().ok_or("road node z")?;
   if !x.is_finite()||!z.is_finite()||x.abs()>1400.||z.abs()>1400.{return Err("road node bounds".into());}
   let mut y=ground(origin,x,z)+0.3;
   if name=="town" {y=civic+0.025;}
   if name=="park" {y=self.ramps.iter().filter_map(|r|r.height(x,z)).reduce(f64::max).unwrap_or(y);}
   if name=="wren" {y=self.solids.iter().filter(|s|(s.center[0]-125.).abs()<0.1&&s.size[0]>90.).map(|s|s.center[1]+s.size[1]/2.).reduce(f64::max).unwrap_or(y);}
   // Local streets sit at their adjacent front garden's finished elevation.
   for (c,size) in &sites {if (x-c[0]).abs()<size[0]/2.+4.&&(z-c[2]).abs()<size[2]/2.+10.{y=y.max(c[1]);}}
   nodes.insert(name.clone(),[x,y,z]);
  }
  // Solve junction elevations together, so connecting roads share an exact
  // endpoint instead of independently raising one end of an intersection.
  for _ in 0..32 {
   let mut changed=false;
   let previous=nodes.clone();
   for v in nodes.values_mut(){for p in previous.values(){if (v[0]-p[0]).abs()<0.01&&(v[2]-p[2]).abs()<0.01{v[1]=v[1].max(p[1]);}}}

   for road in data["roads"].as_array().ok_or("road graph")? {
    let an=road["from"].as_str().ok_or("road from")?;let bn=road["to"].as_str().ok_or("road to")?;
    let a=*nodes.get(an).ok_or("unknown road start")?;let b=*nodes.get(bn).ok_or("unknown road end")?;
    let mut controls=vec![a];for p in road["controls"].as_array().ok_or("controls")? {controls.push([p[0].as_f64().ok_or("curve x")?,0.,p[1].as_f64().ok_or("curve z")?]);}controls.push(b);
    let path=curve(&controls);let total:f64=path.windows(2).map(|p|length([p[1][0]-p[0][0],0.,p[1][2]-p[0][2]])).sum();
    if total<0.01 {continue;}
    let mut need_a=a[1].max(b[1]-total*0.10);let mut need_b=b[1].max(a[1]-total*0.10);let mut distance=0.;
    for (i,p) in path.iter().enumerate() {
     if i>0{distance+=length([p[0]-path[i-1][0],0.,p[2]-path[i-1][2]]);}
     let h=ground(origin,p[0],p[2])+0.3;need_a=need_a.max(h-distance*0.10);need_b=need_b.max(h-(total-distance)*0.10);
    }
    for (name,y) in [(an,need_a),(bn,need_b)] {
     if ["town","park","wren"].contains(&name) {continue;}
     let v=nodes.get_mut(name).unwrap();if y>v[1]+0.0001{v[1]=y;changed=true;}
    }
   }
   if !changed{break;}
  }
  let mut roads=Vec::<(Vec<V>,f64)>::new();
  for road in data["roads"].as_array().filter(|a|a.len()<128).ok_or("road graph")? {
   let a=*nodes.get(road["from"].as_str().ok_or("road from")?).ok_or("unknown road start")?;
   let b=*nodes.get(road["to"].as_str().ok_or("road to")?).ok_or("unknown road end")?;
   if length([a[0]-b[0],0.,a[2]-b[2]])<0.01 {continue;}
   let width=road["width"].as_f64().filter(|w|(4. ..=16.).contains(w)).ok_or("road width")?;
   let mut controls=vec![a];
   for p in road["controls"].as_array().ok_or("road controls")? {controls.push([p[0].as_f64().ok_or("curve x")?,0.,p[1].as_f64().ok_or("curve z")?]);}
   controls.push(b);let mut path=curve(&controls);
   let total:f64=path.windows(2).map(|p|length([p[1][0]-p[0][0],0.,p[1][2]-p[0][2]])).sum();let mut distance=0.;
   for i in 0..path.len() {
    if i>0 {distance+=length([path[i][0]-path[i-1][0],0.,path[i][2]-path[i-1][2]]);}
    let t=(distance/total.max(1e-6)).clamp(0.,1.);let blend=t*t*(3.-2.*t);
    let base=a[1]+(b[1]-a[1])*blend;
    path[i][1]=base.max(ground(origin,path[i][0],path[i][2])+0.25);
   }
   // Conservative profile smoothing: raise dips before building continuous support.
   for _ in 0..2 {
    for i in 1..path.len(){let dx=length([path[i][0]-path[i-1][0],0.,path[i][2]-path[i-1][2]]);path[i][1]=path[i][1].max(path[i-1][1]-dx*0.12);}
    for i in (0..path.len()-1).rev(){let dx=length([path[i+1][0]-path[i][0],0.,path[i+1][2]-path[i][2]]);path[i][1]=path[i][1].max(path[i+1][1]-dx*0.12);}
   }
   path[0]=a;let last=path.len()-1;path[last]=b;
   roads.push((path,width));
  }
  // The original northern esplanade becomes the town's surfaced main street,
  // with continuous pavement edges; its existing deep foundation is retained.
  ribbon(self,&mut collision,[[-310.,civic+0.025,140.],[492.,civic+0.025,140.],[492.,civic+0.025,150.],[-310.,civic+0.025,150.]],[0.105,0.12,0.13]);
  for z in [137.,153.] {ribbon(self,&mut collision,[[-310.,civic+0.035,z-1.5],[492.,civic+0.035,z-1.5],[492.,civic+0.035,z+1.5],[-310.,civic+0.035,z+1.5]],[0.62,0.58,0.48]);}
  for x in (-300..490).step_by(12) {let x=x as f64;ribbon(self,&mut collision,[[x,civic+0.045,144.9],[x+5.,civic+0.045,144.9],[x+5.,civic+0.045,145.1],[x,civic+0.045,145.1]],[0.86,0.81,0.65]);}
  // Every site receives a physical entrance spur, including sports and farm
  // sites whose foundation edge is set back from the collector road.
  let mut spurs=Vec::new();
  for (c,size) in &sites {
   let small=size[0]<30.;
   let search=if small{add(*c,[0.,0.,-size[2]/2.])}else{*c};
   if let Some(end)=roads.iter().flat_map(|(p,_)|p.iter()).filter(|p|(p[0]-c[0]).abs()>size[0]/2.+0.1||(p[2]-c[2]).abs()>size[2]/2.+0.1).min_by(|a,b| {
    let distance=|p:V|length([p[0]-search[0],0.,p[2]-search[2]]);
    distance(**a).total_cmp(&distance(**b))
   }).copied() {
    let start=if small{search}else{[c[0]+(end[0]-c[0]).clamp(-size[0]/2.,size[0]/2.),c[1],c[2]+(end[2]-c[2]).clamp(-size[2]/2.,size[2]/2.)]};
    if length(sub(start,end))>0.1 {spurs.push((vec![start,end],4.));}
   }
  }
  roads.extend(spurs);
  #[cfg(test)] {self.plan_roads=roads.clone();}
  for (path,width) in roads {
   for pair in path.windows(2) {
    let right=mul(unit([pair[1][2]-pair[0][2],0.,pair[0][0]-pair[1][0]]),width/2.);
    let a=sub(pair[0],right);let b=add(pair[0],right);let c=add(pair[1],right);let d=sub(pair[1],right);
    // Four-metre links are pedestrian greenways / entrance walks.
    let paving=if width<=4. {[0.62,0.58,0.48]}else{[0.105,0.12,0.13]};
    ribbon(self,&mut collision,[a,b,c,d],paving);
    for (u,v,sign) in [(a,d,-1.),(b,c,1.)] {
     let outward=mul(unit(right),sign);
     let sidewalk=if width>4. {1.8}else{0.};
     let outer_u=add(u,mul(outward,sidewalk));let outer_v=add(v,mul(outward,sidewalk));
     if sidewalk>0. {ribbon(self,&mut collision,[u,v,outer_v,outer_u],[0.62,0.58,0.48]);}
     let mut e=add(outer_u,mul(outward,2.));let mut f=add(outer_v,mul(outward,2.));e[1]=ground(origin,e[0],e[2])-0.2;f[1]=ground(origin,f[0],f[2])-0.2;
     ribbon(self,&mut collision,[outer_u,outer_v,f,e],[0.29,0.34,0.20]);
    }
   }
  }
  // Join the original park approach to the real ground as well. Its historical
  // renderer skirt stopped at local zero, leaving air below it on falling land.
  let approach:Vec<_>=self.ramps.iter().filter(|r|r.z[1]<=-82.&&r.z[0]< -82.&&(r.x==[-3.,3.]||r.x==[-5.,5.])).cloned().collect();
  for r in approach {for side in [-1.,1.] {
   let x=side*(r.x[1]+if r.x[1]==3.{0.8}else{0.});
   let a=[x,r.y[0],r.z[0]];let b=[x,r.y[1],r.z[1]];
   let c=[x+side*6.,ground(origin,x+side*6.,r.z[1])-0.2,r.z[1]];
   let d=[x+side*6.,ground(origin,x+side*6.,r.z[0])-0.2,r.z[0]];
   ribbon(self,&mut collision,[a,b,c,d],[0.24,0.34,0.13]);
  }}
  // Earth shoulders follow only the three existing outdoor approach roads.
  // Interior floors, balconies and roofs must never receive landscape fill.
  for route in 0..3 {
   let mut spans:Vec<_>=self.solids.iter().filter(|s|match route {
    0=>(s.center[2]+125.).abs()<0.01&&s.center[0]>3.&&s.center[0]<75.&&s.size[2]==5.,
    1=>(s.center[2]+140.).abs()<0.01&&s.center[0]<0.&&s.center[0]>-100.&&s.size[2]==8.,
    _=>(s.center[0]-240.).abs()<0.01&&s.center[2]>145.&&s.center[2]<191.&&s.size[0]==4.
   }).cloned().collect();
   let axis=if route==2{2}else{0};spans.sort_by(|a,b|a.center[axis].total_cmp(&b.center[axis]));
   let mut selected=Vec::new();
   for (i,s) in spans.iter().enumerate() {if i==0||i+1==spans.len()||selected.last().is_some_and(|p:&Solid|(s.center[axis]-p.center[axis]).abs()>3.){selected.push(s.clone());}}
   for pair in selected.windows(2) {for side in [-1.,1.] {
    let edge=if axis==0{2}else{0};let mut a=pair[0].center;let mut b=pair[1].center;
    a[1]+=pair[0].size[1]/2.;b[1]+=pair[1].size[1]/2.;a[edge]+=side*pair[0].size[edge]/2.;b[edge]+=side*pair[1].size[edge]/2.;
    let mut c=b;let mut d=a;c[edge]+=side*4.;d[edge]+=side*4.;c[1]=ground(origin,c[0],c[2])-0.2;d[1]=ground(origin,d[0],d[2])-0.2;
    ribbon(self,&mut collision,[a,b,c,d],[0.24,0.34,0.13]);
   }}
  }
  if std::env::var("WORMWOOD_TOWN_SPATIAL_ORDER").as_deref()!=Ok("0") {
   fn spread(v:u64)->u64 {let mut out=0;for bit in 0..16{out|=((v>>bit)&1)<<(bit*3);}out}
   let mut triangles:Vec<_>=self.vertices.chunks_exact(3).map(|t|[t[0],t[1],t[2]]).collect();
   triangles.sort_by_cached_key(|t| {
    let c:[f64;3]=std::array::from_fn(|k|(t[0][k]as f64+t[1][k]as f64+t[2][k]as f64)/3.);
    let q=c.map(|n|((n+2048.)*8.).clamp(0.,65535.)as u64);
    spread(q[0])|(spread(q[1])<<1)|(spread(q[2])<<2)
   });
   self.vertices=triangles.into_iter().flatten().collect();
  }
  if self.vertices.len()/3>MAX_TRIANGLES{return Err(format!("planned town exceeds venue budget: {}",self.vertices.len()/3));}
  if let Some(park)=&mut self.park {park.extend_collision(collision);}
  self.revision=self.revision.wrapping_add(1);self.acoustic=Snapshot::parse(&self.geometry_snapshot([0.;3]))?;
  Ok(())
 }
}

pub(crate) fn clearings(root:&Path)->Result<Vec<(V,f64)>,String> {
 let data=read(root,"Procedures/Assets/Town/plan.json")?;let mut out=Vec::new();
 for site in data["sites"].as_array().ok_or("plan sites")? {
  let c=vector(&site["center"])?;let w=site["size"][0].as_f64().ok_or("site width")?;let d=site["size"][1].as_f64().ok_or("site depth")?;
  let nx=(w/16.).ceil()as usize;let nz=(d/16.).ceil()as usize;
  for x in 0..=nx{for z in 0..=nz{out.push(([c[0]-w/2.+w*x as f64/nx as f64,crate::terrain::RADIUS,c[2]-d/2.+d*z as f64/nz as f64],14.));}}
 }
 for road in data["roads"].as_array().ok_or("plan roads")? {
  let node=|key:&str|->Result<V,String>{let p=&data["nodes"][road[key].as_str().ok_or("node key")?];Ok([p[0].as_f64().ok_or("node x")?,0.,p[1].as_f64().ok_or("node z")?])};
  let mut controls=vec![node("from")?];for p in road["controls"].as_array().ok_or("controls")?{controls.push([p[0].as_f64().ok_or("x")?,0.,p[1].as_f64().ok_or("z")?]);}controls.push(node("to")?);
  for p in curve(&controls).iter().step_by(3){out.push(([p[0],crate::terrain::RADIUS,p[2]],12.));}
 }
 Ok(out)
}

#[cfg(test)] mod tests {
 use super::*;
 fn full()->Venue {
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut v=load(root).unwrap();let origin=waterpark::theatre_origin();
  v.add_approach(-1.).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),-1.,origin).unwrap();v.add_town(root,origin).unwrap();
  let y=v.add_civic_buildings(root,origin,-1.).unwrap();v.add_marsh(root,origin,y).unwrap();v.add_plan(root,origin,y).unwrap();v
 }
 #[test] fn planned_town_complete_budget_and_road_contact() {
  let v=full();println!("complete planned town {} triangles / {}",v.vertices.len()/3,MAX_TRIANGLES);
  assert!(v.vertices.iter().flatten().all(|v|v.is_finite()));
  let park=v.park.as_ref().unwrap();let mut worst=0f64;
  for (path,_) in &v.plan_roads {for pair in path.windows(2) {
   let horizontal=length([pair[1][0]-pair[0][0],0.,pair[1][2]-pair[0][2]]);
   worst=worst.max((pair[1][1]-pair[0][1]).abs()/horizontal.max(1e-6));
   let mid=mul(add(pair[0],pair[1]),0.5);let start=add(mid,[0.,1.75,0.]);
   let (end,_)=park.resolve(start,add(start,[0.,-0.1,0.]),1.7);
   assert!(end[1]>=mid[1]+1.69,"unsupported road at {mid:?}: {end:?}; pair {pair:?}, grade {worst}");
  }}
  println!("worst road/driveway grade {worst}");assert!(worst<0.35,"road grade too steep: {worst}");
 }
 #[test] fn planned_town_graph_connects_every_destination() {
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));let d=read(root,"Procedures/Assets/Town/plan.json").unwrap();
  let mut seen=std::collections::BTreeSet::from(["park"]);
  for _ in 0..128 {let before=seen.len();for e in d["roads"].as_array().unwrap(){let a=e["from"].as_str().unwrap();let b=e["to"].as_str().unwrap();if seen.contains(a)||seen.contains(b){seen.insert(a);seen.insert(b);}}if before==seen.len(){break;}}
  assert_eq!(seen.len(),d["nodes"].as_object().unwrap().len());
  assert_eq!(d["sites"].as_array().unwrap().len(),62);
  assert_eq!(d["sites"].as_array().unwrap().iter().filter(|s|s["name"].as_str().unwrap().contains(" / ")).count(),54);
  for name in ["Wren Play Green","Linden Common","Meadow Play Green"] {
   assert!(d["sites"].as_array().unwrap().iter().any(|s|s["name"]==name));
  }
 }
}
