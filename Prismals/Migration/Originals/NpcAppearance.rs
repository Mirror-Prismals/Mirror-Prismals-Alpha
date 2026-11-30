//! Small fixed-color placeholder spheres. No lights, shadows or optical work.
use serde_json::{Value, json};
pub(crate) fn spec(color: [f32; 3]) -> Value {
    let mut vertices = Vec::with_capacity(16 * 8 * 6);
    let point = |lat: usize, lon: usize| {
        let a = std::f32::consts::PI * lat as f32 / 8.;
        let b = std::f32::consts::TAU * lon as f32 / 16.;
        let p = [a.sin() * b.cos(), a.cos(), a.sin() * b.sin()];
        // An authored vertex gradient suggests roundness, independent of lights.
        let shade = 0.7 + 0.3 * ((p[1] + 1.) * 0.5);
        [
            p[0] * 0.48,
            p[1] * 0.48,
            p[2] * 0.48,
            color[0] * shade,
            color[1] * shade,
            color[2] * shade,
        ]
    };
    for y in 0..8 {
        for x in 0..16 {
            let (a, b, c, d) = (
                point(y, x),
                point(y + 1, x),
                point(y + 1, x + 1),
                point(y, x + 1),
            );
            if y > 0 {
                vertices.extend([a, b, d]);
            }
            if y < 7 {
                vertices.extend([b, c, d]);
            }
        }
    }
    json!({"kind":"visual","shader":"unlit_surface","vertices":vertices})
}
