"""Export the approved exterior master without rebuilding unrelated theatre hardware."""
import sys,json
from pathlib import Path
import bpy
root=Path(__file__).resolve().parents[2];art=root/'Art/Theatre';sys.path.insert(0,str(art))
import exterior_material as ex
import make_theatre as h
bpy.ops.wm.open_mainfile(filepath=str(art/'TheatreExterior.blend'))
# The reviewed scene already contains the exact maps. Mark only its exterior material.
mat=bpy.data.materials['Exterior — warm dressed limestone'];mat['runtime_exterior_limestone']=True
mat['runtime_status']='Native tag 112; cylindrical PBR exterior; desktop validation in output/checks/exterior-limestone'
mat.update_tag();bpy.context.view_layer.update()
ex.bake_runtime()
col=bpy.data.collections['TheatreArchitecture']
p=root/'Procedures/Assets/Theatre/venue_mesh.json';packet=json.loads(p.read_text())
packet['meshes']['architecture']=h.export(col,'architecture')
p.write_text(json.dumps(packet,separators=(',',':'))+'\n')
# Preserve the reviewed exterior scene with runtime metadata; interior master remains untouched.
bpy.ops.wm.save_as_mainfile(filepath=str(art/'TheatreExterior.blend'))
print('EXTERIOR_RUNTIME triangles',sum(v[-1]==112 for v in packet['meshes']['architecture']['vertices'])//3)
