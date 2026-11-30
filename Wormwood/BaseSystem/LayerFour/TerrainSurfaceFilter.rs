//! Stable far-surface appearance sampled during mesh construction.
//!
//! The local material and collision field remain authoritative. This filter is
//! for undisturbed visible terrain only; callers keep excavation faces exact.
//! A world-space footprint prevents coarse triangles from spreading one tiny
//! patch of soil or one metre of slope variation across an entire hillside.

type Point = [f64; 3];
type Color = [f32; 3];

#[derive(Clone, Copy)]
pub(super) struct Appearance {
    pub color: Color,
    pub normal: Point,
}

fn dot(a: Point, b: Point) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(p: Point) -> Point {
    let length = dot(p, p).sqrt().max(1e-12);
    p.map(|v| v / length)
}
fn difference(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

/// Blend to a fixed 32-metre surface footprint beyond the local editing area.
/// The callback projects each tangent-plane point back onto the undisturbed
/// surface and returns its world position and albedo. Four axial positions also
/// supply the broad normal, avoiding repeated fine surface-normal evaluations.
/// Shared vertices use the same point, camera and footprint on both mesh sides.
pub(super) fn filter(
    point: Point,
    camera: Point,
    original: Appearance,
    mut sample: impl FnMut(Point) -> (Point, Color),
) -> Appearance {
    let distance = dot(difference(point, camera), difference(point, camera)).sqrt();
    let t = ((distance - 256.) / (1024. - 256.)).clamp(0., 1.);
    let blend = t * t * (3. - 2. * t);
    if blend == 0. {
        return original;
    }
    let up = unit(point);
    let east = unit(cross(if up[1].abs() > 0.95 { [0., 0., -1.] } else { [0., 1., 0.] }, up));
    let north = cross(up, east);
    let mut color = original.color.map(|v| v as f64 * 4.);
    let mut axial = [[0.; 3]; 4];
    for (index, (x, y, weight)) in [
        (-1., 0., 2.), (1., 0., 2.), (0., -1., 2.), (0., 1., 2.),
        (-1., -1., 1.), (-1., 1., 1.), (1., -1., 1.), (1., 1., 1.),
    ].into_iter().enumerate() {
        let p = std::array::from_fn(|i| point[i] + 32. * (x * east[i] + y * north[i]));
        let (surface, albedo) = sample(p);
        if index < axial.len() {
            axial[index] = surface;
        }
        for i in 0..3 {
            color[i] += albedo[i] as f64 * weight;
        }
    }
    let mut normal = unit(cross(difference(axial[1], axial[0]), difference(axial[3], axial[2])));
    if dot(normal, original.normal) < 0. {
        normal = normal.map(|v| -v);
    }
    Appearance {
        color: std::array::from_fn(|i| (original.color[i] as f64 * (1. - blend) + color[i] / 16. * blend) as f32),
        normal: unit(std::array::from_fn(|i| original.normal[i] * (1. - blend) + normal[i] * blend)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_editing_area_retains_exact_material_without_sampling() {
        let original = Appearance { color: [0.21, 0.39, 0.17], normal: [0., 1., 0.] };
        let got = filter([0., 1000., 0.], [0., 1001., 0.], original, |_| panic!("near surface must stay exact"));
        assert_eq!(got.color, original.color);
        assert_eq!(got.normal, original.normal);
    }

    #[test]
    fn far_plane_retains_mean_color_and_broad_slope() {
        let original = Appearance { color: [0.21, 0.39, 0.17], normal: unit([-0.25, 1., 0.]) };
        let point = [0., 1000., 0.];
        let got = filter(point, [0., 1000., -2048.], original, |p| {
            ([p[0], 1000. + 0.25 * p[0], p[2]], original.color)
        });
        for i in 0..3 {
            assert!((got.color[i] - original.color[i]).abs() < 1e-6);
            assert!((got.normal[i] - original.normal[i]).abs() < 1e-10);
        }
    }

    #[test]
    fn isolated_material_spot_and_fine_normal_do_not_spread_across_far_face() {
        let point = [0., 1000., 0.];
        let original = Appearance { color: [1.; 3], normal: unit([0.5, 1., 0.]) };
        let got = filter(point, [0., 1000., -2048.], original, |p| ([p[0], 1000., p[2]], [0.2; 3]));
        assert!(got.color.iter().all(|v| (*v - 0.4).abs() < 1e-6));
        assert_eq!(got.normal, [0., 1., 0.]);
    }
}
