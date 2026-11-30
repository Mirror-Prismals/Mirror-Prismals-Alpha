"""Re-render saved editable source with preview-only interior lighting."""
import bpy
from mathutils import Vector
from pathlib import Path
root=Path(__file__).resolve().parents[2]
bpy.ops.wm.open_mainfile(filepath=str(root/'Art/Town/CivicBuildings.blend'))
s=bpy.context.scene;s.cycles.samples=16
# Match the authored flag orientation and overlapping cross join in the source.
for o in s.objects:
 if o.type!='MESH':continue
 if o.data.materials and o.data.materials[0].name.startswith('Progress chevron') and max(v.co.x for v in o.data.vertices)<-240:
  for v in o.data.vertices:v.co.x=-480-v.co.x
 if abs(o.location.z-11.7)<0.01 and abs(o.location.y-39)<0.01 and abs(o.scale.x-6)<0.01:
  o.location.y=40.2;o.scale.y=1
 if o.name.startswith('Cross beam'):
  o.location.y=-84.9;o.scale.y=1.2
# Keep the editable master aligned with native depth separation.
for o in s.objects:
 if o.type=='MESH' and o.data.materials and o.data.materials[0].name.startswith('Progress chevron'):
  idx=int(o.data.materials[0].name.split('Progress chevron')[1].split('.')[0]);
  for v in o.data.vertices:v.co.y=-(89.7-idx*0.75)
if not bpy.data.objects.get('Closed sanctuary gables'):
 points=[(-46.22,40),(-39,45),(-24,54),(-10,59),(0,61),(10,59),(24,54),(39,45),(46.22,40)]
 mesh=bpy.data.meshes.new('Closed gables');mesh.from_pydata([(-240+x,-z,y) for z in [-90.8,90.8] for x,y in points],[],[list(range(9)),list(range(9,18))]);mesh.materials.append(bpy.data.materials['Dark graphite ceramic']);ob=bpy.data.objects.new('Closed sanctuary gables',mesh);s.collection.objects.link(ob)
bpy.ops.wm.save_as_mainfile(filepath=str(root/'Art/Town/CivicBuildings.blend'))
for name in ['Rainbow','Progress chevron']:
 for m in bpy.data.materials:
  if m.name.startswith(name):
   bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Emission Color'].default_value=m.diffuse_color;bs.inputs['Emission Strength'].default_value=0.18
for p,power,size in [((-240,30,70),25000,45),((-240,30,0),25000,45),((-240,25,-60),16000,35)]:
 bpy.ops.object.light_add(type='AREA',location=(p[0],-p[2],p[1]));o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size
camera=s.camera;camera.location=(-240,34,8);camera.rotation_euler=(Vector((-240,-87,22))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.lens=23
s.render.filepath=str(root/'Art/Town/church-sanctuary.png');bpy.ops.render.render(write_still=True)
