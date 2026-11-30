// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// User-editable alternating backdrop colors.
const first=vec3f(0.18,0.03,0.06);const second=vec3f(0.025,0.10,0.18);const seconds:f32=2.0;
fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f{return vec4f(select(first,second,u32(time/seconds)%2u==1u),1.0);}

