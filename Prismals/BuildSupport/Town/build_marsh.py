"""Editable suburban street and pub. Blender metres -> engine X,Y-up,Z.
Runtime uses authored face colours; packed procedural textures remain in the master/GLB.
"""
import bpy, math, json, random
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]; ART=ROOT/'Art/Town'; OUT=ROOT/'Assets/Procedures/Assets/Town'
random.seed(73)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
objects=[];solids=[]
def B(p): return (p[0],-p[2],p[1])
def mat(name,c):
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True
 bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*c,1);bs.inputs['Roughness'].default_value=.82
 noise=m.node_tree.nodes.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=18
 bump=m.node_tree.nodes.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.18;bump.inputs['Distance'].default_value=.035
 m.node_tree.links.new(noise.outputs['Fac'],bump.inputs['Height']);m.node_tree.links.new(bump.outputs['Normal'],bs.inputs['Normal'])
 return m
stone=mat('Warm limestone',(.62,.58,.47));road=mat('Charcoal asphalt',(.105,.12,.13));grass=mat('Garden grass',(.23,.33,.13));wood=mat('Weathered oak',(.26,.13,.065));roof=mat('Slate tiles',(.16,.21,.24));glass=mat('Amber window glass',(.74,.54,.25));cream=mat('Ivory painted trim',(.86,.81,.65));green=mat('Pub bottle green',(.045,.15,.10));brick=mat('Terracotta brick',(.48,.23,.15));hedge=mat('Clipped hedges',(.11,.23,.09))
paints=[mat('House plaster '+str(i),c) for i,c in enumerate([(.72,.63,.47),(.59,.68,.61),(.66,.47,.36),(.77,.75,.61)])]
def box(name,p,s,m,solid=True):
 vs=[(dx*s[0]/2,dy*s[2]/2,dz*s[1]/2) for dx,dy,dz in [(-1,-1,-1),(-1,-1,1),(-1,1,-1),(-1,1,1),(1,-1,-1),(1,-1,1),(1,1,-1),(1,1,1)]]
 mesh=bpy.data.meshes.new(name);mesh.from_pydata(vs,[],[(0,2,6,4),(1,5,7,3),(0,4,5,1),(2,3,7,6),(0,1,3,2),(4,6,7,5)]);mesh.update()
 o=bpy.data.objects.new(name,mesh);bpy.context.collection.objects.link(o);o.location=B(p);o.data.materials.append(m);objects.append(o)
 if solid:solids.append({'center':p,'size':s})
 return o
def text(label,p,size):
 bpy.ops.object.text_add(location=B(p),rotation=(math.pi/2,0,0));o=bpy.context.object;o.data.body=label;o.data.align_x='CENTER';o.data.size=size;o.data.extrude=0;o.data.resolution_u=2;o.data.materials.append(cream);bpy.ops.object.convert(target='MESH');objects.append(bpy.context.object)
def gable(x,z,w,d,h):
 v=[(x-w/2,h,z-d/2),(x+w/2,h,z-d/2),(x,h+2.5,z-d/2),(x-w/2,h,z+d/2),(x+w/2,h,z+d/2),(x,h+2.5,z+d/2)]
 mesh=bpy.data.meshes.new('Pitched roof');mesh.from_pydata([B(p) for p in v],[],[(0,2,1),(3,4,5),(0,3,5,2),(2,5,4,1)]);mesh.update();o=bpy.data.objects.new('Slate gable',mesh);bpy.context.collection.objects.link(o);o.data.materials.append(roof);objects.append(o)
def window(x,y,z):
 box('Window surround',[x,y,z],[1.55,1.8,.16],cream,False);box('Warm glazing',[x,y,z-.10],[1.3,1.53,.06],glass,False)
 box('Window mullion',[x,y,z-.15],[.065,1.55,.06],wood,False);box('Window crossbar',[x,y,z-.15],[1.3,.065,.06],wood,False)
# Fixed site plan, in local metres. No runtime habitat generation.
water=mat('Still peat water',(.075,.19,.17));mud=mat('Peaty banks',(.23,.25,.12));reed=mat('Sedge blades',(.32,.40,.14));seed=mat('Cattail heads',(.19,.105,.045))
box('Contained marsh bed',[0,-.6,0],[144,1.2,116],mud)
# Authored channels and islands leave clear water between reed beds.
def patch(name,x,z,w,d,y,m):
 outline=[(-.48,-.18),(-.38,-.39),(-.13,-.49),(.18,-.45),(.43,-.28),(.50,.04),(.36,.34),(.10,.49),(-.24,.43),(-.47,.22)]
 mesh=bpy.data.meshes.new(name);mesh.from_pydata([B((x,y,z))]+[B((x+px*w,y,z+pz*d)) for px,pz in outline],[],[(0,(i+1)%len(outline)+1,i+1) for i in range(len(outline))]);mesh.update()
 o=bpy.data.objects.new(name,mesh);bpy.context.collection.objects.link(o);o.data.materials.append(m);objects.append(o)
patch('Irregular shallow marsh pool',0,0,138,108,.08,water)
for x,z,w,d in [(-51,35,22,13),(-13,23,18,29),(43,-13,20,16),(11,43,20,12),(-45,-26,15,13)]:
 patch('Sedge island',x,z,w,d,.24,grass)
 # Repeated modeled stalks are baked offline into this one fixed POI asset.
 for i in range(22):
  px=x+random.uniform(-w*.30,w*.30);pz=z+random.uniform(-d*.30,d*.30);h=random.uniform(1.1,2.1)
  box('Reed stem',[px,h/2+.24,pz],[.065,h,.065],reed,False)
  box('Cattail seed head',[px,h+.12,pz],[.14,.42,.14],seed,False)
  for side in [-1,1]:
   o=box('Sedge leaf',[px+side*.15,h*.36,pz],[.09,h*.65,.06],reed,False);o.rotation_euler[1]=side*.24
# Connected trail network: perimeter, cross-marsh route, branches and bird hides.
# Planks are surface quads over a single collision slab, avoiding hidden box faces.
walks=[]
def walk(x,z,w,d):
 walks.append((x,z,w,d));box('Continuous boardwalk support',[x,1.05,z],[w,.3,d],wood)
 along=w>d;length=w if along else d
 for i in range(int(length/.45)):
  t=-length/2+(i+.5)*.45;px=x+t if along else x;pz=z if along else z+t
  ww=.42 if along else w;dd=d if along else .42
  mesh=bpy.data.meshes.new('Deck plank');mesh.from_pydata([B([px+dx*ww/2,1.25,pz+dz*dd/2]) for dx,dz in [(-1,-1),(1,-1),(1,1),(-1,1)]],[],[(0,1,2,3)]);mesh.materials.append(stone)
  o=bpy.data.objects.new('Deck plank',mesh);bpy.context.collection.objects.link(o);objects.append(o)
walk(0,-36,90,4);walk(-45,0,4,72);walk(45,0,4,72);walk(0,36,90,4)
walk(0,-46,4,20)
walk(0,0,90,4);walk(0,18,4,36)
walk(-55,0,20,4);walk(55,0,20,4)
walk(-64,23,4,46);walk(64,-23,4,46)
walk(-54,46,24,4);walk(54,-46,24,4)
for x,z in [(-64,46),(64,-46),(-45,42),(45,42)]:
 walk(x,z,12,10)
 box('Bird hide bench',[x,1.65,z+2],[5,.25,.8],wood)
 for side in [-1,1]:box('Hide roof post',[x+side*5,2.75,z+4],[.2,3,.2],wood)
 box('Bird hide canopy',[x,4.3,z+2],[12,.25,6],roof,False)
# Subtract every intersecting walkway from rails so all T and cross junctions
# remain physically open; posts share those gaps.
for x,z,w,d in walks:
 along=w>d;length=w if along else d
 for side in [-1,1]:
  fixed=(z+side*(d/2-.08)) if along else (x+side*(w/2-.08))
  intervals=[(-length/2+.3,length/2-.3)]
  for xx,zz,ww,dd in walks:
   if (xx,zz,ww,dd)==(x,z,w,d):continue
   if along and abs(fixed-zz)>dd/2+.15:continue
   if not along and abs(fixed-xx)>ww/2+.15:continue
   low=(xx-ww/2-x-.25) if along else (zz-dd/2-z-.25)
   high=(xx+ww/2-x+.25) if along else (zz+dd/2-z+.25)
   pieces=[]
   for lo,hi in intervals:
    if low>=hi or high<=lo:pieces.append((lo,hi));continue
    if low>lo:pieces.append((lo,low))
    if high<hi:pieces.append((high,hi))
   intervals=pieces
  for lo,hi in intervals:
   if hi-lo<.3:continue
   for y in [1.65,2.25]:box('Boardwalk edge rail',[x+(lo+hi)/2 if along else fixed,y,fixed if along else z+(lo+hi)/2],[hi-lo if along else .1,.1,.1 if along else hi-lo],wood)
   for i in range(int((hi-lo)/3)+1):
    t=lo+(hi-lo)*i/max(1,int((hi-lo)/3))
    box('Timber rail post',[x+t if along else fixed,1.8,fixed if along else z+t],[.12,1.2,.12],wood,False)
# Walk-in nature pavilion at the trailhead, open central south/north doorways.
box('Nature center floor',[0,1.05,-64],[24,.3,14],wood)
for x in [-12,12]:box('Cedar side wall',[x,3,-64],[.22,3.6,14],wood)
for z in [-71,-57]:
 for x in [-7.5,7.5]:box('Pavilion wall',[x,3,z],[9,3.6,.22],green)
 box('Door lintel',[0,4.35,z],[6,.9,.22],wood)
gable(0,-64,26,16,4.8)
for x in [-8,8]:
 box('Interpretation table',[x,2,-64],[3,.2,1.2],wood)
 box('Habitat exhibit',[x,2.15,-64],[2.7,.12,1],grass,False)
text('MARSH NATURE CENTER',[0,4,-71.2],.65)
for label,x in [('REEDS & SEDGES',-7.5),('WETLAND WATER',7.5)]:text(label,[x,3,-71.2],.32)
box('Trailhead landing',[0,1.05,-75],[8,.3,8],wood)
text('MARSH TRAILS & BIRD HIDES',[0,2.8,-57.2],.4)
# Evaluated triangles carry deterministic subtle surface variation in the native renderer.
vertices=[]
for o in objects:
 o.data.calc_loop_triangles();c=o.data.materials[0].diffuse_color[:3]
 for t in o.data.loop_triangles:
  shade=random.uniform(.94,1.04)
  for i in t.vertices:
   p=o.matrix_world@o.data.vertices[i].co;vertices.append([round(p.x,5),round(p.z,5),round(-p.y,5)]+[round(v*shade,5) for v in c]+[0])
OUT.mkdir(parents=True,exist_ok=True);ART.mkdir(parents=True,exist_ok=True)
(OUT/'marsh.json').write_text(json.dumps({'schema_version':1,'vertices':vertices,'solids':solids,'source':'Art/Town/MarshNatureCenter.blend'},separators=(',',':')))
bpy.ops.export_scene.gltf(filepath=str(ART/'MarshNatureCenter.glb'),export_format='GLB')
bpy.ops.object.light_add(type='SUN',location=(0,0,60));bpy.context.object.rotation_euler=(.4,-.5,-.3);bpy.context.object.data.energy=2.5
bpy.ops.object.camera_add(location=B([140,125,-160]));cam=bpy.context.object;cam.rotation_euler=(Vector(B([0,0,0]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=205
s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=16;s.render.resolution_x=1200;s.render.resolution_y=1000;s.render.resolution_percentage=100
s.world.use_nodes=True;s.world.node_tree.nodes['Background'].inputs[0].default_value=(.55,.65,.8,1);s.world.node_tree.nodes['Background'].inputs[1].default_value=.5
s.render.filepath=str(ART/'marsh_overview.png');bpy.ops.wm.save_as_mainfile(filepath=str(ART/'MarshNatureCenter.blend'));bpy.ops.render.render(write_still=True)
print('MARSH',len(vertices)//3,'triangles',len(solids),'solids')
