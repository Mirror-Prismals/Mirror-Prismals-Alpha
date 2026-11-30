//! Low, irregular mountain-laurel shrubs with connected woody forks and leaves.
use super::{Asset, Lod};
use crate::vegetation::math::*;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
struct Branch {
    start: V,
    control: V,
    end: V,
    radius: f64,
    seed: u64,
}
impl Branch {
    fn point(self, t: f64) -> V {
        add(
            add(
                mul(self.start, (1. - t) * (1. - t)),
                mul(self.control, 2. * t * (1. - t)),
            ),
            mul(self.end, t * t),
        )
    }
    fn tangent(self, t: f64) -> V {
        unit(add(
            mul(sub(self.control, self.start), 1. - t),
            mul(sub(self.end, self.control), t),
        ))
    }
}

fn branch(start: V, end: V, radius: f64, seed: u64) -> Branch {
    let direction = unit(sub(end, start));
    let (a, b) = basis(direction);
    let length = length(sub(end, start));
    let bow = add(
        mul(a, (random(seed, 1) - 0.5) * length * 0.22),
        mul(b, (random(seed, 2) - 0.5) * length * 0.22),
    );
    Branch {
        start,
        control: add(mul(add(start, end), 0.5), bow),
        end,
        radius,
        seed,
    }
}

fn skeleton(variant: u64, id: usize) -> (Branch, [Branch; 2], [[Branch; 2]; 2]) {
    let seed = hash(0x6c617572656c ^ variant * 104729 ^ id as u64 * 32452843);
    let angle = id as f64 * std::f64::consts::TAU / 5.
        + variant as f64 * 0.41
        + (random(seed, 3) - 0.5) * 0.55;
    let radius = 0.11 + random(seed, 4) * 0.06;
    let primary = branch(
        [angle.cos() * 0.024, 0.012, angle.sin() * 0.024],
        [
            angle.cos() * radius,
            0.28 + random(seed, 5) * 0.14,
            angle.sin() * radius,
        ],
        0.010 + random(seed, 6) * 0.004,
        seed,
    );
    let secondary = std::array::from_fn(|i| {
        let seed = hash(seed ^ (i as u64 + 1) * 49979687);
        let side = if i == 0 { -1. } else { 1. };
        let a = angle + side * (0.47 + random(seed, 7) * 0.40);
        let reach = 0.19 + random(seed, 8) * 0.09;
        branch(
            primary.end,
            add(
                primary.end,
                [
                    a.cos() * reach,
                    0.12 + random(seed, 9) * 0.12,
                    a.sin() * reach,
                ],
            ),
            primary.radius * 0.42,
            seed,
        )
    });
    let tips = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let parent = secondary[i];
            let seed = hash(parent.seed ^ (j as u64 + 1) * 67867967);
            let side = if j == 0 { -1. } else { 1. };
            let a = angle + side * (0.7 + random(seed, 10) * 0.7);
            let reach = 0.12 + random(seed, 11) * 0.08;
            branch(
                parent.end,
                add(
                    parent.end,
                    [
                        a.cos() * reach,
                        0.045 + random(seed, 12) * 0.10,
                        a.sin() * reach,
                    ],
                ),
                parent.radius * 0.45,
                seed,
            )
        })
    });
    (primary, secondary, tips)
}

fn wood_vertex(p: V, n: V, uv: [f32; 2]) -> [f32; 16] {
    [
        p[0] as f32,
        p[1] as f32,
        p[2] as f32,
        n[0] as f32,
        n[1] as f32,
        n[2] as f32,
        uv[0],
        uv[1],
        0.27,
        0.21,
        0.14,
        0.,
        0.,
        0.83,
        0.70,
        8024.,
    ]
}
fn wood(mesh: &mut Lod, b: Branch, sides: usize, steps: usize) {
    let offset = mesh.vertices.len() as u32;
    let (reference, _) = basis(b.tangent(0.));
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let axis = b.tangent(t);
        let p = b.point(t);
        let a = unit(sub(reference, mul(axis, dot(reference, axis))));
        let c = cross(axis, a);
        for j in 0..=sides {
            let u = j as f64 / sides as f64;
            let theta = u * std::f64::consts::TAU;
            let n = add(mul(a, theta.cos()), mul(c, theta.sin()));
            mesh.vertices.push(wood_vertex(
                add(p, mul(n, b.radius * (1. - t * 0.55))),
                n,
                [u as f32, t as f32],
            ));
        }
    }
    let stride = (sides + 1) as u32;
    for i in 0..steps as u32 {
        for j in 0..sides as u32 {
            let a = offset + i * stride + j;
            mesh.indices
                .extend([a, a + 1, a + stride + 1, a, a + stride + 1, a + stride]);
        }
    }
}

fn leaf(mesh: &mut Lod, b: Branch, index: usize, detailed: bool) {
    let seed = hash(b.seed ^ (index as u64 + 1) * 982451653);
    let t = 0.10 + index as f64 * 0.12;
    let base = b.point(t);
    let tangent = b.tangent(t);
    let (a, c) = basis(tangent);
    let angle = index as f64 * 2.39996323 + random(b.seed, 14) * 6.283185307;
    let axis = unit(add(
        add(mul(a, angle.cos()), mul(c, angle.sin())),
        mul(tangent, 0.40),
    ));
    let mut normal = unit(sub([0., 1., 0.], mul(axis, axis[1])));
    normal = unit(add(
        normal,
        mul(unit(cross(axis, normal)), (random(seed, 15) - 0.5) * 0.48),
    ));
    let across = unit(cross(normal, axis));
    let length = 0.115 + random(seed, 16) * 0.055;
    let width = length * (0.34 + random(seed, 17) * 0.08);
    let color = [0.16, 0.29, 0.095].map(|v| v * (0.93 + random(seed, 18) as f32 * 0.14));
    let make = |u: f64, v: f64| {
        let bend = length * (0.055 * (u * std::f64::consts::PI).sin() + 0.05 * v * v);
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
                    0.055 * std::f64::consts::PI * (u * std::f64::consts::PI).cos(),
                ),
                mul(across, 0.10 * v * length / width),
            ),
        ));
        [
            p[0] as f32,
            p[1] as f32,
            p[2] as f32,
            n[0] as f32,
            n[1] as f32,
            n[2] as f32,
            u as f32,
            (v + 0.5) as f32,
            color[0],
            color[1],
            color[2],
            1.,
            0.24,
            0.45,
            0.76,
            0.,
        ]
    };
    let first = mesh.vertices.len() as u32;
    if detailed {
        mesh.vertices.extend([
            make(0., 0.),
            make(0.25, -0.34),
            make(0.68, -0.50),
            make(1., 0.),
            make(0.70, 0.47),
            make(0.23, 0.32),
        ]);
        for tri in [[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]] {
            mesh.indices.extend(tri.map(|i| i + first));
        }
    } else {
        mesh.vertices.extend([
            make(0., 0.),
            make(0.53, -0.47),
            make(1., 0.),
            make(0.53, 0.47),
        ]);
        mesh.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

fn build(variant: u64, level: usize) -> Lod {
    let mut mesh = Lod {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let stems: &[usize] = match level {
        0 => &[0, 1, 2, 3, 4],
        1 => &[0, 1, 3, 4],
        _ => &[0, 2, 4],
    };
    for &id in stems {
        let (primary, secondary, tips) = skeleton(variant, id);
        wood(
            &mut mesh,
            primary,
            if level == 0 { 4 } else { 3 },
            if level == 0 { 2 } else { 1 },
        );
        for i in 0..2 {
            wood(&mut mesh, secondary[i], 3, if level == 0 { 2 } else { 1 });
            for j in 0..if level == 2 { 1 } else { 2 } {
                let tip = tips[i][j];
                if level < 2 {
                    wood(&mut mesh, tip, 3, 1);
                }
                if level == 0 {
                    for index in 0..8 {
                        leaf(&mut mesh, tip, index, true);
                    }
                } else {
                    for index in [0, 2, 5, 7] {
                        leaf(&mut mesh, tip, index, false);
                    }
                }
            }
        }
    }
    mesh
}

pub(super) fn assets() -> &'static [Asset] {
    static DATA: OnceLock<Vec<Asset>> = OnceLock::new();
    DATA.get_or_init(|| {
        (0..3)
            .map(|variant| Asset {
                name: format!("mountain_laurel_shrub_{:02}", variant + 1),
                species: "mountain_laurel".into(),
                lods: (0..3).map(|level| build(variant, level)).collect(),
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn laurel_is_a_branched_shrub_with_connected_waxy_leaves_and_bounded_lods() {
        for variant in 0..3 {
            for id in 0..5 {
                let (primary, secondary, tips) = skeleton(variant, id);
                for i in 0..2 {
                    assert_eq!(secondary[i].start, primary.end);
                    for j in 0..2 {
                        let tip = tips[i][j];
                        assert_eq!(tip.start, secondary[i].end);
                        for index in 0..8 {
                            let mut m = Lod {
                                vertices: vec![],
                                indices: vec![],
                            };
                            leaf(&mut m, tip, index, true);
                            assert_eq!(
                                &m.vertices[0][..3],
                                &tip.point(0.10 + index as f64 * 0.12).map(|v| v as f32)
                            );
                        }
                    }
                }
            }
            for (level, count) in [(0, 960), (1, 296), (2, 102)] {
                let m = build(variant, level);
                assert_eq!(m.indices.len() / 3, count);
                assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
                assert!(
                    m.vertices
                        .iter()
                        .all(|v| v.iter().all(|x| x.is_finite()) && v[1] > 0. && v[1] < 1.05)
                );
                assert!(m.vertices.iter().all(|v| v[11] == 0. || v[11] == 1.));
                let maxx = m
                    .vertices
                    .iter()
                    .map(|v| v[0])
                    .fold(f32::NEG_INFINITY, f32::max);
                let minx = m
                    .vertices
                    .iter()
                    .map(|v| v[0])
                    .fold(f32::INFINITY, f32::min);
                assert!(maxx - minx > 0.70);
            }
        }
    }
}
