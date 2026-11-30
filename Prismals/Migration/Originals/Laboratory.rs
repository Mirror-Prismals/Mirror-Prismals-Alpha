//! Surveyed town laboratory, temporary zoo and paired yarn installation.
use super::*;
#[derive(Clone, Debug)]
pub(crate) struct Site {
    pub lab: V,
    pub zoo: V,
    pub lab_portal: V,
    pub zoo_portal: V,
    pub lab_vertices: Vec<[f32;7]>,
    pub zoo_vertices: Vec<[f32;7]>,
}
impl Site {
    pub fn contains_lab(&self,p:V)->bool {
        (p[0]-self.lab[0]).abs()<14.8 && p[2]>self.lab[2]-10.5 && p[2]<self.lab[2]+11.5 && p[1]>self.lab[1] && p[1]<self.lab[1]+7.5
    }
    pub fn researcher(&self)->V {add(self.lab,[-3.,0.8,3.])}
    pub fn mouse_start(&self)->V {add(self.lab,[-1.,0.,3.])}
    pub fn zoo_home(&self)->V {add(self.zoo,[-6.,0.,4.])}
}
fn ground(origin:V,x:f64,z:f64)->f64 {
    let n=unit(add(origin,[x,0.,z]));n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]
}
impl Venue {
    pub(crate) fn add_laboratory(&mut self,root:&Path,origin:V)->Result<(),String> {
        let data=read(root,"Procedures/Assets/Laboratory/sites.json")?;
        if data["schema_version"]!=1 {return Err("unsupported laboratory asset".into());}
        let mut centers=Vec::new();let mut meshes=Vec::new();
        // Separate from Wren Lane, the greenhouse foundation and Crescent lots.
        for (name,mut center,size) in [("laboratory",[205.,0.,-175.],[32.,0.,24.]),("zoo",[280.,0.,-170.],[44.,0.,44.])] {
            let start=self.vertices.len();
            let entrance=[center[0],0.,center[2]-size[2]/2.];
            let road=self.vertices.chunks_exact(3).filter(|t|(t[0][3]-0.105).abs()<0.001 && (t[0][4]-0.12).abs()<0.001)
                .map(|t|std::array::from_fn(|i|(t[0][i]as f64+t[1][i]as f64+t[2][i]as f64)/3.))
                .min_by(|a:&V,b:&V|((a[0]-entrance[0]).hypot(a[2]-entrance[2])).total_cmp(&((b[0]-entrance[0]).hypot(b[2]-entrance[2]))))
                .ok_or("laboratory requires town road")?;
            let mut low=f64::INFINITY;let mut high=road[1]+0.15;
            for x in 0..=16 {for z in 0..=16 {let h=ground(origin,center[0]+size[0]*(x as f64/16.-0.5),center[2]+size[2]*(z as f64/16.-0.5));low=low.min(h);high=high.max(h+0.35);}}
            center[1]=high;
            self.box_mesh([center[0],(low-1.+high-0.2)/2.,center[2]],[size[0],high-0.2-low+1.,size[2]],[0.45,0.43,0.37],0.,true);
            // One graded walkway uses the existing continuous Ramp contact,
            // avoiding hundreds of redundant stair solids in the town budget.
            let (z,y)=if road[2]<entrance[2] {([road[2],entrance[2]],[road[1]+0.015,high+0.015])}
                else {([entrance[2],road[2]],[high+0.015,road[1]+0.015])};
            if z[1]-z[0]>0.05 {
                self.ramp(Ramp{x:[road[0].min(entrance[0])-2.,road[0].max(entrance[0])+2.],z,y},[0.52,0.49,0.40]);
            }
            let rows:Vec<[f32;7]>=serde_json::from_value(data["sites"][name]["vertices"].clone()).map_err(|e|e.to_string())?;
            if rows.is_empty()||rows.len()%3!=0||rows.len()>60_000||rows.iter().flatten().any(|n|!n.is_finite()) {return Err("invalid laboratory site mesh".into());}
            let shifted:Vec<[f32;7]>=rows.into_iter().map(|mut v|{for k in 0..3{v[k]+=center[k]as f32;}v}).collect();
            // Opaque authored boxes are already exact acoustic solids. Fine
            // yarn, lettering and trim do not need duplicate acoustic faces.
            let mut visible:Vec<_>=self.vertices.drain(start..).collect();
            visible.extend_from_slice(&shifted);
            if visible.len()>60_000 {return Err("laboratory site geometry exceeds budget".into());}
            for row in data["sites"][name]["solids"].as_array().filter(|a|a.len()<256).ok_or("laboratory solids missing")? {
                let size=vector(&row["size"])?;
                if size.iter().any(|n|*n<=0.||*n>64.){return Err("invalid laboratory solid".into());}
                self.solids.push(Solid{center:add(center,vector(&row["center"])?),size,yaw:0.});
            }
            centers.push(center);meshes.push(visible);
        }
        self.laboratory=Some(std::sync::Arc::new(Site{lab:centers[0],zoo:centers[1],lab_portal:add(centers[0],[8.,1.8,7.]),zoo_portal:add(centers[1],[0.,1.8,17.]),lab_vertices:meshes.remove(0),zoo_vertices:meshes.remove(0)}));
        if self.vertices.len()/3>MAX_TRIANGLES {return Err("laboratory exceeds venue triangle budget".into());}
        self.revision=self.revision.wrapping_add(1);self.acoustic=Snapshot::parse(&self.geometry_snapshot([0.;3]))?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn laboratory_doorway_and_zoo_have_supported_walkable_floors() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR"));let mut v=load(root).unwrap();let origin=waterpark::theatre_origin();
        let n=unit([0.,crate::terrain::RADIUS,-94.]);let outside=(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]).min(0.);
        v.add_approach(outside).unwrap();v.add_waterpark(root,waterpark::site_offset(origin),outside,origin).unwrap();v.add_town(root,origin).unwrap();
        let civic=v.add_civic_buildings(root,origin,outside).unwrap();v.add_marsh(root,origin,civic).unwrap();v.add_plan(root,origin,civic).unwrap();v.add_laboratory(root,origin).unwrap();
        let site=v.laboratory.clone().unwrap();assert!(v.vertices.len()/3<=MAX_TRIANGLES);
        let mut p=add(site.lab,[0.,2.,-13.]);
        for _ in 0..80 {p=v.resolve_body(p,add(p,[0.,-0.04,0.1]),2.).0;}
        assert!(p[2]>site.lab[2]-7.,"lab entrance blocked: {p:?}");assert!((p[1]-site.lab[1]-2.).abs()<0.25,"lab unsupported: {p:?}");
        let wall=add(site.lab,[10.,2.,-13.]);let blocked=v.resolve_body(wall,add(wall,[0.,0.,2.]),2.).0;assert!(blocked[2]<site.lab[2]-11.5,"front wall leaked");
        let p=add(site.zoo,[0.,2.,0.]);let q=v.resolve_body(p,add(p,[0.,-0.1,0.]),2.).0;assert!((q[1]-p[1]).abs()<0.1,"zoo unsupported");
    }
}
