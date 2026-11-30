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
    coloredSkyTint: vec4<f32>,
    coloredSpotlight: vec4<f32>,
    coloredLightingParams: vec4<f32>,
    coloredAmbientOcclusionParams: vec4<f32>,
    aerialPerspective: vec4<f32>,
    aerialPerspectiveShape: vec4<f32>,
    stageLightPositionIntensity: array<vec4<f32>, 4>,
    stageLightDirectionRange: array<vec4<f32>, 4>,
    stageLightColorGobo: array<vec4<f32>, 4>,
    stageLightConeParams: array<vec4<f32>, 4>,
    tideVisualParams: vec4<f32>,
    dawLightboxParams: vec4<f32>,
    dawLightPositionIntensity: array<vec4<f32>, 64>,
    dawLightDirectionRange: array<vec4<f32>, 64>,
    dawLightColorGobo: array<vec4<f32>, 64>,
    dawLightConeParams: array<vec4<f32>, 64>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

@group(0) @binding(2)
var grainTexture: texture_2d<f32>;

fn mirrored_coordinate(value: i32, size: i32) -> i32 {
    let period = max(size * 2 - 2, 1);
    let wrapped = ((value % period) + period) % period;
    if (wrapped >= size) { return period - wrapped; }
    return wrapped;
}

fn grain_texel(point: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(grainTexture));
    let coordinate = vec2<i32>(mirrored_coordinate(point.x, size.x),
                               mirrored_coordinate(point.y, size.y));
    return textureLoad(grainTexture, coordinate, 0).r - 0.5;
}

fn baked_grain(point: vec2<f32>) -> f32 {
    return grain_texel(vec2<i32>(round(point)));
}

struct FSIn {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) materialPosition: vec2<f32>,
};

@fragment
fn fs_main(input: FSIn) -> @location(0) vec4<f32> {
    let specular_amount = clamp(u.wallStoneAndWater2.x, 0.0, 1.0);
    let gloss_amount = clamp(u.wallStoneAndWater2.y, 0.0, 1.0);
    if (u.extra.w <= 0.0001 && specular_amount <= 0.0001) {
        return vec4<f32>(input.color.rgb, u.color.a);
    }
    // Convert the interpolated, authored NDC position back to logical UI pixels.
    // This avoids mixing logical coordinates with high-DPI framebuffer pixels.
    let viewport = max(u.vec2Data.zw, vec2<f32>(1.0, 1.0));
    let geometry_pixel = vec2<f32>(
        (input.materialPosition.x + 1.0) * 0.5 * viewport.x,
        (1.0 - input.materialPosition.y) * 0.5 * viewport.y
    );
    let pixel = geometry_pixel - u.vec2Data.xy;
    let face = i32(round(u.params.y));
    var material_point = pixel / 4.5;
    var face_response = 1.0;
    if (face == 1) {
        material_point = vec2<f32>((pixel.x + pixel.y * 0.72) / 5.2, pixel.y / 2.7);
        face_response = 0.72;
    } else if (face == 2) {
        material_point = vec2<f32>(pixel.x / 2.7, (pixel.y + pixel.x * 0.72) / 5.2);
        face_response = 0.84;
    }
    var material_color = input.color.rgb;
    if (u.extra.w > 0.0001) {
        let noise = baked_grain(material_point * 4.5);
        let grain = noise * u.extra.w * 0.56 * face_response;
        material_color = clamp(material_color * (1.0 + grain), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (specular_amount > 0.0001) {
        let surface_position = vec3<f32>(
            geometry_pixel.x / viewport.x * 2.0 - 1.0,
            1.0 - geometry_pixel.y / viewport.y * 2.0,
            0.0
        );
        var normal = vec3<f32>(0.0, 0.0, 1.0);
        if (face == 1) {
            normal = normalize(vec3<f32>(0.0, 1.0, 0.72));
        } else if (face == 2) {
            let side_sign = select(-1.0, 1.0, surface_position.x >= 0.0);
            normal = normalize(vec3<f32>(side_sign, 0.0, 0.72));
        }
        for (var fixture: i32 = 0; fixture < clamp(i32(u.dawLightboxParams.x), 0, 64); fixture += 1) {
        let position_intensity = u.dawLightPositionIntensity[fixture];
        if (position_intensity.w <= 0.0001) { continue; }
        let cone = u.dawLightConeParams[fixture];
        let gel = u.dawLightColorGobo[fixture];
        let to_light = position_intensity.xyz - surface_position;
        let distance_squared = max(dot(to_light, to_light), 0.0001);
        let light_direction = normalize(to_light);
        let fixture_direction = normalize(u.dawLightDirectionRange[fixture].xyz);
        let ray_from_fixture = -light_direction;
        // Build a stable local frame around the fixture aim. Independent
        // horizontal and vertical gates model rectangular studio barn doors,
        // rather than the radial shine produced by an ordinary spot light.
        let reference_up = select(vec3<f32>(0.0, 0.0, 1.0),
                                  vec3<f32>(0.0, 1.0, 0.0),
                                  abs(fixture_direction.z) > 0.94);
        let fixture_right = normalize(cross(fixture_direction, reference_up));
        let fixture_up = normalize(cross(fixture_right, fixture_direction));
        let forward = dot(ray_from_fixture, fixture_direction);
        let local = vec2<f32>(dot(ray_from_fixture, fixture_right), dot(ray_from_fixture, fixture_up)) / max(forward, 0.0001);
        let rotated = vec2<f32>(local.x * cos(cone.w) + local.y * sin(cone.w),
                                -local.x * sin(cone.w) + local.y * cos(cone.w));
        let aperture_x = abs(rotated.x) / max(cone.x, 0.1);
        let aperture_y = abs(rotated.y) / max(cone.y, 0.1);
        let barn_x = 1.0 - smoothstep(0.4245, 0.7002, aperture_x);
        let barn_y = 1.0 - smoothstep(0.3057, 0.5095, aperture_y);
        var gobo_mask = 1.0;
        let pattern = rotated * cone.z;
        let gobo = i32(round(gel.w));
        if (gobo == 1) {
            gobo_mask = smoothstep(0.38, 0.52, fract(pattern.x));
        } else if (gobo == 2) {
            gobo_mask = 1.0 - smoothstep(0.22, 0.32, length(fract(pattern) - vec2<f32>(0.5)));
        } else if (gobo == 3) {
            let cell = abs(fract(pattern) - vec2<f32>(0.5));
            gobo_mask = (1.0 - smoothstep(0.35, 0.43, cell.x)) * (1.0 - smoothstep(0.35, 0.43, cell.y));
        }
        let barn_light = select(0.0, barn_x * barn_y * gobo_mask * position_intensity.w, forward > 0.0);
        let view_direction = normalize(vec3<f32>(0.0, 0.0, 3.2) - surface_position);
        let half_direction = normalize(light_direction + view_direction);
        let shininess = mix(18.0, 96.0, specular_amount);
        let highlight = pow(max(dot(normal, half_direction), 0.0), shininess);
        let attenuation = 1.0 / (1.0 + distance_squared * 0.16);
        // The broad wash makes a source below the screen visibly shine upward
        // even where the mostly-front-facing material catches light at a
        // grazing angle. The tighter lobe supplies the glossy reflection.
        let face_light = max(dot(normal, light_direction), 0.0);
        let grazing_light = 1.0 - abs(dot(normal, light_direction));
        let wash = barn_light * attenuation * specular_amount
                 * (0.10 + face_light * 0.24 + grazing_light * 0.10);
        let reflection = highlight * barn_light * attenuation * specular_amount * 0.92;
        // Gloss changes the material response rather than merely making the
        // existing matte cast brighter. The broad response is retained
        // exactly at zero, then yields to a bright clearcoat core and a narrow
        // shoulder as roughness falls.
        let ndoth = max(dot(normal, half_direction), 0.0);
        let coat_shininess = mix(72.0, 420.0, gloss_amount);
        let coat_highlight = pow(ndoth, coat_shininess);
        let coat_shoulder = pow(ndoth, mix(22.0, 72.0, gloss_amount));
        let view_fresnel = pow(1.0 - max(dot(normal, view_direction), 0.0), 5.0);
        let clearcoat = (coat_highlight * 3.25 + coat_shoulder * 0.34)
                      * barn_light * attenuation * specular_amount * gloss_amount
                      * (0.82 + view_fresnel * 1.65);
        let matte_retention = 1.0 - gloss_amount * 0.72;
        let reflection_retention = 1.0 - gloss_amount * 0.42;
        material_color = clamp(material_color + gel.rgb * (wash * matte_retention
                                      + reflection * reflection_retention + clearcoat),
                               vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    return vec4<f32>(material_color, u.color.a);
}
