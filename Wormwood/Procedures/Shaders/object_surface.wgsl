// Pixel-backed object materials. Authoring/baking is offline; UVs and ordinary
// geometry lighting are supplied by the scene, outside audio callbacks.
fn objectSurfaceTexel(tile:i32,p:vec2<i32>)->vec4<f32>{
 // The sixteen base slots keep their original 256² layout.
 let xy=vec2<u32>(p & vec2<i32>(255));
 return objectSurfaceRead(u32(tile)*65536u+xy.y*256u+xy.x);
}
// Mod slots are 512²..1² mip pyramids, packed slot-major after the base bank.
fn objectSurfaceMipTexel(tile:i32,level:i32,p:vec2<i32>)->vec4<f32>{
 let size=512>>u32(level);let xy=vec2<u32>(p & vec2<i32>(size-1));
 let offset=u32((262144-size*size)*4/3);
 return objectSurfaceRead(1048576u+u32(tile-16)*349525u+offset+xy.y*u32(size)+xy.x);
}
fn objectSurfaceMip(tile:i32,uv:vec2<f32>,level:i32)->vec4<f32>{
 let size=512>>u32(level);let p=fract(uv)*f32(size)-0.5;
 let ip=vec2<i32>(floor(p));let f=fract(p);
 return mix(mix(objectSurfaceMipTexel(tile,level,ip),objectSurfaceMipTexel(tile,level,ip+vec2<i32>(1,0)),f.x),
            mix(objectSurfaceMipTexel(tile,level,ip+vec2<i32>(0,1)),objectSurfaceMipTexel(tile,level,ip+vec2<i32>(1,1)),f.x),f.y);
}
fn objectSurface(data:vec4<f32>,footprint:f32)->vec4<f32>{
 let tile=clamp(i32(floor(data.w))-300,0,23);
 var c:vec4<f32>;
 if tile>=16 {
  // The footprint is evaluated before material branching at each entry point.
  let lod=clamp(log2(max(footprint*512.0,1.0)),0.0,9.0);let level=i32(floor(lod));
  c=mix(objectSurfaceMip(tile,data.xy,level),objectSurfaceMip(tile,data.xy,min(level+1,9)),fract(lod));
 } else {
  let p=fract(data.xy)*256.0-0.5;let ip=vec2<i32>(floor(p));let f=fract(p);
  c=mix(mix(objectSurfaceTexel(tile,ip),objectSurfaceTexel(tile,ip+vec2<i32>(1,0)),f.x),
        mix(objectSurfaceTexel(tile,ip+vec2<i32>(0,1)),objectSurfaceTexel(tile,ip+vec2<i32>(1,1)),f.x),f.y);
 }
 let packed=u32(round(fract(data.w)*32768.0));
 var tint=vec3<f32>(1.0);
 if packed!=0u {tint=vec3<f32>(f32((packed>>10u)&31u),f32((packed>>5u)&31u),f32(packed&31u))/31.0;}
 return vec4<f32>(c.rgb*tint*max(data.z,0.0),1.0);
}
