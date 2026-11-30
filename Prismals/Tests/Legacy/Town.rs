#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn town_pub_entry_and_street_have_physical_support() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut venue=load(root).unwrap();
        let origin=waterpark::theatre_origin();let n=unit([0.,crate::terrain::RADIUS,-94.]);
        let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
        venue.add_approach(outside).unwrap();venue.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();
        let before=venue.vertices.len();venue.add_town(root,origin).unwrap();assert!(venue.vertices.len()>before);assert!(venue.vertices.len()/3<=MAX_TRIANGLES);
        let floor=venue.solids.iter().find(|s|(s.center[0]-93.).abs()<0.01 && (s.center[2]+88.).abs()<0.01 && s.size==[23.,0.2,14.]).unwrap();
        let y=floor.center[1]+0.1;
        let mut p=[93.,y+1.7,-97.];
        for _ in 0..100 {p=venue.resolve_body(p,add(p,[0.,-0.04,0.05]),1.7).0;}
        assert!(p[2]>-93.,"pub doorway blocked: {p:?}");assert!((p[1]-y-1.7).abs()<0.25,"pub floor unsupported: {p:?}");
        let wall=[83.,y+1.7,-95.];let resolved=venue.resolve_body(wall,add(wall,[0.,0.,2.]),1.7).0;assert!(resolved[2]< -94.,"pub wall leaked: {resolved:?}");
    }
}
