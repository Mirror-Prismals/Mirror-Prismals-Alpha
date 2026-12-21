//! Prismals-owned world construction. The native module queries Mirror's
//! continuous terrain through the SDK; it never imports engine source files.
use crate::audio::*;
use serde_json::{json,Value};
use std::path::Path;
use std::sync::Arc;
#[path="Town.rs"]mod town;
#[path="Civic.rs"]pub(crate) mod civic;
#[path="Marsh.rs"]pub(crate) mod marsh;
#[path="Plan.rs"]pub(crate) mod plan;
#[path="Laboratory.rs"]pub(crate) mod laboratory;
#[path="Monastery.rs"]pub(crate) mod monastery;
#[path="RegionalCities.rs"]pub(crate) mod regional_cities;
#[path="Waterpark.rs"]pub(crate) mod waterpark;
// Includes the host's theatre seed plus every Prismals site, with 32,768
// additional faces reserved by the native renderer for the rest of the scene.
const MAX_TRIANGLES:usize=262_144;
#[derive(Clone)]struct Solid{center:V,size:V,yaw:f64}
impl Solid{fn world(&self,p:V)->V{add(self.center,orient(p,self.yaw,0.))}}
#[derive(Clone)]struct Ramp{x:[f64;2],z:[f64;2],y:[f64;2]}
impl Ramp{fn height(&self,x:f64,z:f64)->Option<f64>{(x>=self.x[0]&&x<=self.x[1]&&z>=self.z[0]&&z<=self.z[1]).then(||self.y[0]+(self.y[1]-self.y[0])*(z-self.z[0])/(self.z[1]-self.z[0]))}}
#[derive(Clone,Copy)]struct Surface{color:[f32;3],tag:f32}
impl From<[f32;3]> for Surface{fn from(color:[f32;3])->Self{Self{color,tag:0.}}}
const STONE:Surface=Surface{color:[0.34,0.32,0.30],tag:102.};
pub(crate) struct Venue{
 #[cfg(test)] pub plan_roads:Vec<(Vec<V>,f64)>,
 pub vertices:Vec<[f32;7]>,solids:Vec<Solid>,ramps:Vec<Ramp>,acoustic_triangles:Vec<[V;3]>,revision:u64,
 pub monastery:Option<monastery::Site>,pub laboratory:Option<Arc<laboratory::Site>>,pub park:Option<waterpark::Park>,
 speakers:Vec<()>,computer_position:V,eq_profiles:Value,implicit_floor:bool,
}
fn vector(v:&Value)->Result<V,String>{crate::audio::vector(v)}
fn read(root:&Path,path:&str)->Result<Value,String>{let bytes=std::fs::read(root.join(path)).map_err(|e|format!("{path}: {e}"))?;if bytes.len()>48*1024*1024{return Err("Prismals asset exceeds budget".into());}serde_json::from_slice(&bytes).map_err(|e|e.to_string())}
pub(crate) fn orient(p:V,yaw:f64,tilt:f64)->V {
    let (st,ct)=tilt.to_radians().sin_cos(); let (sy,cy)=yaw.to_radians().sin_cos();
    let q=[p[0],ct*p[1]-st*p[2],st*p[1]+ct*p[2]];
    [cy*q[0]+sy*q[2],q[1],-sy*q[0]+cy*q[2]]
}

impl Venue{
fn triangle(&mut self,p:[V;3],surface:impl Into<Surface>,acoustic:bool) {
        let Surface {color,tag} = surface.into();
        for v in p {self.vertices.push([v[0] as f32,v[1] as f32,v[2] as f32,color[0],color[1],color[2],tag]);}
        if acoustic {self.acoustic_triangles.push(p);}
    }
fn box_mesh(&mut self,center:V,size:V,surface:impl Into<Surface>,yaw:f64,solid:bool) {
        let color=surface.into();
        let b=Solid{center,size,yaw};
        let p:[V;8]=std::array::from_fn(|i|b.world(std::array::from_fn(|a|if i&(1<<a)==0 {-size[a]*0.5}else{size[a]*0.5})));
        for f in [[0,4,6,2],[1,3,7,5],[0,1,5,4],[2,6,7,3],[0,2,3,1],[4,5,7,6]] {for t in [[0,1,2],[0,2,3]] {self.triangle(t.map(|i|p[f[i]]),color,solid);}}
        if solid {self.solids.push(b);}
    }
fn ramp(&mut self,r:Ramp,surface:impl Into<Surface>) {
        let color=surface.into();
        let p=[[r.x[0],r.y[0],r.z[0]],[r.x[1],r.y[0],r.z[0]],[r.x[1],r.y[1],r.z[1]],[r.x[0],r.y[1],r.z[1]]];
        self.triangle([p[0],p[3],p[2]],color,true);self.triangle([p[0],p[2],p[1]],color,true);
        // Keep the skirt below both ends, including the outdoor approach whose
        // terrain end is below the theatre's local floor height.
        let bottom=r.y[0].min(r.y[1]).min(0.)-0.1;
        for i in 0..4 {let j=(i+1)%4;let a=[p[i][0],bottom,p[i][2]];let b=[p[j][0],bottom,p[j][2]];self.triangle([p[i],b,a],color,true);self.triangle([p[i],p[j],b],color,true);}
        self.ramps.push(r);
    }
pub fn add_waterpark(&mut self,root:&Path,offset:V,outside_height:f64,world_origin:V)->Result<(),String> {
        if self.park.is_some(){return Err("waterpark already installed".into());}
        self.park=Some(waterpark::Park::install(root,self,offset)?);
        // Sample the road's full width against the live continuous ground.
        // Endpoints meet the entrance and park exactly; intermediate spans clear
        // any intervening ridge rather than disappearing under it.
        let start=offset[2]+43.;let count=32usize;let mut points=Vec::new();
        for i in 0..=count {let t=i as f64/count as f64;let z=start+(-94.-start)*t;
            let mut y=offset[1]*(1.-t)+outside_height*t;
            if i>0 && i<count {for x in [-4.,0.,4.] {let n=unit(add(world_origin,[x,0.,z]));y=y.max(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-world_origin[1]+0.25);}}
            points.push((z,y));
        }
        for pair in points.windows(2) {
            let z=[pair[0].0,pair[1].0];let y=[pair[0].1,pair[1].1];
            self.ramp(Ramp{x:[-3.,3.],z,y},[0.15,0.16,0.17]);
            for x in [-3.4,3.4] {self.ramp(Ramp{x:[x-0.4,x+0.4],z,y},[0.62,0.58,0.48]);}
        }
        self.revision=self.revision.wrapping_add(1);
        
        if self.vertices.len()/3>MAX_TRIANGLES {return Err(format!("theatre and park exceed shared geometry budget: {}",self.vertices.len()/3));}
        Ok(())
    }

 pub(crate) fn seed(v:&Value)->Result<Self,String>{
  let read=|k:&str|v.get(k).cloned().ok_or_else(||format!("missing scene seed {k}"));
  let solids=v["solids"].as_array().ok_or("scene solids")?.iter().map(|s|Ok(Solid{center:vector(&s["center"])?,size:vector(&s["size"])?,yaw:s["yaw"].as_f64().ok_or("solid yaw")?})).collect::<Result<_,String>>()?;
  let ramps=v["ramps"].as_array().ok_or("scene ramps")?.iter().map(|r|Ok(Ramp{x:serde_json::from_value(r["x"].clone()).map_err(|e|e.to_string())?,y:serde_json::from_value(r["y"].clone()).map_err(|e|e.to_string())?,z:serde_json::from_value(r["z"].clone()).map_err(|e|e.to_string())?})).collect::<Result<_,String>>()?;
  Ok(Self{#[cfg(test)] plan_roads:vec![],vertices:serde_json::from_value(read("vertices")?).map_err(|e|e.to_string())?,solids,ramps,acoustic_triangles:serde_json::from_value(read("acoustic_triangles")?).map_err(|e|e.to_string())?,revision:1,monastery:None,laboratory:None,park:None,speakers:vec![],computer_position:[0.;3],eq_profiles:Value::Null,implicit_floor:false})
 }
 pub(crate) fn packet(&self)->Value{json!({"vertices":self.vertices,"solids":self.solids.iter().map(|s|json!({"center":s.center,"size":s.size,"yaw":s.yaw})).collect::<Vec<_>>(),"ramps":self.ramps.iter().map(|r|json!({"x":r.x,"y":r.y,"z":r.z})).collect::<Vec<_>>(),"acoustic_triangles":self.acoustic_triangles,"park":self.park.as_ref().map(|p|p.packet()),"monastery":self.monastery.map(|s|json!({"center":s.center,"road":s.road})),"laboratory":self.laboratory.as_ref().map(|s|json!({"lab":s.lab,"zoo":s.zoo,"lab_portal":s.lab_portal,"zoo_portal":s.zoo_portal,"lab_vertices":s.lab_vertices,"zoo_vertices":s.zoo_vertices}))})}

}

pub(crate) fn build(root:&Path,input:&Value)->Result<(Value,Arc<Venue>),String>{
 let origin=vector(&input["origin"])?;let outside=input["outside"].as_f64().ok_or("outside height")?;
 let mut venue=Venue::seed(&input["seed"])?;
 let offset=waterpark::site_offset(origin);venue.add_waterpark(root,offset,outside,origin)?;
 venue.add_town(root,origin)?;let floor=venue.add_civic_buildings(root,origin,outside)?;
 venue.add_marsh(root,origin,floor)?;venue.add_plan(root,origin,floor)?;venue.add_laboratory(root,origin)?;venue.add_monastery(origin)?;
 let mut clearings=civic::clearings();clearings.extend(marsh::clearings());clearings.extend(plan::clearings(root)?);
 if let Some(site)=venue.monastery{clearings.push(([site.center[0],crate::terrain::RADIUS,site.center[2]],40.));}
 for z in (-300..=-100).step_by(25){clearings.push(([0.,crate::terrain::RADIUS,z as f64],if z< -180{142.}else{8.}));}
 for x in (10..=175).step_by(15){clearings.push(([x as f64,crate::terrain::RADIUS,-125.],if x>=70{70.}else{5.}));}
 Ok((json!({"scene":venue.packet(),"clearings":clearings}),Arc::new(venue)))
}
pub(crate) fn stage(root:&Path,input:&Value)->Result<Value,String>{
 let origin=vector(&input["origin"])?;let value=input["value"].as_f64().unwrap_or(0.);let mut venue=Venue::seed(&input["seed"])?;
 let result=match input["stage"].as_str().ok_or("scene stage")? {
  "waterpark"=>{venue.add_waterpark(root,vector(&input["offset"])?,value,origin)?;0.},
  "town"=>{venue.add_town(root,origin)?;0.},
  "civic"=>venue.add_civic_buildings(root,origin,value)?,
  "marsh"=>venue.add_marsh(root,origin,value)?,
  "plan"=>{venue.add_plan(root,origin,value)?;0.},
  "laboratory"=>{venue.add_laboratory(root,origin)?;0.},
  "monastery"=>{venue.add_monastery(origin)?;0.},
  _=>return Err("unknown Prismals scene stage".into())
 };Ok(json!({"scene":venue.packet(),"result":result}))
}
pub(crate) fn cities_packet()->Value{json!(regional_cities::cities().iter().map(|c|json!({"center":c.center,"origin":c.origin,"scene":c.venue.packet()})).collect::<Vec<_>>())}
pub(crate) fn cave_profile(root:&Path,base:Value)->Result<Value,String>{
 // Mirror keeps its building excavation. The natural underground network,
 // formations and the park connection belong to this package.
 let mut value=if base["basement_only"]==true {
  let mut authored=read(root,"Procedures/caves.json")?;
  authored["theatre_basement"]=base["theatre_basement"].clone();
  authored
 }else{base};
 let patch=read(root,"Procedures/caves.patch.json")?;
 let origin=waterpark::theatre_origin();let offset=waterpark::site_offset(origin);
 let convert=|p:V|{let p=add(origin,add(offset,p));[p[0],length(p)-crate::terrain::RADIUS,p[2]]};
 for row in patch["waterpark_excavation"]["tunnels"].as_array().ok_or("park tunnels")?{
  let next=json!({"start":convert(vector(&row["start"])?),"end":convert(vector(&row["end"])?),"radius":row["radius"]});value["tunnels"].as_array_mut().ok_or("cave tunnels")?.push(next);
 }
 for row in patch["waterpark_excavation"]["chambers"].as_array().ok_or("park chambers")?{
  let next=json!({"center":convert(vector(&row["center"])?),"radii":row["radii"]});value["chambers"].as_array_mut().ok_or("cave chambers")?.push(next);
 }
 let c=crate::realm::shaft();let top=origin[1]-crate::terrain::RADIUS+offset[1]-86.;
 value["tunnels"].as_array_mut().unwrap().push(json!({"start":[c[0],top+1.5,c[2]+33.],"end":[c[0],-92.95,c[2]],"radius":2.6}));
 value["chambers"].as_array_mut().unwrap().push(json!({"center":[c[0],-92.6,c[2]],"radii":[4.,3.,4.]}));Ok(value)
}
impl Venue{
 pub(crate) fn trace_local(&self,position:V,direction:V,distance:f64)->Option<crate::audio::Hit>{
  let v=crate::bridge::invoke("Mirror.Trace",json!({"position":position,"direction":direction,"distance":distance})).ok()?;
  if v.is_null(){None}else{Some(crate::audio::Hit{position:vector(&v["position"]).ok()?,normal:vector(&v["normal"]).ok()?,distance:v["distance"].as_f64()?})}
 }
}
