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

# Keep Cardinal's visual grammar, vary only the material interpretation.
assets=[]
def film_material(name,color):
 m=mat(name,color,0,.24);p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Transmission Weight'].default_value=.76;p.inputs['IOR'].default_value=1.46;p.inputs['Coat Weight'].default_value=0
 p.inputs['Roughness'].default_value=.36
 n=m.node_tree.nodes;l=m.node_tree.links;transparent=n.new('ShaderNodeBsdfTransparent');transparent.inputs[0].default_value=(*color,1);mix=n.new('ShaderNodeMixShader');mix.inputs[0].default_value=.45;l.new(p.outputs[0],mix.inputs[1]);l.new(transparent.outputs[0],mix.inputs[2]);l.new(mix.outputs[0],n.get('Material Output').inputs['Surface'])
 return m
honey=film_material('Translucent honey acetate',(.68,.31,.09))
rose=film_material('Translucent rose acetate',(.54,.24,.18))
frame=mat('Amber perimeter and sprocket rails',(.31,.135,.055),0,.38)
softink=mat('Soft ivory overlay',(.62,.48,.31),0,.7)
substrate=mat('Underlay fine lines',(.28,.32,.36),0,.8)
def strip(name,x,y,w,face):
 global current
 current=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(current);assets.append(current)
 # Separate central transparent film and narrow, perforated perimeter.
 box('Light transmitting film',x+w/2,y,.047,w-.035,.71,.012,face,.004)
 for side in [-1,1]:
  # Rails are mesh solids with genuine through holes; one Boolean per rail.
  rail=box('Perforated frame',x+w/2,y+side*.43,.048,w,.15,.016,frame,.004)
  cutters=[]
  for i in range(int((w-.18)/.29)):
   hole=box('Cutter',x+.16+i*.29,y+side*.43,.048,.125,.075,.15,dark,.021)
   bpy.context.view_layer.objects.active=hole
   for mod in list(hole.modifiers):bpy.ops.object.modifier_apply(modifier=mod.name)
   cutters.append(hole)
  bpy.ops.object.select_all(action='DESELECT')
  for o in cutters:o.select_set(True)
  bpy.context.view_layer.objects.active=cutters[0];bpy.ops.object.join();cut=cutters[0]
  bpy.context.view_layer.objects.active=rail
  mod=rail.modifiers.new('Actual sprocket holes','BOOLEAN');mod.operation='DIFFERENCE';mod.object=cut
  bpy.ops.object.modifier_apply(modifier=mod.name);bpy.data.objects.remove(cut,do_unlink=True)
 for xx in [x+.009,x+w-.009]:box('Thin end frame',xx,y,.048,.018,.85,.016,frame,.003)
 # Overlay and background remain separate from the tape body.
 wave(x,y,w,.059,softink)
 current=None
 # Repeated subdued marks UNDER the film make its transmission observable.
 for i in range(int(w/.32)):
  box('Backdrop line below transparent face',x+.10+i*.32,y,-.018,.008,.70,.002,substrate)
text('TRANSLUCENT TAPE',-4.4,3.05,.34)
text('03  /  Cardinal frame + perforations. Light-transmitting acetate face.',-4.4,2.65,.145)
text('HONEY AMBER',-4.4,1.94,.18)
strip('Honey_Long',-4.4,1.22,5.5,honey);strip('Honey_Short',1.5,1.22,2.9,honey)
text('SMOKY ROSE',-4.4,.24,.18)
strip('Rose_Long',-4.4,-.48,5.5,rose);strip('Rose_Short',1.5,-.48,2.9,rose)
text('Fine vertical lines sit underneath the film to show translucency. Waveforms are overlays.',-4.4,-1.53,.13)
bg.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.035,.043,.052,1)
box('Backdrop',0,.5,-.08,200,200,.05,bg)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48;scene.cycles.transmission_bounces=8;scene.world.color=(.18,.18,.18)
for loc,power,size in [((-4,5,8),1100,8),((4,-2,6),450,6)]:
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size
bpy.ops.object.camera_add(location=(0,.65,15));cam=bpy.context.object;cam.data.type='ORTHO';cam.data.ortho_scale=10.2;scene.camera=cam
scene.render.resolution_x=1600;scene.render.resolution_y=900;scene.render.resolution_percentage=100;scene.view_settings.view_transform='AgX'
for screen in bpy.data.screens:
 for area in screen.areas:
  if area.type=='VIEW_3D':area.spaces.active.region_3d.view_perspective='CAMERA'
scene.render.filepath=str(R/'translucent-tape.png')
bpy.ops.wm.save_as_mainfile(filepath=str(R/'TranslucentTape.blend'));bpy.ops.render.render(write_still=True)
print('TRANSLUCENT_TAPE_COMPLETE')
