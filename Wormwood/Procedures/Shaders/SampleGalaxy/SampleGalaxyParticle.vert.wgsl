// SampleGalaxyModel.wgsl is prepended by SampleGalaxySystem.
struct VSIn {
    @location(0) corner: vec2<f32>,
    @location(1) center: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) style: vec4<f32>,
    @location(4) detail: vec4<f32>,
};
struct VSOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) style: vec4<f32>,
    @location(3) radiusPx: f32,
    @location(4) detail: vec4<f32>,
};
@vertex fn vs_main(input: VSIn) -> VSOut {
    var source = input.center;
    if (input.style.z == 6.0) {
        let cr = cos(u.extra.x); let sr = sin(u.extra.x);
        source = vec3<f32>(cr*source.x+sr*source.z, source.y, -sr*source.x+cr*source.z);
    }
    var view = galaxyToView(source);
    view.z -= u.params.w;
    let depth = max(0.1,-view.z);
    let viewport = max(u.vec2Data.xy,vec2<f32>(1.0));
    let sample = input.style.z >= 4.0 && input.style.z < 6.0;
    let radius = max(0.65,input.style.x*26.0*u.extra.z/max(2.0,depth));
    let pixel = viewport*0.5 + vec2<f32>(view.x,-view.y)*1.225*viewport.y/depth
              + input.corner*radius;
    var out: VSOut;
    out.position = vec4<f32>(pixel.x/viewport.x*2.0-1.0,1.0-pixel.y/viewport.y*2.0,0.0,1.0);
    if (view.z >= -0.1) { out.position = vec4<f32>(2.0,2.0,0.0,1.0); }
    out.local = input.corner;
    out.color = input.color;
    if (!sample) { out.color *= galaxyTransmission(source); }
    out.style = input.style;
    out.radiusPx = radius;
    out.detail = input.detail;
    return out;
}
