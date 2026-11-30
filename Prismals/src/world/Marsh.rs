//! One authored town wetland; no biome classification or runtime asset generation.
use super::*;
pub(crate) const CENTER: V = [240.,0.,270.];
pub(crate) fn clearings()->Vec<(V,f64)> {
    let mut out=Vec::new();
    for x in (160..=320).step_by(16) {for z in (184..=336).step_by(16) {
        out.push(([x as f64,crate::terrain::RADIUS,z as f64],13.));
    }}
    for z in (152..=184).step_by(8) {out.push(([240.,crate::terrain::RADIUS,z as f64],7.));}
    out
}
impl Venue {
    pub(crate) fn add_marsh(&mut self,root:&Path,origin:V,road:f64)->Result<f64,String> {
        let data=read(root,"Procedures/Assets/Town/marsh.json")?;
        if data["schema_version"]!=1 {return Err("unsupported marsh asset".into());}
        let vertices:Vec<[f32;7]>=serde_json::from_value(data["vertices"].clone()).map_err(|e|e.to_string())?;
        if vertices.is_empty() || vertices.len()%3!=0 || vertices.len()>90_000 || vertices.iter().flatten().any(|v|!v.is_finite()) {return Err("invalid marsh mesh".into());}
        let mut floor=road;
        for x in (168..=312).step_by(2) {for z in (145..=328).step_by(2) {
            let n=unit(add(origin,[x as f64,0.,z as f64]));
            floor=floor.max(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]+1.4);
        }}
        // Raised contained basin hides no excavation. A bounded stepped path
        // connects the northern esplanade to the pavilion's southern landing.
        let top=floor+1.2;let steps=((top-road)/0.12).ceil().max(92.) as usize;
        if steps>2048 {return Err("marsh entrance exceeds step budget".into());}
        for i in 0..steps {
            let w=46./steps as f64;let y=road+(top-road)*(i+1) as f64/steps as f64;
            self.box_mesh([240.,y-0.3,145.+(i as f64+0.5)*w],[4.,0.6,w+0.002],STONE,0.,true);
        }
        // Support the entire authored bed above continuous terrain.
        self.box_mesh([240.,floor-1.,270.],[144.,2.,116.],[0.23,0.25,0.12],0.,true);
        for v in vertices {self.vertices.push([v[0]+240.,v[1]+floor as f32,v[2]+270.,v[3],v[4],v[5],v[6]]);}
        let rows=data["solids"].as_array().filter(|a|a.len()<2048).ok_or("invalid marsh solids")?;
        for row in rows {
            let center=add([240.,floor,270.],vector(&row["center"])?);let size=vector(&row["size"])?;
            if size.iter().any(|v|*v<=0. || *v>150.) {return Err("invalid marsh solid".into());}
            self.solids.push(Solid{center,size,yaw:0.});
        }
        if self.vertices.len()/3>MAX_TRIANGLES {return Err("marsh exceeds shared venue budget".into());}
        self.revision=self.revision.wrapping_add(1);
        
        Ok(floor)
    }
}
