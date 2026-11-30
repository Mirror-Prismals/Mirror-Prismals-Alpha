import bpy, math, random
from pathlib import Path
from mathutils import Vector
OUT=Path(__file__).resolve().parent
random.seed(731)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
S=bpy.context.scene;S.render.engine='CYCLES';S.cycles.samples=40;S.cycles.use_denoising=True
S.render.resolution_x=1440;S.render.resolution_y=900;S.render.resolution_percentage=100
S.world.color=(.19,.19,.19);S.view_settings.view_transform='AgX'
S.render.image_settings.file_format='PNG'
active=None

def move(o):
 if active:
  for c in list(o.users_collection):c.objects.unlink(o)
  active.objects.link(o)
 return o

def material(name,color,metal=0,rough=.3,emission=0):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True;p=m.node_tree.nodes.get('Principled BSDF')
 p.inputs['Base Color'].default_value=(*color,1);p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough
 if emission:p.inputs['Emission Color'].default_value=(*color,1);p.inputs['Emission Strength'].default_value=emission
 return m

def gradient(name,colors,metal=0,rough=.3,emission=0):
 m=material(name,colors[0],metal,rough,emission);n=m.node_tree.nodes;l=m.node_tree.links;p=n.get('Principled BSDF')
 geo=n.new('ShaderNodeNewGeometry');sep=n.new('ShaderNodeSeparateXYZ');l.new(geo.outputs['Position'],sep.inputs[0]);r=n.new('ShaderNodeMapRange');r.inputs['From Min'].default_value=-4.5;r.inputs['From Max'].default_value=4.5;l.new(sep.outputs['X'],r.inputs['Value'])
 ramp=n.new('ShaderNodeValToRGB');cr=ramp.color_ramp;cr.elements.remove(cr.elements[1]);cr.elements[0].color=(*colors[0],1)
 for i,c in enumerate(colors[1:],1):cr.elements.new(i/(len(colors)-1)).color=(*c,1)
 l.new(r.outputs[0],ramp.inputs[0]);l.new(ramp.outputs[0],p.inputs['Base Color'])
 if emission:l.new(ramp.outputs[0],p.inputs['Emission Color'])
 return m

def bump(m,scale=80,strength=.15,distance=.025):
 n=m.node_tree.nodes;l=m.node_tree.links;noise=n.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=scale;noise.inputs['Detail'].default_value=2
 b=n.new('ShaderNodeBump');b.inputs['Strength'].default_value=strength;b.inputs['Distance'].default_value=distance;l.new(noise.outputs['Fac'],b.inputs['Height']);l.new(b.outputs[0],n.get('Principled BSDF').inputs['Normal'])

def cube(name,loc,dim,mat,bevel=.05):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=move(bpy.context.object);o.name=name;o.dimensions=dim;bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(mat)
 if bevel:
  mod=o.modifiers.new('Soft physical edges','BEVEL');mod.width=bevel;mod.segments=5;o.modifiers.new('Weighted normals','WEIGHTED_NORMAL')
 return o

def mesh(name,verts,faces,mat,bevel=0):
 d=bpy.data.meshes.new(name);d.from_pydata(verts,[],faces);d.update();o=bpy.data.objects.new(name,d);(active or S.collection).objects.link(o);o.data.materials.append(mat)
 if bevel:mod=o.modifiers.new('Soft edge','BEVEL');mod.width=bevel;mod.segments=3;o.modifiers.new('Weighted normals','WEIGHTED_NORMAL')
 return o

def solid(name,xy,z0,z1,mat,bevel=0):
 n=len(xy);return mesh(name,[(x,y,z)for z in [z0,z1]for x,y in xy],[tuple(reversed(range(n))),tuple(range(n,2*n))]+[(i,(i+1)%n,(i+1)%n+n,i+n)for i in range(n)],mat,bevel)

def curve(name,pts,r,mat):
 d=bpy.data.curves.new(name,'CURVE');d.dimensions='3D';d.bevel_depth=r;d.bevel_resolution=3;p=d.splines.new('POLY');p.points.add(len(pts)-1)
 for a,v in zip(p.points,pts):a.co=(*v,1)
 o=bpy.data.objects.new(name,d);(active or S.collection).objects.link(o);o.data.materials.append(mat);return o

def sphere(name,loc,r,mat):
 bpy.ops.mesh.primitive_uv_sphere_add(segments=20,ring_count=10,radius=r,location=loc);o=move(bpy.context.object);o.name=name;o.data.materials.append(mat)
 for f in o.data.polygons:f.use_smooth=True
 return o
N=240;xs=[-4.45+8.9*i/N for i in range(N+1)]
def amplitude(x,ch):
 t=(x+4.45)/8.9
 envelope=.015
 for center,width,height in [(.10,.035,.10),(.25,.045,.23),(.39,.025,.34),(.51,.055,.29),(.65,.035,.40),(.78,.045,.23),(.91,.03,.08)]:envelope+=height*math.exp(-((t-center)/(width*(1.05 if ch else 1)))**2)
 return envelope*(.70+.30*math.sin(t*110+ch*.8)**2)*(1-.13*ch)

def outline(ch,cy,scale=1):return [(x,cy+amplitude(x,ch)*scale)for x in xs]+[(x,cy-amplitude(x,ch)*scale)for x in reversed(xs)]
collections=[]
def start(name):
 global active
 active=bpy.data.collections.new(name);S.collection.children.link(active);collections.append(active)

start('01 Liquid Ink')
porcelain=material('Blush porcelain',(.66,.47,.48),.05,.23);porcelain.node_tree.nodes.get('Principled BSDF').inputs['Coat Weight'].default_value=.32
bump(porcelain,120,.05,.018)
well=material('Glazed mulberry well',(.038,.012,.027),.2,.2)
oil=material('Ferrofluid black chrome',(.018,.023,.036),.96,.14);p=oil.node_tree.nodes.get('Principled BSDF');p.inputs['Coat Weight'].default_value=.5
if 'Thin Film Thickness' in p.inputs:p.inputs['Thin Film Thickness'].default_value=420
cube('Porcelain capsule',(0,0,.20),(10.15,2.55,.40),porcelain,.35)
cube('Glazed basin',(0,0,.39),(9.55,1.96,.13),well,.25)
for ch,cy in enumerate([.48,-.48]):
 solid('Mercury signal',outline(ch,cy),.43,.57,oil,.055)
 for i in [14,27,61,93,117,151,171,209,229]:
  x=xs[i];r=.025+random.random()*.023;y=cy+amplitude(x,ch)+.07+random.random()*.04
  sphere('Suspended ink bead',(x,y,.49),r,oil)
# A single colored datum, not a screen bezel.
signal=gradient('Heat anodized index',[(.8,.025,.06),(1,.3,.02),(.9,.8,.07),(.25,.6,.12)],.75,.19)
cube('Spectral datum',(0,-1.03,.43),(8.8,.023,.018),signal,.009)

start('02 Woven Signal')
cloth=material('Aubergine carbon cloth',(.032,.012,.028),.15,.67);bump(cloth,200,.38,.025)
# Two-dimensional cross-weave bump, directional at thread scale.
n=cloth.node_tree.nodes;l=cloth.node_tree.links;tex=n.new('ShaderNodeTexWave');tex.wave_type='BANDS';tex.bands_direction='X';tex.inputs['Scale'].default_value=150
b=n.new('ShaderNodeBump');b.inputs['Strength'].default_value=.25;b.inputs['Distance'].default_value=.012;l.new(tex.outputs['Color'],b.inputs['Height']);l.new(b.outputs['Normal'],n.get('Principled BSDF').inputs['Normal'])
def clothz(x,y):return .2+.035*math.sin(x*.85+y*2)+.10*(abs(x)/5)**7
verts=[]
for i in range(121):
 x=-5+10*i/120
 for j in range(11):y=-1.08+j*.216;verts.append((x,y,clothz(x,y)))
faces=[]
for i in range(120):
 for j in range(10):a=i*11+j;faces.append((a,a+11,a+12,a+1))
fabric=mesh('Flexible woven carrier',verts,faces,cloth);m=fabric.modifiers.new('Fabric thickness','SOLIDIFY');m.thickness=.035
thread=gradient('Copper gold and olive signal yarn',[(.72,.055,.035),(.95,.25,.03),(.9,.64,.055),(.42,.62,.12)],.53,.27,.12)
edge=material('Muted copper selvedge',(.4,.12,.055),.55,.32)
for ch,cy in enumerate([.48,-.48]):
 for strand in range(35):
  u=-1+2*strand/34
  pts=[]
  for i,x in enumerate(xs):
   y=cy+amplitude(x,ch)*u;z=clothz(x,y)+.024+.003*math.sin(i*2.4+strand)
   pts.append((x,y,z))
  curve('Woven signal thread',pts,.009,thread)
for sign in [-1,1]:
 curve('Selvedge',[(x,sign*1.04,clothz(x,sign*1.04)+.016)for x in xs],.019,edge)
 for i in range(41):
  x=-4.8+i*.24
  curve('Edge stitch',[(x,sign*1.10,clothz(x,sign*1.1)),(x+.07,sign*1.02,clothz(x,sign*1.02)+.023),(x+.10,sign*.96,clothz(x,sign*.96)+.018)],.011,edge)

start('03 Ember Cut')
stone=material('Satin volcanic stone',(.022,.025,.032),.28,.31);bump(stone,65,.3,.03)
xy=[(-5,-.94),(-4.72,-1.20),(4.60,-1.20),(5.06,-.84),(4.96,.95),(4.68,1.17),(-4.82,1.17),(-5.08,.80)]
slab=solid('Cut obsidian slab',xy,.04,.42,stone,.075)
# Apply edge bevel before the cutouts.
bpy.context.view_layer.objects.active=slab;slab.select_set(True);bpy.ops.object.modifier_apply(modifier=slab.modifiers[0].name)
ember=gradient('Hot copper to citron',[(.95,.022,.015),(1,.16,.015),(1,.57,.025),(.58,.85,.045)],.42,.23,.55)
for ch,cy in enumerate([.48,-.48]):
 cut=solid('True waveform aperture',outline(ch,cy),-.5,1,stone)
 # Normals must face outwards before a Boolean operation.
 bpy.ops.object.select_all(action='DESELECT');cut.select_set(True);bpy.context.view_layer.objects.active=cut;bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.mesh.normals_make_consistent(inside=False);bpy.ops.object.mode_set(mode='OBJECT')
 bpy.context.view_layer.objects.active=slab;mod=slab.modifiers.new('Recessed signal opening','BOOLEAN');mod.operation='DIFFERENCE';mod.object=cut;bpy.ops.object.modifier_apply(modifier=mod.name);bpy.data.objects.remove(cut,do_unlink=True)
 solid('Recessed radiant copper',outline(ch,cy,1.02),.07,.11,ember,.012)
# Chip at one end reveals its hot core.
cube('Copper seam',(-4.8,0,.2),(.02,1.55,.12),ember,.009)

start('04 Paper Current')
paper=material('Warm cotton paper',(.75,.65,.49),0,.8);bump(paper,170,.17,.025)
# Curled sheet ends, independent of the waveform.
verts=[]
for i in range(121):
 x=-5+10*i/120;z=.10+.32*(abs(x)/5)**12
 verts.extend([(x,-1.14,z),(x,1.14,z)])
base=mesh('Curled archival paper',verts,[(i*2,i*2+2,i*2+3,i*2+1)for i in range(120)],paper);mod=base.modifiers.new('Cotton paper stock','SOLIDIFY');mod.thickness=.032
for layer in range(9):
 colors=[(.43+.026*layer,.11+.030*layer,.055+.022*layer),(.66+.024*layer,.34+.026*layer,.10+.027*layer),(.38+.039*layer,.46+.025*layer,.15+.027*layer)]
 m=gradient('Dyed paper contour %02d'%layer,colors,0,.73)
 for ch,cy in enumerate([.49,-.49]):solid('Cut paper waveform contour',outline(ch,cy,1-layer*.082),.14+layer*.026,.162+layer*.026,m,.004)
# Sparse engraved registration dashes on the sheet edge.
registration=material('Warm graphite',(.13,.075,.044),0,.9)
for i in range(20):cube('Paper registration dash',(-4.6+i*.48,-.97,.147),(.09,.012,.005),registration,.002)

active=None
floor=material('Studio charcoal',(.046,.033,.048),0,.62)
cube('Studio floor',(0,0,-.11),(200,200,.15),floor,0)
def light(name,loc,power,size,color):
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.name=name;o.data.energy=power;o.data.shape='RECTANGLE';o.data.size=size;o.data.size_y=size*.38;o.data.color=color;o.rotation_euler=(Vector((0,0,.2))-o.location).to_track_quat('-Z','Y').to_euler()
light('Large warm key',(-3,-4,8),1700,8,(1,.86,.75));light('Cool rim',(3,5,6),2000,7,(.67,.80,1));light('Quiet frontal fill',(0,-1,9),650,6,(1,.98,.94))
bpy.ops.object.camera_add(location=(3.0,-8.8,12.8));cam=bpy.context.object;cam.rotation_euler=(Vector((0,0,.1))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=12.1;S.camera=cam
# Fix custom mesh winding and retain smooth broad faces.
for o in list(S.objects):
 if o.type=='MESH':
  bpy.ops.object.select_all(action='DESELECT');o.select_set(True);bpy.context.view_layer.objects.active=o;bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.mesh.normals_make_consistent(inside=False);bpy.ops.object.mode_set(mode='OBJECT')
for collection in collections:collection.hide_render=True
collections[0].hide_render=False
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'NewClipDirections.blend'))
for i,collection in enumerate(collections):
 for c in collections:c.hide_render=c!=collection
 S.render.filepath=str(OUT/('%02d-%s.png'%(i+1,collection.name[3:].lower().replace(' ','-'))))
 bpy.ops.render.render(write_still=True)
 print('FINISHED',collection.name,flush=True)
print('ALL_CONCEPTS_RENDERED',flush=True)
