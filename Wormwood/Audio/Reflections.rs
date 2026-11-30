//! Material-aware image sources, prepared outside the real-time callback.
//! Specular first/second-order arrivals are separate from the legacy gain estimator.
//! Presets are explicit approximations, not measured construction assemblies.
use super::{V, add, sub, mul, dot, cross, length, unit, geometry::Geometry};
use std::collections::BTreeMap;

pub(crate) const MAX_TAPS: usize = 24;
const MAX_PLANES: usize = 40;
const MAX_VISIBILITY_PATHS: usize = 96;
const MAX_PATH_METRES: f64 = 512.;
const END_EPSILON: f64 = 0.003;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tap {
    pub delay_seconds: f32,
    /// Direction toward the last reflecting surface, as seen by the listener.
    pub direction: V,
    /// Direction toward the first reflecting surface, as seen by the source.
    pub departure_direction: V,
    pub bands: [f32; 3],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Material { #[default] Hard, Stone, Wood, Carpet, Cloth }
impl Material {
    pub fn from_name(name: &str) -> Self {
        match name { "stone" => Self::Stone, "wood" => Self::Wood,
            "carpet" => Self::Carpet, "cloth" => Self::Cloth, _ => Self::Hard }
    }
    pub fn name(self) -> &'static str { match self {
        Self::Hard=>"hard",Self::Stone=>"stone",Self::Wood=>"wood",Self::Carpet=>"carpet",Self::Cloth=>"cloth"
    }}
    /// Energy reflectance in low/mid/high bands. Pressure gains use its square root.
    pub fn reflectance(self) -> [f64;3] { match self {
        Self::Hard=>[0.98,0.97,0.94], Self::Stone=>[0.98,0.96,0.93],
        Self::Wood=>[0.90,0.84,0.76], Self::Carpet=>[0.85,0.45,0.15], Self::Cloth=>[0.75,0.35,0.10],
    }}
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Patch { pub triangle: [V;3], pub material: Material }
struct Plane { normal:V, offset:f64, patches:Vec<Patch>, center:V, radius:f64 }
impl Plane {
    fn signed(&self,p:V)->f64 { dot(self.normal,p)-self.offset }
    fn image(&self,p:V)->V { sub(p,mul(self.normal,2.*self.signed(p))) }
    fn crossing(&self,a:V,b:V)->Option<V> {
        let denominator=dot(self.normal,sub(b,a));
        if denominator.abs()<1e-10 {return None;}
        let t=-self.signed(a)/denominator;
        (t>1e-7&&t<1.-1e-7).then(||add(a,mul(sub(b,a),t)))
    }
    fn material_at(&self,p:V)->Option<Material> {
        self.patches.iter().filter(|patch|inside(p,patch.triangle)).map(|p|p.material)
            .min_by(|a,b|a.reflectance().iter().sum::<f64>().total_cmp(&b.reflectance().iter().sum::<f64>()))
    }
    fn near(&self,p:V)->f64 { (length(sub(p,self.center))-self.radius).max(self.signed(p).abs()) }
}
fn inside(p:V,t:[V;3])->bool {
    let a=sub(t[1],t[0]);let b=sub(t[2],t[0]);let q=sub(p,t[0]);
    let aa=dot(a,a);let ab=dot(a,b);let bb=dot(b,b);let aq=dot(a,q);let bq=dot(b,q);
    let denominator=aa*bb-ab*ab;
    if denominator<=1e-18{return false;}
    let u=(bb*aq-ab*bq)/denominator;let v=(aa*bq-ab*aq)/denominator;
    u>=-1e-7&&v>=-1e-7&&u+v<=1.+1e-7
}
/// Cache for an immutable geometry revision. Preparation groups triangle seams
/// on one plane so they produce one physical image, not one echo per triangle.
pub(crate) struct Prepared { planes:Vec<Plane> }
impl Prepared {
    pub fn new<G:Geometry+?Sized>(geometry:&G)->Self {
        let mut groups:BTreeMap<[i64;4],Vec<Patch>>=BTreeMap::new();
        for patch in geometry.reflection_patches().into_iter().take(65536) {
            if patch.triangle.iter().flatten().any(|v|!v.is_finite()){continue;}
            let mut n=unit(cross(sub(patch.triangle[1],patch.triangle[0]),sub(patch.triangle[2],patch.triangle[0])));
            if length(n)<0.9{continue;}
            let major=(0..3).max_by(|a,b|n[*a].abs().total_cmp(&n[*b].abs())).unwrap();
            if n[major]<0.{n=mul(n,-1.);}
            let key=[(n[0]*1e6).round() as i64,(n[1]*1e6).round() as i64,(n[2]*1e6).round() as i64,(dot(n,patch.triangle[0])*1e3).round() as i64];
            groups.entry(key).or_default().push(patch);
        }
        let planes=groups.into_values().map(|patches|{
            let t=patches[0].triangle;
            let mut normal=unit(cross(sub(t[1],t[0]),sub(t[2],t[0])));
            let major=(0..3).max_by(|a,b|normal[*a].abs().total_cmp(&normal[*b].abs())).unwrap();
            if normal[major]<0.{normal=mul(normal,-1.);}
            let offset=dot(normal,t[0]);
            let mut min=[f64::INFINITY;3];let mut max=[f64::NEG_INFINITY;3];
            for p in patches.iter().flat_map(|p|p.triangle){for i in 0..3{min[i]=min[i].min(p[i]);max[i]=max[i].max(p[i]);}}
            let center=mul(add(min,max),0.5);let radius=length(sub(max,center));
            Plane{normal,offset,patches,center,radius}
        }).collect();
        Self{planes}
    }
    pub fn is_empty(&self)->bool {self.planes.is_empty()}
    pub fn solve<G:Geometry+?Sized>(&self,geometry:&G,source:V,listener:V)->Vec<Tap> {
        if [source,listener].iter().flatten().any(|v|!v.is_finite()){return Vec::new();}
        let mut nearby:Vec<_>=self.planes.iter().filter_map(|p|{
            let score=p.near(source)+p.near(listener);
            (score<MAX_PATH_METRES).then_some((score,p))
        }).collect();
        nearby.sort_by(|a,b|a.0.total_cmp(&b.0));nearby.truncate(MAX_PLANES);
        let mut candidates=Vec::new();
        for (_,a) in &nearby {
            if a.signed(source)*a.signed(listener)<=1e-8{continue;}
            let Some(point)=a.crossing(listener,a.image(source)) else{continue;};
            let Some(material)=a.material_at(point) else{continue;};
            if let Some(c)=Candidate::new(source,listener,point,None,material.reflectance()) {candidates.push(c);}
        }
        for (i,(_,a)) in nearby.iter().enumerate(){for (j,(_,b)) in nearby.iter().enumerate(){
            if i==j{continue;}
            let first_image=a.image(source);
            let Some(second)=b.crossing(listener,b.image(first_image)) else{continue;};
            let Some(first)=a.crossing(second,first_image) else{continue;};
            if a.signed(source)*a.signed(second)<=1e-8||b.signed(first)*b.signed(listener)<=1e-8{continue;}
            let (Some(ma),Some(mb))=(a.material_at(first),b.material_at(second)) else{continue;};
            let reflectance=std::array::from_fn(|k|ma.reflectance()[k]*mb.reflectance()[k]);
            if let Some(c)=Candidate::new(source,listener,first,Some(second),reflectance){candidates.push(c);}
        }}
        candidates.sort_by(|a,b|b.strength.total_cmp(&a.strength).then(a.tap.delay_seconds.total_cmp(&b.tap.delay_seconds)));
        let mut accepted:Vec<Tap>=Vec::new();let mut checked=0;
        for c in candidates {
            if accepted.iter().any(|t|(t.delay_seconds-c.tap.delay_seconds).abs()<1e-6 && dot(t.direction,c.tap.direction)>1.-1e-7 && dot(t.departure_direction,c.tap.departure_direction)>1.-1e-7){continue;}
            if checked==MAX_VISIBILITY_PATHS || accepted.len()==MAX_TAPS{break;}
            checked+=1;
            let mut path=vec![source,c.first];if let Some(second)=c.second {path.push(second);}path.push(listener);
            if path.windows(2).all(|p|clear_segment(geometry,p[0],p[1])){accepted.push(c.tap);}
        }
        accepted.sort_by(|a,b|a.delay_seconds.total_cmp(&b.delay_seconds));accepted
    }
    /// Statistical late-decay estimate from bounded isotropic observations.
    /// Unmapped hits are not assigned an invented material. Open/unmapped scenes
    /// have no tail estimate. This is not a low-frequency room-mode simulation.
    pub fn decay<G:Geometry+?Sized>(&self,geometry:&G,listener:V)->Option<[f32;3]> {
        if self.planes.is_empty() || listener.iter().any(|v|!v.is_finite()){return None;}
        let mut hits=0usize;let mut classified=0usize;let mut length_sum=0.;let mut energy=[0.;3];
        for i in 0..32 {
            let z=1.-2.*(i as f64+0.5)/32.;let r=(1.-z*z).sqrt();let phi=i as f64*2.399963229728653;
            let direction=[r*phi.cos(),r*phi.sin(),z];
            if let Some(hit)=geometry.trace(listener,direction,128.) {
                hits+=1;
                if let Some(material)=self.planes.iter().filter(|p|p.signed(hit.position).abs()<0.01).find_map(|p|p.material_at(hit.position)) {
                    classified+=1;length_sum+=hit.distance;
                    for k in 0..3{energy[k]+=material.reflectance()[k];}
                }
            }
        }
        if hits<24||classified<24{return None;}
        // Isotropic mean wall distance estimates half a mean free path.
        // Escape directions contribute zero survival, reducing decay at openings.
        let mean_flight=2.*length_sum/classified as f64;
        Some(std::array::from_fn(|k|{
            let survival=(energy[k]/32.).clamp(0.001,0.995);
            ((-6.*std::f64::consts::LN_10/survival.ln())*mean_flight/343.).clamp(0.08,5.) as f32
        }))
    }
}
struct Candidate {tap:Tap,first:V,second:Option<V>,strength:f64}
impl Candidate {
    fn new(source:V,listener:V,first:V,second:Option<V>,energy:[f64;3])->Option<Self>{
        let last=second.unwrap_or(first);
        let distance=length(sub(source,first))+second.map_or(0.,|p|length(sub(p,first)))+length(sub(listener,last));
        if !distance.is_finite() || !(0.01..MAX_PATH_METRES).contains(&distance){return None;}
        let bands=energy.map(|e|(4./distance.max(4.)*e.sqrt()) as f32);
        Some(Self{tap:Tap{delay_seconds:(distance/343.) as f32,direction:unit(sub(last,listener)),departure_direction:unit(sub(first,source)),bands},first,second,strength:bands.iter().map(|v|*v as f64).sum()})
    }
}
fn clear_segment<G:Geometry+?Sized>(geometry:&G,a:V,b:V)->bool {
    let delta=sub(b,a);let distance=length(delta);
    if distance<END_EPSILON*2. {return false;}
    let direction=mul(delta,1./distance);
    geometry.trace(add(a,mul(direction,END_EPSILON)),direction,distance-END_EPSILON*2.).is_none()
}
pub(crate) fn solve<G:Geometry+?Sized>(geometry:&G,source:V,listener:V)->Vec<Tap>{Prepared::new(geometry).solve(geometry,source,listener)}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::geometry::Snapshot;
    fn scene(triangles:Vec<[V;3]>,materials:Vec<&str>,solids:serde_json::Value)->Snapshot {
        Snapshot::parse(&serde_json::json!({"revision":1,"origin":[0.,0.,0.],"triangles":triangles,"triangle_materials":materials,"solids":solids})).unwrap()
    }
    fn wall(x:f64)->Vec<[V;3]>{vec![[[x,-20.,-20.],[x,20.,-20.],[x,20.,20.]],[[x,-20.,-20.],[x,20.,20.],[x,-20.,20.]]]}
    #[test]fn wall_image_timing_direction_and_seam_are_analytic(){
        let g=scene(wall(0.),vec!["stone";2],serde_json::json!([]));
        let taps=solve(&g,[2.,0.,0.],[4.,0.,0.]);assert_eq!(taps.len(),1);
        assert!((taps[0].delay_seconds-6./343.).abs()<1e-7);
        assert_eq!(taps[0].direction,[-1.,0.,0.]);assert_eq!(taps[0].departure_direction,[-1.,0.,0.]);
        assert!((taps[0].bands[0]-(4./6.*0.98_f32.sqrt())).abs()<1e-6);
    }
    #[test]fn second_wall_adds_real_second_order_paths(){
        let mut triangles=wall(0.);triangles.extend(wall(10.));
        let g=scene(triangles,vec!["stone";4],serde_json::json!([]));
        let taps=solve(&g,[3.,0.,0.],[7.,0.,0.]);
        // First arrivals traverse 10m; the two ordered double reflections 16m/24m.
        assert_eq!(taps.len(),4);
        for distance in [10.,16.,24.] {assert!(taps.iter().any(|t|(t.delay_seconds-distance/343.).abs()<1e-7));}
    }
    #[test]fn reflection_requires_finite_patch_and_clear_legs(){
        let g=scene(wall(0.),vec!["stone";2],serde_json::json!([{ "min":[0.7,-1.,-1.],"max":[1.3,1.,1.] }]));
        assert!(solve(&g,[2.,0.,0.],[4.,0.,0.]).is_empty());
        let tiny=scene(vec![[[0.,9.,9.],[0.,10.,9.],[0.,9.,10.]]],vec!["stone"],serde_json::json!([]));
        assert!(solve(&tiny,[2.,0.,0.],[4.,0.,0.]).is_empty());
        let opposite=scene(wall(0.),vec!["stone";2],serde_json::json!([]));
        assert!(solve(&opposite,[-2.,0.,0.],[4.,0.,0.]).is_empty());
    }
    #[test]fn material_changes_color_without_changing_time(){
        let hard=solve(&scene(wall(0.),vec!["stone";2],serde_json::json!([])),[2.,0.,0.],[4.,0.,0.]);
        let soft=solve(&scene(wall(0.),vec!["cloth";2],serde_json::json!([])),[2.,0.,0.],[4.,0.,0.]);
        assert_eq!(hard[0].delay_seconds,soft[0].delay_seconds);
        assert!(soft[0].bands[2]<hard[0].bands[2]*0.4);
        assert!(soft[0].bands[0]>soft[0].bands[2]);
    }
    #[test]fn enclosure_decay_uses_material_absorption(){
        let hard=Snapshot::parse(&serde_json::json!({"revision":1,"origin":[0.,0.,0.],"triangles":[],"solids":[{"min":[-5.,-5.,-5.],"max":[5.,5.,5.]}]})).unwrap();
        let prepared=Prepared::new(&hard);let hard_decay=prepared.decay(&hard,[0.;3]).unwrap();
        assert!(hard_decay.iter().all(|t|t.is_finite()&&*t>0.));
        let triangles:Vec<_>=hard.reflection_patches().into_iter().map(|p|p.triangle).collect();
        let soft=scene(triangles.clone(),vec!["cloth";triangles.len()],serde_json::json!([]));
        let soft_decay=Prepared::new(&soft).decay(&soft,[0.;3]).unwrap();
        assert!(soft_decay[2]<hard_decay[2]);assert!(soft_decay[2]<soft_decay[0]);
    }
    #[test]fn translated_scene_keeps_path_length_and_material(){
        let origin=[0.,6_371_000.,0.];
        let g=Snapshot::parse(&serde_json::json!({"revision":1,"origin":origin,"triangles":wall(0.),"triangle_materials":["cloth","cloth"],"solids":[]})).unwrap();
        let taps=solve(&g,add(origin,[2.,0.,0.]),add(origin,[4.,0.,0.]));
        assert_eq!(taps.len(),1);assert!((taps[0].delay_seconds-6./343.).abs()<1e-7);
        assert!(taps[0].bands[2]<taps[0].bands[0]);
    }
    #[test]fn open_scene_has_no_late_tail(){let g=scene(wall(0.),vec!["stone";2],serde_json::json!([]));assert!(Prepared::new(&g).decay(&g,[2.,0.,0.]).is_none());}
}
