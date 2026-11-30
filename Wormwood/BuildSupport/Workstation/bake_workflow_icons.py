"""Offline Blender export of approved workflow objects; never run at startup.
Run: Blender -b --python BuildSupport/Workstation/bake_workflow_icons.py
Then run pack_workflow_icons.py with Blender to pack the runtime image bank.
"""
import bpy, os, json
from mathutils import Vector
from bpy_extras.object_utils import world_to_camera_view
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'Art/AudioWorkstation/Baked/WorkflowIcons'
specs=[('workflow-concepts.blend', [(-2.35,1.85),(2.35,1.85),(-2.35,-2.35),(2.35,-2.35)],['loop','learn','drum_rack','faders']),('remaining-concepts.blend',[((i%4-1.5)*3.65,(1.5-i//4)*3.45) for i in range(13)],['follow','audio_rays','keyboard','input_monitoring','meters','arming','theatre','headset_view','settings','load','save','origami','noise_canceling'])]
entries=[]
for filename,centers,names in specs:
 bpy.ops.wm.open_mainfile(filepath=str(ROOT/'Art/AudioWorkstation/WorkflowIcons/Source'/filename))
 s=bpy.context.scene; groups=[[] for _ in centers]
 for o in s.objects:
  if o.type in ('LIGHT','CAMERA'): continue
  if o.type=='FONT' or o.name.endswith(' tile') or o.name.endswith('display tile') or o.name in ('Studio floor',):o.hide_render=True;continue
  corners=[o.matrix_world@Vector(v) for v in o.bound_box]; c=sum(corners,Vector())/8
  idx=min(range(len(centers)),key=lambda j:(c.x-centers[j][0])**2+(c.y-centers[j][1])**2)
  groups[idx].append(o)
 # Atlas renders preserve the approved viewpoint and materials, without tiles.
 s.render.film_transparent=True; s.cycles.samples=32
 s.render.resolution_x=2304;s.render.resolution_y=2304;s.render.resolution_percentage=100
 atlas=filename.replace('.blend','-atlas.png');s.render.filepath=str(OUT/atlas)
 s.render.image_settings.color_mode='RGBA'
 bpy.context.view_layer.update()
 for name,objects in zip(names,groups):
  coords=[world_to_camera_view(s,s.camera,o.matrix_world@Vector(v)) for o in objects for v in o.bound_box]
  lo=[min(v.x for v in coords),min(v.y for v in coords)]; hi=[max(v.x for v in coords),max(v.y for v in coords)]
  entries.append(dict(name=name,atlas=atlas,bounds=[lo[0],1-hi[1],hi[0],1-lo[1]]))
 bpy.ops.render.render(write_still=True)
(OUT/'export.json').write_text(json.dumps(entries,indent=2))
