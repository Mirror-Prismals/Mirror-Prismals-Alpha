// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// simulation: water
// Cardinal's damped ripple field. Move the pointer to disturb it.
const base=vec3f(0.05,0.25,0.42);
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f{let wave=clamp(field_at(uv).x/50.0,-1.0,1.0);return vec4f(select(base*(1.0+wave*0.48),mix(base,vec3f(1.0),wave*0.58),wave>=0.0),1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
