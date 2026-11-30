"""Original Pennsylvania understory studies. Blender Z-up, metres.
Run /Applications/Blender.app/Contents/MacOS/Blender -b --python this_file
"""
import bpy, math, random, json
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parent
rng=random.Random(4317)
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
def mat(name,c,rough=.65):
 m=bpy.data.materials.new(name);m.diffuse_color=(*c,1);m.use_nodes=True
 b=m.node_tree.nodes.get('Principled BSDF');b.inputs['Base Color'].default_value=(*c,1);b.inputs['Roughness'].default_value=rough
 return m
mats=[mat('fern green',(.12,.27,.045)),mat('fresh tips',(.24,.39,.075)),mat('leaf ridge',(.19,.32,.055)),mat('laurel leathery green',(.035,.12,.055),.38),mat('weathered stems',(.17,.105,.055)),mat('ivory pink corolla',(.93,.67,.71)),mat('deep pink markings',(.42,.045,.10)),mat('mayapple green',(.16,.31,.065)),mat('leaf litter',(.12,.075,.035))]
class Mesh:
 def __init__(self):self.v=[];self.f=[];self.mi=[]
 def face(self,ps,mi):
  n=len(self.v);self.v.extend([tuple(p) for p in ps]);self.f.append(tuple(range(n,n+len(ps))));self.mi.append(mi)
 def tube(self,a,b,r,mi=4):
  a,b=Vector(a),Vector(b);d=(b-a).normalized();u=d.cross(Vector((0,1,0))).normalized();v=d.cross(u)
  for i in range(5):
   def p(t,j,s):return t+(u*math.cos(j*math.tau/5)+v*math.sin(j*math.tau/5))*r*s
   self.face([p(a,i,1),p(a,i+1,1),p(b,i+1,.55),p(b,i,.55)],mi)
 def leaf(self,a,b,width,mi):
  a,b=Vector(a),Vector(b);d=b-a;u=Vector((-d.y,d.x,0)).normalized()*width
  mid=a+d*.48+Vector((0,0,width*.17))
  self.face([a,a+d*.32+u,b,mid],mi);self.face([a,mid,b,a+d*.32-u],mi)
 def obj(self,name):
  me=bpy.data.meshes.new(name);me.from_pydata(self.v,[],self.f);me.update();ob=bpy.data.objects.new(name,me);bpy.context.collection.objects.link(ob)
  for m in mats:me.materials.append(m)
  for p,i in zip(me.polygons,self.mi):p.material_index=i
  return ob

def fern(seed):
 r=random.Random(seed);m=Mesh()
 for fr in range(9):
  az=fr*math.tau/9+r.uniform(-.23,.23);length=r.uniform(.48,.84);direction=Vector((math.cos(az),math.sin(az),0));side=Vector((-direction.y,direction.x,0))
  def center(t):return direction*(length*.83*t*t)+Vector((0,0,.03+length*(1.25*t-.62*t*t)))
  for j in range(10):m.tube(center(j/10),center((j+1)/10),.003,2)
  for j in range(1,19):
   t=j/20;w=length*.19*math.sin(math.pi*t)**.7
   for sign in [-1,1]:
    a=center(t);b=a+side*w*sign+direction*length*.065+Vector((0,0,.012))
    # Individual narrow pinnae with gently serrated silhouettes.
    axis=b-a;perp=Vector((-axis.y,axis.x,0)).normalized();points=[a]
    for k in range(1,8):
     u=k/8;points.append(a+axis*u+perp*(w*.15*math.sin(math.pi*u)*(1 if k%2 else .78)))
    points.append(b)
    for k in range(7,0,-1):
     u=k/8;points.append(a+axis*u-perp*(w*.15*math.sin(math.pi*u)*(1 if k%2 else .78)))
    ridge=a+axis*.5+Vector((0,0,.007))
    for k in range(len(points)):m.face([ridge,points[k],points[(k+1)%len(points)]],fr%2)
 return m

def mayapple(seed):
 r=random.Random(seed);m=Mesh()
 for stem in range(3):
  base=Vector((r.uniform(-.13,.13),r.uniform(-.13,.13),0));top=base+Vector((r.uniform(-.04,.04),r.uniform(-.04,.04),r.uniform(.30,.48)));m.tube(base,top,.006,2)
  # Peltate umbrella: radial ribs and seven deeply lobed sections.
  radius=r.uniform(.16,.24)
  for l in range(7):
   a=l*math.tau/7
   def p(angle,rad):return top+Vector((math.cos(angle)*rad,math.sin(angle)*rad,-.055*(rad/radius)**2))
   valley=p(a-math.pi/7,radius*.40);tip=p(a,radius);other=p(a+math.pi/7,radius*.40)
   left=p(a-.14,radius*.87);right=p(a+.14,radius*.87)
   m.face([top,valley,left,tip],7);m.face([top,tip,right,other],7)
   m.tube(top,tip,.0014,2)
 return m

def laurel(seed):
 r=random.Random(seed);m=Mesh()
 for arm in range(8):
  az=arm*math.tau/8+r.uniform(-.3,.3);base=Vector((r.uniform(-.12,.12),r.uniform(-.12,.12),0));elbow=Vector((math.cos(az)*.3,math.sin(az)*.3,.48));tip=Vector((math.cos(az)*.62,math.sin(az)*.62,r.uniform(.9,1.35)))
  m.tube(base,elbow,.023);m.tube(elbow,tip,.015)
  for t in [.20,.38,.55,.72,.89]:
   a=elbow.lerp(tip,t)
   for s in [-1,1]:
    ang=az+s*1.0;end=a+Vector((math.cos(ang)*.19,math.sin(ang)*.19,.07));m.leaf(a,end,.042,3)
  for j in range(9):
   angle=j*2.4;cen=tip+Vector((math.cos(angle)*.085*math.sqrt(j/9),math.sin(angle)*.085*math.sqrt(j/9),.03+r.uniform(0,.05)))
   m.tube(tip,cen,.002)
   # Five joined petals form a shallow cup, with ten dark anther pockets.
   for k in range(10):
    a=k*math.tau/10;b=(k+1)*math.tau/10
    def ring(ang,rad,z):return cen+Vector((math.cos(ang)*rad,math.sin(ang)*rad,z))
    m.face([ring(a,.009,0),ring(a,.026,.014),ring((a+b)/2,.031 if k%2==0 else .027,.016),ring(b,.026,.014),ring(b,.009,0)],5)
    pocket=ring(a,.019,.015);m.face([pocket+Vector((-.0015,0,0)),pocket+Vector((.0015,0,0)),pocket+Vector((0,.003,.001))],6)
 return m

assets=[];prototypes={}
for name,fn,latin in [('christmas_fern',fern,'Polystichum acrostichoides'),('mountain_laurel',laurel,'Kalmia latifolia'),('mayapple',mayapple,'Podophyllum peltatum')]:
 for variant in range(3):
  ob=fn(200+variant).obj(f'{name}_{variant+1:02}');ob['scientific_name']=latin;ob['authoring_note']='Original artistic approximation; Z-up metres; ground-root pivot'
  bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob
  bpy.ops.export_scene.gltf(filepath=str(ROOT/(ob.name+'.glb')),use_selection=True,export_format='GLB')
  isolated=bpy.data.scenes.new(ob.name);isolated.collection.objects.link(ob);bpy.data.libraries.write(str(ROOT/(ob.name+'.blend')),{isolated},compress=True);bpy.data.scenes.remove(isolated)
  me=ob.data;me.calc_loop_triangles();assets.append(dict(name=ob.name,species=latin,triangles=len(me.loop_triangles),bounds_m=[list(ob.bound_box[0]),list(ob.bound_box[6])]))
  prototypes[(name,variant)]=ob;ob.hide_render=True;ob.hide_viewport=True
# A small designed habitat vignette. Linked mesh instances keep the source editable.
for name,count in [('christmas_fern',65),('mayapple',27),('mountain_laurel',8)]:
 for i in range(count):
  src=prototypes[(name,i%3)];ob=bpy.data.objects.new(f'patch_{name}_{i:03}',src.data);bpy.context.collection.objects.link(ob)
  if name=='christmas_fern':x,y=rng.gauss(-.8,1.1),rng.gauss(.2,.9)
  elif name=='mayapple':x,y=rng.gauss(1.5,.47),rng.gauss(-.6,.45)
  else:x,y=-2.5+i*.72,2.0+rng.uniform(-.25,.25)
  ob.location=(x,y,0);ob.rotation_euler.z=rng.random()*math.tau;s=rng.uniform(.75,1.15);ob.scale=(s,s,s)
soil=mat('woodland humus',(.065,.042,.025))
bpy.ops.mesh.primitive_cylinder_add(vertices=96,radius=4.6,depth=.18,location=(0,0,-.11));bpy.context.object.name='habitat soil';bpy.context.object.data.materials.append(soil)
# Fallen leaves add scale without concealing the plant silhouettes.
m=Mesh()
for i in range(340):
 a=Vector((rng.uniform(-3.5,3.5),rng.uniform(-2.8,3),.003));ang=rng.random()*math.tau;m.leaf(a,a+Vector((math.cos(ang)*.10,math.sin(ang)*.10,.008)),.026,8)
m.obj('scattered fallen leaves')
scene=bpy.context.scene;scene.unit_settings.system='METRIC';scene.render.engine='CYCLES';scene.cycles.samples=32
scene.world.color=(.28,.28,.28)
bpy.ops.object.light_add(type='AREA',location=(-3,-4,7));bpy.context.object.data.energy=1600;bpy.context.object.data.shape='DISK';bpy.context.object.data.size=5
bpy.ops.object.light_add(type='AREA',location=(4,2,5));bpy.context.object.data.energy=850;bpy.context.object.data.size=4
bpy.ops.object.camera_add(location=(7,-10,7));cam=bpy.context.object;cam.rotation_euler=(Vector((0,.4,.35))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=9.6;scene.camera=cam
scene.render.resolution_x=1500;scene.render.resolution_y=1200;scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ROOT/'Fern_Hollow.png')
(ROOT/'manifest.json').write_text(json.dumps({'units':'metres','blender_up':'Z','gltf_up':'Y','runtime_integrated':False,'assets':assets},indent=2)+'\n')
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Fern_Hollow.blend'),compress=True);bpy.ops.render.render(write_still=True)
