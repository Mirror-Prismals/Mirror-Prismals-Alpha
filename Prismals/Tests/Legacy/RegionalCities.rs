#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn southern_city_local_geometry_lava_and_walkable_glass() {
        let c=cities().last().unwrap();
        let (x,s)=regions::southern_coordinates(unit(c.origin));
        assert!(x.abs()<0.001 && (s-regions::JUNGLE_CITY_SOUTH).abs()<0.001);
        assert!(c.venue.vertices.iter().any(|v|v[6]==72.));
        assert!(c.venue.vertices.iter().all(|v|v[..3].iter().all(|n|n.abs()<1000.)));
        let floor=c.venue.solids.iter().find(|s|s.size==[10.,0.2,12.]).unwrap();
        assert!(floor.center[1].is_finite());
        assert!(c.venue.vertices.len()/3<MAX_TRIANGLES);
    }
    #[test]
    fn northern_ice_city_is_on_polar_ground() {
        let x=regions::TOWN_X/crate::terrain::RADIUS;
        let z=(regions::TOWN_Z-regions::ICE_CITY_NORTH)/crate::terrain::RADIUS;
        let n=[x,(1.-x*x-z*z).sqrt(),z];
        let eye=n.map(|v|v*(crate::terrain::RADIUS+28.));
        let city=nearby(eye,1_000.).expect("ice city at authored polar location");
        let (x,z)=regions::coordinates(unit(city.center));
        assert!(x.abs()<1. && (z+regions::ICE_CITY_NORTH).abs()<2.);
        assert!(regions::polar(unit(city.center)));
        assert!(city.venue.vertices.iter().any(|v|v[3]>0.6 && v[4]>0.85 && v[5]>0.9));
    }
    #[test]
    fn regional_cities_have_glass_geometry_and_solid_contact() {
        for c in cities() {
            assert!(c.venue.vertices.len() / 3 < MAX_TRIANGLES);
            assert!(c.venue.vertices.iter().any(|v| v[6] == GLASS_TAG));
            let selected = crate::base_system::layer_two::theatre_system::mesh(
                &Default::default(),
                &json!({"position":c.center}),
            )
            .unwrap()
            .unwrap();
            assert!(Arc::ptr_eq(&selected.1, &c.venue));
            let eye = add(c.center, [-700., 240., -750.]);
            assert!(
                crate::scene_assets::table_eye(&json!({"table_eye":sub(eye,selected.0)})).is_ok()
            );
            assert!(
                selected.2.vertices.is_empty(),
                "regional cities must not duplicate the theatre chair"
            );
            assert_eq!(c.venue.solids.len() > 200, true);
            assert!(c.venue.vertices.iter().flatten().all(|v| v.is_finite()));
            let b = &c.venue.solids[1];
            let y = b.center[1];
            let a = [b.center[0] - b.size[0] * 0.5 - 1., y, b.center[2]];
            let target = add(a, [2., 0., 0.]);
            let actual = c.venue.resolve_body(a, target, 1.7).0;
            assert!(actual[0] < target[0] - 0.1, "city wall must block movement");
        }
    }
}
