//! Metric church and greenhouse commissary, exported offline from Blender.
use super::*;
pub(crate) const STORE:V=[330.,0.,0.];
pub(crate) const CHURCH:V=[-240.,0.,0.];
pub(crate) const STORE_SIZE:V=[304.,18.,240.];
pub(crate) fn clearings()->Vec<(V,f64)> {
    let mut out=Vec::new();
    // Roads run north of the separate Wren Lane neighborhood.
    for x in (-310..=500).step_by(20) {out.push(([x as f64,crate::terrain::RADIUS,145.],18.));}
    for (c,w,d) in [(STORE,324,260),(CHURCH,140,220),([-80.,0.,244.],430,140)] {
        for x in (-w/2..=w/2).step_by(20) {for z in (-d/2..=d/2).step_by(20) {
            out.push(([c[0]+x as f64,crate::terrain::RADIUS,c[2]+z as f64],19.));
        }}
    }
    for z in (-140..=145).step_by(15) {out.push(([-100.,crate::terrain::RADIUS,z as f64],17.));}
    out
}
fn ground(origin:V,x:f64,z:f64)->f64 {
    let n=unit(add(origin,[x,0.,z]));n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]
}
impl Venue {
    pub(crate) fn add_civic_buildings(&mut self,root:&Path,origin:V,approach:f64)->Result<f64,String> {
        let data=read(root,"Procedures/Assets/Town/civic.json")?;
        if data["schema_version"]!=1 {return Err("unsupported civic asset".into());}
        let vertices:Vec<[f32;7]>=serde_json::from_value(data["vertices"].clone()).map_err(|e|e.to_string())?;
        if vertices.is_empty() || vertices.len()%3!=0 || vertices.len()>150_000 || vertices.iter().flatten().any(|v|!v.is_finite()) {return Err("invalid civic mesh".into());}
        // Join the actual graded park road at this junction, not its distant
        // theatre endpoint.
        let approach=self.ramps.iter().filter_map(|r|r.height(0.,-140.)).reduce(f64::max).unwrap_or(approach);
        let (mut high,mut low)=(approach,approach);
        // Survey foundations and the northern road, preserving continuous ground.
        for (x0,x1,z0,z1) in [(168,492,-132,162),(-310,-170,-110,162),(-115,-85,-152,162),(-290,145,168,302)] {
            for x in (x0..=x1).step_by(3) {for z in (z0..=z1).step_by(3) {
                let h=ground(origin,x as f64,z as f64);high=high.max(h);low=low.min(h);
            }}
        }
        for x in (-310..=492).step_by(3) {for z in [135.,145.,155.] {let h=ground(origin,x as f64,z);high=high.max(h);low=low.min(h);}}
        let floor=high+1.;let depth=floor-low+2.;
        for (center,size) in [(STORE,[316.,0.,252.]),(CHURCH,[136.,0.,196.]),([-80.,0.,235.],[430.,0.,134.]),([91.,0.,145.],[802.,0.,20.]),([-100.,0.,-3.5],[20.,0.,277.])] {
            let top_offset=if center==STORE || center==CHURCH || center[2]>160. {-0.25}else{0.};
            self.box_mesh([center[0],floor-depth*0.5+top_offset,center[2]],[size[0],depth,size[2]],[0.45,0.43,0.37],0.,true);
        }
        // Side branch from the existing theatre approach, followed by a northern
        // esplanade; it avoids both the theatre and the Wren Lane foundations.
        let steps=((floor-approach)/0.15).ceil().max(120.) as usize;
        if steps>4096 {return Err("civic approach exceeds step budget".into());}
        for i in 0..steps {let w=100./steps as f64;let h=approach+(floor-approach)*(i+1) as f64/steps as f64;
            self.box_mesh([-(i as f64+0.5)*w,h-depth*0.5,-140.],[w+0.002,depth,8.],STONE,0.,true);
        }
        // Paths around the buildings connect north esplanade to south entrances.
        for (x,z,width,length) in [(-318.,2.,8.,286.),(162.,8.,8.,274.),(-279.,-101.,86.,10.),(246.,-130.,176.,10.),(-240.,121.,16.,48.),(330.,137.,16.,26.)] {
            self.box_mesh([x,floor-depth*0.5,z],[width,depth,length],[0.45,0.43,0.37],0.,true);
        }
        for triangle in vertices.chunks_exact(3) {
            for v in triangle {self.vertices.push([v[0],v[1]+floor as f32,v[2],v[3],v[4],v[5],v[6]]);}
        }
        // Keep merchandise and decorative ribs out of the acoustic triangle
        // budget. Physical walls/floors/shelves below are volumetric solids;
        // the folded church roof supplies explicit surface triangles.
        for side in [-1.,1.] {
            let profile=[(52.,36.),(39.,45.),(24.,54.),(10.,59.),(0.,61.)];
            for pair in profile.windows(2) {
                let p=[[-240.+side*pair[0].0,floor+pair[0].1,-92.],[-240.+side*pair[1].0,floor+pair[1].1,-92.],[-240.+side*pair[1].0,floor+pair[1].1,92.],[-240.+side*pair[0].0,floor+pair[0].1,92.]];
                self.acoustic_triangles.push([p[0],p[1],p[2]]);self.acoustic_triangles.push([p[0],p[2],p[3]]);
            }
        }
        let rows=data["solids"].as_array().filter(|a|a.len()<4096).ok_or("invalid civic solids")?;
        for row in rows {
            let mut center=vector(&row["center"])?;center[1]+=floor;let size=vector(&row["size"])?;
            if size.iter().any(|v|*v<=0. || *v>400.) {return Err("invalid civic solid".into());}
            self.solids.push(Solid{center,size,yaw:0.});
        }
        if self.vertices.len()/3>MAX_TRIANGLES {return Err(format!("civic buildings exceed venue budget: {}",self.vertices.len()/3));}
        self.revision=self.revision.wrapping_add(1);self.acoustic=Snapshot::parse(&self.geometry_snapshot([0.;3]))?;
        Ok(floor)
    }
}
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
