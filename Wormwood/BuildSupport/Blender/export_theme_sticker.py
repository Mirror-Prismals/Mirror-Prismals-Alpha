"""Export selected Blender geometry to a portable Mirror sticker.
Model in XY, with +Z toward the viewer. Select meshes, then run:
blender your.blend -b --python export_theme_sticker.py -- /absolute/sticker.json
Lighting is resolved here; the DAW only composes the resulting triangles.
"""
import bpy,json,sys,math
from pathlib import Path
from mathutils import Vector
output=Path(sys.argv[sys.argv.index('--')+1])
vertices=[];faces=[];colors=[]
light=Vector((-.4,-.5,1)).normalized()
for obj in bpy.context.selected_objects:
 if obj.type!='MESH':continue
 mesh=obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh();mesh.calc_loop_triangles()
 start=len(vertices);vertices.extend([list(obj.matrix_world@v.co) for v in mesh.vertices])
 for face in mesh.loop_triangles:
  normal=(obj.matrix_world.to_3x3().inverted().transposed()@face.normal).normalized()
  if normal.z<=0:continue
  mat=obj.material_slots[face.material_index].material if face.material_index<len(obj.material_slots) else None
  color=mat.diffuse_color if mat else (.8,.8,.8,1)
  shade=.35+.65*max(0,normal.dot(light));faces.append([start+i for i in face.vertices]);colors.append([min(1,c*shade) for c in color[:3]]+[color[3]])
if not vertices or not faces:raise RuntimeError('Select meshes with front-facing surfaces')
low=[min(v[i] for v in vertices) for i in range(3)];high=[max(v[i] for v in vertices) for i in range(3)]
scale=max(high[0]-low[0],high[1]-low[1],.00001)
vertices=[[(v[0]-(low[0]+high[0])/2)/scale,-(v[1]-(low[1]+high[1])/2)/scale,(v[2]-low[2])/scale] for v in vertices]
order=sorted(range(len(faces)),key=lambda i:sum(vertices[j][2] for j in faces[i]))
if len(vertices)>2048 or len(faces)>2048:raise RuntimeError('Sticker limit: 2048 vertices and triangles; simplify the mesh')
output.write_text(json.dumps(dict(name=output.stem,vertices=vertices,triangles=[faces[i] for i in order],face_colors=[colors[i] for i in order],size=[96,96]),separators=(',',':')))
print('Exported',output)
