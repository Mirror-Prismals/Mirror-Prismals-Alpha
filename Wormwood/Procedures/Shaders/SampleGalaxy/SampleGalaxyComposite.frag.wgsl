// SampleGalaxyModel.wgsl supplies the shared uniform ABI.
@group(0) @binding(1) var galaxySampler: sampler;
@group(0) @binding(2) var galaxyTexture: texture_2d<f32>;

@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let sampleUv = uv - u.vec2Data.zw / max(u.vec2Data.xy, vec2<f32>(1.0));
    if (any(sampleUv < vec2<f32>(0.0)) || any(sampleUv > vec2<f32>(1.0))) { discard; }
    var c = textureSampleLevel(galaxyTexture, galaxySampler, sampleUv, 0.0).rgb;
    // HDR copy from the lower-resolution continuous field.
    if (u.params.x < 0.5) { return vec4<f32>(c, 1.0); }
    let px = 1.0 / vec2<f32>(textureDimensions(galaxyTexture));
    var halo = vec3<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.785398163;
        let offset = vec2<f32>(cos(a),sin(a)) * px;
        halo += textureSampleLevel(galaxyTexture, galaxySampler, sampleUv+offset*3.0, 0.0).rgb * 0.07;
        halo += textureSampleLevel(galaxyTexture, galaxySampler, sampleUv+offset*9.0, 0.0).rgb * 0.055;
    }
    c = (c*0.94 + halo*0.06) * u.extra.y;
    let luminance = dot(c,vec3<f32>(0.2126,0.7152,0.0722));
    let x = luminance * 5.0;
    let mapped = log(x+sqrt(x*x+1.0)) / 2.8;
    c *= mapped / max(luminance,0.000001);
    c /= max(1.0,max(c.x,max(c.y,c.z)));
    // Offscreen RGBA16Float contains linear light. Display target is UNORM.
    c = select(c*12.92, 1.055*pow(max(c,vec3<f32>(0.0)),vec3<f32>(1.0/2.4))-0.055,
               c > vec3<f32>(0.0031308));
    return vec4<f32>(c,1.0);
}
