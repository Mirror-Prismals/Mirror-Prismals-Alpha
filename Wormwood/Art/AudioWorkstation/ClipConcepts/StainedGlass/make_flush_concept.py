import bpy, math, random
from pathlib import Path
from mathutils import Vector
OUT=Path(__file__).resolve().parent / "FlushTranslucent"
OUT.mkdir(exist_ok=True)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=16
scene.cycles.transmission_bounces=12
scene.cycles.use_denoising=True
scene.render.resolution_x=1280;scene.render.resolution_y=800;scene.render.resolution_percentage=100
scene.world.color=(.18,.18,.18)
scene.view_settings.view_transform='AgX'
def mat(name,color,trans=0,metal=0,rough=.15):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True;p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Transmission Weight'].default_value=trans;p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough;p.inputs['IOR'].default_value=1.46
 return m
def glass(name,color):
 m=bpy.data.materials.new(name);m.use_nodes=True;n=m.node_tree.nodes;n.clear()
 out=n.new('ShaderNodeOutputMaterial');g=n.new('ShaderNodeBsdfGlass');g.inputs['Color'].default_value=(*color,1);g.inputs['Roughness'].default_value=.065;g.inputs['IOR'].default_value=1.46;m.node_tree.links.new(g.outputs[0],out.inputs['Surface'])
 return m
clear=glass('Clear glass',(.98,.995,1))
lead=mat('Flush dark solder',(.055,.05,.045),0,.6,.25)
ruby=glass('Translucent ruby',(.95,.32,.38));amber=glass('Translucent amber',(1,.65,.24));gold=glass('Translucent gold',(1,.94,.4));green=glass('Translucent emerald',(.38,.91,.61))
def cube(name,loc,scale,material,bevel=.02):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=scale;bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(material)
 if bevel:m=o.modifiers.new('Polished edges','BEVEL');m.width=bevel;m.segments=3;o.modifiers.new('Weighted normals','WEIGHTED_NORMAL')
 return o
def line(name,pts,r,material):
 c=bpy.data.curves.new(name,'CURVE');c.dimensions='3D';c.bevel_depth=r;c.bevel_resolution=3;p=c.splines.new('POLY');p.points.add(len(pts)-1)
 for a,v in zip(p.points,pts):a.co=(*v,1)
 o=bpy.data.objects.new(name,c);scene.collection.objects.link(o);o.data.materials.append(material)
 return o
def wave_height(x,channel):
 t=(x+5.4)/10.8
 env=.045+.29*(.25+.75*math.sin(t*math.pi)**2)*(0.25+.75*math.sin(t*18+channel*.9)**2)
 return env*(.63+.37*abs(math.sin(t*95+channel)))
def clip(y,name):
 body=cube(name+' clear carrier',(0,y,0),(11.8,1.96,.16),clear,.025)
 # True open rounded rectangular perforations only along the top margin.
 for i in range(21):
  cutter=cube('hole',(-5.5+i*.55,y+.72,0),(.29,.15,.6),clear,.055)
  bpy.context.view_layer.objects.active=cutter
  bpy.ops.object.modifier_apply(modifier=cutter.modifiers[0].name)
  bpy.context.view_layer.objects.active=body;m=body.modifiers.new('Open perforation','BOOLEAN');m.operation='DIFFERENCE';m.object=cutter
  bpy.ops.object.modifier_apply(modifier=m.name);bpy.data.objects.remove(cutter,do_unlink=True)
 for ch,cy in enumerate([y+.2,y-.47]):
  n=180;xs=[-5.55+i*11.1/n for i in range(n+1)];top=[];bot=[]
  for x in xs:h=wave_height(x,ch);top.append((x,cy+h,.012));bot.append((x,cy-h,.012))
  def prism(name,points,material):
   count=len(points);verts=[(x,yy,z) for z in [-.08,.08] for x,yy,_ in points]
   faces=[tuple(reversed(range(count))),tuple(range(count,count*2))]+[(i,(i+1)%count,(i+1)%count+count,i+count)for i in range(count)]
   mesh=bpy.data.meshes.new(name);mesh.from_pydata(verts,[],faces);mesh.update();o=bpy.data.objects.new(name,mesh);scene.collection.objects.link(o);o.data.materials.append(material)
   bpy.ops.object.select_all(action='DESELECT');o.select_set(True);bpy.context.view_layer.objects.active=o;bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.mesh.normals_make_consistent(inside=False);bpy.ops.object.mode_set(mode='OBJECT')
   return o
  # Remove the waveform silhouette from the clear sheet: no overlapping clear lid.
  cutter=prism('Waveform opening',top+list(reversed(bot)),clear)
  cutter.scale.z=3
  bpy.context.view_layer.objects.active=body;m=body.modifiers.new('Glass-to-glass joint','BOOLEAN');m.operation='DIFFERENCE';m.object=cutter
  bpy.ops.object.modifier_apply(modifier=m.name);bpy.data.objects.remove(cutter,do_unlink=True)
  for first in range(0,n,9):
   end=min(n,first+9);points=top[first:end+1]+list(reversed(bot[first:end+1]))
   prism(name+' flush stained glass',points,[ruby,amber,gold,green][min(3,int(first/n*4))])
  # Fine seams meet the surface; all glass shares z = +/- .08.
  line('Flush upper solder',[(x,yy,.071)for x,yy,z in top],.009,lead)
  line('Flush lower solder',[(x,yy,.071)for x,yy,z in bot],.009,lead)
  for i in range(0,n+1,9):line('Flush segment joint',[(top[i][0],top[i][1],.073),(bot[i][0],bot[i][1],.073)],.007,lead)
 return body
clip(1.5,'Hero clip');clip(-1.2,'Second clip')
# Matte oxblood surface echoes the default theme without distracting facets.
back=mat('Oxblood work surface',(.24,.10,.11),0,0,.48)
cube('Theme surface',(0,0,-.48),(200,200,.15),back,.0)
# Subtle tracks behind glass make the clear material visible.
track=mat('Dark track groove',(.028,.007,.012),0,.15,.5)
for y in [-2.25,-1.65,-1.2,-.75,-.22,.46,1.05,1.5,1.95,2.53]:cube('Track rule',(0,y,-.39),(13,.018,.008),track,0)
def area(name,loc,power,size,color,target):
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.name=name;o.data.energy=power;o.data.shape='RECTANGLE';o.data.size=size;o.data.size_y=size*.25;o.data.color=color;o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
area('Long softbox',(-3,8,6),1000,6,(1,.9,.78),(0,0,0));area('Cool edge strip',(7,5,6),450,4,(.7,.84,1),(0,0,0));area('Warm reflection',(-6,-1,3),250,3,(1,.32,.15),(0,0,0))
bpy.ops.object.camera_add(location=(8,-12,17));cam=bpy.context.object;cam.rotation_euler=(Vector((0,.2,0))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=15.4;scene.camera=cam
for obj in list(scene.objects):
 if obj.type=='MESH':
  bpy.ops.object.select_all(action='DESELECT');obj.select_set(True);bpy.context.view_layer.objects.active=obj;bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.mesh.normals_make_consistent(inside=False);bpy.ops.object.mode_set(mode='OBJECT')
scene.render.image_settings.file_format='PNG';scene.render.filepath=str(OUT/'stained-glass-perspective.png');bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'StainedGlassClips.blend'));bpy.ops.render.render(write_still=True)
cam.location=(0,.1,20);cam.rotation_euler=(0,0,0);cam.data.ortho_scale=13.4;scene.render.filepath=str(OUT/'stained-glass-front.png');bpy.ops.render.render(write_still=True)
