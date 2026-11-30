"""Offline planned district: metric Blender sites and a connected curved road graph."""
import bpy, math, json, sys, os
from pathlib import Path
from mathutils import Vector
sys.path.insert(0,str(Path(__file__).resolve().parent))
from surface_textures import textured,colour
ROOT=Path(__file__).resolve().parents[2];ART=ROOT/'Art/Town';OUT=ROOT/'Assets/Procedures/Assets/Town'
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
def mat(n,c):
 m=bpy.data.materials.new(n);m.diffuse_color=(*c,1);return textured(m)
brick=mat('Warm brick',(.58,.29,.18));plaster=mat('Lime plaster',(.77,.72,.59));roof=mat('Slate roof',(.16,.23,.27));wood=mat('Cedar timber',(.39,.23,.12));leaf=mat('Crop leaf',(.18,.43,.1));soil=mat('Cultivated soil',(.2,.12,.055));grass=mat('Mown turf',(.24,.42,.13));white=mat('Chalk and trim',(.92,.9,.78));glass=mat('Blue glazing',(.22,.43,.52));sand=mat('Bunker sand',(.75,.65,.42))
paints=[mat('Neighborhood render '+str(i),c) for i,c in enumerate([(.73,.65,.48),(.56,.68,.61),(.73,.48,.36),(.8,.77,.64),(.54,.61,.68),(.69,.57,.66)])]
sites=[];objects=[];solids=[]
def B(p):return(p[0],-p[2],p[1])
def box(n,p,s,m,solid=True):
 corners=[(p[0]+dx*s[0]/2,p[1]+dy*s[1]/2,p[2]+dz*s[2]/2) for dx,dy,dz in [(-1,-1,-1),(1,-1,-1),(1,1,-1),(-1,1,-1),(-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]]
 faces=[(0,3,2,1),(4,5,6,7),(0,1,5,4),(3,7,6,2),(0,4,7,3),(1,2,6,5)]
 # Thin facade accents face the street. Their hidden rear/edge polygons add no
 # visible detail; collision is independently declared by the solid flag.
 if not solid and s[2]<=.2:faces=[(0,3,2,1)]
 mesh=bpy.data.meshes.new(n);mesh.from_pydata([B(v) for v in corners],[],faces)
 mesh.materials.append(m);o=bpy.data.objects.new(n,mesh);bpy.context.collection.objects.link(o);objects.append(o)
 if solid:solids.append({'center':p,'size':s})
 return o
def face(n,ps,m):
 mesh=bpy.data.meshes.new(n);mesh.from_pydata([B(p) for p in ps],[],[tuple(range(len(ps)))]);mesh.materials.append(m);o=bpy.data.objects.new(n,mesh);bpy.context.collection.objects.link(o);objects.append(o)
def label(n,p,size):
 bpy.ops.object.text_add(location=B(p),rotation=(math.pi/2,0,0));o=bpy.context.object;o.name=n;o.data.body=n;o.data.align_x='CENTER';o.data.size=size;o.data.resolution_u=1;o.data.materials.append(white);bpy.ops.object.convert(target='MESH');objects.append(bpy.context.object)
def begin():objects.clear();solids.clear()
def finish(name,x,z,w,d):
 bpy.context.view_layer.update();vertices=[]
 for o in objects:
  mesh=o.to_mesh();mesh.calc_loop_triangles()
  for t in mesh.loop_triangles:
   m=mesh.materials[t.material_index]
   for j in t.vertices:
    v=o.matrix_world@mesh.vertices[j].co;vertices.append([round(v.x,4),round(v.z,4),round(-v.y,4),*colour(m,v),0])
  o.to_mesh_clear()
 print('SITE',name,flush=True)
 sites.append({'name':name,'center':[x,0,z],'size':[w,d],'vertices':vertices,'solids':list(solids)})
 # Put source collections in their real map locations, keeping each asset editable.
 col=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(col)
 for o in objects:
  for c in list(o.users_collection):c.objects.unlink(o)
  col.objects.link(o);o.location.x+=x;o.location.y-=z

def house(name,x,z,variant=0):
 begin();w=10+variant%4;d=12;h=[3.2,5.6,4.4,6.2,3.6,5.2][variant%6];wall=paints[variant%6]
 box('House foundation',[0,-.2,0],[26,.4,30],grass)
 box('Textured masonry',[0,h/2,0],[w,h,d],wall)
 for side in [-1,1]:face('Slate roof',[[side*(w/2+1),h,-7],[0,h+2.4,-7],[0,h+2.4,7],[side*(w/2+1),h,7]],roof)
 for zz in [-6,6]:face('Gable', [[-w/2,h,zz],[w/2,h,zz],[0,h+2.4,zz]],plaster)
 for xx in [-3.5,3.5]:
  for y in ([1.7,4.2] if h>5 else [1.7]):
   box('Window trim',[xx,y,-6.05],[1.8,1.8,.12],white,False);box('Glazing',[xx,y,-6.13],[1.5,1.5,.05],glass,False)
   box('Window mullion',[xx,y,-6.17],[.07,1.5,.03],wood,False)
 box('Front door',[0,1.2,-6.08],[1.4,2.4,.16],wood,False)
 box('Porch deck',[0,.1,-7.5],[5,.2,3],wood)
 for xx in [-2,2]:box('Porch post',[xx,1.5,-8.4],[.15,3,.15],white)
 box('Porch roof',[0,3,-7.6],[5.5,.2,3.5],roof)
 box('Garden path',[0,.05,-11.5],[2,.1,5],sand)
 box('Garage',[9,1.6,2],[5,3.2,8],wall);box('Garage door',[9,1.45,-2.06],[4.2,2.8,.1],wood,False)
 if variant%3==0:
  box('Bay window',[3,1.6,-6.6],[2.7,2,1],glass)
 if variant%3==1:
  box('Front dormer',[-2,h+.6,-3],[2.5,1.6,2.5],wall)
  box('Dormer glazing',[-2,h+.6,-4.3],[1.6,.9,.1],glass,False)
 box('Driveway',[9,.025,-8],[5,.05,12],sand,False)
 for xx in [-11,11]:
  box('Garden border',[xx,.35,-10],[.6,.7,8],leaf)
  box('Rain garden',[xx,.05,10],[3,.1,6],soil,False)
 box('Chimney',[3,h+1,2],[1,3,1],brick)
 for xx in [-7,7]:
  box('Topiary stem',[xx,.6,-11],[.14,1.2,.14],wood)
  ps=[[xx,.65,-11],[xx,2.6 if variant%2 else 2.35,-11]]+[[xx+.85*math.cos(i*math.tau/8),1.5,-11+.85*math.sin(i*math.tau/8)] for i in range(8)]
  mesh=bpy.data.meshes.new('Clipped topiary');mesh.from_pydata([B(v) for v in ps],[],[(pole,2+i,2+(i+1)%8) if pole else (pole,2+(i+1)%8,2+i) for pole in [0,1] for i in range(8)])
  mesh.materials.append(leaf);o=bpy.data.objects.new('Clipped topiary',mesh);bpy.context.collection.objects.link(o);objects.append(o)
 box('Front pavement',[0,.04,-14],[26,.08,2],sand,False)
 finish(name,x,z,26,30)
# Six connected neighborhoods: each street bends differently around shared spaces.
# Narrow lots and porches face the street; shared play greens are a short walk away.
street_names=['Wren Crescent','Orchard Walk','Linden Bow','Foxglove Lane','Cedar Close','Meadow Reach']
def lot_position(row,i):
 return 235+i*34, -290-row*120-14*math.sin(i*math.pi/8+row*.55)
for row in range(6):
 for i in range(9):
  x,z=lot_position(row,i)
  house('%s / %02d'%(street_names[row],i+1),x,z,i+row*3)
def bench(x,z):
 box('Public bench seat',[x,.55,z],[3,.18,.75],wood)
 box('Public bench back',[x,.95,z+.3],[3,.7,.12],wood)
 for dx in [-1,1]:box('Bench leg',[x+dx,.25,z],[.12,.5,.5],wood)
for row in [1,3,5]:
 begin();box('Neighborhood common',[0,-.1,0],[90,.2,46],grass)
 box('Shared walking axis',[0,.04,0],[90,.08,3],sand,False)
 box('Cross path',[0,.05,0],[3,.1,46],sand,False)
 for x in [-32,32]:
  bench(x,5);bench(x,-5)
  box('Raised community bed',[x,.35,15],[8,.7,4],wood)
  box('Flowers and herbs',[x,.8,15],[7.6,.3,3.6],leaf,False)
 if row!=3:
  box('Playground soft surface',[-16,.03,-11],[23,.06,16],sand,False)
  for x in [-24,-14]:box('Swing upright',[x,1.6,-11],[.2,3.2,.2],wood)
  box('Swing top beam',[-19,3.2,-11],[10.5,.22,.22],wood)
  for x in [-21,-17]:
   for dx in [-.4,.4]:box('Swing chain',[x+dx,1.9,-11],[.035,2.4,.035],white,False)
   box('Swing seat',[x,.7,-11],[1.1,.12,.45],roof)
  box('Play tower',[27,1,-12],[3,2,3],wood)
  face('Slide',[[25.5,2,-13.5],[28.5,2,-13.5],[28.5,.12,-20],[25.5,.12,-20]],glass)
  for z in [-10,-11,-12]:box('Climbing step',[30,.5+(abs(z)-10)*.5,z],[2,.15,.35],wood)
 else:
  for x in [-21,21]:
   for z in [-12,12]:
    box('Pergola post',[x,1.5,z],[.2,3,.2],wood)
   for dx in [-3,0,3]:box('Pergola slat',[x+dx,3,0],[.15,.2,26],wood)
  for x in [-30,-15,15,30]:box('Topiary garden hedge',[x,.8,-17],[6,1.6,2],leaf)
 label(['','WREN PLAY GREEN','','LINDEN COMMON','','MEADOW PLAY GREEN'][row],[0,1.8,19],.8)
 finish(['','Wren Play Green','','Linden Common','','Meadow Play Green'][row],370,-230-row*120,90,46)
begin();box('Village green',[0,-.1,0],[70,.2,35],grass)
for x in [-24,0,24]:
 box('Green bench',[x,.6,0],[4,.25,1],wood)
 box('Planter',[x,.4,8],[3,.8,3],plaster)
label('ORCHARD SQUARE',[0,1.6,-15],1);finish('Orchard Square',610,-650,70,35)
# Regulation-sized recreational football pitch: 105 x 68 metres.
begin();box('Soccer turf',[0,-.12,0],[116,.24,82],grass)
for z in [-34,34]:box('Touch line',[0,.015,z],[105,.025,.12],white,False)
for x in [-52.5,0,52.5]:box('Goal / halfway line',[x,.015,0],[.12,.025,68],white,False)
for j in range(48):
 a=j*math.tau/48;b=(j+1)*math.tau/48
 face('Centre circle',[[r*math.cos(t),.03,r*math.sin(t)] for r,t in [(9.1,a),(9.2,a),(9.2,b),(9.1,b)]],white)
for side in [-1,1]:
 x=side*52.5
 for z in [-3.66,3.66]:box('Goal post',[x,1.22,z],[.12,2.44,.12],white)
 box('Crossbar',[x,2.44,0],[.12,.12,7.44],white)
 for z in [-20.16,20.16]:box('Penalty area line',[side*44.25,.025,z],[16.5,.03,.12],white,False)
 box('Penalty box edge',[side*36,.025,0],[.12,.03,40.32],white,False)
 for y in [.5,1,1.5,2]:box('Goal net horizontal',[x+side*1,y,0],[.035,.035,7.32],white,False)
 for z in range(-3,4):box('Goal net vertical',[x+side*1,1.22,z],[.035,2.44,.035],white,False)
label('WREN RECREATION GROUND',[0,2,-40],1);finish('Soccer field',655,70,116,82)
# Compact nine-hole pitch-and-putt with distinct tees, fairways, greens and bunkers.
begin();box('Golf meadow',[0,-.15,0],[230,.3,240],grass)
for i in range(9):
 x=-75+(i%3)*75;z=-75+(i//3)*75
 box('Fairway',[x,-.01,z],[19,.03,52],leaf,False)
 box('Putting green',[x,.015,z+24],[25,.03,21],grass,False)
 box('Sand bunker',[x+16,.02,z+14],[9,.035,12],sand,False)
 box('Tee pad',[x,.06,z-25],[5,.12,3],wood)
 box('Flagpole',[x,1.2,z+26],[.045,2.4,.045],white,False)
 face('Numbered pin flag',[[x,2.4,z+26],[x+1.3,2.15,z+26],[x,1.9,z+26]],white)
 label(str(i+1),[x,1,z-27],.7)
finish('Nine hole golf course',740,-245,230,240)
# Mixed vegetable growing rows, orchard and greenhouse beside the farmhouse.
begin();box('Farm soil',[0,-.1,0],[140,.2,110],soil)
for row in range(14):
 x=-60+row*8
 box('Raised growing bed',[x,.16,0],[4,.32,80],wood)
 box('Bed soil',[x,.34,0],[3.7,.04,79],soil,False)
 for j in range(12):
  z=-36+j*6
  for side in [-1,1]:face('Growing crop leaves',[[x,.4,z],[x+side*1.2,1.1+(row%3)*.3,z-.6],[x+side*.6,1.5,z],[x,.7,z+.6]],leaf)
  if row%3==0:box('Ripening squash',[x,.6,z],[.45,.4,.45],sand,False)
for x in [-58,-30,0,30,58]:
 box('Orchard trunk',[x,1.4,49],[.25,2.8,.25],wood)
 box('Orchard crown',[x,3,49],[4,3,4],leaf,False)
label('WREN COMMUNITY FARM',[0,2,-55],1.2);finish('Growing farm',580,355,140,110)
house('Farmhouse',475,355,2)
# Curves are authored control points, not a grid. Shared endpoint IDs declare connectivity.
nodes={'park':[0,-190],'wren':[125,-160],'south':[205,-210],'crescent':[345,-240],'east':[535,-155],'town':[492,145],'junction':[535,145],'sport':[655,125],'golf':[620,-245],'farm':[580,295],'farmhouse':[475,335]}
roads=[('Park Avenue','park','wren',[[35,-190],[65,-174]],10),('Wren connector','wren','south',[[160,-180]],9),('Crescent approach','south','crescent',[[255,-225]],10),('East collector south','crescent','east',[[440,-200],[510,-195]],12),('East collector north','east','junction',[[540,-70],[535,35]],12),('Town junction','town','junction',[],12),('Sports lane','junction','sport',[[590,150]],9),('Golf lane','east','golf',[[590,-185]],9),('Farm lane','junction','farm',[[565,210]],9),('Farmhouse lane','farm','farmhouse',[[530,285],[495,300]],6)]
# Collector on both sides closes each loop; no isolated cul-de-sacs.
for row in range(6):
 west='west_%d'%row;east='east_%d'%row
 nodes[west]=[205,-310-row*120];nodes[east]=[548,-310-row*120]
 if row==0:
  roads.append(('West neighborhood gateway','south',west,[],8))
  roads.append(('East neighborhood gateway','east',east,[[565,-235]],8))
 else:
  roads.append(('West neighborhood collector','west_%d'%(row-1),west,[],8))
  roads.append(('East neighborhood collector','east_%d'%(row-1),east,[],8))
 previous=west
 for i in range(9):
  key='lot_%d_%d'%(row,i);x,z=lot_position(row,i);nodes[key]=[x,z-20]
  if i==5:
   gap='gap_%d'%row;px,pz=lot_position(row,4)
   nodes[gap]=[(px+x)/2,(pz+z)/2-20]
   roads.append((street_names[row],previous,gap,[],7));previous=gap
  roads.append((street_names[row],previous,key,[],7));previous=key
 roads.append((street_names[row],previous,east,[],7))
 # Mid-block walking connection to the next street. Runtime gives these the
 # same terrain support as roads but uses pavement material and no asphalt.
 if row<5:
  roads.append(('Pedestrian greenway','gap_%d'%row,'gap_%d'%(row+1),[],4))
nodes['orchard_square']=[610,-675]
roads.append(('Orchard square approach','east_3','orchard_square',[],7))
asset={'schema_version':1,'sites':sites,'nodes':nodes,'roads':[{'name':n,'from':a,'to':b,'controls':p,'width':w} for n,a,b,p,w in roads]}
(OUT/'plan.json').write_text(json.dumps(asset,separators=(',',':')))
# Preview-only ground and road ribbons: runtime builds graded terrain support.
# These are deliberately created after serialization, not duplicated in sites.
box('Preview ground',[400,-.45,-260],[1050,.1,1500],grass,False)
for preview_index,road in enumerate(asset['roads']):
 points=[nodes[road['from']],*road['controls'],nodes[road['to']]]
 for a,b in zip(points,points[1:]):
  dx=b[0]-a[0];dz=b[1]-a[1];length=math.hypot(dx,dz)
  if length<.01:continue
  rx=-dz/length;rz=dx/length;w=road['width']/2
  for offset,half,material in [(0,w,roof if w>2 else sand),(-w-1,1,sand),(w+1,1,sand)]:
   face('Preview road and sidewalk',[[p[0]+rx*(offset+edge*half),.02+preview_index*.0001,p[1]+rz*(offset+edge*half)] for p,edge in [(a,-1),(a,1),(b,1),(b,-1)]],material)
scene=bpy.context.scene;scene.world.color=(.45,.5,.6)
bpy.ops.object.light_add(type='SUN',location=(300,0,400));bpy.context.object.data.energy=3
bpy.ops.object.camera_add(location=B([1000,900,-1000]));cam=bpy.context.object;cam.rotation_euler=(Vector(B([400,0,-340]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.clip_end=5000;cam.data.type='ORTHO';cam.data.ortho_scale=1750;scene.camera=cam
scene.render.engine='CYCLES';scene.cycles.samples=12;scene.render.resolution_x=1400;scene.render.resolution_y=1100;scene.render.resolution_percentage=100
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'TownPlan.blend'))
scene.render.filepath=str(ART/'town-plan.png');
if not os.environ.get('WORMWOOD_SKIP_PLAN_RENDER'):
 bpy.ops.render.render(write_still=True)
 cam.location=B([650,340,-650]);cam.rotation_euler=(Vector(B([370,0,-365]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.ortho_scale=380
 scene.render.filepath=str(ART/'suburbs-detail.png');bpy.ops.render.render(write_still=True)
print('PLAN',len(sites),'sites',sum(len(s['vertices'])//3 for s in sites),'triangles')
