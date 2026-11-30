//! Christmas fern rosettes: arching rachises with attached paired pinnae.
//! Static variants share the normal vegetation transform and wind path.
use super::{Asset, Lod};
use crate::vegetation::math::*;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
struct Frond {
    radial: V,
    side: V,
    length: f64,
    height: f64,
    seed: u64,
}
impl Frond {
    fn new(variant: u64, index: usize) -> Self {
        let seed = hash(0x6665726e5f726f73 ^ variant * 104729 ^ index as u64 * 7919);
        let angle = index as f64 * std::f64::consts::TAU / 8.
            + (random(seed, 1) - 0.5) * 0.40
            + variant as f64 * 0.43;
        let length = 0.62 + random(seed, 2) * 0.28;
        let height =
            length * (if index % 3 == 0 { 0.73 } else { 0.52 }) * (0.91 + random(seed, 3) * 0.18);
        Self {
            radial: [angle.cos(), 0., angle.sin()],
            side: [-angle.sin(), 0., angle.cos()],
            length,
            height,
            seed,
        }
    }
    fn point(self, t: f64) -> V {
        // Cubic Bezier: rise close to the crown, open outwards, then hang down.
        let u = 1. - t;
        let radius = self.length * (3. * u * u * t * 0.12 + 3. * u * t * t * 0.57 + t * t * t);
        let y = 0.012
            + self.height * (3. * u * u * t * 0.92 + 3. * u * t * t * 1.10 + t * t * t * 0.20);
        let curl = (random(self.seed, 4) - 0.5) * self.length * 0.16 * t * t;
        add(
            add(mul(self.radial, radius), mul(self.side, curl)),
            [0., y, 0.],
        )
    }
    fn tangent(self, t: f64) -> V {
        unit(sub(
            self.point((t + 0.0001).min(1.)),
            self.point((t - 0.0001).max(0.)),
        ))
    }
    fn pinna(self, pair: usize, side: f64) -> (V, V, V, f64, f64) {
        let seed = hash(self.seed ^ pair as u64 * 32452843 ^ u64::from(side > 0.));
        let t = 0.16 + pair as f64 * 0.070 + (random(seed, 1) - 0.5) * 0.010;
        let stem = self.point(t);
        let along = self.tangent(t);
        let axis = unit(add(
            mul(self.side, side),
            mul(along, 0.28 + random(seed, 2) * 0.18),
        ));
        let normal = unit(cross(along, axis));
        let normal = if normal[1] < 0. {
            mul(normal, -1.)
        } else {
            normal
        };
        let length = self.length * 0.205 * (1. - t).powf(0.60) * (0.88 + random(seed, 3) * 0.20);
        (
            stem,
            axis,
            normal,
            length,
            length * (0.36 + random(seed, 4) * 0.07),
        )
    }
}

fn vertex(p: V, n: V, uv: [f32; 2], tile: f32, ao: f32) -> [f32; 16] {
    [
        p[0] as f32,
        p[1] as f32,
        p[2] as f32,
        n[0] as f32,
        n[1] as f32,
        n[2] as f32,
        uv[0],
        uv[1],
        0.14,
        0.29,
        0.055,
        7.,
        0.30,
        0.70,
        ao,
        tile,
    ]
}

fn leaflet(
    mesh: &mut Lod,
    base: V,
    axis: V,
    normal: V,
    length: f64,
    width: f64,
    tile: f32,
    detailed: bool,
) {
    let across = unit(cross(normal, axis));
    let make = |u: f64, v: f64| {
        let bend = length * (0.075 * (u * std::f64::consts::PI).sin() - 0.08 * v * v);
        let p = add(
            base,
            add(
                add(mul(axis, u * length), mul(across, v * width)),
                mul(normal, bend),
            ),
        );
        let n = unit(sub(
            normal,
            add(
                mul(
                    axis,
                    0.075 * std::f64::consts::PI * (u * std::f64::consts::PI).cos(),
                ),
                mul(across, -0.16 * v * length / width),
            ),
        ));
        vertex(p, n, [u as f32, (v + 0.5) as f32], tile, 0.80)
    };
    let offset = mesh.vertices.len() as u32;
    if detailed {
        // An uneven basal shoulder and a narrowing tip avoid needle-like pinnae.
        mesh.vertices.extend([
            make(0., 0.),
            make(0.20, -0.38),
            make(0.67, -0.48),
            make(1., 0.),
            make(0.64, 0.44),
            make(0.17, 0.46),
        ]);
        for t in [[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]] {
            mesh.indices.extend(t.map(|i| i + offset));
        }
    } else {
        mesh.vertices.extend([
            make(0., 0.),
            make(0.52, -0.47),
            make(1., 0.),
            make(0.52, 0.47),
        ]);
        mesh.indices.extend([
            offset,
            offset + 1,
            offset + 2,
            offset,
            offset + 2,
            offset + 3,
        ]);
    }
}

fn build(variant: u64, level: usize) -> Lod {
    let mut mesh = Lod {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let fronds: &[usize] = match level {
        0 => &[0, 1, 3, 4, 5, 7],
        1 => &[0, 1, 3, 4, 5, 7],
        _ => &[0, 2, 4, 6],
    };
    let pairs: &[usize] = match level {
        0 => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        1 => &[0, 2, 4, 6, 8, 11],
        _ => &[1, 6, 11],
    };
    let segments = match level {
        0 => 6,
        1 => 4,
        _ => 3,
    };
    for &id in fronds {
        let f = Frond::new(variant, id);
        let offset = mesh.vertices.len() as u32;
        for i in 0..=segments {
            let t = i as f64 / segments as f64;
            let p = f.point(t);
            let n = unit(cross(f.side, f.tangent(t)));
            let n = if n[1] < 0. { mul(n, -1.) } else { n };
            let half_width = 0.004 * (1. - t) + 0.0008;
            mesh.vertices.extend([
                vertex(
                    add(p, mul(f.side, -half_width)),
                    n,
                    [0.48, t as f32],
                    6.,
                    0.65 + 0.2 * t as f32,
                ),
                vertex(
                    add(p, mul(f.side, half_width)),
                    n,
                    [0.52, t as f32],
                    6.,
                    0.65 + 0.2 * t as f32,
                ),
            ]);
        }
        for i in 0..segments as u32 {
            let a = offset + i * 2;
            mesh.indices.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
        }
        for &pair in pairs {
            for side in [-1., 1.] {
                let (base, axis, normal, length, width) = f.pinna(pair, side);
                leaflet(
                    &mut mesh,
                    base,
                    axis,
                    normal,
                    length,
                    width,
                    if pair >= 9 { 6. } else { 5. },
                    level == 0,
                );
            }
        }
        let base = f.point(0.92);
        let axis = f.tangent(0.92);
        let normal = unit(cross(f.side, axis));
        let normal = if normal[1] < 0. {
            mul(normal, -1.)
        } else {
            normal
        };
        leaflet(
            &mut mesh,
            base,
            axis,
            normal,
            f.length * 0.09,
            f.length * 0.025,
            6.,
            level == 0,
        );
    }
    mesh
}

pub(super) fn assets() -> &'static [Asset] {
    static DATA: OnceLock<Vec<Asset>> = OnceLock::new();
    DATA.get_or_init(|| {
        (0..3)
            .map(|variant| Asset {
                name: format!("christmas_fern_rosette_{:02}", variant + 1),
                species: "christmas_fern".into(),
                lods: (0..3).map(|level| build(variant, level)).collect(),
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arching_fern_rosettes_have_grounded_paired_pinnae_and_bounded_lods() {
        for variant in 0..3 {
            for id in 0..8 {
                let f = Frond::new(variant, id);
                let peak = (0..101)
                    .map(|i| f.point(i as f64 / 100.)[1])
                    .fold(0., f64::max);
                assert!(f.point(1.)[1] < peak * 0.55);
                assert!(f.length > peak * 1.5);
                for pair in 0..12 {
                    for side in [-1., 1.] {
                        let (p, axis, n, length, width) = f.pinna(pair, side);
                        assert!(p[1] > 0. && length > width && n[1] > 0.);
                        let mut m = Lod {
                            vertices: vec![],
                            indices: vec![],
                        };
                        leaflet(&mut m, p, axis, n, length, width, 5., true);
                        assert_eq!(&m.vertices[0][..3], &p.map(|v| v as f32));
                    }
                }
            }
            for (level, count) in [(0, 672), (1, 204), (2, 80)] {
                let m = build(variant, level);
                assert_eq!(m.indices.len() / 3, count);
                assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
                assert!(
                    m.vertices
                        .iter()
                        .all(|v| v.iter().all(|x| x.is_finite()) && v[1] > 0. && v[1] < 0.65)
                );
                assert!(
                    m.vertices
                        .iter()
                        .all(|v| v[11] == 7. && (v[15] == 5. || v[15] == 6.))
                );
            }
        }
    }
}
