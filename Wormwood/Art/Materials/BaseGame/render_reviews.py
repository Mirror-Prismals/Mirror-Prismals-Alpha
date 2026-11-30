"""Render representative finished surfaces without modifying source files."""
from pathlib import Path
import bpy,math,os
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[3];OUT=Path(__file__).resolve().parent/'Previews';OUT.mkdir(exist_ok=True)
for name,relative in [('shovel','Art/Tools/Shovel.blend'),('crafting','Art/Crafting/Crafting.blend'),('fern','Art/Understory/christmas_fern_01.blend'),('stone','Art/Understory/shale_01.blend')]:
 if os.environ.get('WORMWOOD_ART_REVIEW') and os.environ['WORMWOOD_ART_REVIEW']!=name:continue
 bpy.ops.wm.open_mainfile(filepath=str(ROOT/relative),load_ui=False,use_scripts=False)
 meshes=[o for o in bpy.data.objects if o.type=='MESH' and not any(t in o.name.lower() for t in ['floor','ground','studio']) and not any(m and any(t in m.name.lower() for t in ['review floor','studio floor']) for m in o.data.materials)]
 if not meshes:continue
 for o in meshes:
  if o.name not in bpy.context.scene.objects:bpy.context.scene.collection.objects.link(o)
 if not any(m and m.get('base_game_surface_revision') for o in meshes for m in o.data.materials):
  print('REVIEW_PENDING',name,flush=True);continue
 for o in bpy.context.scene.objects:
  if o.type in ['MESH','LIGHT']:o.hide_render=True
 for o in meshes:o.hide_render=False
 points=[o.matrix_world@Vector(c) for o in meshes for c in o.bound_box]
 lo=Vector(tuple(min(p[i] for p in points) for i in range(3)));hi=Vector(tuple(max(p[i] for p in points) for i in range(3)));center=(lo+hi)/2;radius=max(hi-lo)*.70
 d=bpy.data.cameras.new('Material review');cam=bpy.data.objects.new(d.name,d);bpy.context.scene.collection.objects.link(cam)
 cam.location=center+Vector((1.2,1.7,2.5) if name=='shovel' else (1.3,-2,1.1))*radius;cam.rotation_euler=(center-cam.location).to_track_quat('-Z','Y').to_euler();d.type='ORTHO';d.ortho_scale=radius*2.5;d.clip_end=10000
 for xyz,power,size in [((-1,-2,3),600,2),((2,1,2),400,2),((1,-2,0),150,2)]:
  d=bpy.data.lights.new('Material review light','AREA');d.energy=power*radius*radius;d.size=size*radius;o=bpy.data.objects.new(d.name,d);bpy.context.scene.collection.objects.link(o);o.location=center+Vector(xyz)*radius;o.rotation_euler=(center-o.location).to_track_quat('-Z','Y').to_euler()
 s=bpy.context.scene;s.camera=cam;s.render.engine='CYCLES';s.cycles.samples=16;s.render.resolution_x=700;s.render.resolution_y=700;s.render.resolution_percentage=100;s.render.image_settings.file_format='PNG';s.render.filepath=str(OUT/(name+'.png'));s.world=s.world or bpy.data.worlds.new('Material review world');s.world.color=(.2,.2,.2);s.view_settings.view_transform='AgX';bpy.ops.render.render(write_still=True)
 print('REVIEW_RENDERED',name,flush=True)
