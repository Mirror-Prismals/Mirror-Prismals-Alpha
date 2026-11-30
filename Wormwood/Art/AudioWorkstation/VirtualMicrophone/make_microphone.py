"""Blender-authored walnut/brass cardioid stage microphone. Metres, Y up, -Z pickup."""
import bpy, json, math
from pathlib import Path
from mathutils import Vector
ART=Path(__file__).resolve().parent
ROOT=ART.parents[2]
OUT=ROOT/'Procedures/Assets/VirtualMicrophone'
OUT.mkdir(parents=True,exist_ok=True)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
parts=[]
def mat(name,color,metal=0,rough=.4):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough
 return m
walnut=mat('Theatre walnut',(.18,.075,.035),0,.32)
metal=mat('Graphite satin metal',(.055,.065,.075),.8,.28)
brass=mat('Warm brushed brass',(.46,.27,.095),.8,.3)
black=mat('Recessed grille',(.012,.015,.02),.3,.6)
violet=mat('Violet glass VM1',(.29,.065,.48),.35,.22)
def cyl(name,radius,depth,loc,material,vertices=32):
 bpy.ops.mesh.primitive_cylinder_add(vertices=vertices,radius=radius,depth=depth,location=loc)
 o=bpy.context.object;o.name=name;o.data.materials.append(material);parts.append(o);return o
def box(name,loc,size,material,bevel=0):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=size
 bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(material)
 if bevel:
  mod=o.modifiers.new('Machined shoulders','BEVEL');mod.width=bevel;mod.segments=3
 parts.append(o);return o
# Blender Z up, +Y faces audience: engine coordinates are (x,z,-y).
cyl('Weighted walnut foot',.17,.04,(0,0,.025),walnut,48)
cyl('Brass foot rim',.174,.009,(0,0,.017),brass,48)
cyl('Stand socket',.035,.075,(0,0,.075),metal)
cyl('Lower telescopic stand',.012,.76,(0,0,.47),metal,20)
cyl('Height locking collar',.024,.055,(0,0,.86),brass,24)
cyl('Upper telescopic stand',.009,.55,(0,0,1.14),metal,16)
cyl('Capsule mount',.023,.055,(0,0,1.423),brass)
box('Walnut capsule housing',(0,0,1.55),(.085,.06,.195),walnut,.012)
box('Dark front grille',(0,.034,1.55),(.067,.012,.157),black,.009)
box('Dark rear grille',(0,-.034,1.55),(.067,.012,.157),black,.009)
for sign in [-1,1]:
 for i in range(12):
  box(f'Brass grille rib {sign} {i}',(0,sign*.042,1.481+i*.0125),(.071,.005,.0028),brass)
for x in [-.037,.037]:box('Grille side rail',(x,.042,1.55),(.004,.006,.16),brass,.001)
box('VM1 violet jewel',(0,.035,1.445),(.016,.009,.012),violet,.003)
# A small strain relief and cable loop make the hardware read as a microphone.
for i in range(24):
 a=math.tau*i/24;b=math.tau*(i+1)/24
 p=Vector((.047*math.cos(a),-.024,.105+.047*math.sin(a)));q=Vector((.047*math.cos(b),-.024,.105+.047*math.sin(b)))
 o=cyl('Cable loop',.0025,(q-p).length,(p+q)/2,black,6);o.rotation_euler=(q-p).to_track_quat('Z','Y').to_euler()
# Export evaluated exact geometry used by the engine; preview furniture excluded.
vertices=[];components=[];deps=bpy.context.evaluated_depsgraph_get()
for o in parts:
 e=o.evaluated_get(deps);mesh=e.to_mesh();mesh.calc_loop_triangles();start=len(vertices)
 color=list(o.data.materials[0].diffuse_color[:3])
 for t in mesh.loop_triangles:
  for i in t.vertices:
   p=e.matrix_world@mesh.vertices[i].co;vertices.append([round(p.x,6),round(p.z,6),round(-p.y,6),*color])
 components.append({'name':o.name,'first_vertex':start,'vertex_count':len(vertices)-start});e.to_mesh_clear()
assert len(vertices)<=15000,len(vertices)
(OUT/'microphone_mesh.json').write_text(json.dumps({'schema_version':1,'coordinate_system':'metres_x_right_y_up_z_front','capsule_local':[0,1.55,0],'forward':[0,0,-1],'vertices':vertices,'components':components},separators=(',',':')))
bpy.ops.object.select_all(action='DESELECT')
for o in parts:o.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(ART/'Microphone.glb'),use_selection=True,export_format='GLB')
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=32
scene.render.resolution_x=700;scene.render.resolution_y=850;scene.render.resolution_percentage=100
scene.world.color=(.18,.18,.18)
def aim(o,p):o.rotation_euler=(Vector(p)-o.location).to_track_quat('-Z','Y').to_euler()
bpy.ops.object.camera_add(location=(2.1,3.2,2.05));scene.camera=bpy.context.object;aim(scene.camera,(0,0,.83));scene.camera.data.type='ORTHO';scene.camera.data.ortho_scale=1.95
for p,power,size in [((2,3,4),450,3),((-2,1,2),350,2),((0,-2,3),600,2)]:
 bpy.ops.object.light_add(type='AREA',location=p);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size;aim(o,(0,0,.9))
scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ART/'Preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Microphone.blend'))
bpy.ops.render.render(write_still=True)
print('MICROPHONE_TRIANGLES',len(vertices)//3)
