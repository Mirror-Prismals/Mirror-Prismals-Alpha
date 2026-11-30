"""Offline Cycles authoring study. Run with Blender --background --python this_file."""
from pathlib import Path
import bpy, math, json, sys
from mathutils import Vector
ROOT=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)

def mat(name,color,trans=0,rough=.22,metal=0):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Transmission Weight'].default_value=trans;p.inputs['Roughness'].default_value=rough;p.inputs['IOR'].default_value=1.46;p.inputs['Metallic'].default_value=metal
 p.inputs['Coat Weight'].default_value=.3;p.inputs['Coat Roughness'].default_value=.12
 return m
def dyed_plastic(name,sigma):
 # Dye is in the volume, not a diffuse paint or an alpha blend.
 m=mat(name,(1,1,1),1,.095)
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['IOR'].default_value=1.57
 p.inputs['Coat Weight'].default_value=0
 v=m.node_tree.nodes.new('ShaderNodeVolumeAbsorption')
 density=max(sigma);v.inputs['Color'].default_value=tuple(1-x/density for x in sigma)+(1,)
 v.inputs['Density'].default_value=density
 m.node_tree.links.new(v.outputs['Volume'],m.node_tree.nodes.get('Material Output').inputs['Volume'])
 # RGB Cycles approximation: weak, light-independent volume emission.
 # This is an art-directed fluorescence proxy, not wavelength conversion.
 scatter=m.node_tree.nodes.new('ShaderNodeVolumePrincipled')
 scatter.inputs['Density'].default_value=0
 scatter.inputs['Emission Color'].default_value=(.38,1.,.008,1)
 scatter.inputs['Emission Strength'].default_value=.8
 add=m.node_tree.nodes.new('ShaderNodeAddShader')
 out=m.node_tree.nodes.get('Material Output')
 m.node_tree.links.new(v.outputs['Volume'],add.inputs[0]);m.node_tree.links.new(scatter.outputs['Volume'],add.inputs[1]);m.node_tree.links.new(add.outputs[0],out.inputs['Volume'])
 m['absorption_per_metre']=sigma;m['note']='Art-directed RGB dye coefficients, not measured historical polymer data'
 return m
lemon=dyed_plastic('Transparent chartreuse amber polymer',(70.,8.,900.))
lime=dyed_plastic('Transparent Swatch green polymer',(160.,12.,650.))
rib=lime
cream=mat('Cream printed legends',(.89,.92,.67),0,.28)
dark=mat('Deep green printed markings',(.015,.045,.02),0,.32)
metal=lime
floor=mat('Studio warm grey',(.55,.55,.53),0,.4)

def box(name,loc,size,material,bevel=.015):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=size;bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
 if bevel:
  b=o.modifiers.new('Molded edge radius','BEVEL');b.width=bevel;b.segments=5
  n=o.modifiers.new('Weighted corner normals','WEIGHTED_NORMAL')
 o.data.materials.append(material)
 return o

def cylinder(name,loc,radius,depth,material):
 bpy.ops.mesh.primitive_cylinder_add(vertices=48,radius=radius,depth=depth,location=loc);o=bpy.context.object;o.name=name;o.data.materials.append(material)
 b=o.modifiers.new('Tooling edge','BEVEL');b.width=.0015;b.segments=3;o.modifiers.new('Normals','WEIGHTED_NORMAL');return o

def shell(name,x,y,w,h,tint):
 # Smooth rectangular pillow: a superellipse footprint and ellipsoidal rise.
 verts=[];faces=[];rings=40;segments=128;power=4.5;rise=min(w,h)*.58
 for j in range(rings):
  phi=(j/(rings-1))*(math.pi/2-.012)
  radial=math.cos(phi);z=.025+rise*math.sin(phi)
  for i in range(segments):
   t=2*math.pi*i/segments;c=math.cos(t);ss=math.sin(t)
   # Square perimeter at the base, relaxing into a rounded crown above.
   blend=math.sin(phi)**.65
   square_x=c/max(abs(c),abs(ss));square_y=ss/max(abs(c),abs(ss))
   rounded_x=math.copysign(abs(c)**(2/power),c);rounded_y=math.copysign(abs(ss)**(2/power),ss)
   xx=(1-blend)*square_x+blend*rounded_x
   yy=(1-blend)*square_y+blend*rounded_y
   verts.append((x+w*.5*radial*xx,y+h*.5*radial*yy,z))
 for j in range(rings-1):
  for i in range(segments):
   n=(i+1)%segments;a=j*segments+i;b=j*segments+n
   faces.append((a,b,b+segments,a+segments))
 # Open bottom; Solidify creates an actual thin molded shell, not a solid block.
 faces.append(tuple((rings-1)*segments+i for i in range(segments)))
 mesh=bpy.data.meshes.new(name);mesh.from_pydata(verts,[],faces);mesh.update()
 obj=bpy.data.objects.new(name+' domed pillow',mesh);bpy.context.collection.objects.link(obj);obj.data.materials.append(tint)
 for p in mesh.polygons:p.use_smooth=len(p.vertices)==4
 wall=obj.modifiers.new('Molded wall 3 mm','SOLIDIFY');wall.thickness=.004;wall.offset=-1
 # Molded features follow the shell, with root fillets and tapered walls.
 along_x=w>h
 length=max(w,h);short=min(w,h)
 t=.004;rib_t=.0022;rib_h=min(.016,short*.16)
 def ring(name,xx,yy,z,outer,inner,height):
  vs=[];fs=[];n=48
  for zz,rr in [(z,outer),(z+height,outer*.93),(z,inner),(z+height,inner*1.05)]:
   for i in range(n):
    aa=i*2*math.pi/n;vs.append((xx+rr*math.cos(aa),yy+rr*math.sin(aa),zz))
  for i in range(n):
   j=(i+1)%n
   fs.extend([(i,j,n+j,n+i),(2*n+j,2*n+i,3*n+i,3*n+j),(n+i,n+j,3*n+j,3*n+i),(j,i,2*n+i,2*n+j)])
  me=bpy.data.meshes.new(name);me.from_pydata(vs,[],fs);me.update();ob=bpy.data.objects.new(name,me);bpy.context.collection.objects.link(ob);ob.data.materials.append(tint)
  bevel=ob.modifiers.new('Mold root radius','BEVEL');bevel.width=.0007;bevel.segments=3
  return ob
 for k in range(1,5):
  along=(k/5-.5)*length*.72
  # Short ribs under the crown, not arbitrary walls through the whole cavity.
  xx=x+along if along_x else x;yy=y if along_x else y+along
  dims=(rib_t,short*.5,rib_h) if along_x else (short*.5,rib_t,rib_h)
  ribobj=box(name+' molded crown rib',(xx,yy,.025+rise*.84-rib_h*.5),dims,tint,.001)
 for sx in [-1,1]:
  for sy in [-1,1]:
   xx=x+sx*w*.31;yy=y+sy*h*.28
   ring(name+' hollow locating boss',xx,yy,.03,short*.039,short*.021,rise*.53)
   # A compact root gusset joins each boss toward its nearest perimeter.
   box(name+' boss root gusset',(xx+sx*short*.035,yy,.044),(short*.065,rib_t,.027),tint,.001)
 # Separate open-backed return lip, not a full-area backing slab.
 for sign in [-1,1]:
  box(name+' long return lip',(x,y+sign*h*.48,.027),(w*.94,t,.008),tint,.002)
  box(name+' end return lip',(x+sign*w*.48,y,.027),(t,h*.94,.008),tint,.002)
 return obj
shell('Top transport',0,.44,1.13,.27,lemon)
shell('Bottom mixer',0,-.45,1.13,.28,lime)
shell('Browser',-.73,-.005,.27,1.16,lime)
shell('Routing',.73,-.005,.27,1.16,lemon)
before_controls=set(bpy.data.objects)
# Smooth button caps with visible collars and cream inset symbols.
for i in range(4):
 x=-.36+i*.24
 before_key=set(bpy.data.objects)
 shell('Transport key '+str(i),x,.44,.099,.094,lime if i%2==0 else lemon)
 for key_part in set(bpy.data.objects)-before_key:key_part.location.z+=.105
 if i==2:cylinder('Record mark',(x,.44,.188),.012,.0015,cream)
 elif i==3:
  mesh=bpy.data.meshes.new('Play triangle');mesh.from_pydata([(x-.011,.426,.188),(x-.011,.454,.188),(x+.014,.44,.188)],[],[(0,1,2)]);o=bpy.data.objects.new('Play legend',mesh);bpy.context.collection.objects.link(o);o.data.materials.append(cream)
 else:box('Transport mark',(x,.44,.188),(.023,.023,.002),cream,.002)
for i in range(6):
 x=-.43+i*.145
 box('Recessed fader track',(x,-.45,.106),(.024,.18,.006),dark,.01)
 box('Fader rail',(x,-.45,.11),(.004,.165,.005),metal,.001)
 box('Lemon slider cap',(x,-.49+(i%3)*.035,.124),(.075,.038,.025),lemon,.009)
 box('Cap grip',(x,-.49+(i%3)*.035,.138),(.043,.003,.001),cream,.001)

for o in set(bpy.data.objects)-before_controls:o.location.z+=.125
# Deliberately clear central work area; labels are product-study typography only.
def text(body,loc,size,material):
 c=bpy.data.curves.new(body,'FONT');c.body=body;c.size=size;c.extrude=.0001;o=bpy.data.objects.new(body,c);bpy.context.collection.objects.link(o);o.location=loc;o.data.materials.append(material)
# Plastic-only revision: retain shell, ribs, towers and exterior controls.
for o in list(bpy.data.objects):
 if any(tag in o.name for tag in ('inset circuit board','IC package','IC lead','screw insert',' cable')):
  bpy.data.objects.remove(o,do_unlink=True)
box('Studio plinth',(0,0,-.022),(200,200,.045),floor,.01)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=64;scene.cycles.use_denoising=True;scene.cycles.max_bounces=24;scene.cycles.transmission_bounces=20
scene.world.color=(.16,.16,.16)
def area(name,loc,power,size,color,target=(0,0,0)):
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.name=name;o.data.energy=power;o.data.shape='DISK';o.data.size=size;o.data.color=color;o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
area('Large silk key',(-1.5,1.3,2.6),95,.85,(1,.96,.82))
area('Cool edge strip',(1.7,.3,1.4),85,.7,(.8,.92,1))
area('Front fill',(0,-2,1.5),45,1.2,(1,1,.9))
bpy.ops.object.camera_add(location=(1.05,-1.65,3.9));camera=bpy.context.object;camera.rotation_euler=(Vector((0,0,.035))-camera.location).to_track_quat('-Z','Y').to_euler();camera.data.type='ORTHO';camera.data.ortho_scale=2.5;scene.camera=camera
scene.render.resolution_x=1600;scene.render.resolution_y=1400;scene.render.resolution_percentage=100;scene.view_settings.view_transform='AgX'
try:
 prefs=bpy.context.preferences.addons['cycles'].preferences;prefs.compute_device_type='METAL';prefs.get_devices()
 for d in prefs.devices:d.use=d.type=='METAL'
 if any(d.type=='METAL' for d in prefs.devices):scene.cycles.device='GPU'
except Exception:pass
bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'ChunkyY2KPanels.blend'))
if '--meter' in sys.argv:
 exec(compile((ROOT/'bake_meter.py').read_text(),str(ROOT/'bake_meter.py'),'exec'))
elif '--bank' in sys.argv:
 exec(compile((ROOT/'bake_bank.py').read_text(),str(ROOT/'bake_bank.py'),'exec'))
 exec(compile((ROOT/'bake_meter.py').read_text(),str(ROOT/'bake_meter.py'),'exec'))
else:
 scene.render.filepath=str(ROOT/'ChunkyY2KPanels_oblique.png');bpy.ops.render.render(write_still=True)
 # Underside inspection: keep the controls hidden and remove the ground.
 for ob in scene.objects:
  if ob.name=='Studio plinth':ob.hide_render=True
 camera.location=(.4,-.7,-3.7);camera.rotation_euler=(Vector((0,0,.08))-camera.location).to_track_quat('-Z','Y').to_euler()
 scene.render.filepath=str(ROOT/'ChunkyY2KPanels_underside.png');bpy.ops.render.render(write_still=True)
 (ROOT/'render_report.json').write_text(json.dumps({'blender':bpy.app.version_string,'engine':'Cycles','samples':scene.cycles.samples,'objects':len(scene.objects),'material':'volume-dyed dielectric; IOR 1.57; RGB absorption per metre stored on materials'},indent=2)+'\n')
