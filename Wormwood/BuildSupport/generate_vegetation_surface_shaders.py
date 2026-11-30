"""Install the identical image-surface sampler in native foliage shader variants."""
from pathlib import Path
import json,re
ROOT=Path(__file__).resolve().parents[1]
manifest=json.loads((ROOT/'Procedures/Assets/Vegetation/surfaces.json').read_text())
START='// BEGIN AUTHORED VEGETATION IMAGE SURFACES\n';END='// END AUTHORED VEGETATION IMAGE SURFACES\n'
def sampler(wgsl,storage):
 if wgsl:
  code='''fn vegetationSurfaceTexel(tile:i32,point:vec2<i32>)->vec4<f32>{
 let p=(point%vec2<i32>(256)+vec2<i32>(256))%vec2<i32>(256);let t=clamp(tile,0,23);
 let xy=vec2<i32>((t%12)*256+p.x,3584+(t/12)*256+p.y);
 return unpack4x8unorm(treeImpostors.pixels[u32(xy.y*3072+xy.x)]);
}
fn vegetationSurfaceMean(tile:i32)->vec4<f32>{
'''
  for t in manifest['tiles']:code+=f" if tile=={t['index']}{{return vec4<f32>("+','.join(f'{x:.8f}' for x in t['mean'])+');}\n'
  code+=' return vec4<f32>(0.5,0.5,0.5,0.8);}\n'
  code+='''fn vegetationSurface(tile:i32,uv:vec2<f32>,footprint:f32)->vec4<f32>{
 let p=fract(uv)*256.0-vec2<f32>(0.5);let i=vec2<i32>(floor(p));let f=fract(p);
 let color=mix(mix(vegetationSurfaceTexel(tile,i),vegetationSurfaceTexel(tile,i+vec2<i32>(1,0)),f.x),mix(vegetationSurfaceTexel(tile,i+vec2<i32>(0,1)),vegetationSurfaceTexel(tile,i+vec2<i32>(1,1)),f.x),f.y);
 return mix(color,vegetationSurfaceMean(tile),smoothstep(1.0,8.0,footprint*256.0));
}
'''
 else:
  read='return unpackUnorm4x8(treeImpostors.pixels[xy.y*3072+xy.x]);' if storage else 'return texelFetch(treeAtlas,xy,0);'
  code='''vec4 vegetationSurfaceTexel(int tile,ivec2 point){
 ivec2 p=(point%ivec2(256)+ivec2(256))%ivec2(256);int t=clamp(tile,0,23);
 ivec2 xy=ivec2((t%12)*256+p.x,3584+(t/12)*256+p.y);
 '''+read+'\n}\nvec4 vegetationSurfaceMean(int tile){\n'
  for t in manifest['tiles']:code+=f" if(tile=={t['index']})return vec4("+','.join(f'{x:.8f}' for x in t['mean'])+');\n'
  code+=' return vec4(0.5,0.5,0.5,0.8);}\n'
  code+='''vec4 vegetationSurface(int tile,vec2 uv,float footprint){
 vec2 p=fract(uv)*256.0-vec2(0.5);ivec2 i=ivec2(floor(p));vec2 f=fract(p);
 vec4 color=mix(mix(vegetationSurfaceTexel(tile,i),vegetationSurfaceTexel(tile,i+ivec2(1,0)),f.x),mix(vegetationSurfaceTexel(tile,i+ivec2(0,1)),vegetationSurfaceTexel(tile,i+ivec2(1,1)),f.x),f.y);
 return mix(color,vegetationSurfaceMean(tile),smoothstep(1.0,8.0,footprint*256.0));
}
'''
 return START+code+END
for name in ['vegetation.frag','vegetation.gl.frag','vegetation.ios.frag','vegetation.wgsl']:
 p=ROOT/'Procedures/Shaders'/name;s=p.read_text();w=name.endswith('wgsl')
 if START in s:
  a=s.index(START);b=s.index(END,a)+len(END);s=s[:a]+sampler(w,name=='vegetation.frag')+s[b:]
 else:
  needle='// END TREE IMPOSTORS\n';assert needle in s;s=s.replace(needle,needle+sampler(w,name=='vegetation.frag'))
 # Do not reinterpret material 7 as a whole-tree impostor.
 if w:
  s=s.replace('if i.properties.x>5.5 {','if i.properties.x>5.5&&i.properties.x<6.5 {')
  s=s.replace('if i.properties.x>5.5{','if i.properties.x>5.5&&i.properties.x<6.5{')
  s=s.replace('if i.properties.x>0.5&&silhouette','if i.properties.x>0.5&&i.properties.x<5.5&&silhouette')
  s=s.replace('if i.properties.x>0.5&&i.properties.x<5.5&&!front{','if ((i.properties.x>0.5&&i.properties.x<5.5)||i.properties.x==7.0)&&!front{')
  s=re.sub(r'var n=normalize\(i.normal\);var base=i.color;(?:var roughness=i.properties.z;)*', 'var n=normalize(i.normal);var base=i.color;var roughness=i.properties.z;',s)
  needle=' let light=normalize(scene.sunDirection.xyz);'
  if '// Native image albedo' not in s and '// BEGIN GENERATED PLANT LIGHTING' not in s:
   s=s.replace(needle,''' // Native image albedo and roughness; previous silhouette equations remain above.
 if i.properties.x>0.5&&i.properties.x<5.5 {
  let tex=vegetationSurface(i32(round(i.properties.x))-1,i.uv,footprint);base=base*tex.rgb*2.0;roughness=tex.a;
 }
 if i.properties.x==7.0 {
  let tex=vegetationSurface(i32(round(i.ridges)),i.uv,footprint);base=tex.rgb;roughness=tex.a;
 }
'''+needle)
  s=s.replace('clamp(i.properties.z,0.0,1.0)','clamp(roughness,0.0,1.0)')
 else:
  s=s.replace('if(material.x>5.5){','if(material.x>5.5&&material.x<6.5){')
  s=s.replace('if(material.x>0.5&&material.x<5.5&&!gl_FrontFacing)', 'if(((material.x>0.5&&material.x<5.5)||material.x==7.0)&&!gl_FrontFacing)')
  s=re.sub(r'vec3 n=normalize\(surfaceNormal\);vec3 base=baseColor;(?:float roughness=material.z;)*', 'vec3 n=normalize(surfaceNormal);vec3 base=baseColor;float roughness=material.z;',s)
  needle=' vec3 light=normalize(sunDirection);'
  if '// Native image albedo' not in s and '// BEGIN GENERATED PLANT LIGHTING' not in s:
   s=s.replace(needle,''' // Native image albedo and roughness; previous silhouette equations remain above.
 if(material.x>0.5&&material.x<5.5){vec4 tex=vegetationSurface(int(round(material.x))-1,leafUV,max(length(duvdx),length(duvdy)));base*=tex.rgb*2.0;roughness=tex.a;}
 if(material.x==7.0){vec4 tex=vegetationSurface(int(round(barkRidges)),leafUV,max(length(duvdx),length(duvdy)));base=tex.rgb;roughness=tex.a;}
'''+needle)
  s=s.replace('clamp(material.z,0.0,1.0)','clamp(roughness,0.0,1.0)')
 p.write_text(s)
for name in ['vegetation.shadow.frag','vegetation.shadow.ios.frag','vegetation.shadow.vk.frag']:
 p=ROOT/'Procedures/Shaders'/name;s=p.read_text().replace('if(material.x>5.5){','if(material.x>5.5&&material.x<6.5){').replace('if(material.x<0.5)return;','if(material.x<0.5||material.x==7.0)return;');p.write_text(s)
print('Vegetation image samplers generated.')
