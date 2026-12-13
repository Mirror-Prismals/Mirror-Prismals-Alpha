"""Author and bake the piano toolbar's physical controls offline in Blender."""
import bpy, json, math
from pathlib import Path
from mathutils import Vector
import numpy as np
root=Path(__file__).resolve().parents[2]
out=root/'Art/AudioWorkstation/Baked/WorkflowIcons'
source=root/'Art/AudioWorkstation/WorkflowIcons/Source/piano-controls.blend'
names=['timeline','draw','paint','snap','tempo','meter','tuning','scale','root','arp','direction','count','harmony','play','spectrum_source','spectrum_type','default_sound','piano_loop']
symbols=['←','✎','▥','#','♩','4/4','12','♮','C','ARP','↑↓','3','♬','▶','IN','FFT','♪','↻']
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
def mat(name,color,metal=0):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True;p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=.27;return m
black=mat('Charcoal enamel',(.025,.035,.04),.4);silver=mat('Brushed aluminium',(.52,.58,.62),.85);ivory=mat('Ivory engraving',(.85,.81,.67));red=mat('Ruby indicator',(.5,.018,.012),.35)
def cube(name,loc,scale,m):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=scale;bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(m);b=o.modifiers.new('Machined rounded edges','BEVEL');b.width=.07;b.segments=4;o.modifiers.new('Weighted normals','WEIGHTED_NORMAL');return o
wood=mat('Warm walnut',(.22,.075,.025));brass=mat('Aged brass',(.65,.39,.09),.8);blue=mat('Scope phosphor',(.03,.55,.38));paper=mat('Music paper',(.8,.72,.51))
def cylinder(loc,r,depth,m,vertices=48):
 bpy.ops.mesh.primitive_cylinder_add(vertices=vertices,radius=r,depth=depth,location=loc);o=bpy.context.object;o.data.materials.append(m);return o
def line(points,r,m):
 c=bpy.data.curves.new('Physical tubing','CURVE');c.dimensions='3D';c.bevel_depth=r;c.bevel_resolution=3;spline=c.splines.new('POLY');spline.points.add(len(points)-1)
 for p,co in zip(spline.points,points):p.co=(*co,1)
 o=bpy.data.objects.new('Tubing',c);bpy.context.collection.objects.link(o);o.data.materials.append(m);return o
def fork(x,y,length):
 line([(x-.19,y+length,.15),(x-.19,y,.15),(x+.19,y,.15),(x+.19,y+length,.15)],.065,silver);line([(x,y,.15),(x,y-.45,.15)],.07,silver)
def reel(x,y):
 cylinder((x,y,.12),.55,.17,silver)
 for j in range(5):
  a=j*math.tau/5;cylinder((x+.33*math.cos(a),y+.33*math.sin(a),.22),.12,.025,black)
 cylinder((x,y,.25),.11,.08,brass)
objects=[]
for i,name in enumerate(names[:-1]):
 x=(i%6)*3.;y=-(i//6)*3.;before=set(bpy.context.scene.objects)
 if name=='timeline':
  reel(x+.25,y);line([(x-.2,y,.1),(x-.8,y-.1,.1),(x-1,y+.3,.1)],.06,wood)
 elif name in ['draw','paint']:
  o=cube('Pencil cedar' if name=='draw' else 'Brush handle',(x,y,.15),(.19,1.5,.19),wood);o.rotation_euler.z=-.45
  if name=='draw':
   bpy.ops.mesh.primitive_cone_add(vertices=6,radius1=.13,radius2=0,depth=.4,location=(x+.4,y+.75,.15));o=bpy.context.object;o.rotation_euler=(-math.pi/2,0,-.45);o.data.materials.append(black)
  else:
   cube('Metal ferrule',(x+.28,y+.58,.15),(.38,.35,.2),silver)
   for k in range(9):line([(x+.13+k*.038,y+.7,.15),(x+.11+k*.042,y+1,.13)],.026,red)
 elif name=='snap':
  line([(x-.5,y+.65,.12),(x-.5,y-.3,.12),(x,y-.6,.12),(x+.5,y-.3,.12),(x+.5,y+.65,.12)],.17,red)
  for k in [-1,1]:cube('Magnet pole',(x+k*.5,y+.65,.13),(.34,.3,.3),silver)
  for k in range(3):cube('Loose iron',(x-.45+k*.45,y+1,.12),(.2,.18,.2),silver)
 elif name=='tempo':
  cube('Metronome base',(x,y-.5,.05),(1.1,.35,.15),wood)
  o=cube('Pyramid case',(x,y,.1),(.85,1.4,.2),wood)
  for vertex in o.data.vertices:
   if vertex.co.y>0:vertex.co.x*=.45
  line([(x,y-.55,.32),(x+.23,y+.8,.32)],.035,brass);cube('Sliding tempo weight',(x+.14,y+.3,.34),(.24,.2,.1),silver)
 elif name=='meter':
  cube('Score paper',(x,y,.03),(1.45,1.6,.05),paper)
  for k in range(5):line([(x-.6,y-.4+k*.18,.07),(x+.6,y-.4+k*.18,.07)],.012,black)
  line([(x-.65,y-.65,.15),(x+.65,y+.7,.2)],.045,ivory);cylinder((x-.65,y-.65,.16),.1,.12,wood)
 elif name in ['tuning','harmony']:
  for k in range(3 if name=='harmony' else 1):fork(x+(k-1)*.5 if name=='harmony' else x-.25,y-.25,.8+k*.16)
  if name=='tuning':
   cylinder((x+.55,y-.25,.1),.4,.12,brass)
   for k in range(12):
    a=k*math.tau/12;line([(x+.55+.3*math.cos(a),y-.25+.3*math.sin(a),.18),(x+.55+.36*math.cos(a),y-.25+.36*math.sin(a),.18)],.015,black)
 elif name in ['scale','root']:
  for k in range(5 if name=='scale' else 1):
   cube('Ivory key',(x+(k-2)*.3 if name=='scale' else x,y+k*.1,.1+k*.04),(.28 if name=='scale' else .7,1.2,.2),red if name=='scale' and k in [1,3] else ivory)
  if name=='root':
   bpy.ops.object.text_add(location=(x-.15,y-.15,.22));o=bpy.context.object;o.data.body='C';o.data.size=.45;o.data.extrude=.01;o.data.materials.append(brass)
 elif name=='arp':
  cube('Organ mechanism',(x,y,.02),(1.5,1.4,.15),wood)
  for k in range(5):
   cylinder((x-.55+k*.27,y,.22),.1,.3,brass)
   for j in range(3):cylinder((x-.55+k*.27,y-.45+j*.4+(k%2)*.1,.43),.045,.15,silver)
 elif name=='direction':
  for side in [-1,1]:
   pts=[(x+side*.35,y-.8+k*.16,.13+k*.02) for k in range(11)];line(pts,.035,silver)
   for k in range(4):cylinder((x+side*.35,y-.6+k*.4,.22),.1,.14,brass)
 elif name=='count':
  cube('Abacus foot',(x,y-.65,.05),(1.65,.2,.15),wood)
  for z in [-.6,.6]:line([(x+z,y-.6,.1),(x+z,y+.65,.1)],.06,brass)
  for row in range(3):
   line([(x-.6,y-.4+row*.4,.15),(x+.6,y-.4+row*.4,.15)],.025,brass)
   for k in range(3):cylinder((x-.38+k*.28,y-.4+row*.4,.2),.11,.18,ivory)
 elif name=='play':
  cube('Pipe organ base',(x,y-.65,.05),(1.6,.25,.2),wood)
  for k in range(3):
   cube('Organ pipe',(x-.5+k*.5,y,.15),(.24,1.1+k*.25,.25),silver);cube('Pipe mouth',(x-.5+k*.5,y-.3,.3),(.17,.1,.02),black)
  line([(x-.65,y-.4,.4),(x+.65,y-.4,.4)],.04,brass);cylinder((x+.65,y-.4,.4),.2,.1,brass)
 elif name=='spectrum_source':
  cube('Patchbay',(x,y,.1),(1.6,1.35,.25),black)
  for k in range(6):
   px=x-.5+(k%3)*.5;py=y-.3+(k//3)*.6;cylinder((px,py,.25),.15,.08,brass);cylinder((px,py,.3),.09,.03,black)
  line([(x-.5,y-.3,.4),(x-.8,y-.7,.5),(x+.4,y-.9,.3),(x+.8,y-.2,.2)],.065,red)
 elif name=='spectrum_type':
  cube('Oscilloscope cabinet',(x,y,.1),(1.8,1.5,.5),silver);cube('Curved glass screen',(x-.18,y,.39),(1.15,1.05,.15),black)
  line([(x-.7+k*.055,y+.25*math.sin(k*.6),.49) for k in range(20)],.024,blue)
  for k in range(2):cylinder((x+.65,y-.3+k*.6,.43),.14,.16,black)
 elif name=='default_sound':
  cube('Speaker enclosure',(x,y,.05),(1.4,1.7,.3),wood);cylinder((x,y,.23),.58,.12,black);cylinder((x,y,.33),.38,.12,silver);cylinder((x,y,.43),.16,.12,black)
  line([(x+.7,y-.5,.3),(x+.9,y-.2,.5)],.04,silver)
 group=list(set(bpy.context.scene.objects)-before)
 for o in group:o.name=name+' / '+o.name
 objects.append(group)
bpy.ops.object.camera_add(location=(0,-2.8,7));camera=bpy.context.object;camera.rotation_euler=(Vector((0,0,0))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.type='ORTHO';camera.data.ortho_scale=2.65
scene=bpy.context.scene;scene.camera=camera;scene.render.engine='CYCLES';scene.cycles.samples=16;scene.render.resolution_x=256;scene.render.resolution_y=256;scene.render.resolution_percentage=100;scene.render.film_transparent=True
lights=[]
for loc,power,size in [((-3,-4,6),700,4),((3,2,5),500,3)]:
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size;o.rotation_euler=(-o.location).to_track_quat('-Z','Y').to_euler();lights.append((o,Vector(loc)))
bpy.ops.wm.save_as_mainfile(filepath=str(source))
manifest=json.loads((out/'manifest.json').read_text());entries=[e for e in manifest['entries'] if not e['name'].startswith('piano_')];end=max(e['offset']+e['width']*e['height'] for e in entries);pixels=bytearray((out/'images.rgba8').read_bytes()[:end*4])
for i,name in enumerate(names[:-1]):
 center=Vector(((i%6)*3.,-(i//6)*3.,0))
 for j,group in enumerate(objects):
  for o in group:o.hide_render=j!=i
 camera.location=center+Vector((0,-2.8,7))
 for light,offset in lights:light.location=center+offset
 scene.render.filepath=str(out/('piano_'+name+'.png'));bpy.ops.render.render(write_still=True)
 im=bpy.data.images.load(scene.render.filepath);arr=np.empty(256*256*4,dtype=np.float32);im.pixels.foreach_get(arr);rgba=np.uint8(np.clip(arr.reshape(256,256,4)[::-1],0,1)*255+.5)
 entries.append(dict(name='piano_'+name,offset=len(pixels)//4,width=256,height=256));pixels.extend(rgba.tobytes())
loop=dict(next(e for e in entries if e['name']=='loop'));loop['name']='piano_piano_loop';entries.append(loop)
manifest['entries']=entries;(out/'images.rgba8').write_bytes(pixels);(out/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
