// Continuous walnut growth grain; no bitmap textures or VM.
fn style_color(uv: vec2<f32>, position: vec3<f32>, size: vec2<f32>, time: f32) -> vec4<f32> {
    let centered = uv - vec2<f32>(0.30, 0.58);
    let knot = exp(-dot(centered * vec2<f32>(7.0, 3.0), centered * vec2<f32>(7.0, 3.0)));
    let warp = sin(uv.x * 8.0) * 0.018 + knot * sin(uv.x * 22.0) * 0.13;
    let growth = 0.5 + 0.5 * sin((uv.y + warp) * 155.0);
    let fiber = 0.5 + 0.5 * sin(uv.y * 950.0 + sin(uv.x * 31.0) * 1.2);
    let light = vec3<f32>(0.29, 0.105, 0.027);
    let dark = vec3<f32>(0.075, 0.020, 0.008);
    let color = mix(dark, light, 0.23 + 0.65 * growth) * (0.88 + 0.12 * fiber);
    return vec4<f32>(color, 1.0);
}

fn style_background(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let center = uv - vec2<f32>(0.5, 0.44);
    let halo = max(0.0, 1.0 - length(center * vec2<f32>(0.9, 1.2)));
    return vec3<f32>(0.008, 0.013, 0.022) + halo * vec3<f32>(0.014, 0.021, 0.032);
}
