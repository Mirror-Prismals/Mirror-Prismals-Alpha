struct Uniforms {
    model: mat4x4<f32>,
    view: mat4x4<f32>,
    projection: mat4x4<f32>,
    mvp: mat4x4<f32>,
    color: vec4<f32>,
    topColor: vec4<f32>,
    bottomColor: vec4<f32>,
    params: vec4<f32>,
    vec2Data: vec4<f32>,
    extra: vec4<f32>,
    cameraAndScale: vec4<f32>,
    lightAndGrid: vec4<f32>,
    ambientAndLeaf: vec4<f32>,
    diffuseAndWater: vec4<f32>,
    atlasInfo: vec4<f32>,
    wallStoneAndWater2: vec4<f32>,
    intParams0: vec4<i32>,
    intParams1: vec4<i32>,
    intParams2: vec4<i32>,
    intParams3: vec4<i32>,
    intParams4: vec4<i32>,
    intParams5: vec4<i32>,
    intParams6: vec4<i32>,
    blockDamageCells: array<vec4<i32>, 64>,
    blockDamageProgress: array<vec4<f32>, 16>,
    projectionWarp: vec4<f32>,
    projectionFlags: vec4<i32>,
    renderOrigin: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

// Shared by the continuous volume and point-source extinction. Galaxy Y is vertical.
// Cox-Gomez logarithmic phase, Rd=1.4, pitch=21 degrees, five semantic arms.
const GALAXY_PI: f32 = 3.14159265359;
const GALAXY_PITCH: f32 = 0.3665191429;
fn galaxyWinding(r: f32) -> f32 {
    return log(max(r, 0.36) / 0.36) / tan(GALAXY_PITCH);
}
fn galaxyFeather(r: f32) -> f32 {
    return 0.035 * sin(r * 5.1) + 0.016 * sin(r * 12.7);
}
fn galaxyPhase(p: vec3<f32>) -> f32 {
    let r = max(length(p.xz), 0.001);
    return 5.0 * (atan2(p.z, p.x) - galaxyWinding(r) - galaxyFeather(r));
}
fn galaxySech2(x: f32) -> f32 {
    let e = exp(-2.0 * abs(x));
    return 4.0 * e / ((1.0 + e) * (1.0 + e));
}
fn galaxyHash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.yzx + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z);
}
fn galaxyNoise(p: vec3<f32>) -> f32 {
    let a = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(galaxyHash(a), galaxyHash(a + vec3<f32>(1,0,0)), w.x),
            mix(galaxyHash(a + vec3<f32>(0,1,0)), galaxyHash(a + vec3<f32>(1,1,0)), w.x), w.y),
        mix(mix(galaxyHash(a + vec3<f32>(0,0,1)), galaxyHash(a + vec3<f32>(1,0,1)), w.x),
            mix(galaxyHash(a + vec3<f32>(0,1,1)), galaxyHash(a + vec3<f32>(1,1,1)), w.x), w.y), w.z);
}
fn galaxyCloud(p: vec3<f32>) -> f32 {
    let q = p * vec3<f32>(3.5, 8.0, 3.5);
    let g = (galaxyNoise(q) - 0.5) * 2.5
          + (galaxyNoise(q * 2.71 + vec3<f32>(19.1, 3.2, 7.8)) - 0.5) * 1.3;
    // Positive correlated log-density surrogate; not a hydrodynamics simulation.
    return exp(g - 0.30);
}
fn galaxyTaper(r: f32) -> f32 {
    return 1.0 - smoothstep(4.8, 6.2, r);
}
fn galaxyDust(p: vec3<f32>) -> f32 {
    let r = length(p.xz);
    let envelope = galaxyTaper(r) * galaxySech2(p.y / 0.055);
    if (envelope < 0.0001) { return 0.0; }
    let phase = galaxyPhase(p);
    let warp = 0.55 * sin(r * 8.0 + sin(phase));
    let lanes = exp(5.0 * (cos(phase + 0.52 + warp * 0.28) - 1.0))
              + 0.35 * exp(11.0 * (cos(phase - 0.23 + warp) - 1.0));
    let inner = smoothstep(0.3, 0.85, r);
    return u.cameraAndScale.w * 9.0 * exp(-r / 3.4) * envelope
         * (0.045 + inner * lanes) * galaxyCloud(p);
}
fn galaxyEmission(p: vec3<f32>) -> vec3<f32> {
    let r = length(p.xz);
    let phase = galaxyPhase(p);
    let taper = galaxyTaper(r);
    let arms = smoothstep(0.35, 0.9, r);
    let old = 0.40 * exp(-r / 1.4) * galaxySech2(p.y / 0.13)
            * (1.0 + arms * 0.28 * cos(phase));
    let cloud = galaxyCloud(p);
    let ridge = exp(3.8 * (cos(phase - 0.16) - 1.0));
    let spur = exp(9.0 * (cos(phase + 0.45 * sin(r * 4.2)) - 1.0));
    let young = arms * exp(-r / 2.7) * galaxySech2(p.y / 0.048)
              * (0.025 + 1.30 * ridge + 0.22 * spur) * cloud;
    // Prugniel-Simien approximation to deprojected Sersic n=1.7, Re=0.30.
    let b = max(0.035, length(p * vec3<f32>(1.0, 1.35, 1.0)) / (0.30 * u.lightAndGrid.w));
    let bulge = 16.0 * pow(b, -0.6606) * exp(-3.073 * pow(b, 1.0 / 1.7));
    let knot = pow(max(0.0, cloud - 1.10), 2.0) * ridge * arms
             * exp(-r / 3.1) * galaxySech2(p.y / 0.038);
    return taper * (u.topColor.rgb * (old + bulge)
         + u.bottomColor.rgb * young + vec3<f32>(0.52, 0.13, 0.22) * knot * 0.065);
}
fn galaxyToView(p: vec3<f32>) -> vec3<f32> {
    let cr = cos(u.extra.x); let sr = sin(u.extra.x);
    let w = vec3<f32>(cr*p.x-sr*p.z, p.y, sr*p.x+cr*p.z);
    let cy = cos(u.params.y); let sy = sin(u.params.y);
    let cp = cos(u.params.z); let sp = sin(u.params.z);
    let z = -sy*w.x+cy*w.z;
    return vec3<f32>(cy*w.x+sy*w.z, cp*w.y-sp*z, sp*w.y+cp*z);
}
fn galaxyFromView(v: vec3<f32>) -> vec3<f32> {
    let cy = cos(u.params.y); let sy = sin(u.params.y);
    let cp = cos(u.params.z); let sp = sin(u.params.z);
    let z = -sp*v.y+cp*v.z;
    let w = vec3<f32>(cy*v.x-sy*z, cp*v.y+sp*v.z, sy*v.x+cy*z);
    let cr = cos(u.extra.x); let sr = sin(u.extra.x);
    return vec3<f32>(cr*w.x+sr*w.z, w.y, -sr*w.x+cr*w.z);
}
// Ray interval in a finite ellipsoid, avoiding missed thin disks at steep angles.
fn galaxyInterval(origin: vec3<f32>, direction: vec3<f32>, extent: vec3<f32>) -> vec2<f32> {
    let o = origin / extent; let d = direction / extent;
    let a = dot(d,d); let b = dot(o,d);
    let disc = b*b - a*(dot(o,o)-1.0);
    if (disc <= 0.0) { return vec2<f32>(0.0); }
    let root = sqrt(disc);
    return vec2<f32>(max(0.0,(-b-root)/a), max(0.0,(-b+root)/a));
}
fn galaxyTransmission(source: vec3<f32>) -> vec3<f32> {
    let eye = galaxyFromView(vec3<f32>(0.0, 0.0, u.params.w));
    let distance = length(source-eye);
    let direction = (source-eye) / max(distance, 0.001);
    let interval = galaxyInterval(eye, direction, vec3<f32>(6.3, 0.38, 6.3));
    let end = min(interval.y, distance);
    let ds = max(0.0, end-interval.x) / 12.0;
    if (ds <= 0.0) { return vec3<f32>(1.0); }
    var tau = 0.0;
    for (var i = 0; i < 12; i++) {
        tau += galaxyDust(eye + direction*(interval.x+(f32(i)+0.5)*ds))*ds;
    }
    // Optical RGB extinction surrogate: blue is attenuated more strongly.
    return exp(-vec3<f32>(0.78,1.0,1.30)*tau);
}
