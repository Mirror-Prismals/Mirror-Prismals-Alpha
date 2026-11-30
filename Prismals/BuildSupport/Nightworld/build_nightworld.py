"""Reproducible Blender master, GLB and paired render/collision triangles.
Run Blender --background --python this_file -- --datum METRES.
Runtime has no Blender dependency. Engine coordinates are X/Y-up/Z.
"""
import bpy, math, json, sys, argparse
from pathlib import Path
from mathutils import Vector
p=argparse.ArgumentParser();p.add_argument('--datum',type=float,required=True)
a=p.parse_args(sys.argv[sys.argv.index('--')+1:])
ROOT=Path(__file__).resolve().parents[2];ART=ROOT/'Art/Nightworld';OUT=ROOT/'Assets/Procedures/Assets/Nightworld'
ART.mkdir(parents=True,exist_ok=True);OUT.mkdir(parents=True,exist_ok=True)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
def material(name,c,metal=0,rough=.4):
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True;b=m.node_tree.nodes.get('Principled BSDF');b.inputs['Base Color'].default_value=(*c,1);b.inputs['Metallic'].default_value=metal;b.inputs['Roughness'].default_value=rough;return m
lime=material('Anodized lime metal',(.24,.82,.026),.78,.28)
magenta=material('Anodized magenta metal',(.67,.012,.25),.78,.28)
steel=material('Brushed landing steel',(.28,.34,.38),.85,.32)
stone=material('Secret passage blue limestone',(.09,.15,.19),0,.9)
light=material('Portal electroluminescent ivory',(.8,.95,.66),.3,.2)
b=light.node_tree.nodes.get('Principled BSDF');b.inputs['Emission Color'].default_value=(.3,.9,.13,1);b.inputs['Emission Strength'].default_value=2
sand=material('Quartz sand with iron oxide grains',(.72,.53,.3),0,.88)
n=sand.node_tree.nodes;l=sand.node_tree.links;bs=n.get('Principled BSDF');tex=n.new('ShaderNodeTexNoise');tex.inputs['Scale'].default_value=240;tex.inputs['Detail'].default_value=3
r=n.new('ShaderNodeValToRGB');r.color_ramp.elements[0].color=(.31,.18,.07,1);r.color_ramp.elements[1].color=(.86,.71,.43,1);l.new(tex.outputs['Fac'],r.inputs[0]);l.new(r.outputs[0],bs.inputs['Base Color'])
bump=n.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.3;bump.inputs['Distance'].default_value=.012;l.new(tex.outputs['Fac'],bump.inputs['Height']);l.new(bump.outputs[0],bs.inputs['Normal'])
# This procedural sand material remains in the master; bake its color to a
# portable 2048px tile, with runtime tint detail supplied by the world field.
objects=[];group='night';boxes=[];tunnels=[]
def B(p):return(p[0],-p[2],p[1])
def mark(o,m,collision=True):
 o.data.materials.append(m);o['collision']=collision;o['realm']=group;objects.append(o);return o
def mesh(name,vs,fs,m,collision=True):
 d=bpy.data.meshes.new(name);d.from_pydata([B(v) for v in vs],[],fs);d.update();o=bpy.data.objects.new(name,d);bpy.context.collection.objects.link(o);return mark(o,m,collision)
def box(name,c,s,m,collision=True):
 bpy.ops.mesh.primitive_cube_add(size=1,location=B(c));o=bpy.context.object;o.name=name;o.scale=(s[0],s[2],s[1]);bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
 if collision:boxes.append({'name':name,'realm':group,'min':[c[i]-s[i]/2 for i in range(3)],'max':[c[i]+s[i]/2 for i in range(3)]})
 return mark(o,m,collision)
def portal(y):
 # A low horizontal iris: stepping onto its center crosses a floor boundary.
 seg=64;vs=[];fs=[]
 for j in range(seg):
  t=j*math.tau/seg
  for radius,yy in [(2.8,y-.22),(2.8,y+.18),(2.3,y+.18),(2.3,y-.22)]:vs.append([radius*math.cos(t),yy,radius*math.sin(t)])
 for j in range(seg):
  for k in range(4):fs.append((j*4+k,((j+1)%seg)*4+k,((j+1)%seg)*4+(k+1)%4,j*4+(k+1)%4))
 mesh('Portal iris forged ring',vs,fs,steel,False)
 for j in range(16):
  t=j*math.tau/16;box('Portal alternating jewel',[2.54*math.cos(t),y+.23,2.54*math.sin(t)],[.18,.08,.18],lime if j%2 else magenta,False)
 # Nested inset metal spirals leave a walkable trigger at the center.
 for arm,m in [(0,lime),(math.pi,magenta)]:
  vs=[];fs=[]
  for j in range(129):
   t=j/128;ang=arm+math.tau*2.5*t;radius=2.25*(1-t)
   for side in [-1,1]:vs.append([(radius+side*.055)*math.cos(ang),y+.025,(radius+side*.055)*math.sin(ang)])
  for j in range(128):fs.append((2*j,2*j+1,2*j+3,2*j+2))
  mesh('Portal inlaid spiral',vs,fs,m,False)
 mesh('Portal luminous event horizon',[[-2.25,y,-2.25],[2.25,y,-2.25],[2.25,y,2.25],[-2.25,y,2.25]],[(0,1,2,3)],light,False)
portal(-95.5)
# Enclosing hollow tube with two long helical colored bands, open at the top.
# No walkable helix: all wall surfaces are vertical, climbing uses the blocks.
N=64;levels=160;vs=[];faces=[[],[]]
for k in range(levels+1):
 y=-96.25+k*(161.25/levels)
 for j in range(N):
  angle=(j-k*.8)*math.tau/N;vs.append([6*math.cos(angle),y,6*math.sin(angle)])
for k in range(levels):
 for j in range(N):
  faces[(j//(N//2))%2].append((k*N+j,k*N+(j+1)%N,(k+1)*N+(j+1)%N,(k+1)*N+j))
for fs,m in zip(faces,[lime,magenta]):mesh('Spiral tube '+m.name,vs,fs,m)
# 0.72 m rise, 1.5 m center spacing at radius 4.1: bounded by the existing
# 8 m/s jump impulse and 21 m/s² gravity. Gaps never become stair risers.
for i in range(222):
 angle=i*.37;y=-94+i*.72
 box('Suspended parkour block %03d'%i,[4.1*math.cos(angle),y,4.1*math.sin(angle)],[1.05,.32,1.05],steel)
box('Landing pool bed',[0,-95.8,0],[11.8,.4,11.8],stone)
# The first jump is accessible from this rim around the landing water.
for x in [-5.3,5.3]:box('Pool coping',[x,-94.8,0],[1.2,.3,11.8],steel)
for z in [-5.3,5.3]:box('Pool coping',[0,-94.8,z],[9.4,.3,1.2],steel)
# Export overworld secret passage relative to portal center (X/Z). Entrance
# joins the existing dry east promenade at park [44,-86,-75].
group='overworld';top=a.datum-86.;bottom=-94.45;run=33.
steps=math.ceil((top-bottom)/.17)
for i in range(steps):
 t=(i+1)/steps;y=top+(bottom-top)*t;z=33.-run*t
 box('Secret tunnel stair %03d'%i,[0,y-.09,z],[3.4,.18,run/steps+.025],stone)
# Cave SDF excavates the same tunnel; visual shell has no cap across entry.
tunnels=[{'start':[0,top+1.5,33.],'end':[0,bottom+1.5,0.],'radius':2.6}]
# Ring at bottom is the same authored portal as Nightworld's floor.
portal(-94.6)
# Bake the granular sand color on a dedicated swatch; excluded from runtime.
bpy.ops.mesh.primitive_plane_add(size=2,location=(22,0,0));swatch=bpy.context.object;swatch.name='Sand material bake swatch';swatch.data.materials.append(sand)
image=bpy.data.images.new('Nightworld sand albedo 2K',width=2048,height=2048);target=n.new('ShaderNodeTexImage');target.image=image;n.active=target
bpy.context.view_layer.objects.active=swatch;bpy.ops.object.select_all(action='DESELECT');swatch.select_set(True)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=16;scene.render.bake.use_pass_direct=False;scene.render.bake.use_pass_indirect=False;scene.render.bake.use_pass_color=True
bpy.ops.object.bake(type='DIFFUSE');image.filepath_raw=str(ART/'sand_albedo.png');image.file_format='PNG';image.save();image.pack();swatch.hide_render=True
# Exact evaluated triangles, both mesh and collision; no terrain voxel port.
data={'schema_version':1,'datum':a.datum,'overworld':[],'night':[],'collision_overworld':[],'collision_night':[],'portal':[],'boxes':boxes,'tunnels':tunnels}
for o in objects:
 o.data.calc_loop_triangles();c=list(o.data.materials[0].diffuse_color[:3]);realm=o['realm'];mw=o.matrix_world
 for t in o.data.loop_triangles:
  tri=[]
  for vi in t.vertices:
   v=mw@o.data.vertices[vi].co;p=[round(v.x,5),round(v.z,5),round(-v.y,5)];data[realm].append(p+c+[0]);tri.append(p)
   if realm=='night' and o.name.startswith('Portal'):data['portal'].append([p[0],round(p[1]+.9,5),p[2]]+c+[0])
  if o['collision']:data['collision_'+realm].append(tri)
(OUT/'site.json').write_text(json.dumps(data,separators=(',',':')))
# Save masters and interchange before preview lights/camera.
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Nightworld.blend'))
bpy.ops.object.select_all(action='DESELECT')
for o in objects:
 if o['realm']=='night':o.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(ART/'Nightworld.glb'),export_format='GLB',use_selection=True)
for o in objects:
 if o['realm']=='overworld':o.hide_render=True
# Cutaway inspection: hide half the wall, keeping original master intact.
for o in objects:
 if o.name.startswith('Spiral tube'):
  o.hide_render=True
  d=o.data.copy();cut=bpy.data.objects.new('Preview cutaway '+o.name,d);bpy.context.collection.objects.link(cut)
  import bmesh
  bm=bmesh.new();bm.from_mesh(d);bmesh.ops.delete(bm,geom=[f for f in bm.faces if f.calc_center_median().y<0],context='FACES');bm.to_mesh(d);bm.free()
preview=material('Preview water only',(.015,.26,.33),0,.12)
preview.node_tree.nodes.get('Principled BSDF').inputs['Transmission Weight'].default_value=.85
preview.node_tree.nodes.get('Principled BSDF').inputs['IOR'].default_value=1.333
box('Preview water surface',[0,-94.6,0],[9.4,.015,9.4],preview,False)
bpy.ops.object.light_add(type='AREA',location=(0,-12,-40));bpy.context.object.data.energy=2200;bpy.context.object.data.shape='DISK';bpy.context.object.data.size=15
bpy.ops.object.light_add(type='SUN');bpy.context.object.rotation_euler=(.4,-.5,-.2);bpy.context.object.data.energy=2
bpy.ops.object.camera_add(location=B([25,-63,30]));cam=bpy.context.object;cam.rotation_euler=(Vector(B([0,-78,0]))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.lens=30;scene.camera=cam
scene.world.use_nodes=True;scene.world.node_tree.nodes['Background'].inputs[0].default_value=(.06,.08,.13,1)
scene.render.resolution_x=1000;scene.render.resolution_y=1000;scene.render.resolution_percentage=100;scene.cycles.samples=24;scene.render.filepath=str(ART/'landing_preview.png');bpy.ops.render.render(write_still=True)
print('NIGHTWORLD_ASSET',len(data['night'])//3,len(data['overworld'])//3)
