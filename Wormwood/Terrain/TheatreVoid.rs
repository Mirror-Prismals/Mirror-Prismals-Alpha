//! Authored basement excavation shared by terrain, contact and acoustic queries.
//! The theatre retains its own concrete floor/walls; these clear only earth.
use crate::audio::{V, sub};

pub(crate) fn distance(point: V) -> f64 {
    // The footprint is fixed at spawn. Reject before evaluating its surveyed
    // foundation height, which is immutable for this landscape definition.
    // Include the 128 m query margin so nearby cave patches can discover it.
    if !(-132. ..=170.).contains(&point[0]) || !(-191. ..=203.).contains(&point[2]) {
        return f64::NEG_INFINITY;
    }
    static ORIGIN: std::sync::OnceLock<V> = std::sync::OnceLock::new();
    let p=sub(point,*ORIGIN.get_or_init(crate::theatre::foundation_origin));
    crate::theatre::basement::excavation_boxes().iter().map(|b|
        (0..3).map(|i|(p[i]-b[0][i]).min(b[1][i]-p[i])).fold(f64::INFINITY,f64::min)
    ).fold(f64::NEG_INFINITY,f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::add;
    #[test]
    fn basement_excavation_clears_room_and_halls_but_keeps_surrounding_earth() {
        let origin=crate::theatre::foundation_origin();
        for p in [[22.,-4.,12.],[38.,-4.,0.],[38.,-3.,-46.],[10.,-4.,70.],[0.,-2.,62.]] {
            assert!(distance(add(origin,p))>0.3,"missing excavation at {p:?}");
        }
        for p in [[10.,-4.,12.],[22.,-8.,12.],[45.,-4.,0.]] {
            assert!(distance(add(origin,p))<0.,"excavation leaked at {p:?}");
        }
    }
    #[test]
    fn configured_caves_and_acoustic_earth_agree_on_basement_air() {
        let profile=serde_json::from_str(include_str!("../Procedures/caves.json")).unwrap();
        let cave=crate::terrain::underground::Field::parse(&profile).unwrap().unwrap();
        assert!(cave.formations.is_empty());
        assert!(!cave.affected([500.,crate::terrain::RADIUS,500.],32.));
        assert!(cave.geological_distance(underground_point(),0.) < -40.);
        fn underground_point()->V {super::super::underground::world([-51.,-44.,16.])}
        let origin=crate::theatre::foundation_origin();
        for local in [[22.,-4.,12.],[38.,-4.,0.],[0.,-1.,62.]] {
            let p=add(origin,local);
            assert!(cave.affected(p,0.));
            assert!(cave.distance(p,crate::terrain::height(crate::audio::unit(p)))>0.3);
        }
    }
    #[test]
    fn basement_routes_survive_production_cave_support_and_contact_order() {
        use crate::audio::{length, mul, sub, unit};
        use crate::base_system::layer_two::cave_system;
        use serde_json::{Value, json};
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let venue=crate::theatre::load(root).unwrap();
        let origin=crate::theatre::foundation_origin();
        let mut caves=cave_system::State::default();
        cave_system::dispatch(&mut caves,root,"Configure",&Value::Null).unwrap();
        // PlanetNavigation applies the radial support, cave capsule, then venue
        // contact in this order. The fresh scene has no dynamic soil bodies.
        let advance=|caves:&mut cave_system::State,previous:V,delta:V| {
            let mut desired=add(previous,delta);
            let support=cave_system::dispatch(caves,root,"Support",&json!({"position":desired,"eye_height":2.,"edits":[]})).unwrap()["height"].as_f64();
            let ground=support.unwrap_or_else(||crate::terrain::height(unit(desired))).max(crate::terrain::BEDROCK_ELEVATION);
            let radius=crate::terrain::RADIUS+ground+2.;
            if length(desired)<radius {desired=mul(unit(desired),radius);}
            let resolved=cave_system::dispatch(caves,root,"ResolveBody",&json!({"previous":previous,"position":desired,"eye_height":2.,"edits":[]})).unwrap();
            let cave_position:V=serde_json::from_value(resolved["position"].clone()).unwrap();
            add(origin,venue.resolve_body(sub(previous,origin),sub(cave_position,origin),2.).0)
        };
        let travel=|caves:&mut cave_system::State,mut position:V,target:V| {
            let local=sub(position,origin);
            let budget=((local[0]-target[0]).hypot(local[2]-target[2])/0.25).ceil() as usize+16;
            for _ in 0..budget {
                let local=sub(position,origin);let dx=target[0]-local[0];let dz=target[2]-local[2];
                let distance=dx.hypot(dz);
                if distance<0.05 {break;}
                let step=distance.min(0.25);
                position=advance(caves,position,[dx/distance*step,-0.15,dz/distance*step]);
            }
            for _ in 0..5 {position=advance(caves,position,[0.,-0.15,0.]);}
            let local=sub(position,origin);
            assert!((local[0]-target[0]).hypot(local[2]-target[2])<0.35,"cave/venue traversal stopped before {target:?}: {local:?}");
            position
        };
        let mut position=add(origin,[38.,2.,-61.]);
        for target in [[38.,-4.,-35.],[38.,-4.,13.],[24.,-4.,13.]] {
            position=travel(&mut caves,position,target);
        }
        assert!((sub(position,origin)[1]+4.).abs()<0.03,"plate-room floor: {:?}",sub(position,origin));
        for target in [[38.,-4.,13.],[38.,-4.,71.4],[0.,-4.,71.4],[0.,5.,53.],[0.,5.,45.]] {
            position=travel(&mut caves,position,target);
        }
        assert!((sub(position,origin)[1]-5.).abs()<0.08,"backstage return: {:?}",sub(position,origin));
    }

}
