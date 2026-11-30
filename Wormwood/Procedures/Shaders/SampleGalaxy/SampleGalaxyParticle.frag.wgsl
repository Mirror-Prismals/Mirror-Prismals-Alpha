// SampleGalaxyModel.wgsl is prepended by SampleGalaxySystem.
struct FSIn {
    @location(0) local: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) style: vec4<f32>,
    @location(3) radiusPx: f32,
    @location(4) detail: vec4<f32>,
};
@fragment fn fs_main(input: FSIn) -> @location(0) vec4<f32> {
    let r2 = dot(input.local,input.local);
    if (r2 > 1.0) { discard; }
    let r = sqrt(r2);
    let a = atan2(input.local.y,input.local.x);
    if (input.style.z >= 4.0 && input.style.z < 6.0) {
        // Interface markers retain category emblems; these are not stellar physics.
        let selected = input.style.z > 4.5;
        let envelope = input.detail.y;
        let core = exp(-r2*32.0)*(1.0+0.6*envelope);
        let halo = 0.10*exp(-r2*3.0);
        let kind = i32(round(input.detail.x));
        var emblem = 0.0;
        if (kind == 0) {
            emblem = pow(abs(cos(a*6.0)),20.0)*exp(-r*6.0)*0.30;
        } else if (kind == 1) {
            emblem = exp(-abs(r-0.40)*44.0)*0.17;
        } else if (kind == 2) {
            emblem = exp(-abs(input.local.x)*55.0)*exp(-abs(input.local.y)*4.0)*0.22;
        } else if (kind == 3) {
            let orbit = length(input.local*vec2<f32>(1.0,1.65));
            emblem = exp(-abs(orbit-0.58)*40.0)*(0.10+0.07*sin(a*3.0+u.params.x*0.22));
        } else {
            emblem = exp(-abs(input.local.x+input.local.y*0.6)*40.0)*exp(-r*5.0)*0.22;
        }
        let corona = select(0.0,exp(-abs(r-(0.73+envelope*0.035))*70.0)
                     *(0.11+0.06*cos(a*3.0+u.params.x*0.3)), selected);
        let radiance = vec3<f32>(1.0,0.98,0.96)*core*1.7 + input.color*(halo+emblem+corona);
        return vec4<f32>(radiance*input.style.w,1.0);
    }
    // Unit-flux reconstruction kernel. Coverage is applied once by SrcAlpha-One;
    // widening the sprite does not multiply its integrated luminosity.
    let core = exp(-r2*10.0);
    let halo = 0.015*exp(-r2*1.5);
    var profile = core+halo;
    if (input.style.z == 10.0) {
        let axes = exp(-abs(input.local.x)*80.0)*exp(-abs(input.local.y)*5.0)
                 + exp(-abs(input.local.y)*80.0)*exp(-abs(input.local.x)*5.0);
        profile += 0.065*axes;
    }
    let normalization = 2.85 / max(input.radiusPx*input.radiusPx,0.10);
    return vec4<f32>(input.color*input.style.w*normalization,profile);
}
