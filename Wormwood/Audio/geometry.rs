//! Immutable geometry boundary. Terrain supplies this trait through its own contracted owner.
use super::*;
use serde_json::Value;
use super::reflections::Material;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub position: V,
    pub normal: V,
    pub distance: f64,
}
/// Pressure arriving along one tested connection, before distance loss.
/// A blocked segment cannot become open because other rays escaped outdoors.
#[derive(Clone, Copy)]
pub(crate) struct Connection {
    pub obstruction: Option<V>,
    pub bands: V,
}
impl Connection {
    pub const CLEAR: Self = Self { obstruction: None, bands: [1.; 3] };
}

// Effective transmission presets, independent of the exposed face's echo
// reflectance. The coefficients set the mass-law rolloff per metre of
// construction in the PA's three bands. They are not measured STC ratings.
fn pressure(material: Material, thickness: f64) -> V {
    let slopes = match material {
        Material::Stone => [120., 1100., 4800.],
        Material::Hard => [80., 720., 3200.],
        Material::Wood => [24., 180., 800.],
        Material::Carpet => [16., 145., 710.],
        Material::Cloth => [6., 55., 290.],
    };
    slopes.map(|k| (1. + (k * thickness).powi(2)).sqrt().recip())
}

/// One segment may cross a solid, both triangles covering each face and
/// overlapping collision pieces. Measure their union once. A standalone
/// surface has no known thickness and uses a surface-only pressure preset.
#[derive(Default)]
pub(crate) struct Barriers {
    spans: Vec<(f64, f64, Material)>,
    sheets: Vec<(f64, Material)>,
}
impl Barriers {
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty() && self.sheets.is_empty()
    }

    pub fn solid(&mut self, a: f64, b: f64, material: Material) {
        if b > a { self.spans.push((a, b, material)); }
    }

    pub fn connection(mut self, start: V, direction: V) -> Connection {
        if self.is_empty() { return Connection::CLEAR; }
        const EPS: f64 = 1e-5;
        let mut first = f64::INFINITY;
        let mut bands = [1.;3];
        self.spans.sort_unstable_by(|a,b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)));
        self.sheets.sort_unstable_by(|a,b| a.0.total_cmp(&b.0));
        // The theatre exports material names on its triangles, including
        // rotated faces. Use those labels on the matching measured interval.
        let mut last_sheet = -1.;
        for (at, material) in self.sheets {
            let mut covered = false;
            for (a,b,tag) in &mut self.spans {
                if at < *a - EPS { break; }
                if at <= *b + EPS {
                    covered = true;
                    if (at-*a).abs() < EPS || (at-*b).abs() < EPS { *tag = material; }
                }
            }
            if covered || at - last_sheet < EPS { continue; }
            last_sheet = at;
            first = first.min(at);
            let sheet = match material {
                Material::Stone => [0.018, 0.002, 0.0005],
                Material::Hard => [0.03, 0.004, 0.001],
                Material::Wood => [0.17, 0.035, 0.009],
                Material::Carpet => [0.22, 0.055, 0.012],
                Material::Cloth => [0.7, 0.35, 0.09],
            };
            for i in 0..3 { bands[i] *= sheet[i]; }
        }
        let mut end = 0_f64;
        let mut thickness = 0.;
        let mut previous = Material::Hard;
        for (a,b,material) in self.spans {
            if b <= end { continue; }
            first = first.min(a);
            if a > end + EPS || material != previous {
                let gain = pressure(previous, thickness);
                for i in 0..3 { bands[i] *= gain[i]; }
                thickness = 0.;
            }
            thickness += b - a.max(end);
            previous = material;
            end = b;
        }
        let gain = pressure(previous, thickness);
        Connection { obstruction: Some(add(start, mul(direction, first))),
            bands: std::array::from_fn(|i| bands[i]*gain[i]) }
    }
}

pub(crate) trait Geometry {
    fn revision(&self) -> u64;
    fn trace(&self, origin: V, direction: V, max_distance: f64) -> Option<Hit>;
    /// Visibility-only tests may stop at any blocker. Path construction
    /// still needs trace() when it needs the nearest surface or its normal.
    fn clear_ray(&self, origin: V, direction: V, distance: f64) -> bool {
        self.trace(origin, direction, distance).is_none()
    }
    fn wall_distance(&self, start: V, end: V, max_distance: f64) -> f64;
    // Optional points in authored openings. They only guide visibility
    // sampling. The listener and source must actually connect through them.
    fn openings(&self) -> &[V] { &[] }
    /// Same complete segment as connection(), including both enclosures.
    /// Coverage tests can stop as soon as any real barrier is found.
    fn clear_connection(&self, start: V, end: V) -> bool {
        self.connection(start,end).obstruction.is_none()
    }
    fn connection(&self, start: V, end: V) -> Connection {
        let distance = length(sub(end, start));
        if self.visible(start, end, distance) { return Connection::CLEAR; }
        let thickness = self.wall_distance(start, end, distance);
        let mut loss = Barriers::default();
        if thickness > 0. { loss.solid(0., thickness, Material::Hard); }
        else { loss.sheets.push((0., Material::Hard)); }
        loss.connection(start, unit(sub(end,start)))
    }
    /// Optional finite reflecting surfaces. Legacy visibility/occlusion queries
    /// keep their exact behavior when a geometry owner has no material patches.
    fn reflection_patches(&self) -> Vec<super::reflections::Patch> { Vec::new() }
    fn visible(&self, start: V, end: V, max_distance: f64) -> bool {
        let delta = sub(end, start);
        let n = length(delta);
        n < 1e-6
            || self
                .trace(start, unit(delta), n.min(max_distance))
                .is_none()
    }
}
#[derive(Default)]
pub(crate) struct Snapshot {
    revision: u64,
    origin: V,
    triangles: Vec<[V; 3]>,
    triangle_materials: Vec<super::reflections::Material>,
    solids: Vec<[V; 2]>,
    oriented: Vec<OrientedSolid>,
    solid_materials: Vec<Material>,
    openings: Vec<V>,
}
pub(crate) struct OrientedSolid { center:V,half:V,yaw:f64 }
fn yaw(p:V,angle:f64)->V {let(s,c)=angle.sin_cos();[c*p[0]+s*p[2],p[1],-s*p[0]+c*p[2]]}
impl OrientedSolid {
    fn interval(&self,o:V,d:V,limit:f64)->Option<(f64,f64,V)> {
        interval(yaw(sub(o,self.center),-self.yaw),yaw(d,-self.yaw),[self.half.map(|n|-n),self.half],limit)
            .map(|(a,b,n)|(a,b,yaw(n,self.yaw)))
    }
}
impl Snapshot {
    /// Intervals through explicitly authored solid prisms, not mesh bounds.
    pub(crate) fn solid_intervals(&self,start:V,end:V)->Vec<[f64;2]> {
        let d=unit(sub(end,start));let limit=length(sub(end,start));let o=sub(start,self.origin);
        self.solids.iter().filter_map(|b| interval(o,d,*b,limit)).chain(self.oriented.iter().filter_map(|b|b.interval(o,d,limit)))
            .filter_map(|(a,z,_)|{let a=a.max(0.);let z=z.min(limit);(z>a).then_some([a,z])}).collect()
    }
    pub fn parse(v: &Value) -> Result<Self, String> {
        let revision = v["revision"]
            .as_u64()
            .ok_or("audio geometry revision required")?;
        let origin = vector(&v["origin"])?;
        let ts = v["triangles"]
            .as_array()
            .ok_or("audio triangles required")?;
        let bs = v["solids"]
            .as_array()
            .ok_or("audio solid bounds required")?;
        // Preserve both surfaces of the long enclosed flumes and the mine stairs.
        // This remains an immutable control/worker-side allocation.
        if ts.len() > 65536 || bs.len() > 4096 {
            return Err("audio geometry budget exceeded".into());
        }
        let mut triangles = Vec::with_capacity(ts.len());
        for t in ts {
            let a = t.as_array().ok_or("triangle array required")?;
            if a.len() != 3 {
                return Err("triangle needs three points".into());
            }
            let p = [vector(&a[0])?, vector(&a[1])?, vector(&a[2])?];
            if length(cross(sub(p[1], p[0]), sub(p[2], p[0]))) < 1e-10 {
                return Err("degenerate audio triangle".into());
            }
            triangles.push(p);
        }
        let triangle_materials = if v["triangle_materials"].is_null() {
            vec![super::reflections::Material::Hard; triangles.len()]
        } else {
            let rows=v["triangle_materials"].as_array().ok_or("triangle materials must be an array")?;
            if rows.len()!=triangles.len(){return Err("triangle material count mismatch".into());}
            rows.iter().map(|row|row.as_str().map(super::reflections::Material::from_name).ok_or_else(||"triangle material name required".to_string())).collect::<Result<Vec<_>,_>>()?
        };
        let mut solids = Vec::with_capacity(bs.len());
        for b in bs {
            let min = vector(&b["min"])?;
            let max = vector(&b["max"])?;
            if (0..3).any(|i| min[i] >= max[i]) {
                return Err("invalid acoustic solid".into());
            }
            solids.push([min, max]);
        }
        let mut oriented=Vec::new();
        if let Some(rows)=v["oriented_solids"].as_array() {
            if rows.len()+solids.len()>4096 {return Err("oriented solid budget exceeded".into());}
            for row in rows {
                let center=vector(&row["center"])?;let size=vector(&row["size"])?;
                let yaw=row["yaw_degrees"].as_f64().filter(|n|n.is_finite()).ok_or("solid yaw required")?.to_radians();
                if size.iter().any(|n|*n<=0.){return Err("positive solid dimensions required".into());}
                oriented.push(OrientedSolid{center,half:mul(size,0.5),yaw});
            }
        }
        let solid_materials = bs.iter().chain(v["oriented_solids"].as_array().into_iter().flatten())
            .map(|b| Material::from_name(b["material"].as_str().unwrap_or("hard"))).collect();
        let openings = v["acoustic_openings"].as_array().into_iter().flatten().take(8)
            .map(|p| vector(p).map(|point| add(origin, point))).collect::<Result<_,_>>()?;
        Ok(Self {
            solid_materials,
            openings,
            revision,
            origin,
            triangles,
            triangle_materials,
            solids,
            oriented,
        })
    }
}
fn interval(o: V, d: V, b: [V; 2], limit: f64) -> Option<(f64, f64, V)> {
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    let mut normal = [0.; 3];
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i] < b[0][i] || o[i] > b[1][i] {
                return None;
            }
            continue;
        }
        let mut a = (b[0][i] - o[i]) / d[i];
        let mut z = (b[1][i] - o[i]) / d[i];
        let mut n = -1.;
        if a > z {
            std::mem::swap(&mut a, &mut z);
            n = 1.;
        }
        if a > lo {
            lo = a;
            normal = [0.; 3];
            normal[i] = n;
        }
        hi = hi.min(z);
        if lo > hi {
            return None;
        }
    }
    if hi <= 1e-5 || lo >= limit {
        None
    } else {
        Some((lo, hi, normal))
    }
}
#[inline]
fn triangle_distance(p: &[V;3], o: V, d: V) -> Option<f64> {
    let e1 = sub(p[1], p[0]);
    let e2 = sub(p[2], p[0]);
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-10 {
        return None;
    }
    let inv = 1. / det;
    let s = sub(o, p[0]);
    let u = dot(s, h) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0. || u + v > 1. {
        return None;
    }
    let t = dot(e2, q) * inv;
    Some(t)
}

impl Snapshot {
    pub fn barriers(&self, start: V, d: V, limit: f64, out: &mut Barriers) {
        let o = sub(start, self.origin);
        let solids = self.solids.iter().map(|b| interval(o, d, *b, limit))
            .chain(self.oriented.iter().map(|b| b.interval(o, d, limit)));
        for (intersection, material) in solids.zip(&self.solid_materials) {
            if let Some((a,b,_)) = intersection {
                out.solid(a.max(0.), b.min(limit), *material);
            }
        }
        for (p, material) in self.triangles.iter().zip(&self.triangle_materials) {
            if let Some(t) = triangle_distance(p, o, d) {
                if t > 1e-5 && t < limit { out.sheets.push((t,*material)); }
            }
        }
    }
}

impl Geometry for Snapshot {
    fn openings(&self) -> &[V] { &self.openings }
    fn connection(&self, start: V, end: V) -> Connection {
        let delta = sub(end, start);
        let d = unit(delta);
        let mut loss = Barriers::default();
        self.barriers(start, d, length(delta), &mut loss);
        loss.connection(start,d)
    }
    fn reflection_patches(&self) -> Vec<super::reflections::Patch> {
        use super::reflections::{Material,Patch};
        let mut patches:Vec<_>=self.triangles.iter().zip(&self.triangle_materials).map(|(triangle,material)|Patch{triangle:triangle.map(|p|add(self.origin,p)),material:*material}).collect();
        // Bare box snapshots (tests and generic geometry clients) still expose
        // their finite surfaces. Authored mesh snapshots already have faces;
        // omit duplicate unlabelled box faces that would erase surface labels.
        if self.triangles.is_empty() {
            let mut append=|points:[V;8]| {
                for face in [[0,4,6,2],[1,3,7,5],[0,1,5,4],[2,6,7,3],[0,2,3,1],[4,5,7,6]] {
                    for indices in [[0,1,2],[0,2,3]] {
                        patches.push(Patch{triangle:indices.map(|i|add(self.origin,points[face[i]])),material:Material::Hard});
                    }
                }
            };
            for bounds in &self.solids {append(std::array::from_fn(|i|std::array::from_fn(|axis|bounds[usize::from(i&(1<<axis)!=0)][axis])));}
            for solid in &self.oriented {append(std::array::from_fn(|i|add(solid.center,yaw(std::array::from_fn(|axis|solid.half[axis]*if i&(1<<axis)==0{-1.}else{1.}),solid.yaw))));}
        }
        patches
    }

    fn revision(&self) -> u64 {
        self.revision
    }
    fn trace(&self, origin: V, direction: V, max_distance: f64) -> Option<Hit> {
        let o = sub(origin, self.origin);
        let d = unit(direction);
        if length(d) < 0.5 {
            return None;
        }
        let mut nearest = max_distance;
        let mut normal = [0.; 3];
        let mut found = false;
        for b in &self.solids {
            if let Some((lo, hi, n)) = interval(o, d, *b, nearest) {
                let (t, n) = if lo > 1e-5 {
                    (lo, n)
                } else {
                    (hi, mul(d, -1.))
                };
                if t > 1e-5 && t < nearest {
                    nearest = t;
                    normal = n;
                    found = true;
                }
            }
        }
        for b in &self.oriented {
            if let Some((lo,hi,n))=b.interval(o,d,nearest) {
                let(t,n)=if lo>1e-5{(lo,n)}else{(hi,mul(d,-1.))};
                if t>1e-5 && t<nearest{nearest=t;normal=n;found=true;}
            }
        }
        for p in &self.triangles {
            let Some(t) = triangle_distance(p, o, d) else { continue };
            if t > 1e-5 && t < nearest {
                nearest = t;
                normal = unit(cross(sub(p[1],p[0]), sub(p[2],p[0])));
                if dot(normal, d) > 0. {
                    normal = mul(normal, -1.)
                }
                found = true;
            }
        }
        found.then(|| Hit {
            position: add(origin, mul(d, nearest)),
            normal,
            distance: nearest,
        })
    }
    fn wall_distance(&self, start: V, end: V, max_distance: f64) -> f64 {
        // Bounds are volumetric acoustic solids. Surface triangles alone carry no invented thickness.
        let d = unit(sub(end, start));
        let limit = length(sub(end, start)).min(max_distance);
        let mut spans: Vec<(f64, f64)> = self.solid_intervals(start,add(start,mul(d,limit))).into_iter().map(|[a,b]|(a,b)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut total, mut end) = (0., 0.);
        for (a, z) in spans {
            if z > end {
                total += z - a.max(end);
                end = z;
            }
        }
        total.max(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surface_tags_colour_the_measured_solid_once_and_seams_do_not_multiply_loss() {
        let mut scene=serde_json::json!({"revision":1,"origin":[0,0,0],
            "solids":[{"min":[-1.,-1.,1.],"max":[1.,1.,1.25]}],
            "triangles":[[[-1.,-1.,1.],[1.,-1.,1.],[1.,1.,1.]],
                         [[-1.,-1.,1.],[-1.,1.,1.],[1.,1.,1.]]],
            "triangle_materials":["wood","wood"]});
        let test=|v:&Value| Snapshot::parse(v).unwrap().connection([0.;3],[0.,0.,4.]).bands;
        assert_eq!(test(&scene),pressure(Material::Wood,0.25));
        scene["solids"]=serde_json::json!([]);
        let sheet=test(&scene);
        assert!(sheet[0] < 1. && sheet[0] > sheet[2]);
        scene["triangles"].as_array_mut().unwrap().pop();
        scene["triangle_materials"].as_array_mut().unwrap().pop();
        assert_eq!(test(&scene),sheet);
    }

    #[test]
    fn oriented_authored_wall_has_actual_thickness() {
        let s=Snapshot::parse(&serde_json::json!({"revision":1,"origin":[0,6371000,0],"triangles":[],"solids":[],"oriented_solids":[{"center":[0,0,0],"size":[1,2,4],"yaw_degrees":45}]})).unwrap();
        let start=[-5.,6371000.,0.];let end=[5.,6371000.,0.];
        assert!((s.wall_distance(start,end,10.)-2_f64.sqrt()).abs()<1e-8);
        let h=s.trace(start,[1.,0.,0.],10.).unwrap();
        assert!((h.distance-(5.-0.5*2_f64.sqrt())).abs()<1e-8);
    }
    #[test]
    fn overlapping_solids_do_not_double_count_wall_thickness() {
        let s=Snapshot::parse(&serde_json::json!({"revision":7,"origin":[0,0,0],"triangles":[],"solids":[{"min":[1,-1,-1],"max":[3,1,1]},{"min":[2,-1,-1],"max":[4,1,1]}]})).unwrap();
        assert!((s.wall_distance([0.; 3], [6., 0., 0.], 64.) - 3.).abs() < 1e-10);
        let hit = s.trace([0.; 3], [1., 0., 0.], 64.).unwrap();
        assert!((hit.distance - 1.).abs() < 1e-10);
        assert_eq!(hit.normal, [-1., 0., 0.]);
        assert!(!s.visible([0.; 3], [6., 0., 0.], 64.));
    }
}
