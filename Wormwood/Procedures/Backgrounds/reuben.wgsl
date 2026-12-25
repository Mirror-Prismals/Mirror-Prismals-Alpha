// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// simulation: pressure
// Keep the pressure grid square and its emitter centered at any aspect ratio.
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let side=max(resolution.x,resolution.y);
 let local=(uv-vec2f(0.5))*resolution/side+vec2f(0.5);
 let p=clamp(field_at(local).x/0.0001,-1.0,1.0);
 return vec4f(max(p,0.0),0.0,max(-p,0.0),1.0);
}

fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
