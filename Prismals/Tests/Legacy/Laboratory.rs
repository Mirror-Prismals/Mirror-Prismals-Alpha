#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn laboratory_doorway_and_zoo_have_supported_walkable_floors() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut v=load(root).unwrap();let origin=waterpark::theatre_origin();
        let n=unit([0.,crate::terrain::RADIUS,-94.]);let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
        v.add_approach(outside).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();v.add_town(root,origin).unwrap();
        let civic=v.add_civic_buildings(root,origin,outside).unwrap();v.add_marsh(root,origin,civic).unwrap();v.add_plan(root,origin,civic).unwrap();v.add_laboratory(root,origin).unwrap();
        let site=v.laboratory.clone().unwrap();assert!(v.vertices.len()/3<=MAX_TRIANGLES);
        let mut p=add(site.lab,[0.,2.,-13.]);
        for _ in 0..80 {p=v.resolve_body(p,add(p,[0.,-0.04,0.1]),2.).0;}
        assert!(p[2]>site.lab[2]-7.,"lab entrance blocked: {p:?}");assert!((p[1]-site.lab[1]-2.).abs()<0.25,"lab unsupported: {p:?}");
        let wall=add(site.lab,[10.,2.,-13.]);let blocked=v.resolve_body(wall,add(wall,[0.,0.,2.]),2.).0;assert!(blocked[2]<site.lab[2]-11.5,"front wall leaked");
        let p=add(site.zoo,[0.,2.,0.]);let q=v.resolve_body(p,add(p,[0.,-0.1,0.]),2.).0;assert!((q[1]-p[1]).abs()<0.1,"zoo unsupported");
    }
}
