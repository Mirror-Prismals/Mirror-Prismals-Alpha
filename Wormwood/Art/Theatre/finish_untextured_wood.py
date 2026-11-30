"""Apply the already-authored walnut to flat wood parts; preserve all geometry/hardware."""
from pathlib import Path
import bpy,json,sys
ART=Path(__file__).resolve().parent;sys.path.insert(0,str(ART))
import make_theatre as h
import wood_material as wood
packet=h.RUNTIME/'venue_mesh.json';before=json.loads(packet.read_text())
reports={}
for filename in ['TheatreInterior.blend','TheatreExterior.blend','TheatreCarpet.blend']:
 bpy.ops.wm.open_mainfile(filepath=str(ART/filename),load_ui=False,use_scripts=False)
 col=bpy.data.collections.get('TheatreArchitecture')
 if not col:continue
 desktop=next(o for o in col.objects if o.name=='FOH solid walnut desktop')
 mat=desktop.data.materials[0]
 assert mat.get('runtime_material')=='walnut_uv'
 assigned=wood.assign_authored_wood(col,h,mat);reports[filename]=assigned
 if filename=='TheatreInterior.blend':
  old=before['meshes']['architecture']['vertices'];result=h.export(col,'architecture');new=result['vertices']
  assert len(old)==len(new),(len(old),len(new))
  assert all(a[:3]==b[:3] for a,b in zip(old,new)),'Wood finish must not alter geometry'
  changed=sum(a!=b for a,b in zip(old,new));assert changed>0
  before['meshes']['architecture']=result
  packet.write_text(json.dumps(before,separators=(',',':'))+'\n')
  reports['changed_vertex_materials']=changed
 bpy.ops.wm.save_as_mainfile(filepath=str(ART/filename))
out=h.ROOT/'output/checks/theatre-missing-art';out.mkdir(parents=True,exist_ok=True)
(out/'wood-materials.json').write_text(json.dumps(reports,indent=2)+'\n')
print('ASSIGNED',reports)
