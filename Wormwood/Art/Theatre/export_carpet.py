"""Publish only carpet changes from the latest theatre master; retain other work."""
import sys,json,copy,hashlib
from pathlib import Path
import bpy
root=Path(__file__).resolve().parents[2];art=root/'Art/Theatre';sys.path.insert(0,str(art))
import carpet_material as carpet
import make_theatre as h
packet_path=root/'Procedures/Assets/Theatre/venue_mesh.json'
before=json.loads(packet_path.read_text())
out=root/'output/checks/red-carpet';out.mkdir(parents=True,exist_ok=True)
(out/'venue-before.json').write_text(json.dumps(before,separators=(',',':'))+'\n')
for name in ['TheatreInterior.blend','TheatreExterior.blend']:
    bpy.ops.wm.open_mainfile(filepath=str(art/name))
    mat,count=carpet.author(bpy.data.collections['TheatreArchitecture'])
    assert count==13,(name,count)
    bpy.context.view_layer.update()
    if name=='TheatreInterior.blend':
        result=h.export(bpy.data.collections['TheatreArchitecture'],'architecture')
        old=before['meshes']['architecture']['vertices'];new=result['vertices']
        assert len(old)==len(new)
        changed=0
        for a,b in zip(old,new):
            assert a[:3]==b[:3],'Carpet must not alter geometry'
            if len(b)==7 and 117<=b[-1]<=120:
                assert len(a)==6 or (len(a)==7 and 117<=a[-1]<=120),'Unexpected prior material on carpet'
                changed+=1
            else:assert a==b,('Unrelated vertex changed',a,b)
        assert changed==78,changed
        after=copy.deepcopy(before);after['meshes']['architecture']=result
        packet_path.write_text(json.dumps(after,separators=(',',':'))+'\n')
        report={'floor_faces':count,'carpet_triangles':changed//3,'unchanged_geometry':True,'unchanged_non_carpet_rows':True,'unchanged_other_meshes':True,'tags':{str(t):sum(len(v)==7 and v[-1]==t for v in new)//3 for t in range(117,121)}}
        (out/'asset-export.json').write_text(json.dumps(report,indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(art/name))
carpet.bake_runtime()
print('CARPET_EXPORT',report)
