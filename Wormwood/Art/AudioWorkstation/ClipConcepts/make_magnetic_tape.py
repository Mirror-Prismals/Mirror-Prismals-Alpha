import bpy, math, json
from pathlib import Path
from mathutils import Vector
R=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
def mat(n,c,metal=0,rough=.4):
 m=bpy.data.materials.new(n); m.diffuse_color=(*c,1); m.use_nodes=True
 p=m.node_tree.nodes.get('Principled BSDF'); p.inputs['Base Color'].default_value=(*c,1); p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough
 return m
peach=mat('Warm acetate',(.57,.29,.16)); rail=mat('Oxide border',(.24,.10,.055)); cream=mat('Ivory ink',(.94,.79,.56)); dark=mat('Deep aubergine',(.045,.018,.033)); pink=mat('Enamel dusty rose',(.43,.17,.21),.12,.32); gold=mat('Champagne bevel',(.54,.32,.14),.65,.28); glass=mat('Smoky plum crystal',(.19,.065,.18),.3,.22); lavender=mat('Lavender ink',(.65,.43,.74)); bg=mat('Charcoal presentation',(.013,.017,.024)); white=mat('Typesetting',(.75,.78,.82))
assets=[]; current=None
def box(n,x,y,z,w,h,d,m,b=.0):
 bpy.ops.mesh.primitive_cube_add(size=1,location=(x,y,z)); o=bpy.context.object;o.name=n;o.dimensions=(w,h,d);bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(m)
 if b:
  mod=o.modifiers.new('Small manufactured edge','BEVEL');mod.width=b;mod.segments=3
  o.modifiers.new('Weighted normals','WEIGHTED_NORMAL')
 if current:
  for c in list(o.users_collection):c.objects.unlink(o)
  current.objects.link(o)
 return o
def text(s,x,y,size,material=white):
 bpy.ops.object.text_add(location=(x,y,.09));o=bpy.context.object;o.name=s;o.data.body=s;o.data.size=size;o.data.extrude=0;o.data.materials.append(material)
 return o
def wave(x,y,w,z,m):
 # Decorative sample content, independently removable.
 for i in range(100):
  t=i/99;a=(.08+.30*abs(math.sin(t*19)*math.sin(t*7+1)))*(.3+.7*math.sin(math.pi*t)**.5)
  box('Preview waveform',x+.22+t*(w-.44),y,z,.022,a*1.6,.009,m,.003)
def clip(kind,x,y,w):
 global current
 current=bpy.data.collections.new(f'{kind}_{w:.1f}');bpy.context.scene.collection.children.link(current); assets.append(current)
 if kind=='A • Acetate':
  box('Thin acetate body',x+w/2,y,.025,w,.93,.035,peach,.012)
  for sy in [-1,1]:
   box('Narrow oxide rail',x+w/2,y+sy*.416,.049,w-.03,.085,.01,rail,.008)
   for i in range(int((w-.2)/.24)):
    box('Subtle perforation inset',x+.14+i*.24,y+sy*.416,.057,.10,.036,.006,dark,.014)
  wave(x,y,w,.052,cream)
 elif kind=='B • Inset enamel':
  box('Fine metal rim',x+w/2,y,.033,w,.93,.065,gold,.045)
  box('Recessed enamel face',x+w/2,y,.069,w-.065,.865,.026,pink,.028)
  box('Quiet header strip',x+w/2,y+.34,.086,w-.09,.145,.009,dark,.012)
  box('Left trim grip',x+.065,y-.06,.09,.028,.48,.01,cream,.007)
  box('Right trim grip',x+w-.065,y-.06,.09,.028,.48,.01,cream,.007)
  wave(x,y-.06,w,.086,cream)
 else:
  box('Faceted plum slab',x+w/2,y,.052,w,.93,.103,glass,.065)
  box('Dark content bed',x+w/2,y,.108,w-.12,.72,.013,dark,.025)
  box('Upper lavender edge',x+w/2,y+.397,.105,w-.15,.018,.013,lavender,.006)
  box('Left end marker',x+.045,y,.115,.025,.55,.018,lavender,.007)
  wave(x,y,w,.12,lavender)
 current=None

# Revision: actual oxide-coated recording tape, not perforated film or a panel.
oxide=mat('Dark brown magnetic oxide',(.055,.024,.013),0,.77)
edge=mat('Cut polyester edge',(.023,.012,.009),0,.68)
ink=mat('Muted waveform overlay',(.23,.15,.085),0,.9)
# Fine longitudinal surface variation, kept below visible grain scale.
p=oxide.node_tree.nodes.get('Principled BSDF'); n=oxide.node_tree.nodes; links=oxide.node_tree.links
tex=n.new('ShaderNodeTexNoise'); tex.inputs['Scale'].default_value=165;tex.inputs['Detail'].default_value=2
coord=n.new('ShaderNodeTexCoord');scale=n.new('ShaderNodeVectorMath');scale.operation='MULTIPLY';scale.inputs[1].default_value=(1,32,4)
links.new(coord.outputs['Generated'],scale.inputs[0]);links.new(scale.outputs[0],tex.inputs['Vector'])
bump=n.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.11;bump.inputs['Distance'].default_value=.0005
links.new(tex.outputs['Fac'],bump.inputs['Height']);links.new(bump.outputs['Normal'],p.inputs['Normal'])
assets=[]
def tape(name,x,y,w,content=False,lift=False):
 global current
 current=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(current);assets.append(current)
 # Continuous surface with a tiny uneven lift, like supple tape resting on a desk.
 verts=[];faces=[];steps=100;h=.88
 for i in range(steps+1):
  u=i/steps;z=.016+( .042*(u**8) if lift else 0)+.002*math.sin(u*math.pi*2)
  for zz in [z-.006,z]:
   for yy in [-h/2,h/2]:verts.append((x+w*u,y+yy,zz))
 for i in range(steps):
  a=4*i;b=a+4
  faces.extend([(a,a+1,b+1,b),(a+2,b+2,b+3,a+3),(a,b,b+2,a+2),(a+1,a+3,b+3,b+1)])
 faces.extend([(0,2,3,1),(4*steps,4*steps+1,4*steps+3,4*steps+2)])
 mesh=bpy.data.meshes.new(name);mesh.from_pydata(verts,[],faces);mesh.update();o=bpy.data.objects.new(name,mesh);current.objects.link(o);o.data.materials.append(oxide);o.data.materials.append(edge)
 for f in mesh.polygons:f.material_index=0 if f.index%4==1 else 1
 if content:wave(x,y,w,.025,ink)
 current=None
text('MAGNETIC TAPE',-4.4,3.05,.34)
text('02  /  Dark oxide. Thin polyester. No perforations or raised frame.',-4.4,2.65,.145)
text('BARE MATERIAL',-4.4,1.94,.18)
tape('Bare_Long',-4.4,1.22,5.5,lift=True);tape('Bare_Short',1.5,1.22,2.9,lift=True)
text('WITH SUBDUED WAVEFORM OVERLAY',-4.4,.24,.18)
tape('Waveform_Long',-4.4,-.48,5.5,True);tape('Waveform_Short',1.5,-.48,2.9,True)
text('Straight-on material study / waveform is removable display content',-4.4,-1.53,.14)
# Dark neutral surroundings retain a readable silhouette without bleaching the oxide.
bg.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.028,.033,.04,1)
box('Backdrop',0,.5,-.08,200,200,.05,bg)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=32;scene.world.color=(.12,.12,.12)
for loc,power,size in [((-4,5,8),750,8),((4,-2,6),200,6)]:
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size
bpy.ops.object.camera_add(location=(0,.65,15));cam=bpy.context.object;cam.data.type='ORTHO';cam.data.ortho_scale=10.2;scene.camera=cam
scene.render.resolution_x=1600;scene.render.resolution_y=900;scene.render.resolution_percentage=100;scene.view_settings.view_transform='AgX'
for screen in bpy.data.screens:
 for area in screen.areas:
  if area.type=='VIEW_3D':area.spaces.active.region_3d.view_perspective='CAMERA'
scene.render.filepath=str(R/'magnetic-tape.png')
bpy.ops.wm.save_as_mainfile(filepath=str(R/'MagneticTape.blend'));bpy.ops.render.render(write_still=True)
print('MAGNETIC_TAPE_COMPLETE')
