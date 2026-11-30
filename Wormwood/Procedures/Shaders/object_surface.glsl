// Pixel-backed object materials. Authoring/baking is offline; UVs and ordinary
// geometry lighting are supplied by the scene, outside audio callbacks.
vec4 objectSurfaceTexel(int tile,ivec2 p){
 // The sixteen base slots keep their original 256² layout.
 ivec2 xy=p & ivec2(255);
 return objectSurfaceRead(tile*65536+xy.y*256+xy.x);
}
// Mod slots are 512²..1² mip pyramids, packed slot-major after the base bank.
vec4 objectSurfaceMipTexel(int tile,int level,ivec2 p){
 int size=512>>level;ivec2 xy=p & ivec2(size-1);
 int offset=(262144-size*size)*4/3;
 return objectSurfaceRead(1048576+(tile-16)*349525+offset+xy.y*size+xy.x);
}
vec4 objectSurfaceMip(int tile,vec2 uv,int level){
 int size=512>>level;vec2 p=fract(uv)*float(size)-0.5;
 ivec2 ip=ivec2(floor(p));vec2 f=fract(p);
 return mix(mix(objectSurfaceMipTexel(tile,level,ip),objectSurfaceMipTexel(tile,level,ip+ivec2(1,0)),f.x),
            mix(objectSurfaceMipTexel(tile,level,ip+ivec2(0,1)),objectSurfaceMipTexel(tile,level,ip+ivec2(1,1)),f.x),f.y);
}
vec4 objectSurface(vec4 data,float footprint){
 int tile=clamp(int(floor(data.w))-300,0,23);
 vec4 c;
 if(tile>=16){
  // The footprint is evaluated before material branching at each entry point.
  float lod=clamp(log2(max(footprint*512.0,1.0)),0.0,9.0);int level=int(floor(lod));
  c=mix(objectSurfaceMip(tile,data.xy,level),objectSurfaceMip(tile,data.xy,min(level+1,9)),fract(lod));
 }else{
  vec2 p=fract(data.xy)*256.0-0.5;ivec2 ip=ivec2(floor(p));vec2 f=fract(p);
  c=mix(mix(objectSurfaceTexel(tile,ip),objectSurfaceTexel(tile,ip+ivec2(1,0)),f.x),
        mix(objectSurfaceTexel(tile,ip+ivec2(0,1)),objectSurfaceTexel(tile,ip+ivec2(1,1)),f.x),f.y);
 }
 int packed=int(round(fract(data.w)*32768.0));
 vec3 tint=packed==0?vec3(1.0):vec3(float((packed>>10)&31),float((packed>>5)&31),float(packed&31))/31.0;
 return vec4(c.rgb*tint*max(data.z,0.0),1.0);
}
