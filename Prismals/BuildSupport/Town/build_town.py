"""Editable suburban street and pub. Blender metres -> engine X,Y-up,Z.
Runtime uses authored face colours; packed procedural textures remain in the master/GLB.
"""
import bpy, math, json, random, sys
sys.path.insert(0,str(__import__("pathlib").Path(__file__).resolve().parent))
from surface_textures import textured,colour
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]; ART=ROOT/'Art/Town'; OUT=ROOT/'Assets/Procedures/Assets/Town'
random.seed(41)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
objects=[];solids=[]
def B(p): return (p[0],-p[2],p[1])
def mat(name,c):
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True
 bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*c,1);bs.inputs['Roughness'].default_value=.82
 noise=m.node_tree.nodes.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=18
 bump=m.node_tree.nodes.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.18;bump.inputs['Distance'].default_value=.035
 m.node_tree.links.new(noise.outputs['Fac'],bump.inputs['Height']);m.node_tree.links.new(bump.outputs['Normal'],bs.inputs['Normal'])
 return textured(m)
stone=mat('Warm limestone',(.62,.58,.47));road=mat('Charcoal asphalt',(.105,.12,.13));grass=mat('Garden grass',(.23,.33,.13));wood=mat('Weathered oak',(.26,.13,.065));roof=mat('Slate tiles',(.16,.21,.24));glass=mat('Amber window glass',(.74,.54,.25));cream=mat('Ivory painted trim',(.86,.81,.65));green=mat('Pub bottle green',(.045,.15,.10));brick=mat('Terracotta brick',(.48,.23,.15));hedge=mat('Clipped hedges',(.11,.23,.09))
paints=[mat('House plaster '+str(i),c) for i,c in enumerate([(.72,.63,.47),(.59,.68,.61),(.66,.47,.36),(.77,.75,.61)])]
def box(name,p,s,m,solid=True):
 bpy.ops.mesh.primitive_cube_add(size=1,location=B(p));o=bpy.context.object;o.name=name;o.scale=(s[0],s[2],s[1]);bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(m);objects.append(o)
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
# Main street, footpaths, and separated garden plots.
box('Neighborhood foundation',[0,-1,0],[100,2,94],stone)
box('Residential road',[0,.025,0],[8,.05,90],road,False)
for x in [-5.3,5.3]:box('Continuous sidewalk',[x,.08,0],[2.6,.16,90],stone)
for z in range(-40,43,8):box('Road centre dash',[0,.06,z],[.12,.025,3],cream,False)
for row,z in enumerate([-28,-3,22]):
 for side in [-1,1]:
  x=side*23;w=12+(row%2)*2;d=12
  box('Front garden',[x,.03,z-9],[24,.06,5.5],grass,False)
  box('House masonry',[x,2.8,z],[w,5.6,d],paints[(row+(side==1))%4]);gable(x,z,w+1,d+1,5.6)
  box('Brick chimney',[x+3,7,z+2],[1,3,1.2],brick)
  for dx in [-3.5,3.5]:
   for y in [1.65,4.25]:window(x+dx,y,z-d/2-.09)
  box('Front door',[x,1.25,z-d/2-.15],[1.25,2.5,.15],green,False)
  box('Doorstep',[x,.1,z-d/2-1],[2,.2,1.5],stone)
  box('Garden walk',[x,.07,z-9],[1.8,.14,6],stone)
  for dx in [-10,10]:box('Garden hedge',[x+dx,.65,z-8],[.7,1.3,9],hedge)
  box('Mailbox',[x-2,1.15,z-12],[.5,.45,.4],green);box('Mailbox post',[x-2,.5,z-12],[.10,1,.10],wood)
# Open-front pub at the street end: collision walls leave a real doorway.
x=26;z=-35
# Pub sits west of the houses, as the street's corner landmark.
x=-32;z=37
box('Pub floor',[x,.10,z],[23,.2,14],wood)
for dx in [-11.5,11.5]:box('Pub side wall',[x+dx,2.8,z],[.4,5.6,14],brick)
box('Pub back wall',[x,2.8,z+7],[23,5.6,.4],brick)
for dx in [-7,7]:box('Pub front wall',[x+dx,2.8,z-7],[9,5.6,.4],brick)
box('Door lintel',[x,4.5,z-7],[5,2.2,.4],brick)
gable(x,z,24,15,5.6)
for dx in [-8,-4,4,8]:window(x+dx,2,z-7.25)
box('Pub signboard',[x,4.65,z-7.35],[10,1,.2],green,False);text('THE COPPER WREN',[x,4.4,z-7.5],.61)
box('Oak bar counter',[x,1.1,z+3],[13,2.2,1.3],wood);box('Bar top',[x,2.25,z+3],[13.5,.16,1.7],stone)
for dx in [-5,-2.5,0,2.5,5]:
 box('Bottle shelf',[x+dx,3,z+6.6],[2.2,.12,.6],wood)
 for k in [-.6,0,.6]:box('Green bottle',[x+dx+k,3.3,z+6.5],[.16,.5,.16],green,False)
for dx in [-7,7]:
 for dz in [-3,2]:
  box('Table top',[x+dx,1.05,z+dz],[2.3,.16,1.6],wood);box('Table pedestal',[x+dx,.5,z+dz],[.3,1,.3],green)
  for q in [-1.3,1.3]:box('Bench seat',[x+dx+q,.55,z+dz],[.5,.18,1.8],wood)
box('Pub forecourt',[x,.06,z-11],[25,.12,7],stone)
box('Pub connecting path',[-16,.05,29],[27,.10,3],stone)
text('WREN LANE',[0,.3,-44],.65)
# Evaluated triangles carry deterministic subtle surface variation in the native renderer.
vertices=[]
for o in objects:
 o.data.calc_loop_triangles();c=o.data.materials[0].diffuse_color[:3]
 for t in o.data.loop_triangles:
  shade=random.uniform(.94,1.04)
  for i in t.vertices:
   p=o.matrix_world@o.data.vertices[i].co;vertices.append([round(p.x,5),round(p.z,5),round(-p.y,5)]+colour(o.data.materials[0],p)+[0])
OUT.mkdir(parents=True,exist_ok=True);ART.mkdir(parents=True,exist_ok=True)
(OUT/'town.json').write_text(json.dumps({'schema_version':1,'vertices':vertices,'solids':solids,'source':'Art/Town/WrenLane.blend'},separators=(',',':')))
bpy.ops.export_scene.gltf(filepath=str(ART/'WrenLane.glb'),export_format='GLB')
bpy.ops.object.light_add(type='SUN',location=(0,0,60));bpy.context.object.rotation_euler=(.4,-.5,-.3);bpy.context.object.data.energy=2.5
bpy.ops.object.camera_add(location=B([115,100,-135]));cam=bpy.context.object;cam.rotation_euler=(Vector(B([0,0,0]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=150
s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=16;s.render.resolution_x=1200;s.render.resolution_y=1000;s.render.resolution_percentage=100
s.world.use_nodes=True;s.world.node_tree.nodes['Background'].inputs[0].default_value=(.55,.65,.8,1);s.world.node_tree.nodes['Background'].inputs[1].default_value=.5
s.render.filepath=str(ART/'overview.png');bpy.ops.wm.save_as_mainfile(filepath=str(ART/'WrenLane.blend'));bpy.ops.render.render(write_still=True)
print('TOWN',len(vertices)//3,'triangles',len(solids),'solids')
