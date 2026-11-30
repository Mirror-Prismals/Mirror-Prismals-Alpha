// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Ported from Cardinal ChuGLBackgroundDefault.h
fn background_original(uv:vec2f,seconds:f32,resolution:vec2f)->vec4f {
    let time = seconds * 0.35;
    let wave = sin(uv.x * 9.0 + time) * 0.08
             + sin(uv.x * 17.0 - time * 1.3) * 0.035;
    let glow = exp(-abs(uv.y - 0.5 - wave) * 12.0);
    let base = mix(vec3f(0.018, 0.025, 0.07), vec3f(0.09, 0.035, 0.15), uv.y);
    let ribbon = mix(vec3f(0.10, 0.60, 0.85), vec3f(0.80, 0.15, 0.50), uv.x);
    return vec4f(base + ribbon * glow * 0.6, 1.0);
}

fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
