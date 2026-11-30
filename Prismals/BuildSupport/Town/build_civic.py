"""Offline Blender master and runtime export for church and commissary.
Run: Blender --background --python BuildSupport/Town/build_civic.py
"""
import bpy, math, json, sys
sys.path.insert(0,str(__import__("pathlib").Path(__file__).resolve().parent))
from surface_textures import textured, colour
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
solids=[];materials={}
def material(name,c,tag=0):
 if name in materials:return materials[name]
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True;bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*c,1);bs.inputs['Roughness'].default_value=0.65;m['runtime_tag']=tag;materials[name]=m;return textured(m) if len(name)<50 and "(" not in name else m
D=material('Dark graphite ceramic',(0.075,0.095,0.11));R=material('Organic oxidized ribs',(0.23,0.31,0.29));G=material('Warm brass',(0.63,0.41,0.16));C=material('Warm mineral plaster',(0.67,0.63,0.5));W=material('Plant stained timber',(0.3,0.18,0.09));CARPET=material('Theatre red carpet',(0.25,0.025,0.05),100);LEAF=material('Living foliage',(0.12,0.38,0.17));SOIL=material('Growing soil',(0.11,0.065,0.025));TEAL=material('Greenhouse tinted louvers',(0.22,0.52,0.48))
def xyz(p):return (p[0],-p[2],p[1])
def box(p,s,m,solid=True,name='Architecture'):
 bpy.ops.mesh.primitive_cube_add(size=1,location=xyz(p));o=bpy.context.object;o.name=name;o.scale=(s[0],s[2],s[1]);o.data.materials.append(m)
 if solid:solids.append({'center':p,'size':s})
 return o
def beam(a,b,r,m):
 d=Vector(xyz(b))-Vector(xyz(a));bpy.ops.mesh.primitive_cylinder_add(vertices=6,radius=r,depth=d.length,location=(Vector(xyz(a))+Vector(xyz(b)))/2);o=bpy.context.object;o.rotation_euler=d.to_track_quat('Z','Y').to_euler();o.data.materials.append(m);return o
def face(points,m):
 mesh=bpy.data.meshes.new('Authored face');mesh.from_pydata([xyz(p) for p in points],[],[list(range(len(points)))]);o=bpy.data.objects.new('Surface',mesh);bpy.context.collection.objects.link(o);mesh.materials.append(m)
def arch(x,y,z,w,h,r=0.3):
 for side in [-1,1]:
  last=(x+side*w/2,y,z)
  for i in range(1,10):
   t=i/9;p=(x+side*w/2*(1-t*t),y+h*t,z);beam(last,p,r,R);last=p
# CHURCH — future Gothic. 104 x 184 m, asymmetric 101/119 m needles.
cx=-240
box((cx,-0.12,0),(104,0.24,184),CARPET,name='Sanctuary carpet')
for x in [-51,51]:
 box((cx+x,5,0),(2,10,184),D);box((cx+x,33,0),(2,6,184),D)
 start=-92
 for z in range(-78,79,26):
  end=z-4
  if end>start:box((cx+x,20,(start+end)/2),(2,20,end-start),D)
  start=z+4
 if start<92:box((cx+x,20,(start+92)/2),(2,20,92-start),D)
box((cx,21,91),(104,42,2),D)
for x in [-32,32]:box((cx+x,20,-91),(40,40,2),D)
box((cx,34,-91),(24,12,2),D)
for i in range(3):arch(cx,0,-92-i*0.5,24+i*3,28+i*2,0.5 if i==0 else 0.22)
for side in [-1,1]:
 profile=[(52,36),(39,45),(24,54),(10,59),(0,61)]
 for (x0,y0),(x1,y1) in zip(profile,profile[1:]):face([(cx+side*x0,y0,-92),(cx+side*x1,y1,-92),(cx+side*x1,y1,92),(cx+side*x0,y0,92)],D)
 for z in range(-78,79,26):
  beam((cx+side*63,0,z),(cx+side*50,24,z),1.1,R);beam((cx+side*50,24,z),(cx+side*33,41,z),0.7,R)
  beam((cx+side*45,0,z),(cx+side*36,30,z),0.6,R);beam((cx+side*36,30,z),(cx,56,z+6),0.4,R)
  for i,col in enumerate([(0.13,0.48,0.52),(0.5,0.13,0.38),(0.46,0.32,0.65)]):
   m=materials.get('Lancet'+str(i)) or material('Lancet'+str(i),col)
   box((cx+side*49.9,13+i*5,z),(0.06,4.6,7),m,False,'Colored lancet')
for x,h in [(-39,101),(39,119)]:
 bpy.ops.mesh.primitive_cylinder_add(vertices=12,radius=10,depth=50,location=xyz((cx+x,25,-73)));bpy.context.object.data.materials.append(D)
 solids.append({'center':(cx+x,25,-73),'size':(16,50,16)})
 for level in range(10):
  def ring(k,j):
   t=k/10;a=j*math.tau/12;r=10*(1-t)**1.3
   return (cx+x+math.copysign(6,x)*math.sin(t*math.pi)+r*math.cos(a),50+(h-50)*t,-73+4*math.sin(t*math.pi)+r*math.sin(a))
  for j in range(12):face([ring(level,j),ring(level,j+1),ring(level+1,j+1),ring(level+1,j)],D)
 for i in range(12):
  a=i*math.tau/12;beam((cx+x+10*math.cos(a),50,-73+10*math.sin(a)),(cx+x,h,-73),0.12,R)
# Rose window, colored sectors and radial tracery.
for i in range(24):
 a=i*math.tau/24;b=(i+1)*math.tau/24;p=(cx+9*math.cos(a),43+9*math.sin(a),-92.2);q=(cx+9*math.cos(b),43+9*math.sin(b),-92.2)
 face([(cx,43,-92.2),p,q],materials['Lancet'+str(i%3)]);beam((cx,43,-92.3),p,0.10,G);beam(p,q,0.18,R)
for z in [-90.8,90.8]:face([(cx+x,y,z) for x,y in [(-46.22,40),(-39,45),(-24,54),(-10,59),(0,61),(10,59),(24,54),(39,45),(46.22,40)]],D)
# U gallery: real carpeted floors, railings and two unobstructed stairways.
box((cx,11.7,-63),(98,0.6,46),CARPET)
for x in [-41,41]:
 box((cx+x,11.7,5),(16,0.6,90),CARPET)
 edge=-33 if x<0 else 33
 box((cx+edge,12.7,5),(0.3,1.4,90),R);box((cx+x,12.7,50),(16,1.4,0.3),R)
 for z in [-70,-42,-14,14,42]:box((cx+x,5.8,z),(1,11.6,1),R)
for x,w in [(-40,16),(0,48),(40,16)]:box((cx+x,12.7,-40),(w,1.4,0.3),R)
for x in [-28,28]:
 box((cx+x,11.7,-40.2),(6,0.6,1),CARPET)
 for i in range(60):
  h=(i+1)*0.2;box((cx+x,h/2,-7-i*0.55),(5,h,0.55),CARPET)
for z in range(-20,47,11):
 for x in [-16,16]:
  box((cx+x,0.65,z),(16,0.35,2),D);box((cx+x,1.2,z+0.8),(16,1.3,0.25),R)
  for dx in [-6,6]:box((cx+x+dx,0.3,z),(0.5,0.6,1.5),G)
box((cx,0.16,73),(32,0.32,23),CARPET);box((cx,1.25,72),(9,2.1,3),D);box((cx,2.4,72),(11,0.3,4),C)
# Whole back-wall Progress Pride banner; observer faces +Z, hoist on their left (+X while facing +Z).
for i,col in enumerate([(0.88,0.035,0.06),(1,0.35,0.02),(0.98,0.81,0.02),(0.03,0.49,0.22),(0.04,0.22,0.8),(0.43,0.08,0.61)]):
 y=42-i*7;face([(cx-50,y-7,89.8),(cx+50,y-7,89.8),(cx+50,y,89.8),(cx-50,y,89.8)],material('Rainbow'+str(i),col))
for i,col in enumerate([(0.015,0.015,0.02),(0.34,0.16,0.075),(0.32,0.75,0.9),(0.96,0.55,0.69),(0.96,0.96,0.92)]):
 inset=i*5;edge=-50+inset*(45-inset)/(21+inset);z=89.7-i*0.75
 face([(cx+50,0,z),(cx-edge,0,z),(cx+5+inset,21,z),(cx-edge,42,z),(cx+50,42,z)],material('Progress chevron'+str(i),col))
box((cx,23,85),(1.7,25,1),G,False,'Suspended plain cross');box((cx,28,84.9),(15,1.7,1.2),G,False,'Cross beam')
for x in [-5,5]:beam((cx+x,29,85),(cx+x,55,85),0.055,G)
# COMMISSARY. 304 x 240 = 72,960 m2, approximately 4x theatre circle.
cx=330
box((cx,-0.1,0),(304,0.2,240),C)
for x in [-151,151]:box((cx+x,8,0),(2,16,240),C)
box((cx,8,119),(304,16,2),C)
for x in [-82,82]:box((cx+x,8,-119),(140,16,2),C)
box((cx,14,-119),(24,4,2),D);box((cx-76,17,0),(152,2,240),D);box((cx+76,17,-52),(152,2,136),D)
for x in [-135,-90,-45,0,45,90,135]:
 for z in [-95,-25,25]:box((cx+x,8,z),(0.65,16,0.65),D)
 beam((cx+x,16,-120),(cx+x,16,120),0.22,G)
box((cx,8,-126),(90,0.5,12),D)
for x in [-43,43]:box((cx+x,4,-130),(0.5,8,0.5),G)
for i in range(30):box((cx-87+i*6,11,-120.2),(5.9,3,0.3),R if i%2==0 else C,False)
# Produce crates, vegan pantry and generous open circulation.
produce=[material('Apples',(0.75,0.08,0.04)),LEAF,material('Squash',(0.95,0.61,0.04)),material('Aubergines',(0.39,0.17,0.53))]
for x in [-119,-87,-55]:
 for k,z in enumerate([-55,-20,15,50]):
  box((cx+x,0.7,z),(17,1.4,12),W)
  for i in range(5):
   for j in range(3):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1,radius=0.6,location=xyz((cx+x-6+i*3,1.9,z-3+j*3)));bpy.context.object.data.materials.append(produce[k])
for outdoor,xs,zs in [(False,[-125,-85,-45],[78,101]),(True,[30,65,100,133],[-65,-20])]:
 for x in xs:
  for z in zs:
   for dx in [-9,9]:box((cx+x+dx,2.5,z),(0.4,5,4),D)
   for level in range(3):
    y=0.5+level*1.6;box((cx+x,y,z),(19,0.2,4),W)
    if not outdoor:
     for i in range(6):box((cx+x-7+i*2.8,y+0.6,z),(1.3,1,1.5),C if i%2==0 else LEAF,False,'Vegan pantry packet')
for x in [-30,-10,10,30]:box((cx+x,1.2,-94),(9,2.4,5),D);box((cx+x,2.5,-94),(9.5,0.2,5.5),G,False)
# Display tents (walkable open front); no weapons or animal gear.
for x in [35,80,125]:
 for side in [-1,1]:face([(cx+x+side*5,0,0),(cx+x,5,0),(cx+x,5,12),(cx+x+side*5,0,12)],R)
 face([(cx+x-5,0,12),(cx+x+5,0,12),(cx+x,5,12)],R)
# 152 x 96 greenhouse: pitched ribbed roof, open glazing bays, raised beds.
for x in range(0,153,19):
 for z in [24,120]:box((cx+x,8,z),(0.4,16,0.4),D)
 for side in [-1,1]:beam((cx+x,16,72+side*48),(cx+x,25,72),0.22,C)
for z in range(-48,49,8):box((cx+76,25-abs(z)*9/48,72+z),(152,0.12,0.65),TEAL,False)
for x in [19,57,95,133]:
 for z in [44,72,100]:
  box((cx+x,0.6,z),(25,1.2,16),W);box((cx+x,1.25,z),(23,0.1,14),SOIL,False)
  for i in range(5):
   px=cx+x-9+i*4.5;beam((px,1.4,z),(px,5.4,z),0.07,LEAF)
   for side in [-1,1]:face([(px,2.4,z),(px+side*2,3.4,z-1),(px+side*2.5,3.4,z+1),(px,4.4,z)],LEAF)
for z in [-65,0,65]:box((cx-155,1,z),(6,2,16),D)
# Place reusable Blender-authored starter products at true metric scale.
goods=json.loads((ROOT/'Assets/Procedures/Assets/Town/goods.json').read_text())['meshes']
def product(name,p):
 rows=goods[name];mesh=bpy.data.meshes.new(name);mesh.from_pydata([xyz([v[i]+p[i] for i in range(3)]) for v in rows],[],[list(range(i,i+3)) for i in range(0,len(rows),3)]);o=bpy.data.objects.new(name,mesh);bpy.context.collection.objects.link(o)
 palette={}
 for i in range(0,len(rows),3):
  col=tuple(rows[i][3:6]);key=str(col)
  if key not in palette:palette[key]=len(mesh.materials);mesh.materials.append(material(name+key,col))
  mesh.polygons[i//3].material_index=palette[key]
for i,name in enumerate(['trail_pack','vegan_hiking_boots','camp_lantern','rope_coil']):
 for z in [-65,-20]:product(name,(cx+30+i*35,0.6,z))
for i,name in enumerate(['oat_canister','tofu_packet','tomato']):
 for j in range(4):product(name,(cx-125+i*40+j*0.4,2.2,78))
for x in [48,52,56,60]:product('rain_jacket',(cx+x,1.1,-42))
for x in [94,95,96]:product('wooden_bird_toy',(cx+x,1.5,-43))
box((cx+95,0.7,-43),(9,1.4,5),W)
for x in [46,62]:beam((cx+x,0,-42),(cx+x,2.2,-42),0.08,G)
beam((cx+46,2.2,-42),(cx+62,2.2,-42),0.08,G)
# Northern civic quarter: entrances face the connected south promenade.
def lettering(label,p,size=1.0):
 bpy.ops.object.text_add(location=xyz(p),rotation=(math.pi/2,0,0));o=bpy.context.object;o.name=label;o.data.body=label;o.data.align_x='CENTER';o.data.size=size;o.data.resolution_u=2;o.data.materials.append(G);bpy.ops.object.convert(target='MESH')
def hall(label,x,z,w,d,h,m):
 box((x,-.12,z),(w,.24,d),C,name=label+' floor')
 for side in [-1,1]:box((x+side*w/2,h/2,z),(.5,h,d),m,name=label+' side wall')
 box((x,h/2,z+d/2),(w,h,.5),m,name=label+' rear wall')
 for side in [-1,1]:box((x+side*(w/4+2),h/2,z-d/2),(w/2-4,h,.5),m,name=label+' entry wall')
 box((x,h-1,z-d/2),(8,2,.5),m,name=label+' doorway lintel')
 box((x,h,z),(w+1,.4,d+1),D,name=label+' roof')
 lettering(label,(x,h-2.5,z-d/2-.31),min(1.4,w/25))
 for side in [-1,1]:
  box((x+side*w*.31,3,z-d/2-.3),(w*.22,3,.08),TEAL,False,'Shop glazing')
# Courtroom with public benches, judge's dais and a clear central aisle.
hall('WREN COUNTY COURTHOUSE',-245,231,76,72,17,C)
for x in [-275,-260,-230,-215]:
 beam((x,0,194),(x,13,194),.8,C)
box((-245,13.5,194),(72,1.5,7),C,name='Courthouse portico')
box((-245,.35,255),(24,.7,12),W,name='Court dais')
box((-245,1.8,256),(12,2.2,2),D,name='Judicial bench')
for z in [217,224,231,238]:
 for x in [-261,-229]:
  box((x,.6,z),(15,.25,2),W,name='Public courtroom bench');box((x,1.2,z+1),(15,1.2,.2),W)
hall('SECOND CHANCE PAWN',-145,219,42,48,10,R)
hall('WREN THRIFT',-86,219,48,48,10,W)
for x in [-158,-144,-130,-101,-86,-71]:
 box((x,1,225),(8,2,2),W,name='Resale display counter')
for i,n in enumerate(['camp_lantern','wooden_bird_toy','trail_pack','rain_jacket']):
 product(n,(-157+i*8,2.1,225));product(n,(-100+i*8,2.1,225))
# Walk-in mall arcade with two rows of open shops and central seating.
hall('WREN GALLERIA',55,242,170,112,15,C)
for side in [-1,1]:
 for i,label in enumerate(['BOOKS','PLANTS','MUSIC','HOME']):
  x=-7+i*40;z=242+side*33
  box((x,1,z),(28,2,3),W,name=label+' shop counter')
  box((x,6,z+side*15),(32,12,.3),R,name='Shop backdrop')
  lettering(label,(x,8,z-2),1.1)
for x in [-8,42,92]:
 box((x,.6,242),(10,.3,2),W,name='Arcade seating')
 box((x+12,.7,242),(3,1.4,3),C,name='Mall planter')
 for side in [-1,1]:beam((x+12,1.4,242),(x+12+side*1.4,5,242),.12,LEAF)
box((-100,-.15,161),(16,.3,34),C,name='Civic street connection')
# A broad public street and short branches connect every new doorway.
for x in [-182.5,22.5]:box((x,-.15,178),(205,.3,20),C,name='Civic quarter promenade')
for x,z,w,d in [(-245,190,12,24),(-145,191,10,26),(-86,191,10,26),(55,190,16,24)]:box((x,-.15,z),(w,.3,d),C,name='Accessible shop approach')
# Expanded grocery stock: full small displays rather than catalog-only entries.
for i,n in enumerate(['apple','aubergine','squash','leafy_greens','berries','rice_bag','pasta_box','bean_tin','oat_milk','soap_bar','tea_box','coffee_bag']):
 x=210+(i%6)*13;z=54+(i//6)*13
 box((x,1,z),(8,2,3),W,name='Grocery display island')
 for j in range(3):product(n,(x-1+j,2.05,z))

# Export architecture before adding preview-only lights and cameras.
bpy.context.view_layer.update();vertices=[]
for o in list(bpy.context.scene.objects):
 if o.type!='MESH':continue
 mesh=o.to_mesh();mesh.calc_loop_triangles()
 for t in mesh.loop_triangles:
  a,b,c=[o.matrix_world@mesh.vertices[j].co for j in t.vertices]
  if (b-a).cross(c-a).length<1e-10:continue
  m=mesh.materials[t.material_index];c=m.diffuse_color[:3];tag=int(m.get('runtime_tag',0))
  for j in t.vertices:
   v=o.matrix_world@mesh.vertices[j].co;vertices.append([round(v.x,5),round(v.z,5),round(-v.y,5),*colour(m,v),tag])
 o.to_mesh_clear()
out=ROOT/'Assets/Procedures/Assets/Town/civic.json';out.write_text(json.dumps({'schema_version':1,'vertices':vertices,'solids':solids},separators=(',',':')))
# Preview cameras are retained in the editable source.
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=16;scene.render.resolution_x=1400;scene.render.resolution_y=900;scene.render.resolution_percentage=100
scene.world.color=(0.25,0.25,0.25)
bpy.ops.object.light_add(type='SUN',location=(0,0,200));bpy.context.object.rotation_euler=(0.3,-0.4,-0.6);bpy.context.object.data.energy=2
bpy.ops.object.camera_add(location=xyz((-380,95,-240)));camera=bpy.context.object;camera.rotation_euler=(Vector(xyz((-240,32,0)))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.lens=32;scene.camera=camera
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Art/Town/CivicBuildings.blend'))
scene.render.filepath=str(ROOT/'Art/Town/church-exterior.png');bpy.ops.render.render(write_still=True)
camera.location=xyz((-240,8,-34));camera.rotation_euler=(Vector(xyz((-240,22,87)))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.lens=23
scene.render.filepath=str(ROOT/'Art/Town/church-sanctuary.png');bpy.ops.render.render(write_still=True)
camera.location=xyz((130,145,-220));camera.rotation_euler=(Vector(xyz((330,0,0)))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.lens=30
scene.render.filepath=str(ROOT/'Art/Town/commissary.png');bpy.ops.render.render(write_still=True)
print('CIVIC_EXPORT',len(vertices)//3,'triangles',len(solids),'solids')
