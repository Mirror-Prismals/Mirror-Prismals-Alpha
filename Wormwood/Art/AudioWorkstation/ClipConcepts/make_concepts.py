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
for kind,y in [('A • Acetate',2.15),('B • Inset enamel',.0),('C • Smoked crystal',-2.15)]:
 text(kind.upper(),-4.4,y+.80,.23)
 clip(kind,-4.4,y,5.5);clip(kind,1.5,y,2.9)
text('CLIP STUDIES',-4.4,4.0,.38)
text('WORMWOOD  /  01     Same footprint. Three material directions.',-4.4,3.57,.15)
text('THIN TAPE  /  INSET PANEL  /  FACETED GLASS',-4.4,-3.18,.16)
text('Illustrative waveforms are separate geometry. Front view at long + short durations.',-4.4,-3.48,.14)
box('Backdrop',0,.25,-.15,200,200,.1,bg)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=24
scene.world.color=(.2,.2,.2)
for loc,power,size in [((-3,1,7),1300,7),((5,3,5),850,5)]:
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size
bpy.ops.object.camera_add(location=(0,.25,15));cam=bpy.context.object;cam.data.type='ORTHO';cam.data.ortho_scale=10.3;scene.camera=cam
scene.render.resolution_x=1600;scene.render.resolution_y=1300;scene.render.resolution_percentage=100
scene.view_settings.view_transform='AgX'
# Select the asset set for easy inspection on opening.
bpy.ops.object.select_all(action='DESELECT')
for col in assets:
 for o in col.objects:o.select_set(True)
for screen in bpy.data.screens:
 for area in screen.areas:
  if area.type=='VIEW_3D':
   area.spaces.active.region_3d.view_perspective='CAMERA'
scene.render.filepath=str(R/'comparison.png')
bpy.ops.wm.save_as_mainfile(filepath=str(R/'ClipConcepts.blend'))
bpy.ops.render.render(write_still=True)
# Individual collections exported without studio or headings.
for i,col in enumerate(assets):
 bpy.ops.object.select_all(action='DESELECT')
 for o in col.objects:o.select_set(True)
 bpy.ops.export_scene.gltf(filepath=str(R/(f'{"ABC"[i//2]}_{"long" if i%2==0 else "short"}.glb')),use_selection=True,export_apply=True)
# Raking view exposes shallow thickness, without labels.
for o in scene.objects:
 if o.type=='FONT':o.hide_render=True
cam.location=(8,-10,15);target=Vector((0,.1,0));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.ortho_scale=11.2
scene.render.filepath=str(R/'angled.png');bpy.ops.render.render(write_still=True)
print('CLIP_CONCEPTS_COMPLETE')
