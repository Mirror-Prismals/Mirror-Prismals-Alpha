//! Camera-relative spotlight shared by world surfaces and vegetation.
//! Geometry work is bounded to one 17 x 17 visibility grid per lit view.
//! Shaders evaluate the cone and surface response per fragment. No world
//! triangle, texture coordinate, or packed material ID is rewritten.
use crate::audio::geometry::Geometry;
use serde_json::Value;

type V = [f64; 3];
const RANGE: f64 = 28.;
const INTENSITY: f64 = 2.0;
const FORWARD_OFFSET: f64 = 0.18;
const GRID: usize = 17;
pub(crate) const ROWS: usize = 2 + (3 * GRID * GRID).div_ceil(4);
pub(crate) type Frame = [[f32; 4]; ROWS];
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: V, s: f64) -> V {
    a.map(|x| x * s)
}
fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    mul(a, 1. / length(a).max(1e-12))
}
fn vector(v: &Value) -> Result<V, String> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or("flashlight requires a three-component vector")?;
    let mut out = [0.; 3];
    for i in 0..3 {
        out[i] = a[i]
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or("flashlight vector must be finite")?;
    }
    Ok(out)
}

struct Lamp {
    right: V,
    up: V,
    forward: V,
    world: V,
    focal: f64,
    horizontal_focal: f64,
    inner_cos: f64,
    outer_cos: f64,
    extent: f64,
}
impl Lamp {
    fn from_view(view: &Value) -> Result<Self, String> {
        let position = vector(&view["position"])?;
        let angle = |key: &str| -> Result<f64, String> {
            if view[key].is_null() {
                Ok(0.)
            } else {
                view[key]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("flashlight {key} must be finite"))
            }
        };
        let (sy, cy) = angle("yaw")?.sin_cos();
        let (sp, cp) = angle("pitch")?.sin_cos();
        let basis = |key: &str, fallback: V| {
            if view[key].is_null() {
                Ok(fallback)
            } else {
                vector(&view[key])
            }
        };
        let right = basis("right", [cy, 0., sy])?;
        let up = basis("up", [-sy * sp, cp, cy * sp])?;
        let forward = basis("forward", [sy * cp, sp, -cy * cp])?;
        if [right, up, forward]
            .iter()
            .any(|v| (length(*v) - 1.).abs() > 1e-4)
            || [dot(right, up), dot(right, forward), dot(up, forward)]
                .iter()
                .any(|v| v.abs() > 1e-4)
        {
            return Err("flashlight camera basis must be orthonormal".into());
        }
        let aspect = if view["aspect"].is_null() {
            4. / 3.
        } else {
            view["aspect"]
                .as_f64()
                .filter(|v| v.is_finite() && (0.2..=8.).contains(v))
                .ok_or("flashlight aspect is invalid")?
        };
        // Keep the optical axis on the aiming ray, including close surfaces.
        let local = mul(forward, FORWARD_OFFSET);
        let world = add(position, local);
        if world.iter().any(|v| !v.is_finite()) {
            return Err("flashlight origin is invalid".into());
        }
        let focal = 1. / (70f64.to_radians() / 2.).tan();
        Ok(Self {
            right,
            up,
            forward,
            world,
            focal,
            horizontal_focal: focal / aspect,
            inner_cos: 22f64.to_radians().cos(),
            outer_cos: 42f64.to_radians().cos(),
            extent: 42f64.to_radians().tan(),
        })
    }
}

/// Attach the view's light to its own completed scene. The presentation
/// thread can be a frame ahead of the worker, so reading current phone state
/// there would move shadows independently of the projected scene.
pub(crate) fn prepare(
    view: &mut Value,
    world_triangles: usize,
    geometry: Option<&dyn Geometry>,
) -> Result<(), String> {
    if let Some(map) = view.as_object_mut() {
        map.remove("phone_light_frame");
    }
    if view["phone"]["equipped"] != true || view["phone"]["flashlight_on"] != true {
        return Ok(());
    }
    let lamp = Lamp::from_view(view)?;
    let mut frame = [[0_f32; 4]; ROWS];
    frame[0] = [
        (1. / lamp.horizontal_focal) as f32,
        (1. / lamp.focal) as f32,
        RANGE as f32,
        INTENSITY as f32,
    ];
    // The hand-held display, phone body and overlay triangles follow the world.
    frame[1] = [
        lamp.outer_cos as f32,
        lamp.inner_cos as f32,
        FORWARD_OFFSET as f32,
        world_triangles as f32,
    ];
    if let Some(geometry) = geometry {
        let planes = frame[2..].as_flattened_mut();
        for y in 0..GRID {
            for x in 0..GRID {
                let slope = |i: usize| (2. * i as f64 / (GRID - 1) as f64 - 1.) * lamp.extent;
                let direction = unit(add(
                    add(lamp.forward, mul(lamp.right, slope(x))),
                    mul(lamp.up, slope(y)),
                ));
                let Some(hit) = geometry.trace(lamp.world, direction, RANGE) else {
                    continue;
                };
                if !(0.0..=RANGE).contains(&hit.distance) {
                    continue;
                }
                // Store the camera-space plane n / dot(n,hit). The shader's
                // dot with a surface point is the ratio of receiver distance
                // to blocker distance. This avoids radial self-shadows on
                // sloping floors. Zero represents an unobstructed ray.
                let point = mul(direction, hit.distance);
                let d = dot(point, hit.normal);
                let plane = if d.is_finite() && d.abs() > 1e-6 {
                    [lamp.right, lamp.up, lamp.forward]
                        .map(|axis| (dot(axis, hit.normal) / d) as f32)
                } else {
                    [0., 0., (1. / dot(point, lamp.forward).max(0.001)) as f32]
                };
                let offset = 3 * (y * GRID + x);
                planes[offset..offset + 3].copy_from_slice(&plane);
            }
        }
    }
    view["phone_light_frame"] = serde_json::json!(frame.as_slice());
    Ok(())
}

/// All backends consume this exact layout. An off frame clears the header
/// even on a reused game surface or when switching to a security camera.
pub(crate) fn read_frame(view: &Value) -> Result<Frame, String> {
    let mut result = [[0.; 4]; ROWS];
    let field = &view["phone_light_frame"];
    if field.is_null() {
        return Ok(result);
    }
    let rows = field
        .as_array()
        .filter(|r| r.len() == ROWS)
        .ok_or("invalid flashlight row count")?;
    for (dest, row) in result.iter_mut().zip(rows) {
        let cols = row
            .as_array()
            .filter(|r| r.len() == 4)
            .ok_or("invalid flashlight row")?;
        for (out, v) in dest.iter_mut().zip(cols) {
            *out = v
                .as_f64()
                .map(|n| n as f32)
                .filter(|n| n.is_finite())
                .ok_or("invalid flashlight data")?;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::geometry::{Hit, Snapshot};
    use serde_json::json;
    use std::cell::Cell;

    fn view() -> Value {
        json!({"position":[0,0,0],"right":[1,0,0],"up":[0,1,0],"forward":[0,0,-1],"yaw":0,"pitch":0,"aspect":1.5,"phone":{"equipped":true,"flashlight_on":true}})
    }

    struct CountGeometry(Cell<usize>);
    impl Geometry for CountGeometry {
        fn revision(&self) -> u64 {
            0
        }
        fn trace(&self, _: V, _: V, _: f64) -> Option<Hit> {
            self.0.set(self.0.get() + 1);
            None
        }
        fn wall_distance(&self, _: V, _: V, _: f64) -> f64 {
            panic!("flashlight must not request allocating volume queries")
        }
    }

    #[test]
    fn trace_budget_is_independent_of_triangle_count_and_off_costs_zero() {
        let mut v = view();
        let g = CountGeometry(Cell::new(0));
        prepare(&mut v, 180_000, Some(&g)).unwrap();
        assert_eq!(g.0.get(), 289);
        let frame = read_frame(&v).unwrap();
        assert_eq!(frame[1][3], 180_000.);
        v["phone"]["flashlight_on"] = json!(false);
        prepare(&mut v, 1, Some(&g)).unwrap();
        assert_eq!(g.0.get(), 289);
        assert!(
            read_frame(&v)
                .unwrap()
                .as_flattened()
                .iter()
                .all(|x| *x == 0.)
        );
        assert!(v.get("phone_light_frame").is_none());
    }

    #[test]
    fn frame_uses_projection_and_authored_cone() {
        let mut v = view();
        prepare(&mut v, 2, None).unwrap();
        let frame = read_frame(&v).unwrap();
        assert_eq!(ROWS, 219);
        assert!((frame[0][0] / frame[0][1] - 1.5).abs() < 1e-5);
        assert_eq!(&frame[0][2..], &[28., 2.]);
        assert_eq!(
            frame[1],
            [42f32.to_radians().cos(), 22f32.to_radians().cos(), 0.18, 2.]
        );
        assert!(frame[2..].as_flattened().iter().all(|x| *x == 0.));
    }

    #[test]
    fn blockers_occupy_only_the_shadowed_half_and_respect_depth() {
        let mut v = view();
        let wall = Snapshot::parse(&json!({"revision":1,"origin":[0,0,0],"triangles":[],
           "solids":[{"min":[-10,-10,-2.3],"max":[-0.1,10,-2.18]}]}))
        .unwrap();
        prepare(&mut v, 2, Some(&wall)).unwrap();
        let frame = read_frame(&v).unwrap();
        let planes = frame[2..].as_flattened();
        for y in 0..GRID {
            for x in 0..GRID {
                let start = 3 * (y * GRID + x);
                let p = &planes[start..start + 3];
                let depth = if x < 8 { 0.5 } else { 0. };
                assert_eq!((p[0], p[1]), (0., 0.));
                assert!((p[2] - depth).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn rotation_keeps_the_light_and_blocker_on_the_aiming_ray() {
        let mut v = view();
        v["forward"] = json!([1, 0, 0]);
        v["right"] = json!([0, 0, 1]);
        let wall = Snapshot::parse(&json!({"revision":1,"origin":[0,0,0],"triangles":[],
           "solids":[{"min":[3.18,-10,-10],"max":[4,10,10]}]}))
        .unwrap();
        prepare(&mut v, 1, Some(&wall)).unwrap();
        let frame = read_frame(&v).unwrap();
        let p = &frame[2..].as_flattened()[3 * 144..3 * 145];
        assert!((p[2] * 3. - 1.).abs() < 1e-5);
    }

    #[test]
    fn invalid_basis_and_malformed_frame_fail_before_upload() {
        let mut v = view();
        v["right"] = v["forward"].clone();
        assert!(prepare(&mut v, 1, None).is_err());
        v["phone_light_frame"] = json!([[0, 0, 0, 0]]);
        assert!(read_frame(&v).is_err());
    }
}
