"""One-time surgical migration of the original full-height computer masters."""
import json, sys, math
from pathlib import Path
import bpy
from mathutils import Matrix, Vector
ART=Path(__file__).resolve().parent
sys.path.insert(0,str(ART))
import make_theatre as h
path=h.RUNTIME/'venue_mesh.json'
packet=json.loads(path.read_text())
for master in ['TheatreHardware','TheatreInterior','TheatreExterior','TheatreCarpet']:
    filename=ART/(master+'.blend')
    if not filename.exists(): continue
    bpy.ops.wm.open_mainfile(filepath=str(filename))
    col=bpy.data.collections['FohComputer']
    assert not col.get('shortened_neck_20cm'), 'Already migrated'
    names={o.name for o in col.objects}
    installed=bpy.data.collections.get('Installed hardware')
    if installed:
        for obj in list(installed.objects):
            if obj.name.rsplit('.',1)[0] in names:
                bpy.data.objects.remove(obj,do_unlink=True)
    h.shorten_computer_stand(col)
    col['shortened_neck_20cm']=True
    if master=='TheatreHardware':
        for obj in col.objects: obj.location.x-=2.5
        bpy.context.view_layer.update()
        packet['meshes']['computer']=h.export(col,'computer')
        for obj in col.objects: obj.location.x+=2.5
    elif installed:
        transform=Matrix.Translation(Vector(h.e((0,7.804,-47)))) @ Matrix.Rotation(math.pi,4,'Z')
        bpy.context.view_layer.update()
        for source in col.objects:
            obj=source.copy();obj.data=source.data;installed.objects.link(obj)
            obj.hide_render=False;obj.matrix_world=transform @ source.matrix_world
    bpy.context.view_layer.update()
    bpy.ops.wm.save_as_mainfile(filepath=str(filename))
path.write_text(json.dumps(packet,separators=(',',':'))+'\n')
rows=packet['meshes']['computer']['vertices']
assert abs(min(v[1] for v in rows)+.352)<.00001
assert 7.804+min(v[1] for v in rows)>7.44
print('Computer seated at',7.804+min(v[1] for v in rows),'m; desktop top 7.45 m')
