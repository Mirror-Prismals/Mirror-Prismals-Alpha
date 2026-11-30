#[cfg(test)]
mod tests {
    use super::*;
    fn town()->(Venue,f64) {
        let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut v=load(root).unwrap();
        let origin=waterpark::theatre_origin();let n=unit([0.,crate::terrain::RADIUS,-94.]);
        let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
        v.add_approach(outside).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();
        v.add_town(root,origin).unwrap();let y=v.add_civic_buildings(root,origin,outside).unwrap();v.add_marsh(root,origin,y).unwrap();(v,y)
    }
    #[test] fn civic_scale_and_complete_town_budget() {
        let (v,_)=town();let ratio=STORE_SIZE[0]*STORE_SIZE[2]/(std::f64::consts::PI*76.*76.);
        assert!((3.9..4.1).contains(&ratio));assert!(v.vertices.iter().flatten().all(|v|v.is_finite()));
        println!("complete town: {} triangles, capacity {}",v.vertices.len()/3,MAX_TRIANGLES);
    }
    #[test] fn civic_balcony_stairs_railing_and_store_door() {
        let (v,y)=town();let mut p=add(CHURCH,[28.,y+2.,-5.]);
        for _ in 0..750 {p=v.resolve_body(p,add(p,[0.,-0.02,-0.05]),2.).0;}
        assert!(p[2]< -40. && p[1]>y+13.9,"stairs {p:?}, floor {y}");
        for _ in 0..100 {p=v.resolve_body(p,add(p,[-0.1,-0.02,0.]),2.).0;}
        for _ in 0..100 {p=v.resolve_body(p,add(p,[0.,-0.02,0.1]),2.).0;}
        assert!(p[2]< -40.,"balcony rail {p:?}");
        let mut p=add(STORE,[0.,y+2.,-130.]);
        for _ in 0..160 {p=v.resolve_body(p,add(p,[0.,-0.02,0.1]),2.).0;}
        assert!(p[2]> -115. && (p[1]-y-2.).abs()<0.01,"store door {p:?}");
    }
}
