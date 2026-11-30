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
