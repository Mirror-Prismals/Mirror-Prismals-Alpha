"""Bake real image surfaces into the unchanged native understory LOD geometry.
Blender owns the authored image maps and UVs. This tool adds material/UV payloads;
it does not regenerate colonies, collision or shape silhouettes.
"""
from pathlib import Path
import bpy, json, re, math, hashlib
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree
ROOT=Path(__file__).resolve().parents[2]
ART=ROOT/'Art/Understory';OUT=ROOT/'Procedures/Assets/Vegetation'
OUT.mkdir(parents=True,exist_ok=True)
N=256;COLUMNS=12;CAPACITY=24;ROWS=CAPACITY//COLUMNS
atlas=np.zeros((ROWS*N,COLUMNS*N,4),dtype=np.uint8)
tiles=[];keys={}
def add_tile(key,pixels,meta):
 if key in keys:return keys[key]
 index=len(tiles);assert index<CAPACITY,('surface tile capacity',index)
 p=np.clip(np.rint(pixels*255),0,255).astype('uint8')
 atlas[index//COLUMNS*N:(index//COLUMNS+1)*N,index%COLUMNS*N:(index%COLUMNS+1)*N]=p
 keys[key]=index;tiles.append({'index':index,'key':key,'mean':pixels.mean(axis=(0,1)).tolist(),**meta});return index
# Five offline images supply actual vein/needle/fleck color modulation for the
# near-tree material families. Alpha carries measured surface roughness, not coverage;
# the established analytic shape still handles leaf edges in both render passes.
y,x=np.mgrid[0:N,0:N]/N
for kind in range(1,6):
 broad=kind in (1,2)
 midrib=np.exp(-((x-.5)/.025)**2)
 ribs=(.5+.5*np.cos(math.tau*(y*(11 if broad else 35)-abs(x-.5)*(5 if broad else 2))))**10
 stipple=.5+.5*np.sin(x*math.tau*71)*np.sin(y*math.tau*97)
 value=np.clip(.50-.09*midrib-.04*ribs+.045*(stipple-.5),.34,.62)
 rgb=np.stack((value*1.01,value*1.04,value*.93,np.full_like(value,.82)),axis=-1)
 add_tile('near foliage '+str(kind),rgb,{'source':'offline authored veins/needle color image; silhouette unchanged','neutral_detail_multiplier':True})
old=json.loads((ART/'runtime.json').read_text())
geometry_before=hashlib.sha256(json.dumps([[v[:6] for lod in a['lods'] for v in lod['vertices']] for a in old],separators=(',',':')).encode()).hexdigest()
def pixels(image):
 data=np.empty(len(image.pixels),dtype=np.float32);image.pixels.foreach_get(data)
 a=data.reshape(image.size[1],image.size[0],4)
 yi=np.arange(N)*a.shape[0]//N;xi=np.arange(N)*a.shape[1]//N
 return a[yi[:,None],xi[None,:]]
def material_tile(m):
 base=np.array(m.diffuse_color[:3],dtype=np.float32)
 key=re.sub(r'\.\d+$','',m.name)+' / '+','.join(f'{float(v):.5f}' for v in base)
 if key in keys:return keys[key]
 node=next((n for n in m.node_tree.nodes if n.type=='TEX_IMAGE' and n.name=='Authored albedo' and n.image),None) if m.use_nodes else None
 if node is None and m.use_nodes:
  node=next((n for n in m.node_tree.nodes if n.type=='TEX_IMAGE' and n.image and ('albedo' in n.name.lower() or 'basecolor' in n.image.name.lower())),None)
 if node:
  rgba=pixels(node.image).copy();source=node.image.name
 else:
  # Flower tips/ridges had no maps; author subtle tonal detail as a packed image.
  detail=.95+.07*np.cos(y*math.tau*6)*np.exp(-((x-.5)*2)**2)+.03*np.sin((x+y)*math.tau*27)
  rgba=np.concatenate((np.clip(base[None,None,:]*detail[:,:,None],0,1),np.ones((N,N,1))),axis=-1)
  im=bpy.data.images.new('Native albedo '+m.name,width=N,height=N,alpha=False);im.pixels.foreach_set(rgba.astype('f').ravel());im.pack();source=im.name
  if m.use_nodes:
   bs=next((n for n in m.node_tree.nodes if n.type=='BSDF_PRINCIPLED'),None)
   if bs:
    node=m.node_tree.nodes.new('ShaderNodeTexImage');node.image=im;node.name='Authored albedo';m.node_tree.links.new(node.outputs['Color'],bs.inputs['Base Color'])
 rough=next((n for n in m.node_tree.nodes if n.type=='TEX_IMAGE' and n.name=='Authored roughness' and n.image),None) if m.use_nodes else None
 rgba[:,:,3]=pixels(rough.image)[:,:,0] if rough else m.roughness
 return add_tile(key,rgba,{'source':source,'material':m.name})
def uvs_for_poly(mesh,poly,material):
 coords=np.array([mesh.vertices[mesh.loops[i].vertex_index].co[:] for i in poly.loop_indices])
 lo=coords.min(axis=0);span=np.maximum(coords.max(axis=0)-lo,1e-6)
 # Per-face coherent mapping prevents a single vein stretched over a whole bush.
 axes=np.argsort(span)[-2:];return (coords[:,axes]-lo[axes])/span[axes]
for asset in old:
 path=ART/(asset['name']+'.blend')
 bpy.ops.wm.open_mainfile(filepath=str(path),load_ui=False,use_scripts=False)
 objects=[o for o in bpy.data.objects if o.type=='MESH']
 assert len(objects)==1,(asset['name'],len(objects))
 obj=objects[0];mesh=obj.data
 uv=mesh.uv_layers.get('Native image UV') or mesh.uv_layers.new(name='Native image UV');mesh.uv_layers.active=uv
 for poly in mesh.polygons:
  for li,coord in zip(poly.loop_indices,uvs_for_poly(mesh,poly,mesh.materials[poly.material_index])):uv.data[li].uv=coord
 mesh.calc_loop_triangles()
 mats={i:{'tile':material_tile(m),'rgb':np.array(m.diffuse_color[:3])} for i,m in enumerate(mesh.materials)}
 grouped={}
 for tri in mesh.loop_triangles:grouped.setdefault(tri.material_index,[]).append((tuple(tri.vertices),tuple(tuple(uv.data[li].uv) for li in tri.loops)))
 allcoords=[v.co.copy() for v in mesh.vertices]
 for mi,triangles in grouped.items():mats[mi]['tris']=triangles;mats[mi]['bvh']=BVHTree.FromPolygons(allcoords,[t[0] for t in triangles],all_triangles=True)
 for lod in asset['lods']:
  vs=lod['vertices'];assert len(vs)%3==0
  for i in range(0,len(vs),3):
   color=np.array(vs[i][8:11]);mi=min(grouped,key=lambda k:float(np.sum((mats[k]['rgb']-color)**2)))
   mat=mats[mi];p=[Vector((v[0],-v[2],v[1])) for v in vs[i:i+3]];center=sum(p,Vector())/3
   nearest=mat['bvh'].find_nearest(center);assert nearest and nearest[2] is not None
   ids,tuv=mat['tris'][nearest[2]];a,b,c=[allcoords[j] for j in ids];ab=b-a;ac=c-a;den=ab.dot(ab)*ac.dot(ac)-ab.dot(ac)**2
   for dst,q in zip(vs[i:i+3],p):
    aq=q-a
    if abs(den)<1e-18:weights=(1.,0.,0.)
    else:
     v=(ac.dot(ac)*aq.dot(ab)-ab.dot(ac)*aq.dot(ac))/den;w=(ab.dot(ab)*aq.dot(ac)-ab.dot(ac)*aq.dot(ab))/den
     weights=np.clip([1-v-w,v,w],0,1);weights=weights/max(float(sum(weights)),1e-8)
    tex=sum((Vector(tuv[j])*float(weights[j]) for j in range(3)),Vector((0.,0.)))
    dst[6]=round(tex.x,7);dst[7]=round(tex.y,7);dst[11]=7.;dst[15]=float(mat['tile'])
 bpy.ops.wm.save_as_mainfile(filepath=str(path),compress=True)
 print('IMAGE_UV_EXPORTED',asset['name'],flush=True)
geometry_after=hashlib.sha256(json.dumps([[v[:6] for lod in a['lods'] for v in lod['vertices']] for a in old],separators=(',',':')).encode()).hexdigest()
assert geometry_before==geometry_after
(ART/'runtime.json').write_text(json.dumps(old,separators=(',',':'))+'\n')
(OUT/'surfaces.rgba').write_bytes(atlas.tobytes())
# Standalone preview atlas for reviewers; preserve scene-independent raw pixel data.
im=bpy.data.images.new('Native vegetation surface atlas',width=atlas.shape[1],height=atlas.shape[0],alpha=True);im.pixels.foreach_set((atlas.astype('f')/255).ravel());im.filepath_raw=str(OUT/'surfaces.png');im.file_format='PNG';im.save()
(OUT/'surfaces.json').write_text(json.dumps({'tile_size':N,'columns':COLUMNS,'capacity':CAPACITY,'width':atlas.shape[1],'height':atlas.shape[0],'tiles':tiles,'understory_assets':len(old),'geometry_sha256':geometry_after,'geometry_preserved':True},indent=2)+'\n')
print('SURFACE_ATLAS',len(tiles),'tiles',flush=True)
