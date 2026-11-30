"""Blender-authored inflatable tube, shared by seated ride presentation."""
import bpy,json,math
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
m=bpy.data.materials.new('Sunspin yellow vinyl');m.diffuse_color=(.98,.66,.035,1)
bpy.ops.mesh.primitive_torus_add(major_segments=24,minor_segments=8,major_radius=.65,minor_radius=.22)
o=bpy.context.object;o.data.materials.append(m)
for side in [-1,1]:
 bpy.ops.mesh.primitive_torus_add(major_segments=8,minor_segments=4,major_radius=.09,minor_radius=.025,location=(side*.65,0,.24),rotation=(math.pi/2,0,0));bpy.context.object.data.materials.append(m)
bpy.context.view_layer.update();vertices=[]
for o in bpy.context.scene.objects:
 o.data.calc_loop_triangles()
 for t in o.data.loop_triangles:
  for i in t.vertices:
   v=o.matrix_world@o.data.vertices[i].co;vertices.append([round(v.x,5),round(v.z,5),round(-v.y,5),.98,.66,.035])
(ROOT/'Assets/Procedures/Assets/Waterpark/tube.json').write_text(json.dumps(vertices,separators=(',',':')))
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Art/Waterpark/InnerTube.blend'))
