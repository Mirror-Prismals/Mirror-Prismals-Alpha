//! Authored quartz appearance and bounded, nonrecursive same-world portal views.
use crate::audio::{V,add,sub,mul,dot,cross,unit,length,vector};
use serde_json::{Value,json};
use super::appearance_system::projection;

pub(crate) fn shade_mouse(vertices:&mut [[f32;6]],instance:&Value,view:&Value)->Result<(),String> {
    let yaw=instance["yaw"].as_f64().unwrap_or(0.);let gait=instance["gait"].as_f64().unwrap_or(0.);
    let origin=vector(&instance["origin"])?;let eye=sub(vector(&view["position"])?,origin);
    let (s,c)=yaw.sin_cos();
    for v in vertices.iter_mut() {
        // The source is unrigged: keep its crystal silhouette intact. Small
        // alternating paw steps and a body bob supply the walking motion.
        if v[1]<0.23 && v[0].abs()>0.15 {v[1]+=(gait+if v[0]<0.{std::f64::consts::PI}else{0.}).sin().max(0.)as f32*0.025;}
        let (x,z)=(v[0]as f64,v[2]as f64);v[0]=(c*x+s*z)as f32;v[2]=(-s*x+c*z)as f32;
    }
    for tri in vertices.chunks_exact_mut(3) {
        let p:[V;3]=std::array::from_fn(|i|[tri[i][0]as f64,tri[i][1]as f64,tri[i][2]as f64]);
        let mut n=unit(cross(sub(p[1],p[0]),sub(p[2],p[0])));let center=mul(add(add(p[0],p[1]),p[2]),1./3.);
        let v=unit(sub(eye,center));if dot(n,v)<0.{n=mul(n,-1.);}
        let nv=dot(n,v).max(0.);let fresnel=0.035+0.965*(1.-nv).powi(5);
        let reflected=sub(mul(n,2.*dot(n,v)),v);
        // Analytic environment bands and soft-box glints. This is an explicit
        // real-time approximation, not Blender's path-traced transmission.
        let sky=((reflected[1]+1.)*0.5).clamp(0.,1.);
        let glint=dot(reflected,unit([-0.4,0.7,-0.6])).max(0.).powi(48)
            +0.6*dot(reflected,unit([0.8,0.3,0.2])).max(0.).powi(64);
        let quartz=tri[0][3..6].iter().all(|c|*c>0.65);
        for vertex in tri {
            for k in 0..3 {
                let base=vertex[3+k]as f64;
                vertex[3+k]=if quartz {
                    let environment=[0.13+0.64*sky,0.17+0.66*sky,0.21+0.72*sky][k];
                    (base*(0.14+0.40*sky)+environment*(0.32+0.62*fresnel)+glint*0.85).clamp(0.,1.)as f32
                } else {(base*(0.52+0.48*dot(n,unit([-0.4,0.8,0.5])).max(0.))+glint*0.32).clamp(0.,1.)as f32};
            }
        }
    }
    Ok(())
}

type Row=[f64;6];
fn clip(poly:Vec<Row>,normal:V,point:V)->Vec<Row> {
    let mut out=Vec::new();if poly.is_empty(){return out;}
    let mut a=*poly.last().unwrap();let mut da=dot(normal,sub([a[0],a[1],a[2]],point));
    for b in poly {
        let db=dot(normal,sub([b[0],b[1],b[2]],point));
        if (da>=0.)!=(db>=0.) {let t=da/(da-db);out.push(std::array::from_fn(|k|a[k]+(b[k]-a[k])*t));}
        if db>=0.{out.push(b);}a=b;da=db;
    }out
}
fn portal_polygon(poly:Vec<Row>,camera:V,source:V,planes:&[V])->Vec<Row> {
    let side=(source[2]-camera[2]).signum();
    let mut polygon=clip(poly,[0.,0.,side],source);
    for n in planes {polygon=clip(polygon,*n,camera);if polygon.is_empty(){break;}}
    polygon
}
/// Project remote site geometry into the aperture, compressing only its depth
/// interval to the portal plane. Foreground local geometry still occludes it.
/// This performs no world switch, recursive render or texture/readback work.
pub(crate) fn portal_view(site:&crate::theatre::laboratory::Site,origin:V,view:&Value,entities:&std::collections::HashMap<u64,std::sync::Arc<crate::base_entity::Entity>>)->Result<Vec<[f32;24]>,String> {
    if view["laboratory_portals"]!=true {return Ok(Vec::new());}
    let camera=sub(vector(&view["position"])?,origin);let mut output=Vec::new();
    let mut local=view.clone();local["position"]=json!([0.,0.,0.]);local["two_sided"]=json!(true);
    let projector=projection::Projector::new(&local);
    for (source,destination,mesh) in [(site.lab_portal,site.zoo_portal,&site.zoo_vertices),(site.zoo_portal,site.lab_portal,&site.lab_vertices)] {
        if length(sub(source,camera))>28. || (source[2]-camera[2]).abs()<0.08 {continue;}
        let ring:Vec<V>=(0..32).map(|i|{let a=std::f64::consts::TAU*i as f64/32.;add(source,[1.68*a.cos(),1.68*a.sin(),0.])}).collect();
        let planes:Vec<V>=(0..ring.len()).map(|i|{let mut n=unit(cross(sub(ring[i],camera),sub(ring[(i+1)%ring.len()],camera)));if dot(n,sub(source,camera))<0.{n=mul(n,-1.);}n}).collect();
        // Opaque far color is restricted to the exact same circular aperture.
        for i in 0..ring.len() {
            let rows=[source,ring[i],ring[(i+1)%ring.len()]].map(|p|{let p=sub(p,camera);[p[0]as f32,p[1]as f32,p[2]as f32,0.32,0.49,0.59]});
            if let Some(t)=projector.triangle(&rows){if projection::in_frustum(&t){output.push(t);}}
        }
        let mut remote:Vec<[f32;6]>=mesh.iter().map(|p|[p[0],p[1],p[2],p[3]*0.82,p[4]*0.82,p[5]*0.82]).collect();
        for item in view["instances"].as_array().into_iter().flatten().filter(|i|i["laboratory"]==true) {
            let actor=sub(vector(&item["origin"])?,origin);
            if (actor[0]-destination[0]).abs()>40. || (actor[2]-destination[2]).abs()>40. {continue;}
            if let Some(entity)=item["entity"].as_u64().and_then(|id|entities.get(&id)) {
                if let crate::base_entity::Appearance::Visual{vertices,..}=&entity.appearance {
                    let mut vertices=vertices.clone();if item["prismasqueek"]==true{shade_mouse(&mut vertices,item,view)?;}
                    for mut p in vertices {for k in 0..3{p[k]+=actor[k]as f32;}remote.push(p);}
                }
            }
        }
        for tri in remote.chunks_exact(3) {
            let poly=tri.iter().map(|r|{let p=add(source,[-(r[0]as f64-destination[0]),r[1]as f64-destination[1],-(r[2]as f64-destination[2])]);[p[0],p[1],p[2],r[3]as f64,r[4]as f64,r[5]as f64]}).collect();
            let polygon=portal_polygon(poly,camera,source,&planes);
            for i in 1..polygon.len().saturating_sub(1) {
                let rows=[polygon[0],polygon[i],polygon[i+1]].map(|r|{
                    let p=[r[0],r[1],r[2]];let delta=sub(p,camera);let distance=length(delta);
                    let scale=(source[2]-camera[2])/delta[2]*(1.-0.02/(1.+distance/50.));let p=mul(delta,scale);
                    [p[0]as f32,p[1]as f32,p[2]as f32,r[3]as f32,r[4]as f32,r[5]as f32]
                });
                if let Some(t)=projector.triangle(&rows){if projection::in_frustum(&t){output.push(t);}}
                if output.len()>24_000{return Err("laboratory portal geometry budget exceeded".into());}
            }
        }
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn clipping_interpolates_and_preserves_aperture_halfspace(){let p=vec![[-1.,0.,0.,0.,0.,0.],[1.,0.,0.,1.,1.,1.],[0.,1.,0.,0.5,0.5,0.5]];let out=clip(p,[1.,0.,0.],[0.;3]);assert_eq!(out.len(),4);assert!(out.iter().all(|p|p[0]>=0.));assert!(out.iter().any(|p|p[3]==0.5));}
}
