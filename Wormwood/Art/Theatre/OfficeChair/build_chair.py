"""Blender-authored FOH chair. Rebuild with Blender -b --python this_file.
Exports editable PBR source, GLB, packed maps and the bounded animated runtime mesh.
"""
from pathlib import Path
import bpy, math, json, hashlib
import numpy as np
from mathutils import Vector
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
ASSET=ROOT/'Procedures/Assets/Theatre/office_chair.json'
H=1.18
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
col=bpy.data.collections.new('FOH office chair — authored source');bpy.context.scene.collection.children.link(col)
N=512
v,u=np.mgrid[0:N,0:N]/N
maps={}
def image(name,a,color=False):
 if a.ndim==2:a=np.repeat(a[:,:,None],3,axis=2)
 if color:a=np.where(a<=.04045,a/12.92,((a+.055)/1.055)**2.4)
 a=np.concatenate((a,np.ones((N,N,1))),axis=2).astype('f')
 im=bpy.data.images.new(name,width=N,height=N,alpha=False)
 im.colorspace_settings.name='sRGB' if color else 'Non-Color';im.pixels.foreach_set(a.ravel())
 im.filepath_raw=str(HERE/(name+'.png'));im.file_format='PNG';im.save();im.pack();return im

def material(name,base,height,rough,metal=0):
 m=bpy.data.materials.new(name);m.use_nodes=True;m.diffuse_color=(*base.mean(axis=(0,1)),1)
 nt=m.node_tree;n=nt.nodes;bs=n.get('Principled BSDF');bs.inputs['Metallic'].default_value=metal
 bs.inputs['Roughness'].default_value=float(np.mean(rough));maps[name]=base
 for channel,a,color in [('BaseColor',base,True),('Height',height,False),('Roughness',rough,False)]:
  tex=n.new('ShaderNodeTexImage');tex.image=image(name+'_'+channel,a,color)
  if channel=='BaseColor':nt.links.new(tex.outputs['Color'],bs.inputs['Base Color'])
  elif channel=='Roughness':nt.links.new(tex.outputs['Color'],bs.inputs['Roughness'])
  else:
   bump=n.new('ShaderNodeBump');bump.inputs['Distance'].default_value=.000025 if metal else .0004
   nt.links.new(tex.outputs['Color'],bump.inputs['Height']);nt.links.new(bump.outputs['Normal'],bs.inputs['Normal'])
 if metal==0 and 'Sheen Weight' in bs.inputs:bs.inputs['Sheen Weight'].default_value=.22
 m['asset_material']=name;return m
noise=.5+.2*np.sin(2*math.pi*(13*u+17*v))+.12*np.sin(2*math.pi*(47*u-31*v))
warp=(.5+.5*np.cos(2*math.pi*u*128))**4
weft=(.5+.5*np.cos(2*math.pi*v*128))**4
weave=.48*warp+.48*weft+.04*noise
base=np.stack((.35+.08*noise+.018*weave,.028+.018*noise,.065+.02*noise),axis=-1)
fabric=material('Wine tweed upholstery',base,weave,np.clip(.88+.09*weave,0,1))
grain=.5+.27*np.sin(2*math.pi*(v*190+.15*np.sin(u*math.pi*8)))+.1*np.sin(2*math.pi*u*4)
metal=material('Satin brushed aluminium',np.stack([.40+.12*grain,.43+.12*grain,.47+.12*grain],-1),grain,.29+.10*grain,.86)
stipple=.5+.25*np.sin(u*2*math.pi*109)*np.sin(v*2*math.pi*103)+.1*np.sin((u+v)*2*math.pi*67)
rubber=material('Fine-grain charcoal polymer',np.stack([.026+.018*stipple,.029+.019*stipple,.032+.020*stipple],-1),stipple,.67+.15*stipple)
seam=material('Wine piping and stitching',base*.60,weave,.87+weave*.08)

def attach(o,mat,group):
 for c in list(o.users_collection):c.objects.unlink(o)
 col.objects.link(o);o.data.materials.clear();o.data.materials.append(mat);o['attachment']=group
 return o

def uv_project(o):
 if o.data.uv_layers:uv=o.data.uv_layers.active
 else:uv=o.data.uv_layers.new(name='Metric material UV')
 for f in o.data.polygons:
  n=f.normal;major=max(range(3),key=lambda i:abs(n[i]));axes=[i for i in range(3) if i!=major]
  for k in f.loop_indices:
   p=o.data.vertices[o.data.loops[k].vertex_index].co
   uv.data[k].uv=(p[axes[0]]*5,p[axes[1]]*5)

def box(name,center,size,mat,group,bevel=.012):
 bpy.ops.mesh.primitive_cube_add(size=1,location=center);o=bpy.context.object;o.name=name;o.dimensions=size
 bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
 if bevel:
  mod=o.modifiers.new('Manufactured edge radius','BEVEL');mod.width=bevel;mod.segments=3;bpy.ops.object.modifier_apply(modifier=mod.name)
 attach(o,mat,group);uv_project(o);return o

def beam(name,a,b,r,mat,group,vertices=16):
 d=Vector(b)-Vector(a);bpy.ops.mesh.primitive_cylinder_add(vertices=vertices,radius=r,depth=d.length,location=(Vector(a)+Vector(b))/2)
 o=bpy.context.object;o.name=name;o.rotation_euler=d.to_track_quat('Z','Y').to_euler();attach(o,mat,group)
 for f in o.data.polygons:f.use_smooth=len(f.vertices)==4
 return o

signed=lambda x:math.copysign(abs(x)**.30,x)

def softbox(name,center,size,mat,group):
 # Rounded sewn cushion: superellipsoid gives a continuous crowned surface.
 verts=[];faces=[];rows=16;cols=40
 signed=lambda x:math.copysign(abs(x)**.30,x)
 for j in range(rows+1):
  lat=-math.pi/2+math.pi*(j+.001)/(rows+.002)
  for i in range(cols):
   lon=2*math.pi*i/cols
   verts.append((center[0]+size[0]/2*signed(math.cos(lat))*signed(math.cos(lon)),center[1]+size[1]/2*signed(math.cos(lat))*signed(math.sin(lon)),center[2]+size[2]/2*signed(math.sin(lat))))
 for j in range(rows):
  for i in range(cols):
   a=j*cols+i;b=j*cols+(i+1)%cols;faces.append((a,b,b+cols,a+cols))
 faces.append(tuple(reversed(range(cols))));faces.append(tuple(rows*cols+i for i in range(cols)))
 mesh=bpy.data.meshes.new(name);mesh.from_pydata(verts,[],faces);mesh.update();o=bpy.data.objects.new(name,mesh);col.objects.link(o)
 attach(o,mat,group)
 for f in mesh.polygons:f.use_smooth=True
 uv_project(o);return o

def piping(name,points,mat,group,r=.003):
 curve=bpy.data.curves.new(name,'CURVE');curve.dimensions='3D';curve.bevel_depth=r;curve.bevel_resolution=1;curve.resolution_u=1
 sp=curve.splines.new('POLY');sp.points.add(len(points)-1)
 for p,q in zip(sp.points,points):p.co=(*q,1)
 sp.use_cyclic_u=True;o=bpy.data.objects.new(name,curve);col.objects.link(o);bpy.context.view_layer.objects.active=o;o.select_set(True)
 bpy.ops.object.convert(target='MESH');attach(o,mat,group);uv_project(o);o.select_set(False)
# Blender Z up; engine forward +Z maps to Blender -Y.
softbox('Crowned seat cushion',(0,0,H),(.68,.64,.16),fabric,'upper')
softbox('Contoured upholstered back',(0,.29,H+.46),(.64,.12,.83),fabric,'upper')
box('Seat underside shell',(0,0,H-.092),(.58,.52,.055),rubber,'upper',.022)
for x in [-.22,.22]:beam('Back support upright',(x,.24,H-.10),(x,.30,H+.36),.023,metal,'upper')
for x in [-.39,.39]:
 beam('Armrest support',(x,0,H-.07),(x,0,H+.28),.025,metal,'upper')
 softbox('Soft-touch arm pad',(x,0,H+.34),(.11,.48,.06),rubber,'upper')
# Rounded rectangular piping on the cushion and back, not painted shadow.
pts=[]
for i in range(80):
 a=i*math.tau/80;pts.append((.327*signed(math.cos(a)),.307*signed(math.sin(a)),H+.012))
piping('Seat perimeter welt',pts,seam,'upper')
pts=[]
for i in range(80):
 a=i*math.tau/80;pts.append((.307*signed(math.cos(a)),.221,H+.46+.402*signed(math.sin(a))))
piping('Back perimeter welt',pts,seam,'upper')
beam('Height adjustment lever',(.24,-.1,H-.11),(.34,-.15,H-.14),.013,metal,'upper')
box('Adjustment lever grip',(.36,-.16,H-.14),(.09,.10,.035),rubber,'upper',.01)
beam('Fixed lift sleeve',(0,0,.20),(0,0,.48),.07,rubber,'fixed',24)
beam('Telescoping gas piston',(0,0,.28),(0,0,H-.10),.038,metal,'lift',24)
beam('Swivel base hub',(0,0,.14),(0,0,.28),.10,metal,'fixed',24)
wheel_specs=[]
for i in range(5):
 a=math.radians(i*72);s,c=math.sin(a),math.cos(a)
 beam('Cast base spoke %d'%i,(s*.06,-c*.06,.23),(s*.46,-c*.46,.15),.037,metal,'fixed')
 beam('Caster stem %d'%i,(s*.48,-c*.48,.095),(s*.48,-c*.48,.205),.021,metal,'fixed')
 pivot=[s*.48,-c*.48,.09];axle=[c,s,0];wheel_specs.append({'pivot':[pivot[0],pivot[2],-pivot[1]],'axis':[axle[0],axle[2],-axle[1]]})
 for side in [-1,1]:
  center=Vector(pivot)+Vector(axle)*(.024*side)
  beam('Twin caster tire %d %d'%(i,side),center-Vector(axle)*.015,center+Vector(axle)*.015,.09,rubber,'wheel%d'%i,24)
  beam('Caster hub %d %d'%(i,side),center-Vector(axle)*.016,center+Vector(axle)*.016,.036,metal,'wheel%d'%i,16)
# Export evaluated mesh; upper assembly translates, lift stretches, wheels rotate.
rows=[];parts=[];deps=bpy.context.evaluated_depsgraph_get()
for o in sorted(col.objects,key=lambda o:o.name):
 ev=o.evaluated_get(deps);me=ev.to_mesh();me.calc_loop_triangles();start=len(rows);group=o['attachment']
 for tri in me.loop_triangles:
  m=me.materials[tri.material_index];arr=maps[m.name];uv=me.uv_layers.active
  for li in tri.loops:
   co=ev.matrix_world@me.vertices[me.loops[li].vertex_index].co
   t=uv.data[li].uv;rgb=arr[int(t.y*N)%N,int(t.x*N)%N]
   rows.append([round(float(x),7) for x in (co.x,co.z,-co.y,*rgb)])
 parts.append({'name':o.name,'attachment':group,'start':start,'count':len(rows)-start})
 ev.to_mesh_clear()
assert len(rows)<48000,len(rows)
ASSET.parent.mkdir(parents=True,exist_ok=True)
ASSET.write_text(json.dumps({'schema_version':1,'source':'Art/Theatre/OfficeChair/OfficeChair.blend','reference_height':H,'wheels':wheel_specs,'parts':parts,'vertices':rows},separators=(',',':'))+'\n')
bpy.ops.object.select_all(action='DESELECT')
for o in col.objects:o.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(HERE/'OfficeChair.glb'),export_format='GLB',use_selection=True,export_apply=True,export_extras=True)
# Studio is excluded from the runtime/GLB export.
floor=box('Studio floor',(0,0,-.04),(200,200,.06),rubber,'studio',0);col.objects.unlink(floor);bpy.context.scene.collection.objects.link(floor)
for name,loc,energy,size in [('Key',(-3,-4,5),700,4),('Rim',(3,2,4),900,3),('Fill',(4,-3,2),350,3)]:
 d=bpy.data.lights.new(name,'AREA');d.energy=energy;d.shape='DISK';d.size=size;o=bpy.data.objects.new(name,d);bpy.context.scene.collection.objects.link(o);o.location=loc;o.rotation_euler=(Vector((0,0,1))-o.location).to_track_quat('-Z','Y').to_euler()
d=bpy.data.cameras.new('Chair material review');cam=bpy.data.objects.new(d.name,d);bpy.context.scene.collection.objects.link(cam)
cam.location=(2.7,-3.8,2.65);cam.rotation_euler=(Vector((0,0,1.))-cam.location).to_track_quat('-Z','Y').to_euler();d.type='ORTHO';d.ortho_scale=2.8
scene=bpy.context.scene;scene.camera=cam;scene.render.engine='CYCLES';scene.cycles.samples=48;scene.render.resolution_x=1200;scene.render.resolution_y=1200;scene.render.resolution_percentage=100
scene.world.color=(.2,.2,.2);scene.view_settings.view_transform='AgX';scene.render.image_settings.file_format='PNG';scene.render.filepath=str(HERE/'OfficeChair-preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(HERE/'OfficeChair.blend'));bpy.ops.render.render(write_still=True)
(HERE/'manifest.json').write_text(json.dumps({'triangles':len(rows)//3,'parts':len(parts),'textures':'packed 512px base color, height and roughness for four materials','runtime':'offline sampled albedo; authored geometry provides shape and seams; no per-pixel PBR parity claimed','sha256':hashlib.sha256(ASSET.read_bytes()).hexdigest()},indent=2)+'\n')
print('CHAIR_EXPORTED',len(rows)//3)
