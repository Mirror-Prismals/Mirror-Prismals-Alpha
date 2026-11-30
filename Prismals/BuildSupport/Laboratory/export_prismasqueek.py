"""Export the authored quartz mouse, excluding its studio and reference image."""
import bpy, json, math, pathlib, hashlib
from mathutils import Vector
ROOT=pathlib.Path(__file__).resolve().parents[2]
source=ROOT/'Art/Prismasqueek/Prismasqueek.blend'
bpy.ops.wm.open_mainfile(filepath=str(source))
collection=bpy.data.collections.get('PRISMASQUEEK | Character')
if collection is None: raise RuntimeError('Authored character collection missing')
objects=[o for o in collection.all_objects if o.type in ('MESH','CURVE')]
# The eyes/pads have dense studio spheres. Reduce only those smooth pieces;
# preserve the authored flat quartz facets exactly.
for obj in objects:
    if obj.type=='CURVE':
        obj.data.resolution_u=4;obj.data.bevel_resolution=2
    if obj.type=='MESH' and not any(m and m.name.startswith('Crystal') for m in obj.data.materials):
        mod=obj.modifiers.new('Runtime smooth-piece budget','DECIMATE');mod.ratio=.28
bpy.context.view_layer.update()
rows=[]; kinds=[]; parts=[]
for obj in objects:
    evaluated=obj.evaluated_get(bpy.context.evaluated_depsgraph_get()); mesh=evaluated.to_mesh();mesh.calc_loop_triangles()
    for triangle in mesh.loop_triangles:
        material=mesh.materials[triangle.material_index] if mesh.materials else None
        color=tuple(material.diffuse_color[:3]) if material else (.8,.7,.6)
        name=material.name if material else ''
        kind=1 if name.startswith('Crystal') else 2 if name.startswith('Eyes') else 0
        for index in triangle.vertices:
            p=obj.matrix_world@mesh.vertices[index].co
            # Blender Z-up and facing -Y -> native Y-up and facing +Z.
            rows.append([round(p.x*.4,6),round(p.z*.4,6),round(-p.y*.4,6),*color])
        kinds.append(kind);parts.append(obj.name)
    evaluated.to_mesh_clear()
if len(rows)>98304: raise RuntimeError(f'Actor mesh exceeds bounded entity budget: {len(rows)}')
data={'schema_version':1,'source_sha256':hashlib.sha256(source.read_bytes()).hexdigest(),'vertices':rows,'materials':kinds,'parts':parts,'material_note':'Authored clear-quartz, ice-blue, lilac, champagne, rose and obsidian. Runtime faceted Fresnel/environment approximation; Blender path-traced transmission is retained in the source.'}
(ROOT/'Assets/Procedures/Assets/Laboratory/prismasqueek.json').write_text(json.dumps(data,separators=(',',':')))
print('PRISMASQUEEK_EXPORT',len(rows)//3,'triangles')
