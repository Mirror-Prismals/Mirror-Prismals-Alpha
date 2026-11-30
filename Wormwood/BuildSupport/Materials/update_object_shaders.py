"""Install the shared image-surface sampler without touching optical kernels.

The old table remains at the same forward byte offset. Reverse-addressed
storage adapters include the appended object atlas; GL's forward atlas stays
at its established offset. Re-running this script is idempotent.
"""
from pathlib import Path
import re
ROOT=Path(__file__).resolve().parents[2]
SH=ROOT/'Procedures/Shaders'
BEGIN='// BEGIN OBJECT SURFACES\n';END='// END OBJECT SURFACES\n'
BASE_WORDS=4_543_844
MATERIAL_WORDS=8_388_620
MATERIAL_ROWS=2_097_155

def storage_layout(source):
 # Only reverse-addressed tail sizes change; forward material offsets stay fixed.
 for old in (4_543_844,5_592_420,5_597_028):
  source=source.replace("-"+str(old),"-"+str(MATERIAL_WORDS))
 for old in (1_135_961,1_398_105,1_399_257):
  source=source.replace("-"+str(old),"-"+str(MATERIAL_ROWS))
 return source
FILES=['triangle.wgsl','triangle.frag','triangle.gl.frag','scene.ios.frag',
       'theatre_camera.wgsl','theatre_camera.glsl','theatre_camera.vulkan.glsl']

def update():
 for filename in FILES:
  path=SH/filename;s=path.read_text().replace('316.','324.');wg=filename.endswith('.wgsl');camera=filename.startswith('theatre_camera')
  s=storage_layout(s)
  s=s.replace('return objectSurface(i.data);','return objectSurface(vec4<f32>(i.data.xyz,i.material));').replace('return objectSurface(data);','return objectSurface(vec4(data.xyz,material));')
  if BEGIN in s:s=s[:s.index(BEGIN)]+s[s.index(END)+len(END):]
  if wg:adapter='fn objectSurfaceRead(n:u32)->vec4<f32>{return tableRead(4543844u+n);}\n'
  elif filename=='scene.ios.frag':adapter='vec4 objectSurfaceRead(int n){int i=528*723+81920+147456+4543840+n;return texelFetch(cloudNoiseAtlas,ivec2(i%textureSize(cloudNoiseAtlas,0).x,i/textureSize(cloudNoiseAtlas,0).x),0);}\n'
  else:adapter='vec4 objectSurfaceRead(int n){return tableRead(4543844+n);}\n'
  block=BEGIN+adapter+(SH/('object_surface.wgsl' if wg else 'object_surface.glsl')).read_text()+END
  if camera:s=s.rstrip()+'\n'+block
  else:
   needle='@fragment fn fs_main' if wg else 'vec4 surface('
   pos=s.index(needle);s=s[:pos].rstrip()+'\n'+block+'\n'+s[pos:]
   branch=' if i.material>=300. && i.material<324.{return objectSurface(vec4<f32>(i.data.xyz,i.material));}\n' if wg else ' if(material>=300. && material<324.)return objectSurface(vec4(data.xyz,material));\n'
   anchor=' if i.material<=-4096.' if wg else ' if(material<=-4096.'
   current=branch.replace('i.material));','i.material),footprint);').replace('data.xyz,material));','data.xyz,material),objectFootprint);')
   if branch not in s and current not in s:
    assert anchor in s,(filename,anchor);s=s.replace(anchor,branch+anchor,1)
  if not camera:
   if wg:
    s=s.replace('objectSurface(vec4<f32>(i.data.xyz,i.material))','objectSurface(vec4<f32>(i.data.xyz,i.material),footprint)')
   else:
    s=s.replace('objectSurface(vec4(data.xyz,material))','objectSurface(vec4(data.xyz,material),objectFootprint)')
    s=s.replace('surface(vec4 data, float material)', 'surface(vec4 data, float material, float objectFootprint)')
    s=s.replace('surface(data,material)', 'surface(data,material,objectFootprint)')
    if 'void main(){float objectFootprint=' not in s:
     s=s.replace('void main(){','void main(){float objectFootprint=max(length(dFdx(data.xy)),length(dFdy(data.xy)));',1)
  path.write_text(s)
 # Camera entry points are generated from a separate source. Preserve all
 # existing physically baked DAW logic; add only an opaque image-material case.
 for path in [SH/'generate_workstation.py',ROOT/'Render/WorkstationCameraColor.wgsl',ROOT/'Render/WorkstationPrerender.wgsl',ROOT/'Render/WorkstationPrerenderDepth.wgsl',
              SH/'workstation.wgsl',SH/'workstation.frag',SH/'workstation.gl.frag',SH/'workstation.ios.frag']:
  s=path.read_text().replace('316.','324.');s=storage_layout(s)
  if path.name.startswith('workstation.'):
   # Keep generated camera blocks in sync without regenerating unrelated code.
   if BEGIN in s:s=s[:s.index(BEGIN)]+s[s.index(END)+len(END):]
   wg=path.suffix=='.wgsl';adapter='fn objectSurfaceRead(n:u32)->vec4<f32>{return tableRead(4543844u+n);}\n' if wg else 'vec4 objectSurfaceRead(int n){return tableRead(4543844+n);}\n'
   block=BEGIN+adapter+(SH/('object_surface.wgsl' if wg else 'object_surface.glsl')).read_text()+END
   needle='@fragment fn fs_main' if wg else 'void main()'
   pos=s.index(needle);s=s[:pos].rstrip()+'\n'+block+'\n'+s[pos:]
  if 'if(input.cameraData.w>=300.' not in s:
   s=s.replace('if((input.cameraData.w>=112.', 'if(input.cameraData.w>=300. && input.cameraData.w<324.){return objectSurface(input.cameraData);}if((input.cameraData.w>=112.')
   # Retained legacy camera entry has only this simpler legacy test.
   if path.name=='WorkstationPrerender.wgsl':s=s.replace(' if(input.cameraData.w>=99.5', ' if(input.cameraData.w>=300. && input.cameraData.w<324.){return objectSurface(input.cameraData);}\n if(input.cameraData.w>=99.5',1)
  if 'if(cameraData.w>=300.' not in s:
   s=s.replace('if((cameraData.w>=112.', 'if(cameraData.w>=300. && cameraData.w<324.){pixel=objectSurface(cameraData);return;}if((cameraData.w>=112.')
  path.write_text(s)
 # A flat varying carries the fractional RGB555 tag without raster
 # interpolation error. The CPU SceneVertex format remains two vec4 values.
 for path in [SH/'generate_workstation.py',ROOT/'Render/WorkstationCameraColor.wgsl',ROOT/'Render/WorkstationPrerender.wgsl',ROOT/'Render/WorkstationPrerenderDepth.wgsl',
              SH/'workstation.wgsl',SH/'workstation.frag',SH/'workstation.gl.frag',SH/'workstation.ios.frag',
              SH/'workstation.vert',SH/'workstation.gl.vert',SH/'workstation.ios.vert']:
  s=path.read_text().replace('316.','324.')
  s=s.replace('@location(1) cameraData:vec4<f32>};','@location(1) cameraData:vec4<f32>,@location(2) @interpolate(flat) cameraMaterial:f32};')
  s=s.replace('o.cameraData=appearance.vertices[index].data;return o;','o.cameraData=appearance.vertices[index].data;o.cameraMaterial=o.cameraData.w;return o;')
  s=re.sub(r'^(?:layout\(location=2\) )?flat out float cameraMaterial;\n','',s,flags=re.M)
  s=s.replace('out vec4 cameraData;\n','out vec4 cameraData;\nflat out float cameraMaterial;\n')
  # The broad replacement above already covers the Vulkan declaration;
  # give its added varying an explicit location.
  s=s.replace('layout(location=1) out vec4 cameraData;\nflat out float cameraMaterial;','layout(location=1) out vec4 cameraData;\nlayout(location=2) flat out float cameraMaterial;')
  s=s.replace('cameraData=vertexData;gl_Position.z','cameraData=vertexData;cameraMaterial=vertexData.w;gl_Position.z')
  s=s.replace('cameraData=scene.vertices[gl_VertexIndex].data;screen=', 'cameraData=scene.vertices[gl_VertexIndex].data;cameraMaterial=cameraData.w;screen=')
  s=s.replace('in vec2 screen;in vec4 cameraData;out vec4 pixel;','in vec2 screen;in vec4 cameraData;flat in float cameraMaterial;out vec4 pixel;')
  s=s.replace('layout(location=1) in vec4 cameraData;layout(location=0) out vec4 pixel;','layout(location=1) in vec4 cameraData;layout(location=2) flat in float cameraMaterial;layout(location=0) out vec4 pixel;')
  s=s.replace('if(input.cameraData.w>=300. && input.cameraData.w<324.){return objectSurface(input.cameraData);}', 'if(input.cameraMaterial>=300. && input.cameraMaterial<324.){return objectSurface(vec4<f32>(input.cameraData.xyz,input.cameraMaterial));}')
  s=s.replace('if(cameraData.w>=300. && cameraData.w<324.){pixel=objectSurface(cameraData);return;}', 'if(cameraMaterial>=300. && cameraMaterial<324.){pixel=objectSurface(vec4(cameraData.xyz,cameraMaterial));return;}')
  # Normalize branch insertion after conversion so repeated updates do
  # not append another old-style (interpolated-tag) camera branch.
  wg_old='if(input.cameraData.w>=300. && input.cameraData.w<324.){return objectSurface(input.cameraData);}'
  wg_new='if(input.cameraMaterial>=300. && input.cameraMaterial<324.){return objectSurface(vec4<f32>(input.cameraData.xyz,input.cameraMaterial));}'
  gl_old='if(cameraData.w>=300. && cameraData.w<324.){pixel=objectSurface(cameraData);return;}'
  gl_new='if(cameraMaterial>=300. && cameraMaterial<324.){pixel=objectSurface(vec4(cameraData.xyz,cameraMaterial));return;}'
  for branch in [wg_old,wg_new,gl_old,gl_new,wg_new.replace('input.cameraMaterial));','input.cameraMaterial),tf);'),gl_new.replace('cameraMaterial));','cameraMaterial),tf);')]:s=s.replace(branch,'')
  s=s.replace('if((input.cameraData.w>=112.',wg_new+'if((input.cameraData.w>=112.')
  s=s.replace('if((cameraData.w>=112.',gl_new+'if((cameraData.w>=112.')
  if path.name in ['WorkstationPrerender.wgsl','WorkstationPrerenderDepth.wgsl']:
   s=re.sub(r'(@fragment fn fs_retained[^\{]*\{)\s*',r'\1\n ',s)
   s=s.replace(' if(input.cameraData.w>=99.5',' '+wg_new+'\n if(input.cameraData.w>=99.5',1)
  s=s.replace('objectSurface(vec4<f32>(input.cameraData.xyz,input.cameraMaterial))','objectSurface(vec4<f32>(input.cameraData.xyz,input.cameraMaterial),tf)')
  s=s.replace('objectSurface(vec4(cameraData.xyz,cameraMaterial))','objectSurface(vec4(cameraData.xyz,cameraMaterial),tf)')
  if path.name in ['WorkstationPrerender.wgsl','WorkstationPrerenderDepth.wgsl']:
   entry='@fragment fn fs_retained(input:VertexOutput)->@location(0) vec4<f32> {'
   derivative='let tf=max(length(dpdx(input.cameraData.xy)),length(dpdy(input.cameraData.xy)));'
   if entry+'\n '+derivative not in s:s=s.replace(entry,entry+'\n '+derivative,1)
   s=re.sub(re.escape(derivative)+r'\s*\n(?:[ \t]*\n)*',derivative+'\n ',s)
  path.write_text(s)
 # These generators own only delimited equation blocks and must keep the new
 # reverse offset when refreshing sky programs later.
 path=ROOT/'BuildSupport/generate_sky_shaders.py';s=path.read_text().replace('316.','324.');path.write_text(storage_layout(s))

if __name__=='__main__':update()
