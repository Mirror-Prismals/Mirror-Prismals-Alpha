"""Render the authored expansion assets; not an in-game screenshot."""
import bpy, math
from pathlib import Path
from mathutils import Vector
R=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
for i,name in enumerate(['witch_hazel','wood_sorrel','pennsylvania_sedge','sandstone','shale','streamstone']):
 with bpy.data.libraries.load(str(R/(name+'_01.blend'))) as (src,dst):dst.objects=[n for n in src.objects if n==name+'_01']
 for ob in dst.objects:
  bpy.context.collection.objects.link(ob);ob.hide_render=False;ob.hide_viewport=False;ob.location=(i%3*1.8,i//3*1.8,0)
bpy.ops.mesh.primitive_plane_add(size=200)
m=bpy.data.materials.new('forest floor');m.diffuse_color=(.10,.075,.045,1);bpy.context.object.data.materials.append(m)
bpy.ops.object.light_add(type='SUN');bpy.context.object.rotation_euler=(.5,-.5,-.5);bpy.context.object.data.energy=2.4
bpy.ops.object.camera_add(location=(6,-8,7));cam=bpy.context.object;cam.rotation_euler=(Vector((1.8,.9,.35))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=6.6
s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=20;s.render.resolution_x=1200;s.render.resolution_y=900;s.render.resolution_percentage=100;s.world.color=(.35,.35,.35);s.render.filepath=str(R/'Woodland_Expansion.png');bpy.ops.wm.save_as_mainfile(filepath=str(R/'Woodland_Expansion.blend'),compress=True);bpy.ops.render.render(write_still=True)
