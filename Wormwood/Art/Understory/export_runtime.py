import bpy,json,math
from pathlib import Path
R=Path(__file__).resolve().parent
assets=[a for a in json.loads((R/'runtime.json').read_text()) if a['species'] not in ['christmas_fern','mountain_laurel','mayapple']] if (R/'runtime.json').exists() else []
extra_assets=assets;assets=[]
for species in ['christmas_fern','mountain_laurel','mayapple']:
 for variant in range(1,4):
  name=f'{species}_{variant:02}'
  bpy.ops.wm.open_mainfile(filepath=str(R/(name+'.blend')))
  obj=next(o for o in bpy.context.scene.objects if o.type=='MESH');bpy.context.view_layer.objects.active=obj
  lods=[]
  for ratio in ([.075,.035,.018] if species=='christmas_fern' else [.16,.08,.04] if species=='mountain_laurel' else [1,.65,.4]):
   mod=obj.modifiers.new('runtime simplification','DECIMATE');mod.ratio=ratio
   dg=bpy.context.evaluated_depsgraph_get();ev=obj.evaluated_get(dg);me=ev.to_mesh();me.calc_loop_triangles();vertices=[];indices=[]
   # Triangle vertices retain face normals and authored per-face materials.
   for tri in me.loop_triangles:
    mat=obj.data.materials[me.polygons[tri.polygon_index].material_index];c=list(mat.diffuse_color[:3]);rough=mat.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value
    for vi in tri.vertices:
     v=me.vertices[vi].co;n=tri.normal
     vertices.append([v.x,v.z,-v.y,n.x,n.z,-n.y,.5,.5,*c,1.,.08 if 'stem' not in mat.name else 0.,rough,.9,0.]);indices.append(len(indices))
   ev.to_mesh_clear();obj.modifiers.remove(mod);lods.append({'vertices':vertices,'indices':indices})
  assets.append({'name':name,'species':species,'lods':lods})
(R/'runtime.json').write_text(json.dumps(assets+extra_assets,separators=(',',':'))+'\n')
print('Runtime triangles',[(a['name'],[len(l['indices'])//3 for l in a['lods']]) for a in assets])
