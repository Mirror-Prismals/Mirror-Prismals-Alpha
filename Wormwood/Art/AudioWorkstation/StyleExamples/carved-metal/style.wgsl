// Procedural aged bronze over authored metal scrollwork.
fn style_color(uv: vec2<f32>, position: vec3<f32>, size: vec2<f32>, time: f32) -> vec4<f32> {
    let grain = 0.5 + 0.5 * sin(uv.x * 731.0 + sin(uv.y * 103.0) * 2.0);
    let tarnish = 0.5 + 0.5 * sin(uv.x * 39.0 + sin(uv.y * 21.0) * 3.0);
    let patina = smoothstep(0.66, 0.97, tarnish) * 0.55;
    let bronze = vec3<f32>(0.31, 0.17, 0.052) * (0.85 + 0.15 * grain);
    let oxidized = vec3<f32>(0.032, 0.092, 0.068);
    return vec4<f32>(mix(bronze, oxidized, patina), 1.0);
}

fn style_background(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let center = uv - vec2<f32>(0.5, 0.44);
    let halo = max(0.0, 1.0 - length(center * vec2<f32>(0.9, 1.2)));
    return vec3<f32>(0.008, 0.013, 0.022) + halo * vec3<f32>(0.014, 0.021, 0.032);
}
