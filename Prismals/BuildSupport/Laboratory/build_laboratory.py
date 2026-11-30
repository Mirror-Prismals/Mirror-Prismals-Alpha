"""Editable Blender laboratory and zoo; export bounded native geometry/solids."""
import bpy, json, pathlib, math
from mathutils import Vector
ROOT=pathlib.Path(__file__).resolve().parents[2]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene;scene.name='Town laboratory and Prismal zoo'
materials={}
def mat(name,color):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);materials[name]=m;return m
ivory=mat('Ivory plaster',(.72,.72,.64));wood=mat('Honey oak',(.38,.20,.095));green=mat('Laboratory teal',(.045,.25,.23));glass=mat('Sea glass',(.28,.54,.54));red=mat('Crimson yarn',(.62,.012,.025));metal=mat('Brushed brass',(.48,.31,.1));grass=mat('Meadow',(.27,.42,.16));stone=mat('Warm limestone',(.52,.49,.4));ink=mat('Lettering',(.94,.85,.61));water=mat('Drinking pool',(.12,.39,.49))
collections={};solids={};current=None
for name in ['laboratory','zoo']:
 c=bpy.data.collections.new(name);scene.collection.children.link(c);collections[name]=c;solids[name]=[]
def move(o):
 for c in list(o.users_collection):c.objects.unlink(o)
 collections[current].objects.link(o);return o
def box(name,p,size,m,solid=True):
 bpy.ops.mesh.primitive_cube_add(size=1,location=(p[0],-p[2],p[1]));o=move(bpy.context.object);o.name=name;o.dimensions=(size[0],size[2],size[1]);o.data.materials.append(m)
 bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
 if solid:solids[current].append({'center':p,'size':size})
 return o
def line(name,a,b,r,m):
 aa=Vector((a[0],-a[2],a[1]));bb=Vector((b[0],-b[2],b[1]));v=bb-aa
 bpy.ops.mesh.primitive_cylinder_add(vertices=6,radius=r,depth=v.length,location=(aa+bb)/2);o=move(bpy.context.object);o.name=name;o.rotation_euler=v.to_track_quat('Z','Y').to_euler();o.data.materials.append(m)
def text(body,p,size=.4):
 bpy.ops.object.text_add(location=(p[0],-p[2],p[1]),rotation=(math.pi/2,0,math.pi));o=move(bpy.context.object);o.name=body;o.data.body=body;o.data.align_x='CENTER';o.data.size=size;o.data.resolution_u=2;o.data.extrude=.006;o.data.materials.append(ink)
def portal(cx,cz):
 for x in [-3.5,3.5]:box('Yarn installation upright',[cx+x,2.6,cz],[.16,5.2,.22],wood,False)
 box('Yarn installation top',[cx,5.2,cz],[7.16,.16,.22],wood,False)
 box('Yarn installation base',[cx,.05,cz],[7.16,.1,.22],wood,False)
 # Every thread is a straight tangent to the same circle, clipped to a square.
 for i in range(64):
  angle=math.tau*i/64;n=(math.cos(angle),math.sin(angle));t=(-n[1],n[0]);r=1.7
  center=(n[0]*r,n[1]*r);lo=-100.;hi=100.
  for axis in range(2):
   if abs(t[axis])>1e-8:
    lower=-3.4 if axis==0 else -1.75
    ts=sorted(((lower-center[axis])/t[axis],(3.4-center[axis])/t[axis]));lo=max(lo,ts[0]);hi=min(hi,ts[1])
  a=(cx+center[0]+t[0]*lo,1.8+center[1]+t[1]*lo,cz+(i%2)*.025)
  b=(cx+center[0]+t[0]*hi,1.8+center[1]+t[1]*hi,cz+(i%2)*.025)
  line('Taut crimson yarn %02d'%i,a,b,.014,red)
current='laboratory'
box('Laboratory oak floor',[0,-.1,0],[32,.2,24],wood)
for x in [-16,16]:box('Laboratory side wall',[x,3.8,0],[.3,7.6,24],ivory)
box('Laboratory back wall',[0,3.8,12],[32,7.6,.3],ivory)
for x in [-9,9]:box('Laboratory front wall',[x,3.8,-12],[14,7.6,.3],ivory)
box('Entrance lintel',[0,5.55,-12],[4,4.1,.3],green)
box('Laboratory roof',[0,7.75,0],[33,.3,25],green)
box('Welcome sign',[0,5.3,-12.25],[11,1.1,.15],green,False);text('PRISMAL LABORATORY',[0,5.05,-12.36],.6)
for x in [-10,10]:
 box('Work bench',[x,.95,-4],[6,1.9,1.5],green);box('Stone worktop',[x,1.96,-4],[6.2,.12,1.7],stone)
 for i in range(5):
  box('Sample bottle',[x-2+i,2.2,-4],[.22,.42,.22],glass,False)
for x in [-11,-7]:
 for z in [4,8]:
  box('Cabinet',[x,1.5,z],[2,3,1],green)
box('Research desk',[-3,1.,5],[5,2.,1.8],wood);text('PRISMASQUEEK',[-3,2.3,4],.35)
portal(8,7)
current='zoo'
box('Zoo meadow',[0,-.11,0],[44,.22,44],grass)
box('Visitor walk',[0,.015,0],[6,.03,44],stone,False)
for x in [-22,22]:box('Zoo boundary',[x,.65,0],[.2,1.3,44],wood)
for z in [-22,22]:
 for x in [-12,12]:box('Zoo boundary',[x,.65,z],[20,1.3,.2],wood)
for x in [-18,18]:
 box('Shelter post',[x,1.5,11],[.22,3.,.22],wood)
box('Prismal shelter roof',[0,3.15,12],[37,.25,7],green)
box('Drinking pool',[10,.12,3],[5,.24,4],stone);box('Water surface',[10,.25,3],[4.5,.015,3.5],water,False)
for x in [-12,12]:box('Resting log',[x,.3,-8],[5,.6,.6],wood)
portal(0,17)
text('TOWN PRISMAL ZOO',[0,3.8,-22.25],.72)
text('PRISMASQUEEK  -  TEMPORARY HOME',[-10,1.6,-14],.28)
bpy.context.view_layer.update();data={'schema_version':1,'sites':{}}
for name,col in collections.items():
 rows=[]
 for obj in col.objects:
  if obj.type not in ('MESH','FONT','CURVE'):continue
  ev=obj.evaluated_get(bpy.context.evaluated_depsgraph_get());mesh=ev.to_mesh();mesh.calc_loop_triangles()
  for tri in mesh.loop_triangles:
   color=mesh.materials[tri.material_index].diffuse_color[:3] if mesh.materials else (.5,.5,.5)
   for index in tri.vertices:
    p=obj.matrix_world@mesh.vertices[index].co;rows.append([round(p.x,5),round(p.z,5),round(-p.y,5),*color,0.])
  ev.to_mesh_clear()
 data['sites'][name]={'vertices':rows,'solids':solids[name]}
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Art/Laboratory/LaboratoryAndZoo.blend'))
(ROOT/'Assets/Procedures/Assets/Laboratory/sites.json').write_text(json.dumps(data,separators=(',',':')))
print('LABORATORY_EXPORT',[(k,len(v['vertices'])//3) for k,v in data['sites'].items()])
