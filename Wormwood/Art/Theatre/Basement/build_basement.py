"""Editable Blender counterpart of the base theatre service halls and plate room.
The runtime still owns movement, excavation and acoustic geometry.
"""
from pathlib import Path
import bpy, math, json, hashlib, os
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[3];HERE=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
col=bpy.data.collections.new('Basement architecture and plate hardware');bpy.context.scene.collection.children.link(col)
colors={};materials={}
def mat(name,rgb,metal=0,scale=40,bump=.0005):
 m=bpy.data.materials.new(name);m.use_nodes=True;m.diffuse_color=(*rgb,1);n=m.node_tree.nodes;l=m.node_tree.links;p=n.get('Principled BSDF');p.inputs['Base Color'].default_value=(*rgb,1);p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=.36 if metal else .83
 noise=n.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=scale;noise.inputs['Detail'].default_value=3
 ramp=n.new('ShaderNodeValToRGB');ramp.color_ramp.elements[0].color=(*(c*.83 for c in rgb),1);ramp.color_ramp.elements[1].color=(*(min(c*1.12,1) for c in rgb),1)
 l.new(noise.outputs['Fac'],ramp.inputs[0]);l.new(ramp.outputs['Color'],p.inputs['Base Color'])
 normal=n.new('ShaderNodeBump');normal.inputs['Distance'].default_value=bump;l.new(noise.outputs['Fac'],normal.inputs['Height']);l.new(normal.outputs['Normal'],p.inputs['Normal'])
 colors[name]=rgb;materials[name]=m;return m
stone=mat('Honed service-floor concrete',(.34,.36,.38),scale=12,bump=.0007)
wall=mat('Warm mineral wall finish',(.53,.51,.46),scale=24,bump=.0003)
dark=mat('Graphite powder-coated frame',(.12,.14,.15),scale=110,bump=.00005)
steel=mat('Brushed plate steel',(.59,.62,.65),.87,220,.00002)
brass=mat('Satin brass safety rails',(.65,.52,.30),.7,100,.00002)
black=mat('Flexible cable rubber',(.06,.07,.07),scale=100,bump=.0001)
light=mat('Warm luminaire diffuser',(.94,.85,.64),scale=40,bump=0)
p=light.node_tree.nodes.get('Principled BSDF');p.inputs['Emission Color'].default_value=(.94,.85,.64,1);p.inputs['Emission Strength'].default_value=.3
cyan=mat('Cyan service indicators',(.22,.58,.61),scale=40,bump=0)
def e(p):return(p[0],-p[2],p[1])
def own(o,m):
 for c in list(o.users_collection):c.objects.unlink(o)
 col.objects.link(o);o.data.materials.append(m);return o

def box(name,center,size,m,bevel=0):
 bpy.ops.mesh.primitive_cube_add(size=1,location=e(center));o=bpy.context.object;o.name=name;o.dimensions=(size[0],size[2],size[1]);bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
 if bevel:
  mod=o.modifiers.new('Manufactured edge','BEVEL');mod.width=bevel;mod.segments=2;bpy.ops.object.modifier_apply(modifier=mod.name)
 return own(o,m)
def slab(name,lo,hi,m):return box(name,[(a+b)/2 for a,b in zip(lo,hi)],[b-a for a,b in zip(lo,hi)],m)
def beam(name,a,b,width,m):
 a,b=Vector(e(a)),Vector(e(b));d=b-a;bpy.ops.mesh.primitive_cylinder_add(vertices=12,radius=width/2,depth=d.length,location=(a+b)/2);o=bpy.context.object;o.name=name;o.rotation_euler=d.to_track_quat('Z','Y').to_euler();return own(o,m)
F=-6.
for x,z in [([36,40],[-36,72]),([-2,36],[68,72]),([30,36],[11,15]),([14,30],[4,22])]:
 slab('Concrete service floor',[x[0],F-.35,z[0]],[x[1],F,z[1]],stone)
 slab('Service ceiling',[x[0],-.75,z[0]],[x[1],-.65,z[1]],wall)
for x,z in [(35.8,[-36,11]),(35.8,[15,68]),(40.2,[-60,72])]:slab('East corridor wall',[x-.2,F,z[0]],[x+.2,-.4,z[1]],wall)
for lo,hi in [([35.6,F,-60],[36,.25,-36]),([40,-.4,-60],[40.4,.25,-36]),([-2.4,F,67.6],[-2,-.4,72.4]),([-2,F,72],[40.4,-.4,72.4]),([2,F,67.6],[36,-.4,68]),([13.6,F,3.6],[14,-.4,22.4]),([14,F,3.6],[30.4,-.4,4]),([14,F,22],[30.4,-.4,22.4]),([-2,2.65,49.3],[2,3,54])]:slab('Basement wall or landing',lo,hi,wall)
for z in [10.6,15]:slab('Plate room access wall',[30,F,z],[36,-.4,z+.4],wall)
for z in [[4,11],[15,22]]:slab('Plate room east wall',[30,F,z[0]],[30.4,-.4,z[1]],wall)
for x in [-2.4,2]:slab('Backstage stair retaining wall',[x,F,50.6],[x+.4,3.3,68],wall)
def stairs(x,z,y,count):
 for i in range(count):
  top=y[0]+(y[1]-y[0])*i/(count-1);za=z[0]+(z[1]-z[0])*i/count;zb=z[0]+(z[1]-z[0])*(i+1)/count
  slab('Concrete stair tread',[x[0],F-.35,za],[x[1],top,zb],stone)
  box('Anti-slip brass nosing',[(x[0]+x[1])/2,top+.005,za+.025],[x[1]-x[0],.01,.05],brass)
 for side in [x[0]-.18,x[1]+.18]:
  beam('Continuous handrail',[side,y[0]+1.05,z[0]],[side,y[1]+1.05,z[1]],.065,brass)
  for i in range(9):
   t=i/8;yy=y[0]+(y[1]-y[0])*t;zz=z[0]+(z[1]-z[0])*t;beam('Rail stanchion',[side,yy,zz],[side,yy+1.05,zz],.04,steel)
stairs([36,40],[-60,-36],[0,F],33)
stairs([-2,2],[54,72],[3,F],49)
for z in [-30,-10,10,30,50,68]:
 box('Recessed service light',[38,-.82,z],[1.4,.1,.32],light,.01)
 box('Cyan route marker',[39.985,-5.35,z],[.025,.1,2],cyan)
for x in [18,26]:box('Plate room ceiling light',[x,-.82,13],[1.6,.1,.5],light,.01)
box('Two metre resonating steel plate',[22,-4.35,10],[2,1,.0005],steel)
for x in [20.84,23.16]:
 slab('Plate support upright',[x-.035,F,9.97],[x+.035,-3.58,10.03],dark)
 slab('Plate stand foot',[x-.35,F,9.65],[x+.35,F+.065,10.35],dark)
for y in [-4.98,-3.72]:slab('Plate support crossrail',[20.8,y-.035,9.965],[23.2,y+.035,10.035],dark)
# Helical springs replace the four straight visual links; contact remains native.
for x in [21,23]:
 for y in [-4.85,-3.85]:
  a=Vector((x,y,10));b=a+Vector((-.16 if x<22 else .16,-.13 if y<-4.3 else .13,0));d=b-a;side=Vector((-d.y,d.x,0)).normalized()
  points=[a+d*t+side*(.014*math.sin(t*math.tau*7))+Vector((0,0,.014*math.cos(t*math.tau*7))) for t in [i/64 for i in range(65)]]
  curve=bpy.data.curves.new('Plate suspension spring','CURVE');curve.dimensions='3D';curve.bevel_depth=.003;curve.bevel_resolution=1;sp=curve.splines.new('POLY');sp.points.add(len(points)-1)
  for p,q in zip(sp.points,points):p.co=(*e(q),1)
  o=bpy.data.objects.new('Plate suspension spring',curve);col.objects.link(o);curve.materials.append(brass);bpy.context.view_layer.objects.active=o;o.select_set(True);bpy.ops.object.convert(target='MESH');o.select_set(False)
box('Contact driver puck',[21.834,-4.469,9.97],[.11,.11,.045],dark,.008)
beam('Driver signal cable',[21.834,-4.469,9.93],[21.46,-5.9,9.8],.012,black)
box('Wireless send return enclosure',[29.75,-4.4,17],[.45,.9,.3],dark,.025)
for y in [-4.2,-4.5]:box('Wireless signal meter',[29.75,y,17.16],[.26,.06,.015],cyan,.004)
# Preserve per-object names in Blender; serialize the evaluated visible model.
rows=[];parts=[];deps=bpy.context.evaluated_depsgraph_get()
for o in col.objects:
 if o.type!='MESH':continue
 ev=o.evaluated_get(deps);me=ev.to_mesh();me.calc_loop_triangles();start=len(rows)
 for tri in me.loop_triangles:
  m=me.materials[tri.material_index];rgb=colors[m.name]
  for vi in tri.vertices:
   p=ev.matrix_world@me.vertices[vi].co;pos=(p.x,p.z,-p.y);grain=.96+.04*math.sin(pos[0]*23+pos[1]*37+pos[2]*17)
   rows.append([round(float(v),7) for v in (*pos,*(c*grain for c in rgb),0)])
 parts.append({'name':o.name,'start':start,'count':len(rows)-start});ev.to_mesh_clear()
assert len(rows)<90000
asset=ROOT/'Procedures/Assets/Theatre/basement_visual.json';asset.write_text(json.dumps({'schema_version':1,'parts':parts,'vertices':rows},separators=(',',':'))+'\n')
bpy.ops.object.select_all(action='DESELECT')
for o in col.objects:o.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(HERE/'Basement.glb'),export_format='GLB',use_selection=True)
# Cutaway studio; saved source retains complete architecture but hides ceilings in render.
for o in col.objects:
 if o.name.startswith('Service ceiling'):o.hide_render=True
camd=bpy.data.cameras.new('Plate room material review');cam=bpy.data.objects.new(camd.name,camd);bpy.context.scene.collection.objects.link(cam)
cam.location=e((27,-1,20));target=Vector(e((22,-4.5,10)));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler();camd.lens=32
s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=24;s.render.resolution_x=1100;s.render.resolution_y=800;s.render.resolution_percentage=100;s.world.color=(.25,.25,.25)
for p in [(18,-1,13),(26,-1,13),(22,-2,18)]:
 d=bpy.data.lights.new('Room light','AREA');d.energy=600;d.size=4;o=bpy.data.objects.new(d.name,d);bpy.context.scene.collection.objects.link(o);o.location=e(p)
s.render.image_settings.file_format='PNG';s.render.filepath=str(HERE/'Basement-preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(HERE/'Basement.blend'))
if os.environ.get('WORMWOOD_SKIP_PREVIEWS')!='1':bpy.ops.render.render(write_still=True)
(HERE/'manifest.json').write_text(json.dumps({'triangles':len(rows)//3,'objects':len(parts),'runtime_sha256':hashlib.sha256(asset.read_bytes()).hexdigest(),'source_contract':'Theatre/Basement.rs; visuals only, native contact/acoustic geometry preserved'},indent=2)+'\n')
print('BASEMENT_EXPORTED',len(rows)//3)
