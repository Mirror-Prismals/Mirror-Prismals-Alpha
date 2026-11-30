#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marsh_complete_site_supports_entry_loop_and_lookouts() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut v=load(root).unwrap();
        let origin=waterpark::theatre_origin();let n=unit([0.,crate::terrain::RADIUS,-94.]);
        let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
        v.add_approach(outside).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();
        v.add_town(root,origin).unwrap();let road=v.add_civic_buildings(root,origin,outside).unwrap();
        let y=v.add_marsh(root,origin,road).unwrap();
        assert!(v.vertices.len()/3<=MAX_TRIANGLES);
        // Walk north through both pavilion doorways and onto the near boardwalk.
        let mut p=[240.,y+1.2+1.7,192.];
        for _ in 0..440 {p=v.resolve_body(p,add(p,[0.,-0.04,0.1]),1.7).0;}
        assert!(p[2]>233.,"nature center entry blocked: {p:?}");
        assert!((p[1]-(y+1.2+1.7)).abs()<0.15,"unsupported entry: {p:?}");
        for (x,z) in [(-45.,0.),(45.,0.),(0.,36.),(-45.,38.),(45.,38.)] {
            let start=[240.+x,y+3.,270.+z];let mut p=start;
            for _ in 0..20 {p=v.resolve_body(p,add(p,[0.,-0.05,0.]),1.7).0;}
            assert!(p[1]>=y+2.8,"boardwalk/deck lacks floor at {start:?}: {p:?}");
        }
        let mut p=[240.,y+2.9,234.];
        for target in [[285.,y+2.9,234.],[285.,y+2.9,306.],[195.,y+2.9,306.],[195.,y+2.9,234.],[240.,y+2.9,234.]] {
            for _ in 0..1000 {
                let delta=[target[0]-p[0],0.,target[2]-p[2]];
                if length(delta)<0.1 {break;}
                p=v.resolve_body(p,add(p,add(mul(unit(delta),0.1),[0.,-0.04,0.])),1.7).0;
            }
            assert!(length([target[0]-p[0],0.,target[2]-p[2]])<0.15,"blocked boardwalk loop at {p:?}, target {target:?}");
            assert!((p[1]-y-2.9).abs()<0.15,"unsupported boardwalk loop at {p:?}");
        }
        println!("town including marsh: {} triangles / {}",v.vertices.len()/3,MAX_TRIANGLES);
    }
}
