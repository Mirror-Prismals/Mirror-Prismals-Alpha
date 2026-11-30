// SampleGalaxyModel.wgsl is prepended by SampleGalaxySystem.
@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(uv.x*2.0-1.0, 1.0-uv.y*2.0);
    let eye = galaxyFromView(vec3<f32>(0.0, 0.0, u.params.w));
    let direction = normalize(galaxyFromView(vec3<f32>(
        ndc.x * u.vec2Data.x / u.vec2Data.y / 2.45, ndc.y / 2.45, -1.0)));
    let interval = galaxyInterval(eye, direction, vec3<f32>(6.3, 1.15, 6.3));
    var light = vec3<f32>(0.0);
    var transmission = vec3<f32>(1.0);
    let ds = (interval.y-interval.x)/64.0;
    if (ds > 0.0) {
        for (var i = 0; i < 64; i++) {
            let p = eye + direction * (interval.x + (f32(i)+0.5)*ds);
            let extinction = vec3<f32>(0.78, 1.0, 1.30) * galaxyDust(p);
            let segmentT = exp(-extinction*ds);
            let integral = (vec3<f32>(1.0)-segmentT)/max(extinction,vec3<f32>(0.00001));
            let stepEmission = galaxyEmission(p) * select(integral, vec3<f32>(ds), extinction < vec3<f32>(0.00001));
            light += transmission * stepEmission;
            transmission *= segmentT;
        }
    }
    return vec4<f32>(light * 4.0, 1.0);
}
