"""Add original material maps only to unfinished base-game surfaces.
Never touches Prismals/Town, speakers, existing textured materials or gem optics.
Geometry is preserved. Each changed Blender file is recorded at object/material level.
"""
from pathlib import Path
import bpy,numpy as np,math,json,hashlib,re
ROOT=Path(__file__).resolve().parents[3];OUT=Path(__file__).resolve().parent
N=256
v,u=np.mgrid[0:N,0:N]/N
noise=.5+.20*np.sin(math.tau*(7*u+11*v))+.13*np.sin(math.tau*(19*u-13*v))+.08*np.sin(math.tau*(37*u+41*v))
wood=.5+.25*np.sin(math.tau*(38*u+.7*np.sin(math.tau*v*2)))+.18*np.sin(math.tau*u*91)
veins=np.exp(-((u-.5)/.018)**2)+.55*(.5+.5*np.cos(math.tau*(v*9-abs(u-.5)*5)))**16
leaf=.32+.32*noise+.24*veins
rock=.5+.23*np.sin(math.tau*(v*17+.6*np.sin(math.tau*u*3)))+.22*noise
ceramic=.55+.4*noise
rubber=.5+.25*np.sin(math.tau*u*109)*np.cos(math.tau*v*97)
brush=.5+.30*np.sin(math.tau*(v*97+.10*np.sin(u*math.tau*3)))+.1*noise
fields={'wood':wood,'leaf':leaf,'rock':rock,'ceramic':ceramic,'polymer':rubber,'metal':brush,'paper':noise}
manifest=[]

def family(name,path):
 s=name.lower()
 if any(t in s for t in ['studio','review','floor','ground','soil','humus','litter','shadow','ink','markings','corolla','tips','edge','contact','gold','rivet','glass','optical','display','flash','lens']):return None
 if any(t in s for t in ['wood','walnut','timber','shaft','ash','stems']):return 'wood'
 if any(t in s for t in ['foliage','fern','leaf','laurel','mayapple','sedge']):return 'leaf'
 if any(t in s for t in ['sandstone','shale','streamstone']):return 'rock'
 if any(t in s for t in ['clay','ceramic']):return 'ceramic'
 if any(t in s for t in ['rubber','polymer','silicone']):return 'polymer'
 if any(t in s for t in ['brushed','forged','anodized','titanium']):return 'metal'
 if 'paper' in s:return 'paper'
 return None

def img(name,a,color=False):
 if a.ndim==2:a=np.repeat(a[:,:,None],3,axis=2)
 rgba=np.concatenate((a,np.ones((N,N,1))),axis=2).astype('f')
 im=bpy.data.images.new(name,width=N,height=N,alpha=False);im.colorspace_settings.name='sRGB' if color else 'Non-Color';im.pixels.foreach_set(rgba.ravel())
 # Packed independent maps keep moved/copied assets self-contained.
 im.pack();return im

def detailed(m):
 if not m.use_nodes or not m.node_tree:return False
 return any(n.type.startswith('TEX_') or n.type in ['BUMP','NORMAL_MAP'] for n in m.node_tree.nodes if n.type!='TEX_COORD')

def upgrade(m,kind):
 nt=m.node_tree;bs=next((n for n in nt.nodes if n.type=='BSDF_PRINCIPLED'),None)
 if not bs or bs.inputs['Base Color'].is_linked:return False
 if bs.inputs.get('Transmission Weight') and bs.inputs['Transmission Weight'].default_value>.05:return False
 if bs.inputs.get('Emission Strength') and bs.inputs['Emission Strength'].default_value>.1:return False
 base=np.array(bs.inputs['Base Color'].default_value[:3])
 field=fields[kind];fac=.84+.30*field
 rgb=np.clip(base[None,None,:]*fac[:,:,None],0,1)
 rough=float(bs.inputs['Roughness'].default_value)
 # Three physically separate channels, all packed in the .blend.
 baseim=img(m.name+' | Albedo',rgb,True)
 height=img(m.name+' | Height',field)
 roughim=img(m.name+' | Roughness',np.clip(rough+(field-.5)*.13,.12,.98))
 tx=nt.nodes.new('ShaderNodeTexImage');tx.name='Authored albedo';tx.image=baseim;nt.links.new(tx.outputs['Color'],bs.inputs['Base Color'])
 tx=nt.nodes.new('ShaderNodeTexImage');tx.name='Authored roughness';tx.image=roughim;nt.links.new(tx.outputs['Color'],bs.inputs['Roughness'])
 tx=nt.nodes.new('ShaderNodeTexImage');tx.name='Authored relief';tx.image=height
 bump=nt.nodes.new('ShaderNodeBump');bump.inputs['Distance'].default_value={'leaf':.0003,'wood':.0005,'rock':.002,'ceramic':.00015,'polymer':.00012,'metal':.00002,'paper':.00004}[kind]
 nt.links.new(tx.outputs['Color'],bump.inputs['Height']);nt.links.new(bump.outputs['Normal'],bs.inputs['Normal'])
 m['base_game_surface_family']=kind;m['base_game_surface_revision']=1
 return True

def geom_hash():
 h=hashlib.sha256();seen=set()
 for o in sorted((o for o in bpy.data.objects if o.type=='MESH'),key=lambda o:o.name):
  h.update(o.name.encode());h.update(np.array(o.matrix_world,dtype='f').tobytes())
  if o.data.as_pointer() in seen:continue
  seen.add(o.data.as_pointer())
  coords=np.empty(len(o.data.vertices)*3,dtype='f');o.data.vertices.foreach_get('co',coords)
  indices=np.empty(len(o.data.loops),dtype='i');o.data.loops.foreach_get('vertex_index',indices)
  counts=np.empty(len(o.data.polygons),dtype='i');o.data.polygons.foreach_get('loop_total',counts)
  h.update(coords.tobytes());h.update(indices.tobytes());h.update(counts.tobytes())
 return h.hexdigest()

def add_uv(o):
 if o.data.uv_layers:return
 uv=o.data.uv_layers.new(name='Authored material UV')
 coords=np.empty(len(o.data.vertices)*3,dtype='f');o.data.vertices.foreach_get('co',coords);coords=coords.reshape(-1,3)
 if not len(coords):return
 lo=coords.min(axis=0);span=np.maximum(coords.max(axis=0)-lo,1e-5);axes=np.argsort(span)[-2:]
 ids=np.empty(len(o.data.loops),dtype='i');o.data.loops.foreach_get('vertex_index',ids)
 values=((coords[ids][:,axes]-lo[axes])/span[axes]).astype('f')
 uv.data.foreach_set('uv',values.ravel())

paths=[]
for folder in ['Art/Understory','Art/Trees','Art/Tools','Art/Crafting','Art/Phone','Art/Glasses','Art/AudioWorkstation/VirtualMicrophone']:
 paths+=list((ROOT/folder).glob('*.blend'))
for path in sorted(paths):
 bpy.ops.wm.open_mainfile(filepath=str(path),load_ui=False,use_scripts=False)
 before=geom_hash();changed={m.name:m.get('base_game_surface_family') for m in bpy.data.materials if m.get('base_game_surface_revision')}
 used={slot.material for o in bpy.data.objects if o.type=='MESH' for slot in o.material_slots if slot.material}
 for m in used:
  k=family(m.name,str(path))
  if k and not detailed(m) and upgrade(m,k):changed[m.name]=k
 if not changed:continue
 objects=[]
 for o in bpy.data.objects:
  if o.type=='MESH' and any(s.material and s.material.name in changed for s in o.material_slots):add_uv(o);objects.append(o.name)
 assert geom_hash()==before,'Surface pass must not modify geometry'
 bpy.ops.wm.save_as_mainfile(filepath=str(path))
 manifest.append({'path':str(path.relative_to(ROOT)),'materials':changed,'objects':objects,'geometry_sha256':before,'geometry_preserved':True})
 print('FINISHED_SURFACES',path.name,len(changed),flush=True)
OUT.mkdir(exist_ok=True)
(OUT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('FINISHED_FILES',len(manifest),flush=True)
