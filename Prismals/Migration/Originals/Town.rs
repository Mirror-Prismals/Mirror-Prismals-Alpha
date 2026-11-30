//! Offline Blender neighborhood; native colour triangles and explicit solid envelopes.
use super::*;
pub(crate) const CENTER: V = [125.,0.,-125.];
impl Venue {
    pub fn add_town(&mut self, root:&Path, world_origin:V)->Result<(),String> {
        let data=read(root,"Procedures/Assets/Town/town.json")?;
        if data["schema_version"]!=1 {return Err("unsupported town asset".into());}
        let vertices:Vec<[f32;7]>=serde_json::from_value(data["vertices"].clone()).map_err(|e|e.to_string())?;
        if vertices.is_empty() || vertices.len()%3!=0 || vertices.len()>90_000 || vertices.iter().flatten().any(|v|!v.is_finite()) {return Err("invalid town mesh".into());}
        // Raise the complete site above the actual continuous ground, including
        // its foundation thickness. No terrain replacement or hidden excavation.
        let ground=|x:f64,z:f64| {let n=unit(add(world_origin,[x,0.,z]));n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-world_origin[1]};
        let mut height=f64::NEG_INFINITY;
        for x in (70..=180).step_by(2) {for z in (-175..=-75).step_by(2) {height=height.max(ground(x as f64,z as f64)+2.5);}}
        let road_y=self.ramps.iter().filter_map(|r|r.height(0.,CENTER[2])).fold(f64::NEG_INFINITY,f64::max);
        if !road_y.is_finite(){return Err("town requires the existing park approach".into());}
        height=height.max(road_y);
        // Short stepped branch leaves the graded park road at its eastern edge.
        // Bound every rise below the existing 0.36 m step allowance.
        let steps=((height-road_y)/0.12).ceil().max(144.) as usize;
        if steps>2048{return Err("town approach exceeds safe step budget".into());}
        for i in 0..steps {
            let t=(i+1) as f64/steps as f64;let width=72./steps as f64;
            let top=road_y+(height-road_y)*t;
            self.box_mesh([3.+(i as f64+0.5)*width,top-0.15,CENTER[2]],[width+0.001,0.3,5.],[0.53,0.50,0.43],0.,true);
        }
        let offset=[CENTER[0],height,CENTER[2]];
        for triangle in vertices.chunks_exact(3) {
            let points=std::array::from_fn(|i|add(offset,[triangle[i][0] as f64,triangle[i][1] as f64,triangle[i][2] as f64]));
            for v in triangle {self.vertices.push([v[0]+offset[0] as f32,v[1]+offset[1] as f32,v[2]+offset[2] as f32,v[3],v[4],v[5],0.]);}
            // Rounded Blender exports may collapse decorative seam faces.
            if length(crate::audio::cross(sub(points[1],points[0]),sub(points[2],points[0])))>=1e-10 {self.acoustic_triangles.push(points);}
        }
        let solids=data["solids"].as_array().filter(|a|a.len()<=2048).ok_or("invalid town solids")?;
        for row in solids {
            let center=add(offset,vector(&row["center"])?);let size=vector(&row["size"])?;
            if size.iter().any(|v|*v<=0. || *v>150.) {return Err("invalid town solid dimensions".into());}
            self.solids.push(Solid{center,size,yaw:0.});
        }
        if self.vertices.len()/3>MAX_TRIANGLES {return Err("town exceeds shared venue geometry budget".into());}
        self.revision=self.revision.wrapping_add(1);
        self.acoustic=Snapshot::parse(&self.geometry_snapshot([0.;3]))?;
        Ok(())
    }
}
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
