// A two-triangle, zero-thickness UI surface viewed head-on.
fn style_color(uv: vec2<f32>, position: vec3<f32>, size: vec2<f32>, time: f32) -> vec4<f32> {
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let inset = smoothstep(0.012, 0.020, edge);
    let band = 1.0 - smoothstep(0.16, 0.18, uv.y);
    let paper = mix(vec3<f32>(0.065, 0.11, 0.15), vec3<f32>(0.025, 0.046, 0.070), uv.y);
    let accent = vec3<f32>(0.035, 0.42, 0.36);
    return vec4<f32>(mix(accent, paper + band * vec3<f32>(0.015, 0.035, 0.035), inset), 1.0);
}

fn style_background(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let center = uv - vec2<f32>(0.5, 0.44);
    let halo = max(0.0, 1.0 - length(center * vec2<f32>(0.9, 1.2)));
    return vec3<f32>(0.008, 0.013, 0.022) + halo * vec3<f32>(0.014, 0.021, 0.032);
}
