"""Open the selected Liquid Ink study directly, retaining editable geometry."""
import bpy
from pathlib import Path
OUT=Path(__file__).resolve().parent
bpy.ops.wm.open_mainfile(filepath=str(OUT.parent/'DAWWorkshop/DAWClipWorkshop.blend'))
for scene in list(bpy.data.scenes):
    if 'Liquid Ink' not in scene.name:bpy.data.scenes.remove(scene)
view=next(s for s in bpy.data.scenes if s.name.startswith('View / '))
geometry=next(s for s in bpy.data.scenes if s.name.startswith('Edit geometry / '))
view.name='Liquid Ink — DAW preview';geometry.name='Liquid Ink — editable geometry'
bpy.context.window.scene=view
for area in bpy.context.screen.areas:
    if area.type=='VIEW_3D':
        area.spaces.active.camera=view.camera
        area.spaces.active.region_3d.view_perspective='CAMERA'
view.render.filepath=str(OUT/'liquid-ink-in-daw.png')
bpy.ops.render.render(write_still=True)
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'LiquidInkWorkshop.blend'))
print('LIQUID_INK_WORKSHOP_READY',flush=True)
