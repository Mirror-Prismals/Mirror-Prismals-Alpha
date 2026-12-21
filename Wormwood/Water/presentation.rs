//! Immutable numeric water attributes shared by Entity snapshots and native scenes.
//! JSON is an explicit compatibility adapter, never the live mesh transport.
use super::math::Frame;
use serde_json::{Value, json};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub(crate) struct Packet {
    pub frame: Frame,
    pub rows: Arc<Vec<[[f64; 4]; 6]>>,
    pub indices: Arc<Vec<u32>>,
    pub optics: Value,
    pub ripples: Value,
}
/// Compact repeated wet corners once, before validation, scene publication
/// and conversion to native f32 vertices. Position is a lookup hint only.
/// Hard seams and signed zeros must survive in every attribute. Collisions
/// can miss reuse but never replace a different corner.
pub(crate) fn indexed_rows(rows:&[[[f64;4];6]], faces:&[u32])
    ->Result<(Vec<[[f64;4];6]>,Vec<u32>),String> {
    let mut unique:Vec<[[f64;4];6]>=Vec::with_capacity(faces.len()/2);
    let mut indices=Vec::with_capacity(faces.len());
    let mut slots=[u32::MAX;2048];
    for &id in faces {
        let row=rows.get(id as usize).ok_or("invalid water index")?;
        let [x,y,z,_]=row[0].map(f64::to_bits);
        let hash=(x ^ y.rotate_left(19) ^ z.rotate_left(37)).wrapping_mul(0x9e3779b97f4a7c15);
        let slot=&mut slots[(hash>>53) as usize];
        if !unique.get(*slot as usize).is_some_and(|p| {
            p.iter().zip(row).all(|(a,b)|a.map(f64::to_bits)==b.map(f64::to_bits))
        }) {
            *slot=unique.len() as u32;
            unique.push(*row);
        }
        indices.push(*slot);
    }
    Ok((unique,indices))
}

#[cfg(test)]
#[test]
fn indexed_water_preserves_triangle_order_and_attribute_seams() {
    let mut rows=vec![[[1.;4];6];5];
    rows[1][0][0]=2.;
    rows[2][5][3]=0.;
    rows[3][5][3]=-0.;
    rows[4][1][3]=0.7;
    let faces=[0,1,2,0,2,1,3,4,0];
    let (storage,indices)=indexed_rows(&rows,&faces).unwrap();
    assert!(storage.len()<faces.len());
    for (actual,wanted) in indices.iter().zip(faces) {
        assert_eq!(storage[*actual as usize].map(|v|v.map(f64::to_bits)),rows[wanted as usize].map(|v|v.map(f64::to_bits)));
    }
    assert!(indexed_rows(&rows,&[0,1,5]).is_err());
}
impl Packet {
    /// Deep terrain omits the exterior height field. Surface pools cannot be
    /// drawn through that missing domain; crossing descent sheets remain.
    pub(crate) fn retain_deep_surfaces(&mut self) {
        let indices=self.indices.chunks_exact(3).filter(|tri|tri.iter().any(|&i|{
            let p=self.rows[i as usize][0];
            let world=std::array::from_fn(|k|self.frame.origin[k]+p[k]);
            crate::terrain::underground::local(world)[1]< -18.
        })).flat_map(|tri|tri.iter().copied()).collect();
        self.indices=Arc::new(indices);
    }
    pub fn metadata(&self) -> Value {
        json!({"frame":{"origin":self.frame.origin,"right":self.frame.right,"up":self.frame.up,"forward":self.frame.forward},"optics":self.optics,"ripples":self.ripples})
    }
    pub fn json(&self) -> Value {
        let mut p = self.metadata();
        p["water_vertices"] = Value::Array(
            self.rows
                .iter()
                .map(|r| {
                    json!([
                        r[0],
                        r[1],
                        r[2],
                        r[3],
                        r[4],
                        [
                            json!(r[5][0]),
                            json!(r[5][1]),
                            json!(r[5][2] as u32),
                            json!(r[5][3] as u32)
                        ]
                    ])
                })
                .collect(),
        );
        p["water_indices"] = json!(self.indices.as_ref());
        p
    }
    pub fn parse(p: &Value) -> Result<Self, String> {
        let vector = |k: &str| {
            serde_json::from_value(p["frame"][k].clone())
                .map_err(|_| format!("water frame {k} required"))
        };
        Ok(Self {
            frame: Frame {
                origin: vector("origin")?,
                right: vector("right")?,
                up: vector("up")?,
                forward: vector("forward")?,
            },
            rows: Arc::new(
                serde_json::from_value(p["water_vertices"].clone())
                    .map_err(|_| "water rows required")?,
            ),
            indices: Arc::new(
                serde_json::from_value(p["water_indices"].clone())
                    .map_err(|_| "water indices required")?,
            ),
            optics: p["optics"].clone(),
            ripples: p["ripples"].clone(),
        })
    }
}
pub(crate) fn parse_collection(p: &Value) -> Result<Vec<Packet>, String> {
    if p.is_null() {
        return Ok(Vec::new());
    }
    p.as_array()
        .filter(|a| a.len() <= 8)
        .ok_or("bounded water packet array required")?
        .iter()
        .map(Packet::parse)
        .collect()
}
fn mesh_row(frame:Frame,p:&super::surface_mesh::Vertex)->[[f64;4];6] {
    mesh_row_with_cover(frame,p,1.-crate::terrain::underground::sky_exposure(p.position))
}
fn mesh_row_with_cover(frame:Frame,p:&super::surface_mesh::Vertex,cover:f64)->[[f64;4];6] {
            let a = super::math::sub(p.position, frame.origin);
            [
                [a[0], a[1], a[2], 1.],
                [p.normal[0], p.normal[1], p.normal[2], cover],
                [p.geometric[0], p.geometric[1], p.geometric[2], 0.],
                [p.axis[0], p.axis[1], p.axis[2], 0.],
                [p.uv[0], p.uv[1], p.flow[0], p.flow[1]],
                [p.depth, p.thickness, p.class as f64, p.flags as f64],
            ]
}
fn same_vertex_bits(a:&super::surface_mesh::Vertex,b:&super::surface_mesh::Vertex)->bool {
    a.position.map(f64::to_bits)==b.position.map(f64::to_bits)
        && a.normal.map(f64::to_bits)==b.normal.map(f64::to_bits)
        && a.geometric.map(f64::to_bits)==b.geometric.map(f64::to_bits)
        && a.axis.map(f64::to_bits)==b.axis.map(f64::to_bits)
        && a.uv.map(f64::to_bits)==b.uv.map(f64::to_bits)
        && a.flow.map(f64::to_bits)==b.flow.map(f64::to_bits)
        && a.depth.to_bits()==b.depth.to_bits()&&a.thickness.to_bits()==b.thickness.to_bits()
        && a.class==b.class&&a.flags==b.flags
}
pub(crate) fn mesh_rows(frame: Frame, mesh: &super::surface_mesh::Mesh) -> Vec<[[f64; 4]; 6]> {
    mesh.vertices.iter().map(|p|mesh_row(frame,p)).collect()
}
/// Reuse only exactly unchanged numeric inputs. Live waves and flumes still
/// update their changed vertices. Origin motion changes relative positions;
/// exposure depends on the exact world position alone.
#[derive(Default)]
pub(crate) struct MeshRowsCache {
    origin:Option<[f64;3]>,
    vertices:Vec<super::surface_mesh::Vertex>,
    rows:Vec<[[f64;4];6]>,
    // Exact world-position keys only. The table is cleared for each mesh, so
    // newly visible geometry never inherits stale cover from a prior frame.
    cover:std::collections::HashMap<[u64;3],f64>,
}
impl MeshRowsCache {
    pub(crate) fn update(&mut self,frame:Frame,mesh:&super::surface_mesh::Mesh)->&[[[f64;4];6]] {
        static MEMO:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
        let memo=*MEMO.get_or_init(||std::env::var("WORMWOOD_WATER_EXPOSURE_MEMO").as_deref()!=Ok("0"));
        self.update_with_memo(frame,mesh,memo)
    }
    fn update_with_memo(&mut self,frame:Frame,mesh:&super::surface_mesh::Mesh,memo:bool)->&[[[f64;4];6]] {
        let cache=super::hydrology::static_cache_enabled();
        let memo=memo&&cache;
        let moved=self.origin!=Some(frame.origin);
        if !cache||moved&&!memo {self.vertices.clear();self.rows.clear();}
        self.cover.clear();
        for (i,p) in mesh.vertices.iter().enumerate() {
            if i<self.vertices.len()&&(if memo{same_vertex_bits(&self.vertices[i],p)}else{self.vertices[i]==*p}) {
                // Every attribute except the relative position is independent
                // of the camera origin. Preserve it and perform the same
                // subtraction as mesh_row when the observer moves.
                if moved {let a=super::math::sub(p.position,frame.origin);self.rows[i][0]=[a[0],a[1],a[2],1.];}
                continue;
            }
            let row=if memo {
                let key=p.position.map(f64::to_bits);
                let previous=(i<self.vertices.len()&&self.vertices[i].position.map(f64::to_bits)==key)
                    .then(||self.rows[i][1][3]);
                let cover=*self.cover.entry(key).or_insert_with(||previous.unwrap_or_else(||1.-crate::terrain::underground::sky_exposure(p.position)));
                mesh_row_with_cover(frame,p,cover)
            }else{mesh_row(frame,p)};
            if i==self.vertices.len(){self.vertices.push(*p);self.rows.push(row);}
            else {self.vertices[i]=*p;self.rows[i]=row;}
        }
        self.vertices.truncate(mesh.vertices.len());self.rows.truncate(mesh.vertices.len());
        self.origin=Some(frame.origin);
        &self.rows
    }
}

#[cfg(test)] mod cave_water_tests {
 use super::*;
 fn assert_row_bits(actual:&[[[f64;4];6]],expected:&[[[f64;4];6]]) {
  assert_eq!(actual.len(),expected.len());
  for (i,(a,b)) in actual.iter().zip(expected).enumerate(){assert_eq!(a.map(|v|v.map(f64::to_bits)),b.map(|v|v.map(f64::to_bits)),"water row {i}");}
 }
 #[test] fn exposure_memo_preserves_bits_across_origins_attributes_and_topology() {
  let mut frame=super::super::surface_mesh::chart();
  let point=crate::terrain::underground::world([12.,0.,-40.]);
  let vertex=super::super::surface_mesh::Vertex{position:point,normal:[0.,1.,0.],geometric:[0.,1.,0.],axis:[0.,1.,0.],uv:[0.;2],flow:[0.;2],depth:1.,thickness:1.,class:2,flags:2};
  let mut mesh=super::super::surface_mesh::Mesh{vertices:vec![vertex;12],..Default::default()};
  // Positions may be shared while independent optical attributes differ.
  for (i,p) in mesh.vertices.iter_mut().enumerate(){p.uv=[i as f64,0.];p.flow=[0.,i as f64];}
  let mut memo=MeshRowsCache::default();
  let mut reference=MeshRowsCache::default();
  for step in 0..5 {
   frame.origin[0]+=0.25;frame.origin[2]-=0.5;
   if step==1 {mesh.vertices[0].normal=[0.1,1.,0.];mesh.vertices[3].uv=[-0.,1.];}
   if step==2 {mesh.vertices[2].position[1]-=3.;mesh.vertices[7].position[0]+=0.5;}
   if step==3 {mesh.vertices.drain(0..4);mesh.vertices.reverse();}
   assert_row_bits(memo.update_with_memo(frame,&mesh,true),&mesh_rows(frame,&mesh));
   assert_row_bits(memo.update_with_memo(frame,&mesh,true),reference.update_with_memo(frame,&mesh,false));
  }
  mesh.vertices.clear();assert!(memo.update_with_memo(frame,&mesh,true).is_empty());
  mesh.vertices.push(vertex);assert_row_bits(memo.update_with_memo(frame,&mesh,true),&mesh_rows(frame,&mesh));
 }
 #[test] #[ignore="explicit release CPU water row benchmark; no native FPS is inferred"]
 fn water_exposure_rows_benchmark() {
  use std::{hint::black_box,time::Instant};
  let r=crate::terrain::RADIUS;
  let mut bodies=super::super::bodies::State::parse(&serde_json::json!({"ocean":false,"generated":true,"rivers":[],"sources":[]})).unwrap();
  // Use the production extractor and authored-pool path, with shared vertices
  // and live per-row attributes. Timings exclude the extraction itself.
  bodies.pools.push(super::super::bodies::Pool{min:[-70.,r-3.,-140.],max:[70.,r+1.,-20.]});
  let (mut frame,mesh)=super::super::surface_mesh::free_surfaces([0.,r+8.,0.],[0.,0.,-1.],&bodies,0.,&Default::default(),&Default::default());
  assert!(mesh.vertices.len()>10000);
  let mut variants=[MeshRowsCache::default(),MeshRowsCache::default()];
  let mut times=[Vec::new(),Vec::new()];
  for round in 0..8 {
   frame.origin[2]-=0.25;
   for variant in if round%2==0 {[0,1]}else{[1,0]} {
    let mut current_frame=frame;let mut current_mesh=mesh.clone();
    let start=Instant::now();
    for step in 0..12 {
     current_frame.origin[0]+=0.125;
     // Live UV changes ensure the memo also covers changed attributes rather
     // than relying exclusively on whole-vertex equality across origins.
     if step%2==0 {for p in &mut current_mesh.vertices {p.uv[0]+=0.001;}}
     black_box(variants[variant].update_with_memo(current_frame,&current_mesh,variant==1));
    }
    times[variant].push(start.elapsed().as_secs_f64()*1000./12.);
   }
  }
  assert_row_bits(variants[1].update_with_memo(frame,&mesh,true),&mesh_rows(frame,&mesh));
  for x in &mut times{x.sort_by(f64::total_cmp);}
  let median=|v:&Vec<f64>|(v[3]+v[4])*0.5;
  eprintln!("water rows: vertices={} reference_median_ms={:.4} memo_median_ms={:.4} ratio={:.3}",mesh.vertices.len(),median(&times[0]),median(&times[1]),median(&times[0])/median(&times[1]));
 }
 #[test] fn cached_rows_match_live_vertex_changes_removal_and_origin_changes() {
  let mut frame=super::super::surface_mesh::chart();
  let vertex=super::super::surface_mesh::Vertex{position:[0.,crate::terrain::RADIUS+1.,0.],normal:[0.,1.,0.],geometric:[0.,1.,0.],axis:[0.,1.,0.],uv:[0.;2],flow:[0.;2],depth:1.,thickness:1.,class:2,flags:2};
  let mut mesh=super::super::surface_mesh::Mesh{vertices:vec![vertex,vertex],..Default::default()};
  let mut cache=MeshRowsCache::default();
  assert_eq!(cache.update(frame,&mesh),mesh_rows(frame,&mesh));
  assert_eq!(cache.update(frame,&mesh),mesh_rows(frame,&mesh));
  mesh.vertices[1].position[1]-=4.;mesh.vertices[1].flow=[1.,2.];mesh.vertices[1].class=3;
  assert_eq!(cache.update(frame,&mesh),mesh_rows(frame,&mesh));
  mesh.vertices.pop();assert_eq!(cache.update(frame,&mesh),mesh_rows(frame,&mesh));
  frame.origin[0]+=0.25;assert_eq!(cache.update(frame,&mesh),mesh_rows(frame,&mesh));
  mesh.vertices.clear();assert!(cache.update(frame,&mesh).is_empty());
 }
 #[test] fn cave_water_carries_roof_cover_without_changing_geometry() {
  let frame=super::super::surface_mesh::chart();
  let vertices=[0.,-44.].map(|height|super::super::surface_mesh::Vertex {
   position:crate::terrain::underground::world([-51.,height,16.]),normal:[0.,1.,0.],geometric:[0.,1.,0.],axis:[0.,1.,0.],uv:[0.;2],flow:[0.;2],depth:2.,thickness:2.,class:2,flags:2
  });
  let mesh=super::super::surface_mesh::Mesh{vertices:vertices.to_vec(),..Default::default()};
  let rows=mesh_rows(frame,&mesh);assert_eq!(rows[1][1][3],1.);
  for i in 0..2 {for k in 0..3 {assert_eq!(rows[i][0][k],vertices[i].position[k]-frame.origin[k]);}}
 }
 #[test] fn cave_water_shader_validates_with_roof_and_inspection_varyings() {
  let source=include_str!("../Procedures/Water/Shaders/water.wgsl");
  let module=naga::front::wgsl::parse_str(source).unwrap();
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
  // Assert the GPU layout against the CPU byte packing, including the new
  // world chart origin before the bounded interaction-ripple array.
  let uniforms=module.types.iter().find_map(|(_,ty)|{
   if ty.name.as_deref()==Some("Uniforms") {Some(&ty.inner)} else {None}
  }).unwrap();
  let naga::TypeInner::Struct{members,span}=uniforms else {panic!("water uniforms must be a struct")};
  assert_eq!(*span,1312);
  for (name,offset) in [("chart_origin",272),("ripples",288)] {
   assert_eq!(members.iter().find(|m|m.name.as_deref()==Some(name)).unwrap().offset,offset);
  }
 }
}

#[cfg(test)] mod deep_surface_visibility_tests {
 use super::*;
 #[test] fn deep_view_excludes_surface_pools_but_retains_cave_and_crossing_water() {
  let frame=super::super::surface_mesh::chart();
  let rows=[0.,0.,0.,-40.,-40.,-40.,0.,-40.,0.].map(|h| {
   let p=crate::terrain::underground::world([0.,h,0.]);
   let mut row=[[0.;4];6];row[0]=[p[0]-frame.origin[0],p[1]-frame.origin[1],p[2]-frame.origin[2],1.];row
  });
  let mut p=Packet{frame,rows:Arc::new(rows.to_vec()),indices:Arc::new((0..9).collect()),optics:Value::Null,ripples:Value::Null};
  let original=p.clone();p.retain_deep_surfaces();
  assert_eq!(*p.indices,vec![3,4,5,6,7,8]);assert_eq!(original.indices.len(),9);
 }
}
