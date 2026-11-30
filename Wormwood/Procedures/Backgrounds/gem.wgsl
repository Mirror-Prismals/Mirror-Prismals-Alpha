// Parameters: hue.
// Editable unlit gem backdrop. Facet color is fixed display paint, never live optics.
const tint=vec3f(0.48,0.035,0.08);
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f{let p=(uv-0.5)*vec2f(resolution.x/resolution.y,1.0);let angle=atan2(p.y,p.x);let facet=floor((angle+3.14159265)*8.0/6.2831853);let band=floor(length(p)*8.0);let shade=0.62+0.18*sin(facet*2.3+band*0.7);return vec4f(tint*shade,1.0);}

fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
