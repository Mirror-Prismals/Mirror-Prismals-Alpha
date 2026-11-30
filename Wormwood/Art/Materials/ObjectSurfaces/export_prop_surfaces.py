"""Attach UV/image tags to existing runtime prop meshes, without altering geometry."""
from pathlib import Path
import sys,json,math,hashlib
ROOT=Path(__file__).resolve().parents[3];sys.path.insert(0,str(Path(__file__).resolve().parent))
from materials import family,uv,SLOTS

def normal(t):
 a=[t[1][i]-t[0][i] for i in range(3)];b=[t[2][i]-t[0][i] for i in range(3)]
 return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def guess(rgb,default='powdercoat'):
 r,g,b=rgb
 if max(rgb)<.12:return 'rubber'
 if r>g*1.35 and r>b*1.6:return 'ash'
 if max(rgb)-min(rgb)<.13 and min(rgb)>.17:return 'aluminium'
 return default

def assign(model,components=None,default='powdercoat',colored=False):
 vs=model['vertices'];kinds=[default]*len(vs)
 for c in components or []:
  name=c['name'];start=c.get('first_vertex',c.get('first_triangle',0)*3);n=c.get('vertex_count',c.get('triangles',0)*3)
  k=family(name,default)
  if 'cushion' in name.lower() and default=='powdercoat':k='rubber'
  if 'warm trim' in name.lower():k='brass'
  if any(w in name.lower()for w in ['grille bar','grille rib']):k='brass' if 'brass' in name.lower()else'aluminium'
  kinds[start:start+n]=[k]*n
 out=[]
 for i in range(0,len(vs),3):
  tri=vs[i:i+3];n=normal(tri);k=kinds[i]
  if colored:k=guess(tri[0][3:6],default)
  for v in tri:
   if k is None:out.append([0,0,0])
   else:out.append([*uv(v,n,k),300+SLOTS[k]])
 model['object_surfaces']=out
 return sum(v[2]>0 for v in out)//3
reports=[]
for relative,default in [('Phone/phone_mesh.json','powdercoat'),('VirtualMicrophone/microphone_mesh.json','aluminium')]:
 p=ROOT/'Procedures/Assets'/relative;d=json.loads(p.read_text());before=hashlib.sha256(json.dumps(d['vertices']).encode()).hexdigest();n=assign(d,d.get('components'),default)
 assert hashlib.sha256(json.dumps(d['vertices']).encode()).hexdigest()==before
 p.write_text(json.dumps(d,separators=(',',':'))+'\n');reports.append({'asset':relative,'textured_triangles':n,'geometry_sha256':before})
p=ROOT/'Procedures/Assets/Glasses/glasses_mesh.json';d=json.loads(p.read_text())
for name,m in d['models'].items():reports.append({'asset':'glasses/'+name,'textured_triangles':assign(m,m['components'],'powdercoat')})
p.write_text(json.dumps(d,separators=(',',':'))+'\n')
p=ROOT/'Procedures/Assets/Crafting/crafting_mesh.json';d=json.loads(p.read_text())
for name,m in d['models'].items():
 # Keep ink/recipe strokes as geometric color; texture their underlying paper.
 kind={'jar':'clay','blueprint':'paper','plank':'ash'}[name];assign(m,default=kind)
 if name=='blueprint':
  for i,t in enumerate(m['vertices']):
   if max(t[3:6])>.5:m['object_surfaces'][i]=[0,0,0]
  # Every triangle carries a single flat material selector.
  for i in range(0,len(m['vertices']),3):
   if any(v[2]==0 for v in m['object_surfaces'][i:i+3]):m['object_surfaces'][i:i+3]=[[0,0,0]]*3
 reports.append({'asset':'crafting/'+name,'textured_triangles':sum(v[2]>0 for v in m['object_surfaces'])//3})
p.write_text(json.dumps(d,separators=(',',':'))+'\n')
p=ROOT/'Procedures/Assets/shovel.json';d=json.loads(p.read_text());reports.append({'asset':'shovel','textured_triangles':assign(d,default='aluminium',colored=True)});p.write_text(json.dumps(d,separators=(',',':'))+'\n')
# The optional sound-source marker is a translated authored mesh with a tiny
# amber indicator kept in its original color.
p=ROOT/'Art/Audio/OmniSpeaker/runtime.json';vs=json.loads(p.read_text());m={'vertices':vs};assign(m,default='powdercoat')
for i in range(0,len(vs),3):
 rgb=vs[i][3:6]
 if max(rgb)-min(rgb)>.12:m['object_surfaces'][i:i+3]=[[0,0,0]]*3
 elif max(rgb)>.25:
  n=normal(vs[i:i+3]);m['object_surfaces'][i:i+3]=[[*uv(v,n,'aluminium'),301]for v in vs[i:i+3]]
(p.parent/'object_surfaces.json').write_text(json.dumps(m['object_surfaces'],separators=(',',':'))+'\n')
reports.append({'asset':'omni_speaker','textured_triangles':sum(v[2]>0 for v in m['object_surfaces'])//3})
(ROOT/'Art/Materials/ObjectSurfaces/prop_export_report.json').write_text(json.dumps(reports,indent=2)+'\n')
print(reports)
