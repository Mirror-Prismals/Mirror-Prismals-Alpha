//! Fixed forest poses, available only to the bounded verified gameplay replay.
//! The normal game world, terrain, clouds, materials and wildlife still render.
use crate::vegetation::math::*;
use std::sync::OnceLock;
use super::V;
pub(super) fn view() -> Result<Option<(V,V)>,String> {
    static VIEW:OnceLock<Result<Option<(V,V)>,String>>=OnceLock::new();
    VIEW.get_or_init(|| {
        let Ok(name)=std::env::var("WORMWOOD_VEGETATION_REVIEW") else {return Ok(None)};
        let (x,z,height,range)=match name.as_str() {
            "forest-floor"=>(4125.,-125.,1.7,9.),
            "forest-edge"=>(4125.,-125.,2.5,38.),
            "forest-ridge"=>(4125.,-125.,75.,150.),
            "meadow"=>(700.,250.,1.7,0.),
            _=>return Err("vegetation review must be forest-floor, forest-edge, forest-ridge or meadow".into()),
        };
        let normal=unit([x,crate::terrain::RADIUS,z]);
        let point=mul(normal,crate::terrain::RADIUS+crate::terrain::height(normal));
        let (east,north)=basis(normal);
        let site=if range>0. {crate::vegetation::sites_near(point,180.,2048).into_iter()
            .filter(|s|s.profile==2 || s.profile==6).min_by(|a,b|length(sub(a.origin,point)).total_cmp(&length(sub(b.origin,point))))}else{None};
        let center=site.map_or(point,|s|s.origin);
        let offset=add(center,mul(north,range));
        let up=unit(offset);
        let eye=mul(up,crate::terrain::RADIUS+crate::terrain::height(up)+height);
        let target=if range>0. {add(center,mul(normal,if height>10. {4.}else{height+range*0.035}))}else{add(eye,add(mul(east,40.),mul(normal,-1.)))};
        Ok(Some((eye,unit(sub(target,eye)))))
    }).clone()
}
