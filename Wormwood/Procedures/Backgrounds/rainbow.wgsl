// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Cardinal buildRainbowGeometry: the same two interpolated triangles.
fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let tl=0.5+0.5*sin(vec3f(0.0,2.0,4.0)+time);let tr=0.5+0.5*sin(vec3f(1.0,3.0,5.0)+time);
 let br=0.5+0.5*sin(vec3f(2.0,4.0,6.0)+time);let bl=0.5+0.5*sin(vec3f(3.0,5.0,7.0)+time);
 if(uv.x>=uv.y){return vec4f(tl*(1.0-uv.x)+tr*(uv.x-uv.y)+br*uv.y,1.0);}return vec4f(tl*(1.0-uv.y)+br*uv.x+bl*(uv.y-uv.x),1.0);
}
