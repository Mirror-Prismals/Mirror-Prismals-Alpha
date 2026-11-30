"""Build original tileable material images for actual game texture sampling.
Run under Blender for its bundled NumPy. No illumination is baked into albedo.
"""
from pathlib import Path
import math,json,struct,zlib,hashlib,sys
import numpy as np
ROOT=Path(__file__).resolve().parents[3];ART=Path(__file__).resolve().parent
sys.path.insert(0,str(ART));from materials import SLOTS,METRES
N=256;y,x=np.mgrid[:N,:N]/N;rng=np.random.default_rng(20261114)
def noise(k):
 a=rng.random((k,k));xx=x*k;yy=y*k;ix=xx.astype(int);iy=yy.astype(int);fx=xx-ix;fy=yy-iy;fx=fx*fx*(3-2*fx);fy=fy*fy*(3-2*fy)
 return ((1-fx)*a[iy%k,ix%k]+fx*a[iy%k,(ix+1)%k])*(1-fy)+((1-fx)*a[(iy+1)%k,ix%k]+fx*a[(iy+1)%k,(ix+1)%k])*fy
fine=noise(97);mid=noise(23);coarse=noise(5);grain=noise(53)
fbm=.46*coarse+.30*mid+.16*grain+.08*fine
warp=(.5+.5*np.cos(math.tau*x*91))**6;weft=(.5+.5*np.cos(math.tau*y*97))**6
thread=.45*warp+.45*weft+.10*mid
brushed=.5+.25*np.sin(math.tau*(x*119+.2*np.sin(math.tau*y*3)))+.18*noise(113)
woodline=.5+.5*np.sin(math.tau*(x*26+.75*np.sin(math.tau*y)+.25*np.sin(math.tau*y*3)+coarse*.4))
woodfine=.5+.5*np.sin(math.tau*(x*91+.32*np.sin(math.tau*y*2)))
knots=(.5+.5*np.cos(math.tau*x*2))*np.exp(-((np.sin(math.tau*y))/.19)**2)
wood=np.clip(.42*woodline+.2*woodfine+.25*fbm+.13*knots,0,1)
colors={'brass':(.61,.44,.22),'aluminium':(.51,.55,.60),'powdercoat':(.12,.14,.17),'rubber':(.045,.05,.055),'upholstery':(.32,.035,.07),'concrete':(.40,.42,.44),'plaster':(.63,.60,.54),'walnut':(.36,.19,.09),'ash':(.58,.35,.16),'clay':(.64,.30,.15),'paper':(.045,.095,.24),'ceramic':(.24,.30,.35),'glass':(.08,.13,.17),'ivory':(.75,.71,.61),'fur':(.97,.97,.97),'white':(.76,.78,.79)}
roughness={'brass':.35,'aluminium':.32,'powdercoat':.78,'rubber':.88,'upholstery':.93,'concrete':.91,'plaster':.88,'walnut':.49,'ash':.61,'clay':.81,'paper':.92,'ceramic':.37,'glass':.12,'ivory':.54,'fur':.91,'white':.72}
def png(path,rgba):
 a=np.asarray(np.clip(rgba,0,1)*255+.5,dtype=np.uint8);h,w=a.shape[:2]
 def chunk(t,b):return struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b)&0xffffffff)
 path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'sRGB',b'\0')+chunk(b'IDAT',zlib.compress(b''.join(b'\0'+row.tobytes() for row in a),9))+chunk(b'IEND',b''))
def rgba(a):
 if a.ndim==2:a=np.repeat(a[:,:,None],3,axis=2)
 return np.concatenate([a,np.ones((N,N,1))],axis=2)
raw=bytearray();atlas=np.ones((N*4,N*4,4));records=[]
for kind,index in SLOTS.items():
 if kind in ('walnut','ash'):height=wood;mod=.74+.46*height
 elif kind in ('brass','aluminium'):height=brushed;mod=.90+.20*height
 elif kind=='upholstery':height=thread;mod=.80+.38*height
 elif kind=='concrete':height=fbm;mod=.78+.43*height
 elif kind=='plaster':height=.7*fbm+.3*fine;mod=.91+.18*height
 elif kind=='clay':height=.78*fbm+.22*np.sin(math.tau*y*17)*.5+.11;mod=.84+.29*height
 elif kind in ('rubber','powdercoat'):height=.25*mid+.75*fine;mod=.84+.32*height
 elif kind=='paper':height=.55*noise(109)+.45*np.sin(math.tau*y*121)**2;mod=.92+.16*height
 elif kind=='fur':height=.5+.25*np.sin(math.tau*(x*61+.25*np.sin(math.tau*y*3)))+.25*fbm;mod=.80+.38*height
 else:height=fbm;mod=.94+.12*height
 rgb=np.clip(np.array(colors[kind])[None,None,:]*mod[:,:,None],0,1)
 if kind=='concrete':
  # Fine pores and isolated pale aggregate, no repeated painted shadows.
  fleck=np.clip((fine-.74)*4,0,.11);rgb=np.clip(rgb+fleck[:,:,None],0,1)
 if kind in ('walnut','ash'):rgb=np.clip(rgb-np.maximum(woodline-.90,0)[:,:,None]*np.array([.13,.09,.035]),0,1)
 image=rgba(rgb);filename=f'{index:02}_{kind}_BaseColor.png';png(ART/filename,image)
 r=np.clip(roughness[kind]+(height-.5)*.13,.05,.99);png(ART/f'{index:02}_{kind}_Roughness.png',rgba(r))
 dx=(np.roll(height,-1,1)-np.roll(height,1,1));dy=np.roll(height,-1,0)-np.roll(height,1,0)
 strength=1.8 if kind in ('upholstery','concrete','wood','walnut','ash','clay') else .45
 normal=np.stack([-dx*strength,-dy*strength,np.ones_like(dx)],axis=-1);normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
 png(ART/f'{index:02}_{kind}_Normal.png',rgba(normal*.5+.5))
 raw.extend((image*255+.5).astype('u1').tobytes());atlas[(index//4)*N:(index//4+1)*N,(index%4)*N:(index%4+1)*N]=image
 records.append({'name':kind,'index':index,'tag':300+index,'period_m':METRES[kind],'file':f'Art/Materials/ObjectSurfaces/{filename}','normal':f'Art/Materials/ObjectSurfaces/{index:02}_{kind}_Normal.png','roughness':f'Art/Materials/ObjectSurfaces/{index:02}_{kind}_Roughness.png'})
assert len(raw)==4194304
runtime=ROOT/'Procedures/Assets/Materials/object_surfaces.rgba';runtime.parent.mkdir(parents=True,exist_ok=True);runtime.write_bytes(raw)
png(ART/'material-atlas.png',atlas)
manifest={'schema_version':1,'width':N,'height':N,'channels':4,'tiles':SLOTS,'runtime_tag_base':300,'layout':'contiguous RGBA8 tiles; no header','period_metres':METRES,'materials':records,'sha256':hashlib.sha256(raw).hexdigest(),'provenance':'Original seamless material images, generated offline. Albedo contains no scene illumination. Native rendering samples these bytes; no runtime procedural replacement.'}
(ART/'slots.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('OBJECT_SURFACES',runtime,len(raw),manifest['sha256'])
# Keep a packed editable Blender material library alongside the image sources.
import bpy
bpy.ops.wm.read_factory_settings(use_empty=True)
for record in records:
 m=bpy.data.materials.new(record['name']);m.use_nodes=True;m.use_fake_user=True;m['runtime_tag']=record['tag'];nt=m.node_tree;p=nt.nodes.get('Principled BSDF');p.inputs['Metallic'].default_value=.8 if record['name'] in ('brass','aluminium') else 0
 for channel,input_name in [('file','Base Color'),('roughness','Roughness'),('normal','Normal')]:
  im=bpy.data.images.load(str(ROOT/record[channel]),check_existing=True);im.colorspace_settings.name='sRGB' if channel=='file' else 'Non-Color';im.pack();node=nt.nodes.new('ShaderNodeTexImage');node.image=im
  if channel=='normal':
   n=nt.nodes.new('ShaderNodeNormalMap');nt.links.new(node.outputs['Color'],n.inputs['Color']);nt.links.new(n.outputs['Normal'],p.inputs['Normal'])
  else:nt.links.new(node.outputs['Color'],p.inputs[input_name])
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'ObjectSurfaces.blend'))
