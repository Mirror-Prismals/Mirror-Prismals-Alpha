// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// simulation: pressure
// Cardinal's 200x200 pressure field and original 1600x900 composition.
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f {let pixel=uv*resolution;let scale=resolution.x/1600.0;let local=(pixel-vec2f(155.0,-300.0)*scale)/(1600.0*scale);if(any(local<vec2f(0.0))||any(local>=vec2f(1.0))){return vec4f(0.0,0.0,0.0,1.0);}let p=clamp(field_at(local).x/0.0001,-1.0,1.0);return vec4f(max(p,0.0),0.0,max(-p,0.0),1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
