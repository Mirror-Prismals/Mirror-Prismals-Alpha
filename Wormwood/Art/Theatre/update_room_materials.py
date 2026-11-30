"""Update the existing masters and architecture export, preserving all hardware."""
import sys,json
from pathlib import Path
import bpy
ART=Path(__file__).resolve().parent
sys.path.insert(0,str(ART))
import make_theatre as h
import exterior_material as stone
import acoustic_material as foam
for name in ['TheatreInterior.blend','TheatreExterior.blend']:
    bpy.ops.wm.open_mainfile(filepath=str(ART/name))
    col=bpy.data.collections['TheatreArchitecture']
    # Reset only perimeter material slots so repeated authoring cannot accumulate.
    for obj in col.objects:
        if obj.type=='MESH' and obj.name.startswith('Dressed perimeter wall'):
            old=obj.data.materials[0];obj.data.materials.clear();obj.data.materials.append(old)
    stone.author(col,h);foam.author(col,h)
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/name))
    if name=='TheatreInterior.blend':
        path=h.RUNTIME/'venue_mesh.json';packet=json.loads(path.read_text())
        packet['meshes']['architecture']=h.export(col,'architecture')
        path.write_text(json.dumps(packet,separators=(',',':'))+'\n')
        scene=bpy.context.scene
        scene.render.resolution_x=1000;scene.render.resolution_y=700
        scene.render.resolution_percentage=100;scene.cycles.samples=16
        scene.render.filepath=str(ART/'Materials/AcousticFoam/Room_preview.png')
        bpy.ops.render.render(write_still=True)
