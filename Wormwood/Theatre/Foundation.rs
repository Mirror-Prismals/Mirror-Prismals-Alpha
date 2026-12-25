//! Retaining wall under the existing 96-sided shell. Keep the surveyed
//! building datum and the continuous planetary terrain unchanged.
use super::*;

const SIDES: usize = 96;
const STONE_BASE: [f32; 3] = [0.34, 0.32, 0.30];

fn ground(origin: V, x: f64, z: f64) -> f64 {
    let n = unit(add(origin, [x, 0., z]));
    n[1] * (crate::terrain::RADIUS + crate::terrain::height(n)) - origin[1]
}

fn footing() -> f64 {
    static Y: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *Y.get_or_init(|| {
        let origin = foundation_origin();
        let mut low = -0.6f64;
        for i in 0..SIDES * 4 {
            let (z, x) = (std::f64::consts::TAU * i as f64 / (SIDES * 4) as f64).sin_cos();
            low = low.min(ground(origin, 76. * x, 76. * z));
        }
        for z in -94..=-74 {
            for x in [-5., 0., 5.] {
                low = low.min(ground(origin, x, z as f64));
            }
        }
        low - 1.
    })
}

fn face(v: &mut Venue, a: V, b: V, bottom: f64) {
    let c = [b[0], bottom, b[2]];
    let d = [a[0], bottom, a[2]];
    for triangle in [[a, b, c], [a, c, d]] {
        v.triangle(triangle, STONE_BASE, false);
        v.acoustic_triangles.push(triangle);
        v.acoustic_materials.push("stone".into());
    }
}

// Split a wall panel wherever a service hall crosses its chord. The existing
// concrete ceiling closes the upper edge of each passage.
fn panel(v: &mut Venue, a: V, b: V, depth: f64) {
    let delta = sub(b, a);
    let at = |t| add(a, mul(delta, t));
    let mut cuts = vec![0., 1.];
    for bounds in basement::excavation_boxes() {
        if [0, 2]
            .iter()
            .any(|&k| a[k].max(b[k]) < bounds[0][k] || a[k].min(b[k]) > bounds[1][k])
        {
            continue;
        }
        for k in [0, 2] {
            if delta[k].abs() < 1e-9 {
                continue;
            }
            for edge in bounds {
                let t = (edge[k] - a[k]) / delta[k];
                if t > 0. && t < 1. {
                    cuts.push(t);
                }
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    for span in cuts.windows(2) {
        if span[1] - span[0] < 1e-7 {
            continue;
        }
        let p = at(span[0]);
        let q = at(span[1]);
        let mid = mul(add(p, q), 0.5);
        let hall = basement::excavation_boxes().iter().any(|bounds| {
            [0, 2]
                .iter()
                .all(|&k| mid[k] >= bounds[0][k] && mid[k] <= bounds[1][k])
        });
        let bottom = if hall { -0.68 } else { depth };
        face(v, p, q, bottom);
        v.solids.push(Solid {
            center: [mid[0], bottom * 0.5, mid[2]],
            size: [length(sub(q, p)), -bottom, 0.18],
            yaw: (-delta[2]).atan2(delta[0]).to_degrees(),
        });
    }
}

pub(super) fn install(v: &mut Venue) {
    let bottom = footing();
    let point = |i: usize| {
        let (z, x) = (std::f64::consts::TAU * (i % SIDES) as f64 / SIDES as f64).sin_cos();
        [76. * x, 0., 76. * z]
    };
    for i in 0..SIDES {
        panel(v, point(i), point(i + 1), bottom);
    }
    // The authored landing already supplies its top and first 40 cm.
    v.box_mesh(
        [0., (bottom - 0.4) * 0.5, -78.],
        [10., -0.4 - bottom, 8.],
        STONE_BASE,
        0.,
        true,
    );
    v.revision = v.revision.wrapping_add(1);
}

pub(super) fn support_ramp(v: &mut Venue, skirt: f64) {
    let bottom = footing();
    if skirt > bottom + 1e-5 {
        v.box_mesh(
            [0., (bottom + skirt) * 0.5, -88.],
            [10., skirt - bottom, 12.],
            STONE_BASE,
            0.,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perimeter_and_landing_reach_below_terrain() {
        let origin = foundation_origin();
        let mut v = Venue::empty_mod_scene();
        install(&mut v);
        let outside = ground(origin, 0., -94.).min(0.);
        v.add_approach(outside).unwrap();
        let covered = |p: V| {
            v.solids.iter().any(|s| {
                let local = s.local(p);
                (0..3).all(|k| local[k].abs() <= s.size[k] * 0.5 + 1e-6)
            })
        };
        for i in 0..SIDES * 8 {
            let (z, x) = (std::f64::consts::TAU * i as f64 / (SIDES * 8) as f64).sin_cos();
            let y = ground(origin, 76. * x, 76. * z);
            for h in [-0.05, y - 0.15] {
                let p = [76. * x, h, 76. * z];
                if !basement::contains(p) {
                    assert!(covered(p), "open foundation at {p:?}");
                }
            }
        }
        for z in -94..=-76 {
            for x in [-4.99, 4.99] {
                let y = ground(origin, x, z as f64);
                let p = [x, y - 0.2, z as f64];
                if z >= -82 || y - 0.2 < outside - 0.1 {
                    assert!(covered(p), "open entry at {p:?}");
                }
            }
        }
        let (p, _) = v.resolve_body([78., -0.5, 0.], [74., -0.5, 0.], 2.);
        assert!(p[0] > 76.);
    }
}
