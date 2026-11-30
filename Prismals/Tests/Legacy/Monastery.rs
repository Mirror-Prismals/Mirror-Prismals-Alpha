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
