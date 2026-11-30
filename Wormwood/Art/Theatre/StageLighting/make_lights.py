"""Author fixed metric stage lights, matching Wormwood's generic PA hardware.
Blender --background --factory-startup --python Art/Theatre/StageLighting/make_lights.py
Only writes this lighting kit and its own runtime packet; existing room stays intact.
"""
import bpy,sys,json,math,hashlib
from pathlib import Path
from mathutils import Vector,Matrix
ART=Path(__file__).resolve().parent
ROOT=ART.parents[2]
sys.path.insert(0,str(ART.parent))
import make_theatre as h
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
coat=h.material('Graphite textured cast housing',(.07,.08,.09),.65)
black=h.material('Recessed acoustic black',(.025,.028,.032),.9)
steel=h.material('Grille steel',(.22,.24,.25),.42,.65)
metal=h.material('Machined aluminium',(.45,.47,.5),.3,.8)
pin=h.material('Captive stainless fittings',(.6,.63,.67),.23,.85)
rubber=h.material('Cable rubber',(.045,.048,.052),.88)
blue=h.material('Locking power connector',(.09,.19,.36),.48)
lens=h.material('Individual LED optics',(.7,.78,.87),.19,.25,emission=.35)
lens['led_lens']=True

def collection(name):
 c=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(c);return c

def body(c,wash=False):
 b=lambda name,p,s,m=coat,bevel=0:h.box(c,name,p,s,m,bevel)
 if not wash:
  h.cylinder(c,'Cast rear barrel',(0,0,-.12),.27,.44,coat,32)
  h.ring(c,'Machined optical bezel',(0,0,.125),.29,.246,.09,steel,32)
  h.cylinder(c,'Recessed optical plate',(0,0,.13),.245,.025,black,32)
  # Seven separate recessed TIR lenses, each with a retaining ring and inner optic.
  for k in range(7):
   a=math.tau*(k-1)/6;r=0 if k==0 else .151;x,y=r*math.cos(a),r*math.sin(a)
   h.ring(c,'Lens retaining ring '+str(k),(x,y,.158),.065,.052,.022,metal,16)
   h.cylinder(c,'LED optic '+str(k),(x,y,.165),.051,.014,lens,16)
  for k in range(10):
   a=math.tau*k/10
   b('Longitudinal cooling rib '+str(k),(.25*math.cos(a),.25*math.sin(a),-.13),(.025,.025,.31),steel,.003)
  for x in [-.32,.32]:
   b('Yoke side arm',(x,.12,-.1),(.045,.51,.065),steel,.009)
   h.cylinder(c,'Tilt locking handwheel',(x,0,-.1),.068,.07,black,16)
  b('Yoke crossbar',(0,.37,-.1),(.68,.05,.07),steel,.01)
  b('Suspension stem',(0,.49,-.1),(.065,.2,.065),metal,.006)
  h.ring(c,'Pipe clamp',(0,.6,-.1),.095,.06,.065,metal,16)
  for x in [-.18,.18]:h.cylinder(c,'Captive front bolt',(x,.18,.178),.013,.012,pin,8)
  h.cylinder(c,'PowerCON rear blue',( .10,-.08,-.35),.033,.024,blue,12)
  h.cylinder(c,'DMX rear XLR',(-.10,-.08,-.35),.032,.024,metal,12)
  b('Recessed status display',(0,.08,-.348),(.13,.05,.012),black,.003)
  for i in range(4):b('Rubber menu button',(-.048+i*.032,.035,-.357),(.019,.014,.012),rubber,.003)
 else:
  b('Extruded wash bar',(0,0,-.05),(1.5,.16,.22),coat,.018)
  b('Recessed optic bed',(0,0,.066),(1.42,.115,.018),black,.005)
  for i in range(12):
   x=-.66+i*.12
   h.ring(c,'Wash cell collar '+str(i),(x,0,.083),.048,.038,.023,steel,12)
   h.cylinder(c,'Wash LED '+str(i),(x,0,.094),.037,.014,lens,12)
  for y in [-.06,-.02,.02,.06]:b('Extruded heat sink fin',(0,y,-.185),(1.38,.012,.08),steel,.002)
  for x in [-.79,.79]:
   b('End cap',(x,0,-.05),(.065,.19,.25),black,.012)
   b('Mounting bracket',(x,-.12,-.05),(.05,.2,.07),metal,.007)
   b('Foot',(x,-.23,-.05),(.18,.045,.32),steel,.009)
   h.cylinder(c,'Captive bracket knob',(x,0,.1),.029,.025,pin,12)
  h.cylinder(c,'Locking power socket',(.59,0,-.205),.03,.022,blue,12)
  h.cylinder(c,'XLR socket',(-.59,0,-.205),.03,.022,metal,12)

sources=[]
for name,wash in [('LED profile',False),('LED wash bar',True)]:
 c=collection(name);body(c,wash);sources.append(c)
 # Write GLB from the identical evaluated geometry used for the runtime.
 bpy.ops.object.select_all(action='DESELECT')
 for o in c.objects:o.select_set(True)
 bpy.ops.export_scene.gltf(filepath=str(ART/('LedWash.glb' if wash else 'LedSpot.glb')),export_format='GLB',use_selection=True,export_apply=True,export_yup=True)
rig=json.loads((ROOT/'Procedures/theatre_lighting.json').read_text())
installed=collection('Installed fixed stage lighting')
for f in rig['fixtures']:
 direction=Vector(h.e(tuple(b-a for a,b in zip(f['position'],f['target'])))).normalized()
 # Source faces local engine +Z, equivalent Blender -Y.
 rot=Vector((0,-1,0)).rotation_difference(direction).to_matrix().to_4x4()
 transform=Matrix.Translation(Vector(h.e(f['position'])))@rot
 for src in sources[0 if f['kind']=='spot' else 1].objects:
  obj=src.copy();obj.data=src.data;installed.objects.link(obj);obj.matrix_world=transform@src.matrix_world
  obj['fixture_id']=f['id']
 # Real review lights; runtime uses cached Cardinal attenuation, not Cycles.
 data=bpy.data.lights.new(f['label'],'SPOT');data.energy=38000 if f['kind']=='spot' else 14000;data.color=f['color'];data.spot_size=math.radians(f['outer_degrees']*2);data.spot_blend=.55;data.shadow_soft_size=.08
 o=bpy.data.objects.new(f['label'],data);installed.objects.link(o);o.location=Vector(h.e(f['position']))+direction*.32;o.rotation_euler=direction.to_track_quat('-Z','Y').to_euler()
for z in [17,45]:
 o=h.box(installed,'Fixed suspension rail',(0,17.45,z),(38,.18,.18),steel,.025);o['fixture_id']=0
for f in rig['fixtures']:
 if f['kind']=='spot':
  x,y,z=f['position']
  direction=Vector(h.e(tuple(b-a for a,b in zip(f['position'],f['target'])))).normalized()
  rot=Vector((0,-1,0)).rotation_difference(direction).to_matrix().to_4x4()
  transform=Matrix.Translation(Vector(h.e(f['position'])))@rot
  end=transform@Vector(h.e((0,.6,-.1)));start=Vector(h.e((x,17.4,z)));delta=end-start
  bpy.ops.mesh.primitive_cylinder_add(vertices=12,radius=.0225,depth=delta.length,location=(start+end)*.5)
  o=bpy.context.object;o.name='Safety drop rod';o.rotation_euler=delta.to_track_quat('Z','Y').to_euler()
  for c in list(o.users_collection):c.objects.unlink(o)
  installed.objects.link(o);o.data.materials.append(metal);o['fixture_id']=0
rows=[]
deps=bpy.context.evaluated_depsgraph_get()
for obj in installed.objects:
 if obj.type!='MESH':continue
 ev=obj.evaluated_get(deps);m=ev.to_mesh();m.calc_loop_triangles()
 for tri in m.loop_triangles:
  mat=m.materials[tri.material_index];tag=200+obj['fixture_id'] if mat.get('led_lens') else 0
  for index in tri.vertices:
   p=h.engine(ev.matrix_world@m.vertices[index].co)
   rows.append([round(v,7) for v in (*p,*mat['source_rgb'],tag)])
 ev.to_mesh_clear()
assert len(rows)//3<26000,len(rows)//3
packet=dict(schema_version=1,coordinate_system='metres_x_right_y_up_z_front',triangles=len(rows)//3,vertices=rows,rig_sha256=hashlib.sha256((ROOT/'Procedures/theatre_lighting.json').read_bytes()).hexdigest())
(ROOT/'Procedures/Assets/Theatre/stage_lighting_mesh.json').write_text(json.dumps(packet,separators=(',',':'))+'\n')
# Review alongside the actual room and PA. Linked copies leave originals untouched.
for c in sources:
 for o in c.objects:o.hide_render=True;o.hide_set(True)
room=ART.parent/'TheatreInterior.blend'
with bpy.data.libraries.load(str(room),link=False) as (src,dst):dst.objects=[n for n in src.objects if not n.startswith(('Theatre kit camera','Interior softbox'))]
roomcol=collection('Existing venue reference — not exported')
for o in dst.objects:
 if o:
  roomcol.objects.link(o)
  if o.type=='MESH':o.hide_render=False
  if o.type=='CAMERA':o.hide_render=True
camdata=bpy.data.cameras.new('Stage lighting review');cam=bpy.data.objects.new('Stage lighting review',camdata);bpy.context.scene.collection.objects.link(cam)
cam.location=h.e((0,11,7));target=Vector(h.e((0,6,34)));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler();camdata.lens=25;camdata.clip_end=300
s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=24;s.render.resolution_x=1280;s.render.resolution_y=800;s.render.resolution_percentage=100;s.world.color=(.05,.05,.05);s.view_settings.view_transform='AgX';s.render.image_settings.file_format='PNG';s.render.filepath=str(ART/'StageLighting_preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'StageLighting.blend'))
bpy.ops.render.render(write_still=True)
# Equipment close review with a genuine speaker reference.
for o in roomcol.objects:o.hide_render=True
for o in installed.objects:o.hide_render=True
for i,c in enumerate(sources):
 for o in c.objects:o.hide_render=False;o.hide_set(False);o.location.x+=(-.9 if i==0 else .8)
with bpy.data.libraries.load(str(ART.parent/'TheatreHardware.blend'),link=False) as (src,dst):dst.objects=[n for n in src.objects if n.startswith('Cabinet')][:1]
# Studio key/fill for the close review.
for pos,power in [((1,-3,4),1000),((-3,-1,2),750),((0,2,3),1100)]:
 d=bpy.data.lights.new('Kit softbox','AREA');d.energy=power;d.shape='DISK';d.size=3;o=bpy.data.objects.new('Kit softbox',d);s.collection.objects.link(o);o.location=pos;o.rotation_euler=(-o.location).to_track_quat('-Z','Y').to_euler()
cam.location=(2,-3,1.6);cam.rotation_euler=(Vector((0,0,.05))-cam.location).to_track_quat('-Z','Y').to_euler();camdata.type='ORTHO';camdata.ortho_scale=3.8;s.render.filepath=str(ART/'Fixture_preview.png');bpy.ops.render.render(write_still=True)
print('STAGE_LIGHTING_TRIANGLES',len(rows)//3)
