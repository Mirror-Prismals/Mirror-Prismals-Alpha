//! Bounded native review of the production sky and unchanged cloud compositor.
use super::Session;
use serde_json::json;
use std::path::Path;

pub(super) fn run(root: &Path, output: &Path, backend: &str) -> Result<(), String> {
    use crate::base_system::layer_four::{atmosphere::Lighting, cloud_system};
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    let entity = crate::base_entity::Entity::from_spec(1, &json!({"kind":"visual","shader":"planet_surface","vertices":[[-1.,-1.,0.,1.,1.,1.],[1.,-1.,0.,1.,1.,1.],[0.,1.,0.,1.,1.,1.]]}))?;
    let mut session = Session::prepare(root, output, backend, &entity)?;
    session.environment("planet_surface");
    session.texture(&[1,0,0,0,1,0,0,0,255,255,255,255])?;
    let mut cases:Vec<(String,f64,f64,f64,bool,f64)> = [
        ("midnight", 0., 0., 0.65, false),
        ("midnight-east", 0., 1.57, 0.65, false),
        ("midnight-zenith", 0., 0., 1.50, false),
        ("midnight-clouds", 0., 0., 0.65, true),
        ("midnight-clouds-hidden", 0., 0., 0.65, true),
        ("midnight-clouds-restored", 0., 0., 0.65, true),
        ("dawn", 5.5, 0., 0.65, false),
        ("dawn-clouds", 5.5, 0., 0.18, true),
        ("noon-clouds", 12., 0., 0.65, true),
        ("noon-clouds-zenith", 12., 1.57, 1.50, true),
        ("noon", 12., 0., 0.65, false),
        ("before-midnight", 23.9999, 0., 0.65, false),
    ].into_iter().map(|(n,h,y,p,c)|(n.to_owned(),h,y,p,c,0.)).collect();
    cases.extend([
        ("midnight-t0500".into(),0.,0.,0.65,false,0.5),
        ("midnight-t2000".into(),0.,0.,0.65,false,2.),
        ("midnight-t8000".into(),0.,0.,0.65,false,8.),
        ("noon-t8000".into(),12.,0.,0.65,false,8.),
    ]);
    if let Ok(count)=std::env::var("WORMWOOD_SKY_MOTION_FRAMES") {
        let count=count.parse::<usize>().unwrap_or(48).min(240);
        cases=(0..count).map(|i|(format!("motion-{i:03}"),0.,0.,0.65,false,i as f64/12.)).collect();
    }
    if std::env::var("WORMWOOD_CHECK_NIGHT_WATER").as_deref()==Ok("1") {
        cases=vec![("water-night-t0".into(),22.,0.,-0.10,false,0.),("water-night-t2".into(),22.,0.,-0.10,false,2.),("water-night-t8".into(),22.,0.,-0.10,false,8.),("water-night-away".into(),22.,1.57,-0.10,false,2.),("water-day".into(),12.,0.,-0.10,false,2.)];
    }
    let aspect=std::env::var("WORMWOOD_SKY_CAPTURE_SIZE").ok()
        .and_then(|s|{let (w,h)=s.split_once('x')?;Some(w.parse::<f64>().ok()?/h.parse::<f64>().ok()?)})
        .unwrap_or(1.5);
    let mut reports=Vec::new();
    for (name, hour, yaw, pitch, clouds, time) in cases {
        let mut view = json!({"entity":1,"time":time,"position":[0.,6371002.,0.],"yaw":yaw,"pitch":pitch,"aspect":aspect,"day_night":{"fraction":hour/24.},"calendar":{"unix_seconds":1794441600.,"day_of_year":316.}});
        if clouds { view["clouds"] = cloud_system::dispatch(&view)?; }
        view["hide_clouds"] = json!(name == "midnight-clouds-hidden");
        let triangles = Lighting::from_view(&view).sky(&view);
        session.table_eye(&view)?;
        session.set_batch(&triangles)?;
        // Optional water study uses the production shader, upload and sky lighting
        // at eye level. A flat finite plane isolates optical changes from terrain.
        let mut packets=json!([]);
        if std::env::var("WORMWOOD_CHECK_NIGHT_WATER").as_deref()==Ok("1") {
            use crate::water::{math::Frame,surface_mesh::{Mesh,Vertex}};
            let origin=[0.,crate::terrain::RADIUS,0.];
            let frame=Frame::radial(origin,[0.,0.,-1.]);
            let mut mesh=Mesh::default();
            let n=41usize;
            for j in 0..n {for i in 0..n {
                let x=(i as f64-20.)*25.;let z=(j as f64-20.)*25.;
                let position=[x,origin[1],z];let chart=crate::water::surface_mesh::chart().local(position);
                mesh.vertices.push(Vertex{position,normal:[0.,1.,0.],geometric:[0.,1.,0.],axis:[0.,1.,0.],uv:[chart[0],chart[2]],flow:[0.;2],depth:12.,thickness:12.,class:0,flags:0});
            }}
            for j in 0..n-1 {for i in 0..n-1 {let a=(j*n+i) as u32;mesh.indices.extend([a,a+n as u32,a+1,a+1,a+n as u32,a+n as u32+1]);}}
            let light=Lighting::from_view(&view);
            let mut packet=crate::water::runtime::mesh_packet(frame,&mesh);
            packet["optics"]=json!({"time":time,"murkiness":0.1,"sky_color_intensity":1.,"neutral_reflection_intensity":0.,"sky_top":crate::base_system::layer_four::atmosphere::palette(hour/24.,0.),"sky_bottom":crate::base_system::layer_four::atmosphere::palette(hour/24.,1.),"light":light.primary,"night_factor":1.-light.daylight,"planar_reflection":false,"micro_phase":[0.,0.,0.],"mean_height":0.});
            packet["ripples"]=json!([]);packets=json!([packet]);
        }
        session.set_water(root, &packets, &view, &triangles)?;
        session.capture_next();
        let report=session.pump(true, true)?;
        std::fs::copy(output.join(format!("triangle-{backend}.ppm")), output.join(format!("{name}.ppm"))).map_err(|e| e.to_string())?;
        reports.push(json!({"name":name,"frame":report,"hour":hour,"time":time,"clouds":clouds,"hide_clouds":view["hide_clouds"]}));
    }
    session.finish()?;
    std::fs::write(output.join("review.json"),serde_json::to_vec_pretty(&reports).unwrap()).map_err(|e|e.to_string())?;
    Ok(())
}
