"""Offline pop-out artwork; reuse the authored piano meshes. Never run at startup."""
import bpy, math
from pathlib import Path
from mathutils import Vector
root=Path(__file__).resolve().parents[2]
out=root/'Art/AudioWorkstation/KeyboardPopout';out.mkdir(parents=True,exist_ok=True)
bpy.ops.wm.open_mainfile(filepath=str(root/'Art/AudioWorkstation/PianoKeyboard/PianoKeyboard.blend'))
white=bpy.data.objects['Ivory C'].data.copy()
black=bpy.data.objects['Ebony 1'].data.copy()
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
def material(name,color,metal=0.):
 m=bpy.data.materials.new(name);m.use_nodes=True
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1);p.inputs['Roughness'].default_value=.26;p.inputs['Metallic'].default_value=metal
 return m
def cube(name,loc,size,mat,bevel):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.name=name;o.dimensions=size
 bpy.ops.object.transform_apply(location=False,rotation=False,scale=True);o.data.materials.append(mat)
 b=o.modifiers.new('Rounded machined edges','BEVEL');b.width=bevel;b.segments=5
 o.modifiers.new('Weighted normals','WEIGHTED_NORMAL');return o
ivory=material('Ivory',(0.84,.81,.70));ebony=material('Ebony',(.009,.011,.014));lit=material('Played jade',(.14,.8,.58),.12)
body=material('Deep walnut',(.036,.024,.019));brass=material('Warm metal',(.3,.2,.08),.65)
case=cube('Chord machine walnut case',(0,0,-.3),(12.2,5.1,.65),body,.22)
buttons=[]
for row in range(3):
 for col in range(9):
  buttons.append(cube(f'Chord {row}-{col}',((col-4)*1.25,(1-row)*1.3,.12),(.94,.94,.28),ivory,.15))
bpy.ops.wm.save_as_mainfile(filepath=str(out/'ChordMachine.blend'))
for o in bpy.context.scene.objects:o.hide_render=True
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=24
scene.render.film_transparent=True;scene.render.image_settings.file_format='PNG';scene.render.image_settings.color_mode='RGBA'
scene.view_settings.view_transform='AgX'
bpy.ops.object.camera_add(location=(0,0,10));camera=bpy.context.object;camera.rotation_euler=(0,0,0);camera.data.type='ORTHO';scene.camera=camera
for loc,power,size in [((-3,4,7),650,5),((4,-2,5),350,4)]:
 bpy.ops.object.light_add(type='AREA',location=loc);o=bpy.context.object;o.data.energy=power;o.data.shape='DISK';o.data.size=size;o.rotation_euler=(Vector((0,0,0))-o.location).to_track_quat('-Z','Y').to_euler()
scene.world.color=(.25,.25,.25)
def render(obj,name,w,h,width,height,mat):
 obj.hide_render=False;obj.location=(0,0,0);obj.data.materials.clear();obj.data.materials.append(mat)
 scene.render.resolution_x=w;scene.render.resolution_y=h;scene.render.resolution_percentage=100;camera.data.ortho_scale=max(width,height)
 scene.render.filepath=str(out/name);bpy.ops.render.render(write_still=True);obj.hide_render=True
button=buttons[0]
render(button,'chord.png',160,160,1.04,1.04,ivory)
render(button,'chord_down.png',160,160,1.04,1.04,lit)
def key(mesh,name,width,height):
 obj=bpy.data.objects.new(name,mesh);bpy.context.collection.objects.link(obj);obj.rotation_euler.z=math.pi/2; bpy.context.view_layer.update()
 bpy.ops.object.select_all(action="DESELECT");obj.select_set(True);bpy.context.view_layer.objects.active=obj;bpy.ops.object.transform_apply(location=False,rotation=True,scale=False)
 # Reuse the existing key mesh and its bevel topology, rotated horizontally.
 obj.dimensions=(width,height,.2);obj.hide_render=True;return obj
w=key(white,'Horizontal ivory',1.,4.9);b=key(black,'Horizontal ebony',.565,3.)
for obj,name,width,height,mat in [(w,'white',1.04,5.0,ivory),(b,'black',.605,3.1,ebony)]:
 render(obj,name+'.png',96,round(96*height/width),width,height,mat)
 render(obj,name+'_down.png',96,round(96*height/width),width,height,lit)
print('Baked keyboard pop-out artwork:',out)

import base64
for p in out.glob("*.png"): p.with_suffix(".b64").write_text(base64.b64encode(p.read_bytes()).decode())

import json
(out/"manifest.json").write_text(json.dumps({"schema_version":1,"offline_only":True,"model":"ChordMachine.blend","piano_source":"../PianoKeyboard/PianoKeyboard.blend","images":["chord.png","chord_down.png","white.png","white_down.png","black.png","black_down.png"]},indent=2)+"\n")
