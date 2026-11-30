// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// simulation: oscilloscope
// Cardinal stereo XY display. field_at carries the observed audio trace; shader colors remain editable.
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f {let grid=vec2f(fract(uv.x*8.0),fract(uv.y*6.0));let line=select(0.0,0.10,grid.x<0.005||grid.y<0.005);let trace=field_at(uv);return vec4f(max(vec3f(0.005,0.015,0.008)+vec3f(0.0,line,0.0),trace.rgb),1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
