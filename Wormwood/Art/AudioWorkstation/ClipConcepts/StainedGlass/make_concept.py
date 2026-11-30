import bpy, math, random
from pathlib import Path
from mathutils import Vector
OUT=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48
scene.cycles.use_denoising=True
scene.render.resolution_x=1600;scene.render.resolution_y=1000;scene.render.resolution_percentage=100
scene.world.color=(.18,.18,.18)
scene.view_settings.view_transform='AgX'
def mat(name,color,trans=0,metal=0,rough=.15):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True;p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Transmission Weight'].default_value=trans;p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough;p.inputs['IOR'].default_value=1.46
 return m
clear=mat('Optical clear glass',(.94,.99,1),1,0,.075)
lead=mat('Fine dark pewter came',(.065,.075,.08),0,.72,.24)
ruby=mat('Ruby glass',(.63,.018,.045),.72,0,.13);amber=mat('Amber glass',(.96,.29,.025),.72,0,.13);gold=mat('Citron glass',(.92,.72,.07),.72,0,.13);green=mat('Emerald glass',(.06,.5,.18),.72,0,.13)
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
  # Individually colored solid glass facets, buried within the clear carrier.
  for i in range(n):
   pts=[top[i],bot[i],bot[i+1],top[i+1]];verts=[(x,yy,z)for z in [-.042,.042]for x,yy,_ in pts];faces=[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]
   mesh=bpy.data.meshes.new('Inlaid glass');mesh.from_pydata(verts,[],faces);mesh.update();o=bpy.data.objects.new(name+' waveform glass',mesh);scene.collection.objects.link(o)
   section=min(3,int(i/n*4));o.data.materials.append([ruby,amber,gold,green][section])
  line('Waveform fine upper came',top,.009,lead);line('Waveform fine lower came',bot,.009,lead)
  for i in range(0,n,9):line('Glass segment joint',[top[i],bot[i]],.007,lead)
 return body
clip(1.5,'Hero clip');clip(-1.2,'Second clip')
# Matte oxblood surface echoes the default theme without distracting facets.
back=mat('Oxblood work surface',(.11,.009,.018),0,0,.48)
cube('Theme surface',(0,0,-.48),(200,200,.15),back,.0)
# Subtle tracks behind glass make the clear material visible.
track=mat('Dark track groove',(.028,.007,.012),0,.15,.5)
for y in [-2.25,-.22,.46,2.53]:cube('Track rule',(0,y,-.39),(13,.018,.008),track,0)
def area(name,loc,power,size,color,target):
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.name=name;o.data.energy=power;o.data.shape='RECTANGLE';o.data.size=size;o.data.size_y=size*.25;o.data.color=color;o.rotation_euler=(Vector(target)-o.location).to_track_quat('-Z','Y').to_euler()
area('Long softbox',(-2,4,7),1800,9,(1,.9,.78),(0,0,0));area('Cool edge strip',(4,-3,5),1200,7,(.7,.84,1),(0,0,0));area('Warm reflection',(-6,-1,3),500,4,(1,.32,.15),(0,0,0))
bpy.ops.object.camera_add(location=(8,-12,17));cam=bpy.context.object;cam.rotation_euler=(Vector((0,.2,0))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=15.4;scene.camera=cam
scene.render.image_settings.file_format='PNG';scene.render.filepath=str(OUT/'stained-glass-perspective.png');bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'StainedGlassClips.blend'));bpy.ops.render.render(write_still=True)
cam.location=(0,.1,20);cam.rotation_euler=(0,0,0);cam.data.ortho_scale=13.4;scene.render.filepath=str(OUT/'stained-glass-front.png');bpy.ops.render.render(write_still=True)
