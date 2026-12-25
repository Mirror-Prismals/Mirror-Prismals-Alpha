//! Continuous free surfaces. The finite density sampling grid below is only a
//! visual isosurface extractor; it never stores terrain or settled water blocks.
use super::{bodies, hydrology, math::*, ocean, soft_body};
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Vertex {
    pub position: V,
    pub normal: V,
    pub geometric: V,
    pub axis: V,
    pub uv: V2,
    pub flow: V2,
    pub depth: f64,
    pub thickness: f64,
    pub class: u32,
    pub flags: u32,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub(crate) struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub truncated: bool,
    pub visibility: VisibilityStats,
}
#[derive(Default,Clone,Copy,Debug,PartialEq,serde::Serialize)]
pub(crate) struct VisibilityStats {pub grid_cells:usize,pub grid_cells_skipped:usize,pub grid_samples:usize,pub authored_triangles_skipped:usize}
const MAX_SURFACE_VERTICES:usize=196608;
impl Mesh {
    /// Rings emit independent triangles via Mesh::triangle. Rebase their
    /// consecutive indices with the same cap and draw order as serial assembly.
    fn append_ring(&mut self,mut ring:Self){
        let base=self.vertices.len();
        let count=ring.vertices.len().min(MAX_SURFACE_VERTICES-base);
        self.truncated|=ring.truncated || count<ring.vertices.len();
        if count==0 {return;}
        debug_assert_eq!(ring.vertices.len(),ring.indices.len());
        debug_assert!(ring.indices.iter().enumerate().all(|(i,&id)|i==id as usize));
        if base==0 {
            self.vertices=ring.vertices;
            self.indices=ring.indices;
        } else {
            ring.vertices.truncate(count);
            self.vertices.append(&mut ring.vertices);
            self.indices.extend(base as u32..(base+count) as u32);
        }
    }
    pub fn remove_material_domains(&mut self,domains:&[crate::terrain::material_domain::Domain]) {
        for domain in domains {
            let old=std::mem::take(self);let mut next=Mesh::default();
            for ids in old.indices.chunks_exact(3) {
                let mut inside:Vec<_>=ids.iter().map(|&i|old.vertices[i as usize]).collect();
                for axis in 0..3{for upper in [false,true]{
                    if inside.is_empty(){break;}
                    let distance=|v:Vertex|{let x=domain.local(v.position)[axis];if upper{domain.max[axis]-x}else{x-domain.min[axis]}};
                    let cut=|keep:bool|{let mut out=Vec::new();let mut a=*inside.last().unwrap();let mut da=distance(a);
                        for &b in &inside{let db=distance(b);let ka=if keep{da>=0.}else{da<0.};let kb=if keep{db>=0.}else{db<0.};
                            if ka!=kb{let t=da/(da-db);let mix=|a:V,b:V|add(a,mul(sub(b,a),t));let mut v=a;v.position=mix(a.position,b.position);v.normal=unit(mix(a.normal,b.normal));v.geometric=unit(mix(a.geometric,b.geometric));v.axis=unit(mix(a.axis,b.axis));v.uv=std::array::from_fn(|k|a.uv[k]+t*(b.uv[k]-a.uv[k]));v.flow=std::array::from_fn(|k|a.flow[k]+t*(b.flow[k]-a.flow[k]));v.depth=a.depth+t*(b.depth-a.depth);out.push(v);}if kb{out.push(b);}a=b;da=db;
                        }out};
                    let outside=cut(false);for k in 1..outside.len().saturating_sub(1){next.triangle([outside[0],outside[k],outside[k+1]]);}inside=cut(true);
                }}
            }
            next.truncated|=old.truncated;next.visibility=old.visibility;*self=next;
        }
    }
    pub fn material_water(&mut self,vertices:&[[f64;3]],frame:Frame) {
        let global=chart();let anchor=global.local(frame.origin);
        for t in vertices.chunks_exact(3){let n=unit(cross(sub(t[1],t[0]),sub(t[2],t[0])));if len(n)<0.5{continue;}
            self.triangle(std::array::from_fn(|i|{let p=t[i];let uv=global.local(p);Vertex{position:p,normal:n,geometric:n,axis:n,uv:[uv[0]-anchor[0],uv[2]-anchor[2]],flow:[0.;2],depth:0.10,thickness:0.08,class:4,flags:0}}));
        }
    }
    fn triangle(&mut self, mut p: [Vertex; 3]) {
        if self.vertices.len() + 3 > MAX_SURFACE_VERTICES {
            self.truncated = true;
            return;
        }
        let normal = cross(
            sub(p[1].position, p[0].position),
            sub(p[2].position, p[0].position),
        );
        if len(normal) < 1e-12 {
            return;
        }
        if dot(normal, add(add(p[0].normal, p[1].normal), p[2].normal)) < 0. {
            p.swap(1, 2);
        }
        let first = self.vertices.len() as u32;
        self.vertices.extend(p);
        self.indices.extend([first, first + 1, first + 2]);
    }
}
pub(crate) fn chart() -> Frame {
    Frame::radial([0., crate::terrain::RADIUS, 0.], [0., 0., -1.])
}
// One matched control for the two presentation shortcuts below. The older
// sample reuse control also changes bed rays and chart construction.
fn skip_redundant_work() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("WORMWOOD_WATER_SKIP_REDUNDANT").as_deref() != Ok("0"))
}
#[cfg(test)]
thread_local! { static GRID_DRAINAGE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
fn grid_drainage(up: V) -> Option<crate::terrain::drainage::Water> {
    #[cfg(test)]
    GRID_DRAINAGE_CALLS.with(|n| n.set(n.get()+1));
    crate::terrain::drainage::water_candidate(up)
}
pub(crate) fn free_surfaces(
    focus: V,
    _forward: V,
    bodies: &bodies::State,
    mean: f64,
    ocean: &ocean::State,
    terrain: &hydrology::State,
) -> (Frame, Mesh) {
    free_surfaces_visible(focus,_forward,bodies,mean,ocean,terrain,None)
}
#[derive(Clone)]
pub(crate) struct SurfaceSamples {
    pub focus:[u64;3],
    ocean:bool,
    generated:bool,
    pub points:Vec<Option<(Vertex,f64)>>,
    sampled:Vec<bool>,
}
pub(crate) fn free_surfaces_visible(focus:V,forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,view:Option<&super::visibility::View>)->(Frame,Mesh){
    free_surfaces_with_samples(focus,forward,bodies,mean,ocean,terrain,view,None)
}
pub(crate) fn free_surfaces_cached(focus:V,forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,view:Option<&super::visibility::View>,samples:&mut Option<SurfaceSamples>)->(Frame,Mesh){
    free_surfaces_with_samples(focus,forward,bodies,mean,ocean,terrain,view,Some(samples))
}
fn free_surfaces_with_samples(focus:V,forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,view:Option<&super::visibility::View>,samples:Option<&mut Option<SurfaceSamples>>)->(Frame,Mesh){
    static PARALLEL:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    let parallel=*PARALLEL.get_or_init(||!cfg!(test)&&std::env::var("WORMWOOD_WATER_SAMPLE_PARALLEL").as_deref()!=Ok("0")&&std::thread::available_parallelism().map_or(false,|n|n.get()>=4));
    let (frame,mut mesh)=natural_surfaces_impl_visible(focus,forward,bodies,mean,ocean,terrain,parallel,view,samples,bodies::sample_reuse_enabled(),skip_redundant_work());
    append_authored(&mut mesh,focus,frame,bodies,view);
    (frame,mesh)
}
fn free_surfaces_impl(focus:V,_forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,parallel:bool)->(Frame,Mesh){
    free_surfaces_impl_visible(focus,_forward,bodies,mean,ocean,terrain,parallel,None)
}
fn free_surfaces_impl_visible(focus:V,_forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,parallel:bool,view:Option<&super::visibility::View>)->(Frame,Mesh){
    let (frame,mut mesh)=natural_surfaces_impl_visible(focus,_forward,bodies,mean,ocean,terrain,parallel,view,None,bodies::sample_reuse_enabled(),skip_redundant_work());
    append_authored(&mut mesh,focus,frame,bodies,view);
    (frame,mesh)
}
fn natural_surfaces_impl_visible(focus:V,_forward:V,bodies:&bodies::State,mean:f64,ocean:&ocean::State,terrain:&hydrology::State,parallel:bool,view:Option<&super::visibility::View>,samples:Option<&mut Option<SurfaceSamples>>,sample_reuse:bool,skip_redundant:bool)->(Frame,Mesh){
    let radial = unit(focus);
    let origin = mul(radial, crate::terrain::RADIUS);
    let frame = Frame::radial(origin, [0., 0., -1.]);
    let global = chart();
    let chart_origin = global.local(frame.origin);
    let mut mesh = Mesh::default();
    // Preserve the central 1.5 m samples and add coarser outer coverage.
    let side = 128usize;
    let coordinate = |i: usize| {
        let x = i as f64 - side as f64 * 0.5;
        x.signum() * (x.abs().min(32.) * 1.5 + (x.abs()-32.).max(0.) * 6.)
    };
    let coordinates:[f64;129]=std::array::from_fn(coordinate);
    let mut cells=vec![true;side*side];let mut needed=vec![view.is_none();(side+1)*(side+1)];
    if let Some(view)=view {
        let heights=super::visibility::height_bounds(len(focus)-crate::terrain::RADIUS < -18.,bodies,mean,ocean);
        for z in 0..side {for x in 0..side {
            let visible=heights.is_some_and(|heights|{let(a,b,r)=super::visibility::cell_capsule(frame,[coordinates[x],coordinates[x+1]],[coordinates[z],coordinates[z+1]],heights);view.capsule(a,b,r)});
            cells[z*side+x]=visible;
            if visible {let a=z*(side+1)+x;for i in [a,a+1,a+side+1,a+side+2]{needed[i]=true;}}
        }}
    }
    mesh.visibility=VisibilityStats{grid_cells:side*side,grid_cells_skipped:cells.iter().filter(|&&v|!v).count(),grid_samples:needed.iter().filter(|&&v|v).count(),authored_triangles_skipped:0};
    let key=focus.map(f64::to_bits);
    // Only inland hydrology hands us a reusable cache. A change in
    // geometry or water state already drops it at the owning System.
    // Recycle storage on movement, never old sample validity.
    let mut ephemeral=None;
    let grid=samples.unwrap_or(&mut ephemeral).get_or_insert_with(||SurfaceSamples {
        focus:key, ocean:bodies.ocean, generated:bodies.generated,
        points:vec![None;needed.len()], sampled:vec![false;needed.len()],
    });
    if grid.focus!=key || grid.ocean!=bodies.ocean || grid.generated!=bodies.generated {
        grid.focus=key;
        grid.ocean=bodies.ocean;
        grid.generated=bodies.generated;
        grid.sampled.fill(false);
    }
    let deep=len(focus)-crate::terrain::RADIUS < -18.;
    let sample=|x:usize,z:usize|{
            let p = frame.world([
                coordinates[x],
                0.,
                coordinates[z],
            ]);
            let water = if deep {
                bodies.depths_surface_boundary(p)
            } else {
                // Both queries use unit(p) at this exact grid corner. Keep
                // even a dry answer, but allow the first lookup here if an
                // authored river returned early without consulting drainage.
                let mut regional = None;
                let mut drainage = |up| {
                    if skip_redundant {
                        *regional.get_or_insert_with(|| grid_drainage(up))
                    } else {
                        grid_drainage(up)
                    }
                };
                bodies.natural_candidate_with_drainage(p, mean, ocean, terrain, sample_reuse, &mut drainage).or_else(|| {
                    if !bodies.generated || coordinates[x].abs().max(coordinates[z].abs()) <= 48. {
                        return None;
                    }
                    // Outside the finite accepted mesh, show only generated regional
                    // drainage over its analytic bed. This is presentation, not a
                    // collision/occupancy fallback. Keep local unknown coverage open.
                    let up = unit(p);
                    // A dry fallback needs no analytic bed. The reference
                    // selection retains the former eager height calculation.
                    let bed = (!sample_reuse).then(||crate::terrain::height(up));
                    if bodies.ocean && crate::terrain::regions::ocean(up) {
                        let bed=bed.unwrap_or_else(||crate::terrain::height(up));
                        let uv=global.local(p);
                        let (shore,direction)=crate::terrain::regions::sea_shore(up);
                        return Some(super::flow::WetPoint {frame,point:frame.local(p),uv:[uv[0],uv[2]],surface_height:ocean.surface([uv[0],uv[2]],mean,bed,shore),mean_height:mean,bed_height:bed,shore_distance:shore,shore_gradient:direction.map(|v| -v),wave_amplitude:ocean.settings.amplitude,shore_direction:direction,downstream_direction:[0.;2],kind:super::flow::Kind::Ocean});
                    }
                    let w = drainage(up)?;
                    let bed=bed.unwrap_or_else(||crate::terrain::height(up));
                    let world = [w.direction[0], 0., w.direction[1]];
                    Some(super::flow::WetPoint {
                        frame, point: frame.local(p), uv: [0.;2],
                        surface_height: w.level, mean_height: w.level, bed_height: bed,
                        shore_distance: w.shore_distance, shore_gradient: [0.;2],
                        wave_amplitude: 0., shore_direction: [0.;2],
                        downstream_direction: [dot(world,frame.right),dot(world,frame.forward)],
                        kind: match w.kind {
                            crate::terrain::drainage::Kind::River => super::flow::Kind::River,
                            crate::terrain::drainage::Kind::Lake => super::flow::Kind::Lake,
                        },
                    })
                })
            };
            let vertex = water.map(|w| {
                let up = unit(p);
                // Fade wave displacement and slope together as the grid coarsens.
                // The first horizon ring must meet a calm, radial surface.
                let ocean_vertex = w.kind == super::flow::Kind::Ocean;
                let t = ((coordinates[x].hypot(coordinates[z]) - 48.) / 96.).clamp(0., 1.);
                let detail = 1. - t*t*(3. - 2.*t);
                let height = if ocean_vertex && t > 0. {
                    w.mean_height + detail * (w.surface_height - w.mean_height)
                } else { w.surface_height };
                let position = mul(up, crate::terrain::RADIUS + height);
                let uv = global.local(position);
                let normal = if ocean_vertex && detail > 0. {
                    let n = ocean.normal(
                        [uv[0], uv[2]],
                        w.mean_height,
                        w.bed_height,
                        w.shore_distance,
                        w.shore_gradient,
                    );
                    unit(add(
                        up,
                        add(
                            mul(global.right, detail * n[0] / n[1].max(1e-6)),
                            mul(global.forward, detail * n[2] / n[1].max(1e-6)),
                        ),
                    ))
                } else {
                    up
                };
                let signed_depth = if w.kind == super::flow::Kind::River {
                    (height - w.bed_height).min(w.shore_distance)
                } else {
                    height - w.bed_height
                };
                (
                    Vertex {
                        position,
                        normal,
                        geometric: normal,
                        axis: up,
                        uv: [uv[0] - chart_origin[0], uv[2] - chart_origin[2]],
                        flow: w.downstream_direction,
                        depth: (height - w.bed_height).max(0.),
                        thickness: (height - w.bed_height).max(0.),
                        class: match w.kind {
                            super::flow::Kind::River => 3,
                            super::flow::Kind::Lake => 2,
                            _ => 1,
                        },
                        flags: 2,
                    },
                    signed_depth,
                )
            });
            vertex
    };
    // Cache only samples actually needed by this view. A moving observer
    // therefore never pays for an extra full-grid fill on each cache miss.
    // Turning in place fills newly visible entries; sampled dry points remain
    // distinguishable from entries that have not yet been evaluated.
    // Local rays and both horizons read one immutable snapshot. Build
    // ocean geography here to preserve its thread-local cache. The lake
    // shares the sample workers. Always join before assembling triangles.
    let ocean_ring=|m:&mut Mesh| {
        if bodies.ocean && bodies.generated {super::horizon::append(m,frame,focus,mean,ocean,view,skip_redundant);}
    };
    let lake_ring=|m:&mut Mesh| {
        if bodies.generated {super::lake_horizon::append(m,frame,focus,view);}
    };
    let (mut sea,mut lake)=(Mesh::default(),Mesh::default());
    let rings_ready=sample_grid(side+1,parallel,&needed,&mut grid.sampled,&mut grid.points,
        &sample, ||ocean_ring(&mut sea), ||lake_ring(&mut lake));
    // A cell only reads its four marked corners. Unmarked entries may still
    // contain data from another pose, so both triangle loops must gate on cells.
    let points=&grid.points;
    for z in 0..side {
        for x in 0..side {
            if !cells[z*side+x]{continue;}
            let a = z * (side + 1) + x;
            for t in [[a, a + 1, a + side + 2], [a, a + side + 2, a + side + 1]] {
                // Clip the continuous wet boundary through each triangle.
                // Unknown collision coverage remains an explicit hole.
                if let (Some(a), Some(b), Some(c)) = (points[t[0]], points[t[1]], points[t[2]]) {
                    clip_wet_triangle(&mut mesh,[a,b,c]);
                }
            }
        }
    }
    // Distant ocean is appearance over the shared analytic landform, not a
    // replacement for the finite collision/occupancy snapshot above.
    if rings_ready {
        mesh.append_ring(sea);
        mesh.append_ring(lake);
    } else {
        ocean_ring(&mut mesh);
        lake_ring(&mut mesh);
    }
    // Join abrupt drops between adjacent underground river surfaces with a
    // falling sheet. Water occupancy remains governed by the river query.
    if len(focus)-crate::terrain::RADIUS < -18. {
        for z in 0..side { for x in 0..side {
            if !cells[z*side+x]{continue;}
            let a=z*(side+1)+x;
            for (b,c) in [(a+1,a+side+1),(a+side+1,a+1)] {
                let (Some((high,_)),Some((low,_)),Some((edge,_)))=(points[a],points[b],points[c]) else {continue;};
                let drop=len(high.position)-len(low.position);
                if !(2.0..=16.0).contains(&drop) {continue;}
                let side_vector=sub(edge.position,high.position);
                let width=len(side_vector);
                if width<0.01 {continue;}
                let up=unit(high.position);
                let normal=unit(cross(side_vector,up));
                let top0=high.position;
                let top1=add(top0,side_vector);
                let bottom0=sub(top0,mul(up,drop));
                let bottom1=sub(top1,mul(up,drop));
                let make=|position:V,uv:V2| Vertex {position,normal,geometric:normal,axis:up,uv,flow:[0.,-1.],depth:drop,thickness:0.4,class:3,flags:2};
                let v0=make(top0,high.uv);let v1=make(top1,edge.uv);
                let v2=make(bottom1,[edge.uv[0],edge.uv[1]+drop]);let v3=make(bottom0,[high.uv[0],high.uv[1]+drop]);
                mesh.triangle([v0,v1,v2]);mesh.triangle([v0,v2,v3]);
            }
        }}
    }
    (frame,mesh)
}
pub(crate) fn append_authored(mesh:&mut Mesh,focus:V,frame:Frame,bodies:&bodies::State,view:Option<&super::visibility::View>){
    // All water shares the fixed chart, relative to the packet origin. The
    // renderer restores this origin once when evaluating world-anchored waves.
    let global=chart();let anchor=global.local(frame.origin);
    // Shallow continuously flowing flume films follow the authored ride paths.
    for t in &bodies.sheets {
        if len(sub(t[0],focus))>500. {continue;}
        if view.is_some_and(|v|!v.triangle(*t)){mesh.visibility.authored_triangles_skipped+=1;continue;}
        let normal=unit(cross(sub(t[1],t[0]),sub(t[2],t[0])));let normal=if normal[1]<0. {mul(normal,-1.)}else{normal};
        mesh.triangle(t.map(|p|{let uv=global.local(p);Vertex{position:p,normal,geometric:normal,axis:normal,uv:[uv[0]-anchor[0],uv[2]-anchor[2]],flow:[0.,-1.],depth:0.08,thickness:0.06,class:3,flags:2}}));
    }
    // Authored finite basins have a measured bed and exact rectangular edges.
    // Render them separately from regional drainage, including the grotto pool.
    for pool in &bodies.pools {
        let center=mul(add(pool.min,pool.max),0.5);
        if len(sub(center,focus))>500. {continue;}
        let sign=if pool.min[1]<0. {-1.}else{1.};
        let surface=if sign<0. {pool.min[1]}else{pool.max[1]};
        let nx=((pool.max[0]-pool.min[0])/2.).ceil() as usize;
        let nz=((pool.max[2]-pool.min[2])/2.).ceil() as usize;
        let center=[center[0],surface,center[2]];
        let radius=((pool.max[0]-pool.min[0]).powi(2)+(pool.max[2]-pool.min[2]).powi(2)).sqrt()*0.5;
        if view.is_some_and(|v|!v.sphere(center,radius)){mesh.visibility.authored_triangles_skipped+=2*nx*nz;continue;}
        let make=|x:usize,z:usize| {let p=[pool.min[0]+(pool.max[0]-pool.min[0])*x as f64/nx as f64,surface,pool.min[2]+(pool.max[2]-pool.min[2])*z as f64/nz as f64];
            let uv=global.local(p);Vertex{position:p,normal:[0.,sign,0.],geometric:[0.,sign,0.],axis:[0.,sign,0.],uv:[uv[0]-anchor[0],uv[2]-anchor[2]],flow:[0.;2],depth:pool.max[1]-pool.min[1],thickness:pool.max[1]-pool.min[1],class:2,flags:2}};
        for z in 0..nz {for x in 0..nx {
            let a=make(x,z);let b=make(x+1,z);let c=make(x+1,z+1);let d=make(x,z+1);
            for t in [[a,b,c],[a,c,d]]{if view.is_none_or(|v|v.triangle(t.map(|p|p.position))){mesh.triangle(t);}else{mesh.visibility.authored_triangles_skipped+=1;}}
        }}
    }
}
#[inline]
pub(super) fn clip_wet_triangle(mesh:&mut Mesh,source:[(Vertex,f64);3]){
    if source.iter().all(|(_,d)|*d>=0.){mesh.triangle(source.map(|(v,_)|v));return;}
    if source.iter().all(|(_,d)|*d<0.){return;}
    // A triangle clipped by one linear wet boundary has at most four corners.
    let mut polygon=[source[0].0;4];let mut count=0;
    for i in 0..3 {let(a,da)=source[i];let(b,db)=source[(i+1)%3];
        if da>=0.{polygon[count]=a;count+=1;}
        if (da>=0.)!=(db>=0.){polygon[count]=interpolate(a,b,da/(da-db));count+=1;}
    }
    for i in 1..count.saturating_sub(1){mesh.triangle([polygon[0],polygon[i],polygon[i+1]]);}
}
fn interpolate(a: Vertex, b: Vertex, t: f64) -> Vertex {
    let scalar = |x: f64, y: f64| x + (y - x) * t;
    Vertex {
        position: mix(a.position, b.position, t),
        normal: unit(mix(a.normal, b.normal, t)),
        geometric: unit(mix(a.geometric, b.geometric, t)),
        axis: unit(mix(a.axis, b.axis, t)),
        uv: std::array::from_fn(|i| scalar(a.uv[i], b.uv[i])),
        flow: std::array::from_fn(|i| scalar(a.flow[i], b.flow[i])),
        depth: 0.,
        thickness: 0.,
        class: a.class,
        flags: a.flags,
    }
}
pub(crate) fn parcels(mesh: &mut Mesh, frame: Frame, water: &soft_body::State) {
    let selected: Vec<_> = water
        .parcels
        .iter()
        .filter(|p| p.covered && len(sub(p.position, frame.origin)) < 64.)
        .collect();
    if selected.is_empty() {
        return;
    }
    let range = water.settings.radius * 2.;
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for p in &selected {
        let q = frame.local(p.position);
        for i in 0..3 {
            low[i] = low[i].min(q[i] - range);
            high[i] = high[i].max(q[i] + range);
        }
    }
    let spacing = (water.settings.radius * 0.7)
        .max((0..3).map(|i| high[i] - low[i]).fold(0., f64::max) / 62.);
    let dims: [usize; 3] =
        std::array::from_fn(|i| (((high[i] - low[i]) / spacing).ceil() as usize + 1).clamp(2, 64));
    let index = |x: usize, y: usize, z: usize| (z * dims[1] + y) * dims[0] + x;
    let count = dims.iter().product();
    let mut density = vec![0.; count];
    for p in &selected {
        let q = frame.local(p.position);
        let lo: [usize; 3] = std::array::from_fn(|i| {
            (((q[i] - range - low[i]) / spacing).floor().max(0.) as usize).min(dims[i] - 1)
        });
        let hi: [usize; 3] = std::array::from_fn(|i| {
            (((q[i] + range - low[i]) / spacing).ceil().max(0.) as usize).min(dims[i] - 1)
        });
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let r: V = [
                        low[0] + x as f64 * spacing,
                        low[1] + y as f64 * spacing,
                        low[2] + z as f64 * spacing,
                    ];
                    let d = len(sub(r, q)) / range;
                    if d < 1. {
                        density[index(x, y, z)] += (1. - d * d).powi(3);
                    }
                }
            }
        }
    }
    let gradient = |c: [usize; 3]| -> V {
        std::array::from_fn(|i| {
            let mut a = c;
            let mut b = c;
            a[i] = a[i].saturating_sub(1);
            b[i] = (b[i] + 1).min(dims[i] - 1);
            -(density[index(b[0], b[1], b[2])] - density[index(a[0], a[1], a[2])])
                / ((b[i] - a[i]).max(1) as f64 * spacing)
        })
    };
    let offsets = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    let tetra = [
        [0, 1, 2, 6],
        [0, 2, 3, 6],
        [0, 3, 7, 6],
        [0, 7, 4, 6],
        [0, 4, 5, 6],
        [0, 5, 1, 6],
    ];
    let edges = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
    let level = 0.421875;
    let global = chart();
    let uv_origin = global.local(frame.origin);
    for z in 0..dims[2] - 1 {
        for y in 0..dims[1] - 1 {
            for x in 0..dims[0] - 1 {
                let coords = offsets.map(|d| [x + d[0], y + d[1], z + d[2]]);
                let values = coords.map(|c| density[index(c[0], c[1], c[2])]);
                if values.iter().all(|n| *n < level) || values.iter().all(|n| *n >= level) {
                    continue;
                }
                for tet in tetra {
                    let mut crossing = Vec::with_capacity(4);
                    for edge in edges {
                        let a = tet[edge[0]];
                        let b = tet[edge[1]];
                        if (values[a] < level) == (values[b] < level) {
                            continue;
                        }
                        let amount = (level - values[a]) / (values[b] - values[a]);
                        let local: V = std::array::from_fn(|i| {
                            low[i]
                                + (coords[a][i] as f64
                                    + (coords[b][i] as f64 - coords[a][i] as f64) * amount)
                                    * spacing
                        });
                        let position = frame.world(local);
                        let normal = safe_unit(
                            frame.vector(mix(gradient(coords[a]), gradient(coords[b]), amount)),
                            unit(position),
                        );
                        let uv = global.local(position);
                        crossing.push(Vertex {
                            position,
                            normal,
                            geometric: normal,
                            axis: normal,
                            uv: [uv[0] - uv_origin[0], uv[2] - uv_origin[2]],
                            flow: [0.; 2],
                            depth: water.settings.radius * 2.,
                            thickness: water.settings.radius * 2.,
                            class: 4,
                            flags: 0,
                        });
                    }
                    if crossing.len() == 3 {
                        mesh.triangle([crossing[0], crossing[1], crossing[2]]);
                    } else if crossing.len() == 4 {
                        let centre = mul(
                            crossing.iter().fold([0.; 3], |a, p| add(a, p.position)),
                            0.25,
                        );
                        let normal = unit(crossing.iter().fold([0.; 3], |a, p| add(a, p.normal)));
                        let axis = safe_unit(sub(crossing[0].position, centre), frame.right);
                        let side = cross(normal, axis);
                        crossing.sort_by(|a, b| {
                            let a = sub(a.position, centre);
                            let b = sub(b.position, centre);
                            dot(a, side)
                                .atan2(dot(a, axis))
                                .total_cmp(&dot(b, side).atan2(dot(b, axis)))
                        });
                        mesh.triangle([crossing[0], crossing[1], crossing[2]]);
                        mesh.triangle([crossing[0], crossing[2], crossing[3]]);
                    }
                }
            }
        }
    }
}

// Independent scalar samples retain their original row-major assembly order.
// Scoped workers borrow immutable inputs; native graphics and Host stay on their owners.
/// Disjoint row bands let workers steal the expensive shoreline jobs without
/// moving the mesh, copying hydrology or changing the order of its triangles.
/// The caller waits only for this scope. No audio callback enters this pool.
fn sample_grid<T: Send>(stride:usize, parallel:bool, needed:&[bool], sampled:&mut [bool],
    points:&mut [T], sample:&(impl Fn(usize,usize)->T + Sync),
    ocean_ring:impl FnOnce(),lake_ring:impl FnOnce()+Send)->bool {
    static POOL:std::sync::OnceLock<Option<rayon_core::ThreadPool>>=std::sync::OnceLock::new();
    let missing=needed.iter().zip(sampled.iter()).filter(|(need,have)| **need && !**have).take(256).count();
    if missing==0 {return false;}
    let fill=|base:usize, flags:&mut [bool], values:&mut [T]| {
        for (i,(ready,value)) in flags.iter_mut().zip(values).enumerate() {
            let index=base+i;
            if needed[index] && !*ready {
                *value=sample(index%stride,index/stride);
                *ready=true;
            }
        }
    };
    if parallel && missing>=256 {
        let pool=POOL.get_or_init(||rayon_core::ThreadPoolBuilder::new()
            .num_threads(3).thread_name(|i|format!("mirror-water-samples-{i}")).build().ok());
        if let Some(pool)=pool {
            let band=4*stride;
            pool.in_place_scope(|scope| {
                scope.spawn(move |_| {
                    let _scope=crate::host::performance_telemetry::Scope::new(crate::host::performance_telemetry::Category::GameLogic);
                    lake_ring();
                });
                for (i,(flags,values)) in sampled.chunks_mut(band).zip(points.chunks_mut(band)).enumerate() {
                    let base=i*band;
                    if !flags.iter().enumerate().any(|(j,ready)|needed[base+j] && !*ready) {continue;}
                    let fill=&fill;
                    scope.spawn(move |_| {
                        let _scope=crate::host::performance_telemetry::Scope::new(crate::host::performance_telemetry::Category::GameLogic);
                        fill(base,flags,values);
                    });
                }
                ocean_ring();
            });
            return true;
        }
    }
    fill(0,sampled,points);
    false
}
#[cfg(test)]mod parallel_water_tests {
 use super::*;
 #[test]
 fn sample_only_newly_exposed_corners_and_reset_on_movement() {
    let mut values=vec![usize::MAX;129*129];
    let mut sampled=vec![false;values.len()];
    for step in 0..4 {
        if step==3 {sampled.fill(false);}
        let needed:Vec<_>=(0..values.len()).map(|i|i%3!=step%3).collect();
        let before=sampled.clone();
        let calls=std::sync::atomic::AtomicUsize::new(0);
        sample_grid(129,true,&needed,&mut sampled,&mut values,&|x,z|{
            calls.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            z*129+x+if step==3 {1}else{0}
        },||{},||{});
        assert_eq!(calls.into_inner(),(0..values.len()).filter(|&i|needed[i]&&!before[i]).count());
        for i in 0..values.len(){if needed[i]{assert_eq!(values[i],i+usize::from(step==3));}}
    }
 }
 #[test]fn parallel_water_sampling_preserves_every_vertex_and_triangle(){
  let r=crate::terrain::RADIUS;let bodies=bodies::State::parse(&serde_json::json!({"ocean":false,"generated":true,"rivers":[],"sources":[],"pools":[{"min":[-40.,r-70.,-300.],"max":[40.,r-64.,-240.]}]})).unwrap();
  let mut bodies=bodies;
  bodies.ocean=true;
  for focus in [[0.,r+8.,0.],[20.,r-40.,-60.],[25.,r-64.,-272.],[0.,r+100.,0.]]{
   let a=free_surfaces_impl(focus,[0.,0.,-1.],&bodies,0.,&Default::default(),&Default::default(),false);
   let b=free_surfaces_impl(focus,[0.,0.,-1.],&bodies,0.,&Default::default(),&Default::default(),true);
   assert_eq!(a.0.origin.map(f64::to_bits),b.0.origin.map(f64::to_bits));assert_eq!(a.1,b.1);
  }
 }
}

#[cfg(test)]
pub(super) fn assert_mesh_bits(a: &Mesh, b: &Mesh) {
    assert_eq!(a.indices, b.indices);
    assert_eq!(a.truncated, b.truncated);
    assert_eq!(a.visibility, b.visibility);
    assert_eq!(a.vertices.len(), b.vertices.len());
    for (a, b) in a.vertices.iter().zip(&b.vertices) {
        for (a, b) in [a.position, a.normal, a.geometric, a.axis].into_iter()
            .zip([b.position, b.normal, b.geometric, b.axis]) {
            assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
        }
        for (a, b) in [a.uv, a.flow].into_iter().zip([b.uv, b.flow]) {
            assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
        }
        assert_eq!([a.depth, a.thickness].map(f64::to_bits), [b.depth, b.thickness].map(f64::to_bits));
        assert_eq!((a.class, a.flags), (b.class, b.flags));
    }
}

#[cfg(test)]mod visibility_mesh_tests {
 use super::*;
 #[test]
 fn one_drainage_query_per_corner_including_dry_and_missing_beds() {
    let r = crate::terrain::RADIUS;
    let terrain = hydrology::State::default();
    let wave = ocean::State::default();
    let mut bodies = bodies::State { generated: true, ..Default::default() };
    for authored in [false, true] {
        if authored {
            // The missing bed ends the authored path before drainage. The
            // outer fallback still needs a first lookup in that case.
            bodies.rivers.push(bodies::River {
                id: 1, points: vec![[-240., r, 90.], [240., r, 90.]], width: 8.,
            });
        }
        let run = |skip| {
            GRID_DRAINAGE_CALLS.with(|n| n.set(0));
            let (_, mesh) = natural_surfaces_impl_visible(
                [0.,r+8.,0.], [0.,0.,-1.], &bodies, 0., &wave, &terrain,
                false, None, None, true, skip,
            );
            (mesh, GRID_DRAINAGE_CALLS.with(|n| n.get()))
        };
        let (reference, before) = run(false);
        let (optimized, after) = run(true);
        assert_mesh_bits(&reference, &optimized);
        assert_eq!(after, optimized.visibility.grid_samples);
        assert!(before > after);
        if !authored {
            // The central 65 by 65 region never uses analytic fallback.
            assert_eq!(before - after, after - 65*65);
        }
        eprintln!("Local drainage calls, authored={authored}, identical output: {before} -> {after}");
    }
 }
 #[test]fn deferred_dry_bed_preserves_generated_mesh_bits() {
  let r=crate::terrain::RADIUS;
  let bodies=bodies::State::parse(&serde_json::json!({"ocean":false,"generated":true,"rivers":[],"sources":[],"pools":[{"min":[-40.,r-70.,-300.],"max":[40.,r-64.,-240.]}],"sheets":[[[0.,r+10.,-50.],[1.,r+10.,-50.],[0.,r+5.,-60.]]]})).unwrap();
  let (bank,_)=crate::terrain::drainage::camera_bank();
  let mut sampled=0;
  for focus in [[0.,r+8.,0.],[bank[0],r+8.,bank[1]],[25.,r-64.,-272.]] {
   let run=|reuse|{let(frame,mut mesh)=natural_surfaces_impl_visible(focus,[0.,0.,-1.],&bodies,0.,&Default::default(),&Default::default(),false,None,None,reuse,reuse);append_authored(&mut mesh,focus,frame,&bodies,None);(frame,mesh)};
   let (fa,a)=run(false);let(fb,b)=run(true);
   assert_eq!(fa.origin.map(f64::to_bits),fb.origin.map(f64::to_bits));
   assert_mesh_bits(&a,&b);sampled+=a.vertices.len();
  }
  assert!(sampled>1000,"must compare live natural, pool and sheet geometry");
 }
 #[test]fn early_water_culling_preserves_every_potentially_visible_reference_triangle(){
  use std::collections::HashSet;
  let r=crate::terrain::RADIUS;
  let bodies=bodies::State::parse(&serde_json::json!({"ocean":false,"generated":true,"rivers":[],"sources":[],"pools":[{"min":[-40.,r-70.,-300.],"max":[40.,r-64.,-240.]}],"sheets":[[[0.,r+10.,-50.],[1.,r+10.,-50.],[0.,r+5.,-60.]]]})).unwrap();
  let signature=|t:&[Vertex]|{let mut s=Vec::new();for v in t {for a in [v.position,v.normal,v.geometric,v.axis]{s.extend(a.map(f64::to_bits));}s.extend(v.uv.map(f64::to_bits));s.extend(v.flow.map(f64::to_bits));s.extend([v.depth.to_bits(),v.thickness.to_bits(),v.class as u64,v.flags as u64]);}s};
  let mut skipped=0;
  for focus in [[0.,r+8.,0.],[20.,r-40.,-60.],[25.,r-64.,-272.]]{
   let(_,reference)=free_surfaces_impl(focus,[0.,0.,-1.],&bodies,0.,&Default::default(),&Default::default(),false);
   let up=unit(focus);
   for forward in [[0.,0.,-1.],[1.,0.,0.],[0.,0.,1.]]{for aspect in [0.5,1.6,3.]{
    let right=unit(cross(forward,up));let forward=unit(cross(up,right));
    let view=super::super::visibility::View::parse(&serde_json::json!({"position":focus,"right":right,"up":up,"forward":forward,"aspect":aspect})).unwrap();
    let(_,culled)=free_surfaces_impl_visible(focus,forward,&bodies,0.,&Default::default(),&Default::default(),false,Some(&view));
    skipped+=culled.visibility.grid_cells_skipped;
    let kept:HashSet<_>=culled.vertices.chunks_exact(3).map(&signature).collect();
    for t in reference.vertices.chunks_exact(3){if view.triangle([t[0].position,t[1].position,t[2].position]){assert!(kept.contains(&signature(t)),"visible water removed at {focus:?}, {forward:?}, aspect {aspect}");}}
    assert!(culled.vertices.len()<=reference.vertices.len());
   }}
  }
  assert!(skipped>100_000,"must actually avoid sampling hidden cells");
 }
}

#[cfg(test)]mod wet_clip_tests {
 use super::*;
 #[test]fn fixed_wet_clip_matches_reference_at_shores_and_zero_distance(){
  let vertex=|i:usize|Vertex{position:[[0.,0.,-1.],[1.,0.,-1.],[0.,0.,1.]][i],normal:[0.,1.,0.],geometric:[0.,1.,0.],axis:[0.,1.,0.],uv:[i as f64,0.],flow:[0.1,0.2],depth:2.,thickness:2.,class:3,flags:2};
  for a in [-1.,-1e-14,0.,1e-14,1.] {for b in [-1.,-1e-14,0.,1e-14,1.] {for c in [-1.,-1e-14,0.,1e-14,1.] {
   let source=[(vertex(0),a),(vertex(1),b),(vertex(2),c)];let mut expected=Mesh::default();let mut polygon=Vec::with_capacity(4);
   for i in 0..3{let(a,da)=source[i];let(b,db)=source[(i+1)%3];if da>=0.{polygon.push(a);}if(da>=0.)!=(db>=0.){polygon.push(interpolate(a,b,da/(da-db)));}}
   for i in 1..polygon.len().saturating_sub(1){expected.triangle([polygon[0],polygon[i],polygon[i+1]]);}
   let mut actual=Mesh::default();clip_wet_triangle(&mut actual,source);assert_eq!(actual,expected);
  }}}
 }
}

#[cfg(test)]mod world_anchored_uv_tests {
 use super::*;
 #[test]fn authored_and_material_water_keep_world_phase_when_the_camera_moves(){
  let r=crate::terrain::RADIUS;
  let bodies=bodies::State::parse(&serde_json::json!({"ocean":false,"generated":false,"rivers":[],"sources":[],
   "pools":[{"min":[101.,r-3.,-45.],"max":[107.,r+1.,-39.]}],
   "sheets":[[[100.,r+1.,-50.],[102.,r+1.,-50.],[100.,r+1.,-48.]]]})).unwrap();
  let material=[[109.,r+1.,-50.],[111.,r+1.,-50.],[109.,r+1.,-48.]];
  let global=chart();let mut reference:Option<Vec<[f64;3]>>=None;
  for origin in [[0.,r,0.],[160.,r-1.,-70.],[-63.,r+4.,37.]] {
   let frame=Frame::radial(origin,[0.,0.,-1.]);let anchor=global.local(origin);
   let mut mesh=Mesh::default();append_authored(&mut mesh,[104.,r+8.,-44.],frame,&bodies,None);
   mesh.material_water(&material,frame);assert!(!mesh.vertices.is_empty());
   let mut phases=Vec::new();
   for v in &mesh.vertices {
    let world=global.local(v.position);
    for axis in 0..2 {assert!((v.uv[axis]+anchor[axis*2]-world[axis*2]).abs()<1e-9);}
    let mut direction=[1.,0.7];let mut waves=[0.;3];
    for (i,frequency) in [2.5,4.5,8.75].into_iter().enumerate(){
     if i>0 {let a:f64=if i==1{1.5}else{2.2};direction=[direction[0]*a.cos()-direction[1]*a.sin(),direction[0]*a.sin()+direction[1]*a.cos()];}
     let local=dot2(v.uv,direction)*frequency;
     let offset=(dot2([anchor[0],anchor[2]],direction)*frequency).rem_euclid(std::f64::consts::TAU);
     waves[i]=(local+offset+4.25).sin();
     assert!((waves[i]-(dot2([world[0],world[2]],direction)*frequency+4.25).sin()).abs()<1e-9);
    }
    phases.push(waves);
   }
   if let Some(previous)=&reference {
    for (a,b) in phases.iter().zip(previous){for i in 0..3 {assert!((a[i]-b[i]).abs()<1e-9);}}
   }
   reference=Some(phases);
   let sheet=mesh.vertices.iter().find(|v|v.class==3).unwrap();
   assert_eq!(global.vector([sheet.flow[0],0.,sheet.flow[1]]),[0.,0.,1.]);
  }
 }
}
