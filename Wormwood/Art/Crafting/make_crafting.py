"""Blender-authored cave jar, plank recipe sheet and individual timber plank.
Run Blender --background --factory-startup --python Art/Crafting/make_crafting.py.
Blender Z-up is exported to engine Y-up; meshes are metric, origin at ground.
"""
import bpy, json, math
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
def mat(name,color):
    m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
    m.node_tree.nodes['Principled BSDF'].inputs['Base Color'].default_value=(*color,1)
    m.node_tree.nodes['Principled BSDF'].inputs['Roughness'].default_value=.65
    return m
clay=mat('Ochre fired clay',(.39,.19,.085));rim=mat('Glazed dark lip',(.17,.10,.065))
blue=mat('Indigo blueprint paper',(.045,.16,.36));ink=mat('Ivory recipe ink',(.85,.91,.87))
wood=mat('Fresh split honey timber',(.62,.38,.15));grain=mat('Timber grain',(.31,.15,.055))
models={}
def cube(name,loc,scale,m,bevel=0):
    bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.scale=scale
    bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(m)
    if bevel:
        mod=o.modifiers.new('Soft worked edges','BEVEL');mod.width=bevel;mod.segments=2
        bpy.context.view_layer.objects.active=o;bpy.ops.object.modifier_apply(modifier=mod.name)
    return o
def begin(name):
    col=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(col);return col
def finish(kind,objects,col):
    verts=[];deps=bpy.context.evaluated_depsgraph_get()
    for o in objects:
        for old in list(o.users_collection):old.objects.unlink(o)
        col.objects.link(o)
        e=o.evaluated_get(deps);me=e.to_mesh();me.calc_loop_triangles()
        for tri in me.loop_triangles:
            m=me.materials[tri.material_index];c=list(m.diffuse_color[:3])
            for i in tri.vertices:
                p=o.matrix_world@me.vertices[i].co;verts.append([p.x,p.z,-p.y,*c])
        e.to_mesh_clear()
    models[kind]={'vertices':verts}
col=begin('Cave blueprint jar');objects=[]
# Closed bottom and an open mouth; the inside wall is modeled explicitly.
profile=[(0,0),(.17,0),(.22,.05),(.26,.22),(.24,.40),(.15,.51),(.15,.56),(.12,.56),(.12,.51),(.21,.39),(.23,.22),(.19,.07),(0,.07)]
v=[];f=[];n=24
for rad,z in profile:
    for i in range(n):a=2*math.pi*i/n;v.append((rad*math.cos(a),rad*math.sin(a),z))
for j in range(len(profile)-1):
    for i in range(n):f.append((j*n+i,j*n+(i+1)%n,(j+1)*n+(i+1)%n,(j+1)*n+i))
me=bpy.data.meshes.new('Hollow pottery');me.from_pydata(v,[],f);me.materials.append(clay);me.materials.append(rim)
o=bpy.data.objects.new('Hand thrown jar',me);bpy.context.collection.objects.link(o)
for face in me.polygons:
    if 5*n<=face.index<8*n:face.material_index=1
objects.append(o)
objects.append(cube('Rolled indigo plan peeking out',(0,0,.48),(.09,.09,.23),blue,.012))
finish('jar',objects,col)
col=begin('Plank blueprint');objects=[cube('Indigo ground sheet',(0,0,.008),(.66,.46,.012),blue,.007)]
for x in [-.303,.303]:objects.append(cube('Paper border',(x,0,.015),(.006,.414,.002),ink))
for y in [-.202,.202]:objects.append(cube('Paper border',(0,y,.015),(.606,.006,.002),ink))
# A literal diagram of the six planks, with a log input pictogram.
for row in range(3):
    for side in [-1,1]:objects.append(cube('Plank recipe drawing',(side*.115,-.10+row*.075,.016),(.19,.037,.002),ink))
objects.append(cube('Log requirement symbol',(0,.148,.016),(.37,.025,.002),wood))
finish('blueprint',objects,col)
col=begin('Individual timber plank');objects=[cube('Split plank',(0,0,.045),(.25,1.15,.09),wood,.008)]
for i in range(5):objects.append(cube('Long grain',(-.095+i*.047,.015*math.sin(i),.091),(.0025,.97-.05*(i%2),.001),grain))
finish('plank',objects,col)
out=ROOT/'Procedures/Assets/Crafting';out.mkdir(parents=True,exist_ok=True)
(out/'crafting_mesh.json').write_text(json.dumps({'schema_version':1,'models':models},separators=(',',':')))
# Lay out the masters for a single review image; export above retains local origins.
for i,col in enumerate([bpy.data.collections['Cave blueprint jar'],bpy.data.collections['Plank blueprint'],bpy.data.collections['Individual timber plank']]):
    for o in col.objects:o.location.x+=(i-1)*1.3
bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.015));bpy.context.object.data.materials.append(mat('Review floor',(.13,.15,.18)))
bpy.ops.object.camera_add(location=(2.8,-4.5,3.2));cam=bpy.context.object
from mathutils import Vector
cam.rotation_euler=(Vector((0,0,.15))-cam.location).to_track_quat('-Z','Y').to_euler();bpy.context.scene.camera=cam;cam.data.type='ORTHO';cam.data.ortho_scale=4.7
bpy.ops.object.light_add(type='AREA',location=(0,-2,5));bpy.context.object.data.energy=700;bpy.context.object.data.shape='DISK';bpy.context.object.data.size=4
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=24;scene.render.resolution_x=1000;scene.render.resolution_y=650;scene.render.resolution_percentage=100
scene.world.color=(.25,.25,.25);scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ROOT/'Art/Crafting/review.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Art/Crafting/Crafting.blend'));bpy.ops.render.render(write_still=True)
