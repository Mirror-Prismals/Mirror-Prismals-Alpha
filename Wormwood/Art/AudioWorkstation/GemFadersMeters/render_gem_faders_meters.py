"""Render the saved kit with its optical materials; does not alter the .blend."""
from pathlib import Path
import bpy

root=Path(__file__).resolve().parent
scene=bpy.context.scene
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='METAL';prefs.get_devices()
    if any(d.type=='METAL' for d in prefs.devices):
        for d in prefs.devices:d.use=d.type=='METAL'
        scene.cycles.device='GPU'
except Exception as error:
    print('Using default render device:',error)
scene.render.engine='CYCLES'
scene.render.filepath=str(root/'GemFadersMeters_preview.png')
bpy.ops.render.render(write_still=True)
print('GEM_FADERS_METERS_PREVIEW_OK')
