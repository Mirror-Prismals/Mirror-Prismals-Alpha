//! Shared outdoor diffuse response. Geometry and authored albedo remain in the
//! terrain builder; energy is evaluated in linear space before display encoding.
use crate::base_system::layer_four::atmosphere::Lighting;
use std::sync::OnceLock;
type V = [f64; 3];
const TRANSFER_SAMPLES: usize = 16_384;
struct Transfer {
    linear: Box<[f64]>,
    display: Box<[f64]>,
}
impl Transfer {
    fn shared() -> &'static Self {
        static TABLE: OnceLock<Transfer> = OnceLock::new();
        TABLE.get_or_init(|| Self {
            linear: (0..=TRANSFER_SAMPLES).map(|i| (i as f64 / TRANSFER_SAMPLES as f64).powf(2.2)).collect(),
            // Sample display encoding in sqrt(linear) space. Uniform linear
            // samples lose precision around black, where the curve is steep.
            display: (0..=TRANSFER_SAMPLES).map(|i| (i as f64 / TRANSFER_SAMPLES as f64).powf(2. / 2.2)).collect(),
        })
    }
    #[inline]
    fn sample(table: &[f64], value: f64) -> f64 {
        let x=value * TRANSFER_SAMPLES as f64;
        let i=x as usize;
        if i>=TRANSFER_SAMPLES {return table[TRANSFER_SAMPLES];}
        table[i] + (table[i+1]-table[i])*(x-i as f64)
    }
    #[inline]
    fn linear(&self, value:f64)->f64 {
        if value<=0. {0.} else if value>1. {value.powf(2.2)} else {Self::sample(&self.linear,value)}
    }
    #[inline]
    fn display(&self, value:f64)->f64 {
        let value=value.max(0.);
        let mapped=if value>0.8 {1.-0.2*(-(value-0.8)/0.2).exp()} else {value};
        Self::sample(&self.display,mapped.sqrt())
    }
}
pub(super) struct Illumination {
    sun: V,
    ambient: V,
    direction: V,
    up: V,
    transfer: &'static Transfer,
}
impl Illumination {
    pub(super) fn new(light: &Lighting) -> Self {
        Self {
            sun: light.sun_color().map(|v| v.max(0.).powf(2.2) * 1.6),
            ambient: light.ambient().map(|v| v.max(0.).powf(1.4) * 1.25),
            direction: light.primary,
            up: light.up,
            transfer: Transfer::shared(),
        }
    }
    pub(super) fn shade(&self, albedo: V, mut normal: V, visibility: f64, sky_visibility: f64) -> V {
        let dot = |a: V, b: V| a.iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
        // Terrain winding is two-sided in the source transport. Choose its
        // outward physical normal, rather than lighting both slopes equally.
        if dot(normal, self.up) < 0. { normal = normal.map(|v| -v); }
        let direct = dot(normal, self.direction).max(0.) * visibility;
        let hemisphere = (dot(normal, self.up) * 0.5 + 0.5).clamp(0., 1.);
        std::array::from_fn(|i| {
            let sky = [0.42,0.39,0.30][i] * (1.-hemisphere) + [0.80,0.92,1.12][i] * hemisphere;
            let linear = self.transfer.linear(albedo[i])
                * (self.sun[i] * direct * 0.965 + self.ambient[i] * sky * sky_visibility);
            self.transfer.display(linear)
        })
    }
    pub(super) fn ground(&self, albedo:V, normal:V, light:[f64;3], world:V, day:f64)->V {
        self.shade(forest_floor(albedo,light[2],world,day),normal,light[0],light[1])
    }
}
/// Presentation-only soil/litter color. Substance, support and collision remain
/// the accepted matter field. Open glades and non-green materials are unchanged.
fn forest_floor(albedo:V, litter:f64, world:V, day:f64)->V {
    if albedo[1]<=albedo[0]*1.12 || albedo[2]>=albedo[1]*0.8 {return albedo;}
    let cover=litter.clamp(0.,1.);
    if cover<=0. {return albedo;}
    let patch=(0.5+0.25*(world[0]*0.37+world[2]*0.23).sin()+0.25*(world[0]*0.91-world[2]*0.71).sin()).clamp(0.,1.);
    let autumn=if day>245. || day<95. {1.} else {0.65};
    let litter=[0.225+0.065*patch,0.170+0.045*patch,0.105+0.035*patch];
    let mix=cover*(0.90+0.09*autumn);
    std::array::from_fn(|i|albedo[i]*(1.-mix)+litter[i]*mix)
}
fn display(value: f64) -> f64 {
    Transfer::shared().display(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sun_facing_slopes_and_canopy_shadows_have_distinct_irradiance() {
        let l = Illumination {sun:[1.;3],ambient:[0.1;3],direction:[0.8,0.6,0.],up:[0.,1.,0.],transfer:Transfer::shared()};
        let bright=l.shade([0.3;3],[0.8,0.6,0.],1.,1.);
        let away=l.shade([0.3;3],[-0.8,0.6,0.],1.,1.);
        let shade=l.shade([0.3;3],[0.8,0.6,0.],0.12,0.6);
        assert!(bright[1]>away[1]*1.5 && bright[1]>shade[1]*1.5);
    }
    #[test]
    fn display_shoulder_is_continuous_and_bounded() {
        assert!((display(0.8-1e-8)-display(0.8+1e-8)).abs()<1e-6);
        for value in [0.,0.01,0.8,1.,10.,1000.] {assert!((0. ..=1.).contains(&display(value)));}
    }
    #[test]
    fn forest_floor_preserves_glades_and_nonplant_materials() {
        let green=[0.18,0.34,0.08];let p=[120.,6371000.,-20.];
        assert_eq!(forest_floor(green,0.,p,300.),green);
        assert_eq!(forest_floor([0.4,0.3,0.2],0.2,p,300.),[0.4,0.3,0.2]);
        let a=forest_floor(green,0.25,p,300.);let b=forest_floor(green,0.25,[122.,6371000.,-18.],300.);
        assert!(a[0]>green[0] && a[1]<green[1]);assert_ne!(a,b);
        assert!(a.iter().chain(&b).all(|v|(0. ..=1.).contains(v)));
    }
    #[test]
    fn lookup_preserves_the_display_curve_including_dark_values() {
        let table=Transfer::shared();
        let mut previous=0.;
        for i in 0..=100_000 {
            let x=i as f64/100_000.;
            assert!((table.linear(x)-x.powf(2.2)).abs()<2e-8);
            // Log-spaced dark samples and the full shoulder are both covered.
            for value in [x*x, x*4.] {
                let mapped=if value>0.8 {1.-0.2*(-(value-0.8)/0.2).exp()}else{value};
                assert!((table.display(value)-mapped.powf(1./2.2)).abs()<8e-6,"{value}");
            }
            let encoded=table.display(x);
            assert!(encoded>=previous);previous=encoded;
        }
    }
}
