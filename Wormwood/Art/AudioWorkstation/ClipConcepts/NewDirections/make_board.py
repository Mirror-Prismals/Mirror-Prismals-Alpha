import bpy
from pathlib import Path
from mathutils import Vector
O=Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
s=bpy.context.scene;s.render.engine='CYCLES';s.cycles.samples=1;s.view_settings.view_transform='Standard';s.world.color=(0,0,0)
s.render.resolution_x=1920;s.render.resolution_y=1440;s.render.resolution_percentage=100
font=bpy.data.fonts.load('/System/Library/Fonts/Supplemental/Arial.ttf')
def emission(name,color):
 m=bpy.data.materials.new(name);m.use_nodes=True;n=m.node_tree.nodes;n.clear();e=n.new('ShaderNodeEmission');e.inputs[0].default_value=(*color,1);out=n.new('ShaderNodeOutputMaterial');m.node_tree.links.new(e.outputs[0],out.inputs[0]);return m
bg=emission('Backdrop',(.017,.019,.025));ink=emission('Titles',(.85,.80,.72));sub=emission('Captions',(.43,.45,.49))
bpy.ops.mesh.primitive_plane_add(size=2);o=bpy.context.object;o.scale=(11,9,1);o.data.materials.append(bg)
def text(body,x,y,size,mat):
 d=bpy.data.curves.new(body,'FONT');d.body=body;d.size=size;d.font=font;d.align_y='TOP';o=bpy.data.objects.new(body,d);s.collection.objects.link(o);o.location=(x,y,.05);o.data.materials.append(mat)
text('CLIP MATERIAL STUDIES',-9.55,7.14,.4,ink);text('Four different directions  /  Blender concepts',-9.55,6.60,.22,sub)
items=[('01-liquid-ink.png','01   LIQUID INK','Iridescent liquid metal in a glazed porcelain basin.'),('02-woven-signal.png','02   WOVEN SIGNAL','Copper-to-olive embroidery on a dark woven ribbon.'),('03-ember-cut.png','03   EMBER CUT','A warm metal core revealed through volcanic stone.'),('04-paper-current.png','04   PAPER CURRENT','Stacked paper contours on a curled cotton sheet.')]
for i,(path,title,caption) in enumerate(items):
 x=-4.85 if i%2==0 else 4.85;y=3.35 if i<2 else -3.45
 bpy.ops.mesh.primitive_plane_add(size=2,location=(x,y,.02));p=bpy.context.object;p.scale=(4.65,2.90625,1)
 m=bpy.data.materials.new(title);m.use_nodes=True;n=m.node_tree.nodes;n.clear();im=n.new('ShaderNodeTexImage');im.image=bpy.data.images.load(str(O/path));e=n.new('ShaderNodeEmission');out=n.new('ShaderNodeOutputMaterial');m.node_tree.links.new(im.outputs['Color'],e.inputs[0]);m.node_tree.links.new(e.outputs[0],out.inputs[0]);p.data.materials.append(m)
 text(title,x-4.65,y-3.05,.29,ink);text(caption,x-4.65,y-3.49,.185,sub)
bpy.ops.object.camera_add(location=(0,0,20));s.camera=bpy.context.object;s.camera.data.type='ORTHO';s.camera.data.ortho_scale=20
s.render.image_settings.file_format='PNG';s.render.filepath=str(O/'comparison.png');bpy.ops.render.render(write_still=True)
