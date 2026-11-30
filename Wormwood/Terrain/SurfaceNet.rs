//! Experimental surface-net extraction for a continuous scalar field.
//! Sampling is temporary mesh construction, not stored world occupancy.
#[derive(Debug)]
pub(crate) struct Mesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

pub(crate) fn extract(
    origin: [f64; 3], cells: [usize; 3], step: f64,
    sample: impl Fn([f64; 3]) -> f64,
) -> Result<Mesh, String> {
    extract_with_spacing(origin, cells, [step; 3], sample)
}

/// Independent axis spacing keeps thin vertical layers distinct without
/// increasing the horizontal mesh density or changing the sampled field.
pub(crate) fn extract_with_spacing(
    origin: [f64; 3], cells: [usize; 3], spacing: [f64; 3],
    sample: impl Fn([f64; 3]) -> f64,
) -> Result<Mesh, String> {
    if cells.iter().any(|&n| n == 0 || n > 128) || spacing.iter().any(|v| !v.is_finite() || *v <= 0.) || origin.iter().any(|v| !v.is_finite()) {
        return Err("invalid surface-net bounds".into());
    }
    let [nx, ny, nz] = cells;
    let point_index = |x: usize, y: usize, z: usize| x + (nx + 1) * (y + (ny + 1) * z);
    let cell_index = |x: usize, y: usize, z: usize| x + nx * (y + ny * z);
    let mut values = Vec::with_capacity((nx + 1) * (ny + 1) * (nz + 1));
    for z in 0..=nz { for y in 0..=ny { for x in 0..=nx {
        let p = [origin[0] + x as f64 * spacing[0], origin[1] + y as f64 * spacing[1], origin[2] + z as f64 * spacing[2]];
        let value = sample(p);
        if !value.is_finite() { return Err("nonfinite surface-net sample".into()); }
        values.push(value);
    } } }
    let offsets = [[0,0,0],[1,0,0],[0,1,0],[1,1,0],[0,0,1],[1,0,1],[0,1,1],[1,1,1]];
    let edges = [[0,1],[2,3],[4,5],[6,7],[0,2],[1,3],[4,6],[5,7],[0,4],[1,5],[2,6],[3,7]];
    let mut mesh = Mesh { vertices: Vec::new(), triangles: Vec::new() };
    let mut cell_vertex = vec![None; nx * ny * nz];
    for z in 0..nz { for y in 0..ny { for x in 0..nx {
        let v = offsets.map(|o| values[point_index(x+o[0], y+o[1], z+o[2])]);
        let mut sum = [0.; 3]; let mut count = 0;
        for [a,b] in edges {
            if (v[a] < 0.) == (v[b] < 0.) { continue; }
            let t = v[a] / (v[a] - v[b]);
            for k in 0..3 {
                let base = [x,y,z][k] as f64;
                sum[k] += origin[k] + (base + offsets[a][k] as f64 + t * (offsets[b][k] as f64 - offsets[a][k] as f64)) * spacing[k];
            }
            count += 1;
        }
        if count > 0 {
            cell_vertex[cell_index(x,y,z)] = Some(mesh.vertices.len() as u32);
            mesh.vertices.push(sum.map(|v| v / count as f64));
        }
    } } }
    let mut quad = |coords: [[usize;3];4], flip: bool| {
        let q = coords.map(|c| cell_vertex[cell_index(c[0], c[1], c[2])]);
        if let [Some(a),Some(b),Some(c),Some(d)] = q {
            if flip { mesh.triangles.extend([[a,c,b],[a,d,c]]); }
            else { mesh.triangles.extend([[a,b,c],[a,c,d]]); }
        }
    };
    // Each sign-changing grid edge connects the four adjacent cell vertices.
    for z in 1..nz { for y in 1..ny { for x in 0..nx {
        let a=values[point_index(x,y,z)]; let b=values[point_index(x+1,y,z)];
        if (a<0.) != (b<0.) { quad([[x,y-1,z-1],[x,y,z-1],[x,y,z],[x,y-1,z]], a>=0.); }
    } } }
    for z in 1..nz { for y in 0..ny { for x in 1..nx {
        let a=values[point_index(x,y,z)]; let b=values[point_index(x,y+1,z)];
        if (a<0.) != (b<0.) { quad([[x-1,y,z-1],[x-1,y,z],[x,y,z],[x,y,z-1]], a>=0.); }
    } } }
    for z in 0..nz { for y in 1..ny { for x in 1..nx {
        let a=values[point_index(x,y,z)]; let b=values[point_index(x,y,z+1)];
        if (a<0.) != (b<0.) { quad([[x-1,y-1,z],[x,y-1,z],[x,y,z],[x-1,y,z]], a>=0.); }
    } } }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn top_at(mesh:&Mesh,x:f64,z:f64)->f64 {
        let mut top=f64::NEG_INFINITY;
        for face in &mesh.triangles {
            let p=face.map(|i|mesh.vertices[i as usize]);
            let a=[p[0][0]-x,p[0][2]-z];let b=[p[1][0]-x,p[1][2]-z];let c=[p[2][0]-x,p[2][2]-z];
            let det=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1]);
            if det.abs()<1e-12 {continue;}
            let u=((b[1]-c[1])*(-c[0])+(c[0]-b[0])*(-c[1]))/det;
            let v=((c[1]-a[1])*(-c[0])+(a[0]-c[0])*(-c[1]))/det;
            if u>=-1e-8&&v>=-1e-8&&u+v<=1.+1e-8 {
                top=top.max(u*p[0][1]+v*p[1][1]+(1.-u-v)*p[2][1]);
            }
        }
        top
    }
    #[test]
    fn anisotropic_surface_net_resolves_thin_roof() {
        let height=|x:f64,z:f64|0.1*(x*0.73).sin()*(z*0.61).cos();
        let sample=|p:[f64;3]|{let h=height(p[0],p[2]);(p[1]-h).max(h-3.-p[1])};
        let previous=extract([-12.,-6.,-12.],[8,4,8],3.,sample).unwrap();
        let actual=extract_with_spacing([-12.,-6.,-12.],[8,8,8],[3.,1.5,3.],sample).unwrap();
        let mut failures=0;
        for x in -8..=8 {for z in -8..=8 {
            let (x,z)=(x as f64,z as f64);
            let old=height(x,z)-top_at(&previous,x,z);
            failures+=usize::from(!old.is_finite()||old>=0.5);
            let top=top_at(&actual,x,z);
            assert!(top.is_finite()&&(height(x,z)-top).abs()<0.15,
                "thin roof missing or collapsed at ({x},{z}): {top}");
        }}
        assert!(failures>0,"uniform reference must exercise the thin-roof defect");
    }
    #[test]
    fn rejects_invalid_axis_spacing() {
        let sample=|p:[f64;3]|p.iter().map(|v|v*v).sum::<f64>()-4.;
        for spacing in [[0.,1.,1.],[1.,-1.,1.],[1.,1.,f64::NAN],[f64::INFINITY,1.,1.]] {
            assert!(extract_with_spacing([0.;3],[2;3],spacing,sample).is_err());
        }
    }
    #[test]
    fn extracts_a_closed_sphere_without_unmatched_edges() {
        let mesh=extract([-4.;3],[16;3],0.5,|p| p.iter().map(|v|v*v).sum::<f64>()-4.).unwrap();
        assert!(!mesh.triangles.is_empty());
        let mut edges=std::collections::BTreeMap::new();
        for t in &mesh.triangles { for [a,b] in [[t[0],t[1]],[t[1],t[2]],[t[2],t[0]]] {
            *edges.entry((a.min(b),a.max(b))).or_insert(0usize)+=1;
        } }
        assert!(edges.values().all(|&n|n==2));
        assert!(mesh.vertices.iter().all(|p| (p.iter().map(|x|x*x).sum::<f64>().sqrt()-2.).abs()<0.3));
    }
}
