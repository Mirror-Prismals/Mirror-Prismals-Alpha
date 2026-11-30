"""Blender surgical peripheral refresh; preserve all unrelated room geometry."""
import sys,json,math
from pathlib import Path
import bpy
from mathutils import Matrix,Vector
ART=Path(__file__).resolve().parent
sys.path.insert(0,str(ART))
import make_theatre as h
path=h.RUNTIME/'venue_mesh.json'
packet=json.loads(path.read_text());old=packet['meshes']['computer']['triangles']
for master in ['TheatreHardware','TheatreInterior']:
    bpy.ops.wm.open_mainfile(filepath=str(ART/(master+'.blend')))
    h.MATERIALS.update({m.name:m for m in bpy.data.materials})
    col=bpy.data.collections['FohComputer']
    obsolete={o.data for o in col.objects if o.name.startswith(('Mouse ','Cable '))}
    for obj in list(bpy.data.objects):
        if obj.data in obsolete:bpy.data.objects.remove(obj,do_unlink=True)
    before=set(col.objects);h.mouse(col);added=set(col.objects)-before
    if master=='TheatreHardware':
        for obj in col.objects:
            if obj not in added:obj.location.x-=2.5
        bpy.context.view_layer.update()
        packet['meshes']['computer']=h.export(col,'computer')
        for obj in col.objects:obj.location.x+=2.5
    else:
        installed=bpy.data.collections['Installed hardware']
        transform=Matrix.Translation(Vector(h.e((0,8,-47)))) @ Matrix.Rotation(math.pi,4,'Z')
        for obj in added:
            obj.hide_render=True
            copy=obj.copy();copy.data=obj.data;installed.objects.link(copy)
            copy.hide_render=False;copy.matrix_world=transform @ obj.matrix_world
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/(master+'.blend')))
packet['instanced_hardware_triangles']+=packet['meshes']['computer']['triangles']-old
assert packet['instanced_hardware_triangles']+packet['meshes']['architecture']['triangles']<48000
path.write_text(json.dumps(packet,separators=(',',':'))+'\n')
print('Updated computer triangles:',packet['meshes']['computer']['triangles'])
