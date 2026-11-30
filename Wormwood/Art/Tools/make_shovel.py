import bpy, math, json, hashlib
from pathlib import Path
from mathutils import Vector
ROOT=Path('/Users/mira/Documents/Code/Languages/_cpp/Projects/SALAMANDER/WORKSPACE_OCT_21/Wormwood')
ART=ROOT/'Art/Tools';ART.mkdir(parents=True,exist_ok=True)
ASSET=ROOT/'Procedures/Assets/shovel.json'
# Preserve the open sanctuary session before starting this independent asset.
bpy.ops.wm.save_as_mainfile(filepath='/tmp/blender-before-mirror-shovel.blend',copy=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene;scene.name='Mirror — round point digging shovel'
scene.unit_settings.system='METRIC'
parts=[]
def material(name,rgb,metal=0.,rough=.5):
 m=bpy.data.materials.new(name);m.diffuse_color=(*rgb,1);m.use_nodes=True
 bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*rgb,1);bs.inputs['Metallic'].default_value=metal;bs.inputs['Roughness'].default_value=rough
 return m
steel=material('Forged brushed steel',(.24,.29,.32),.85,.28)
edge=material('Polished cutting edge',(.51,.57,.59),.95,.18)
wood=material('Oiled ash shaft',(.40,.22,.085),0,.42)
grip=material('Dark rubber grip',(.055,.065,.06),0,.78)
brass=material('Warm rivet heads',(.5,.34,.12),.7,.32)
def mesh(name,verts,faces,mat):
 data=bpy.data.meshes.new(name);data.from_pydata(verts,[],faces);data.update()
 obj=bpy.data.objects.new(name,data);scene.collection.objects.link(obj);obj.data.materials.append(mat);parts.append(obj);return obj
def rod(name,start,end,radius,mat,sides=12):
 a,b=Vector(start),Vector(end);direction=(b-a).normalized();side=direction.cross(Vector((0,0,1)))
 if side.length<.01:side=direction.cross(Vector((1,0,0)))
 side.normalize();other=direction.cross(side)
 verts=[tuple(center+radius*(math.cos(j*math.tau/sides)*side+math.sin(j*math.tau/sides)*other)) for center in [a,b] for j in range(sides)]
 faces=[(j,(j+1)%sides,(j+1)%sides+sides,j+sides) for j in range(sides)]+[tuple(reversed(range(sides))),tuple(range(sides,2*sides))]
 return mesh(name,verts,faces,mat)
# Closed shallow concave steel blade. Blender and the game use x-right/y-up/z-forward.
nx,nz=9,9;verts=[]
for side in range(2):
 for row in range(nz):
  t=row/(nz-1);z=-.16+.38*t
  width=.13*(1.-.84*max(0.,(t-.72)/.28)**1.2)
  for col in range(nx):
   u=col/(nx-1)*2.-1.;x=u*width;y=.025+.045*u*u+.018*(t-.45)**2-side*.008
   verts.append((x,y,z))
faces=[];n=nx*nz
for row in range(nz-1):
 for col in range(nx-1):
  a=row*nx+col;faces.extend([(a,a+nx,a+nx+1,a+1),(n+a,n+a+1,n+a+nx+1,n+a+nx)])
boundary=list(range(nx))+[row*nx+nx-1 for row in range(1,nz)]+list(range(n-2,n-nx-1,-1))+[row*nx for row in range(nz-2,0,-1)]
for j,a in enumerate(boundary):
 b=boundary[(j+1)%len(boundary)];faces.append((a,b,b+n,a+n))
blade=mesh('01 — curved round-point blade / collision shell',verts,faces,steel)
blade.data.materials.append(edge)
for face in blade.data.polygons:
 if max(blade.data.vertices[i].co.z for i in face.vertices)>.17:face.material_index=1
rod('02 — steel socket',(0,.03,-.13),(0,.30,-.13),.031,steel)
rod('03 — ash handle',(0,.22,-.13),(0,1.04,-.13),.023,wood,16)
rod('04 — grip left fork',(0,1.02,-.13),(-.085,1.20,-.13),.017,steel)
rod('05 — grip right fork',(0,1.02,-.13),(.085,1.20,-.13),.017,steel)
rod('06 — D handle crossbar',(-.09,1.20,-.13),(.09,1.20,-.13),.025,grip,16)
for y in [.10,.21]:rod('Socket rivet '+str(y),(-.034,y,-.13),(.034,y,-.13),.007,brass,8)
for name,position in [('Left hand grip',(0,.40,-.13)),('Right hand grip',(0,1.10,-.13))]:
 obj=bpy.data.objects.new(name,None);scene.collection.objects.link(obj);obj.location=position;obj.empty_display_size=.035
bpy.context.view_layer.update()
def triangles(obj):
 obj.data.calc_loop_triangles();return [list(t.vertices) for t in obj.data.loop_triangles]
appearance=[]
light=Vector((-.4,.8,.25)).normalized()
for obj in parts:
 obj.data.calc_loop_triangles()
 for tri in obj.data.loop_triangles:
  mat=obj.data.materials[obj.data.polygons[tri.polygon_index].material_index]
  shade=.55+.45*abs(tri.normal.dot(light))
  color=[min(1.,float(c)*shade) for c in mat.diffuse_color[:3]]
  for idx in tri.vertices:appearance.append([round(float(c),7) for c in obj.data.vertices[idx].co]+color)
asset={'schema_version':1,'coordinate_system':'x_right_y_up_z_forward','vertices':appearance,'blade_collision':{'vertices':[list(v.co) for v in blade.data.vertices],'triangles':triangles(blade)},'grip_positions':{'left':[0,.40,-.13],'right':[0,1.10,-.13]}}
ASSET.parent.mkdir(parents=True,exist_ok=True);ASSET.write_text(json.dumps(asset,separators=(',',':'))+'\n')
provenance={'authoring':'Original mesh created in the open Blender application for Mirror through its Python console','source':'Art/Tools/Shovel.blend','geometry':'Procedures/Assets/shovel.json','sha256':hashlib.sha256(ASSET.read_bytes()).hexdigest(),'license':'Apache-2.0','triangles':len(appearance)//3,'collision_triangles':len(asset['blade_collision']['triangles'])}
(ASSET.with_suffix('.provenance.json')).write_text(json.dumps(provenance,indent=2)+'\n')
text=bpy.data.texts.new('Shovel authoring and export source');text.write((ART/'make_shovel.py').read_text())
(ART/'make_shovel.py').write_text((ART/'make_shovel.py').read_text())
bpy.ops.object.select_all(action='DESELECT');blade.select_set(True);bpy.context.view_layer.objects.active=blade
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Shovel.blend'))
print('MIRROR_SHOVEL_EXPORTED',len(appearance)//3,'triangles',len(asset['blade_collision']['triangles']),'collision faces')
