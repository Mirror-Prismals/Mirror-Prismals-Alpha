//! Blender-authored flumes and landscaped grotto; all positions use venue metres.
use super::*;
use crate::audio::cross;
#[derive(Clone)]
struct Face { points:[V;3], min:V, max:V }
pub(crate) struct Park {
    pub offset:V,
    faces:Vec<Face>,
    pub rides:Vec<Vec<V>>,
    pub pools:Vec<(V,V)>,
    river:Vec<(V,V)>,
    features:Vec<(V,V,f64)>,
    bins:std::collections::HashMap<[i32;3],Vec<usize>>,
    large:Vec<usize>,
}

impl Park {
    /// Static supplementary architecture uses the same swept capsule solver
    /// and triangle broadphase as the waterpark, without fabricating rides.
    pub(crate) fn collision_mesh(triangles:Vec<[V;3]>)->Self {
        let faces:Vec<_>=triangles.into_iter().map(|points| {
            let min=std::array::from_fn(|i|points.iter().map(|p|p[i]).fold(f64::INFINITY,f64::min));
            let max=std::array::from_fn(|i|points.iter().map(|p|p[i]).fold(f64::NEG_INFINITY,f64::max));
            Face{points,min,max}
        }).collect();
        let mut bins=std::collections::HashMap::<[i32;3],Vec<usize>>::new();let mut large=Vec::new();
        for (index,face) in faces.iter().enumerate(){
            let a=face.min.map(|x|(x/4.).floor() as i32);let b=face.max.map(|x|(x/4.).floor() as i32);
            if (0..3).map(|i|(b[i]-a[i]+1) as usize).product::<usize>()>512 {large.push(index);continue;}
            for x in a[0]..=b[0]{for y in a[1]..=b[1]{for z in a[2]..=b[2]{bins.entry([x,y,z]).or_default().push(index);}}}
        }
        Self{offset:[0.;3],faces,rides:Vec::new(),pools:Vec::new(),river:Vec::new(),features:Vec::new(),bins,large}
    }
    pub(crate) fn extend_collision(&mut self,triangles:Vec<[V;3]>) {
        let all=self.faces.iter().map(|f|f.points).chain(triangles).collect();
        let mesh=Self::collision_mesh(all);self.faces=mesh.faces;self.bins=mesh.bins;self.large=mesh.large;
    }
    pub fn install(root:&Path, venue:&mut Venue, offset:V)->Result<Self,String> {
        let path=root.join("Procedures/Assets/Waterpark/waterpark.json");
        let bytes=std::fs::read(path).map_err(|e|format!("waterpark asset: {e}"))?;
        if bytes.len()>48*1024*1024{return Err("waterpark asset exceeds budget".into());}
        let data:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        if data["schema_version"]!=1{return Err("unsupported waterpark asset".into());}
        let vertices:Vec<[f32;7]>=serde_json::from_value(data["vertices"].clone()).map_err(|e|e.to_string())?;
        if vertices.len()%3!=0 || vertices.len()>360_000 || vertices.iter().flatten().any(|v|!v.is_finite()) {return Err("invalid waterpark mesh".into());}
        let triangles:Vec<[V;3]>=serde_json::from_value(data["collision"].clone()).map_err(|e|e.to_string())?;
        if triangles.len()>110_000 || triangles.iter().flatten().flatten().any(|v|!v.is_finite()) {return Err("invalid waterpark collision".into());}
        let mut faces=Vec::with_capacity(triangles.len());
        for t in triangles {
            let points=t.map(|p|add(p,offset));
            if length(cross(sub(points[1],points[0]),sub(points[2],points[0])))<1e-9 {continue;}
            let min=std::array::from_fn(|i|points.iter().map(|p|p[i]).fold(f64::INFINITY,f64::min));
            let max=std::array::from_fn(|i|points.iter().map(|p|p[i]).fold(f64::NEG_INFINITY,f64::max));
            faces.push(Face{points,min,max});
        }
        let mut rides=Vec::new();
        for row in data["rides"].as_array().filter(|r|(2..=4).contains(&r.len())).ok_or("bounded park rides required")? {
            let points:Vec<V>=serde_json::from_value(row["points"].clone()).map_err(|e|e.to_string())?;
            if points.len()<2 || points.len()>2048 || points.iter().flatten().any(|v|!v.is_finite()) || points.windows(2).any(|p|length(sub(p[1],p[0]))<1e-6){return Err("invalid ride path".into());}
            rides.push(points.into_iter().map(|p|add(p,offset)).collect());
        }
        let mut pools=Vec::new();
        for row in data["pools"].as_array().filter(|r|r.len()<=8 && r.len()>=2).ok_or("bounded park pools required")? {
            let min=add(vector(&row["min"] )?,offset);let max=add(vector(&row["max"] )?,offset);
            if (0..3).any(|i|max[i]<=min[i]){return Err("invalid pool bounds".into());}pools.push((min,max));
        }
        for v in vertices {venue.vertices.push([v[0]+offset[0] as f32,v[1]+offset[1] as f32,v[2]+offset[2] as f32,v[3],v[4],v[5],v[6]]);}
        // Acoustic traces share the actual authored shell. Collision keeps its
        // own broadphase bounds and never rebuilds triangles during interaction.
        venue.acoustic_triangles.extend(faces.iter().map(|f|f.points));
        let mut features=Vec::new();
        for row in data["water_features"].as_array().ok_or("water features required")? {
            if features.len()>=256{return Err("water feature budget".into());}
            let width=row["width"].as_f64().filter(|w|w.is_finite() && (0.02..=1.).contains(w)).ok_or("invalid jet width")?;
            features.push((add(vector(&row["start"])?,offset),add(vector(&row["end"])?,offset),width));
        }
        let mut bins=std::collections::HashMap::<[i32;3],Vec<usize>>::new();let mut large=Vec::new();
        for (index,face) in faces.iter().enumerate() {
            let a=face.min.map(|x|(x/4.).floor() as i32);let b=face.max.map(|x|(x/4.).floor() as i32);
            if (0..3).map(|i|(b[i]-a[i]+1) as usize).product::<usize>()>512 {large.push(index);continue;}
            for x in a[0]..=b[0]{for y in a[1]..=b[1]{for z in a[2]..=b[2]{bins.entry([x,y,z]).or_default().push(index);}}}
        }
        let mut river=Vec::new();
        if let Some(rows)=data["lazy_river"].as_array() {
            if rows.len()!=4{return Err("four lazy river reaches required".into());}
            for row in rows {let a=add(vector(&row[0])?,offset);let b=add(vector(&row[1])?,offset);if (0..3).any(|i|b[i]<=a[i]){return Err("invalid river reach".into());}river.push((a,b));}
        }
        Ok(Self{offset,faces,rides,pools,river,features,bins,large})
    }

    pub(crate) fn packet(&self)->Value{json!({"offset":self.offset,"collision":self.faces.iter().map(|f|f.points).collect::<Vec<_>>(),"rides":self.rides,"pools":self.pools,"river":self.river,"features":self.features})}
}
pub(crate) fn theatre_origin()->V {
    let mut highest=crate::terrain::height([0.,1.,0.]);
    for x in -8..=8 {for z in -8..=8 {if x*x+z*z<=64 {
        highest=highest.max(crate::terrain::height(unit([x as f64*10.,crate::terrain::RADIUS,z as f64*10.])));
    }}}
    [0.,crate::terrain::RADIUS+highest+0.5,0.]
}
pub(crate) fn site_offset(theatre_origin:V)->V {
    let mut highest=0f64;
    for x in (-80..=80).step_by(10) {for z in (-330..=-165).step_by(10) {
        let p=[x as f64,crate::terrain::RADIUS,z as f64];let n=unit(p);
        highest=highest.max(n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-theatre_origin[1]);
    }}
    [0.,highest+14.,-235.]
}
