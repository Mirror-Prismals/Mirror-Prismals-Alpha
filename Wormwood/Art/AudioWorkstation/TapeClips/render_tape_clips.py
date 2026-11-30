"""Render magnetic tape material and a close detail from the saved master."""
from pathlib import Path
import bpy
from mathutils import Vector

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
scene.render.filepath=str(root/'TapeClips_preview.png');bpy.ops.render.render(write_still=True)
# End-lift detail exposes the thin backing and perforations without altering
# the reusable saved file or its flat GLB defaults.
cam=scene.camera
cam.location=(.16,-.19,.16)
target=Vector((.055,-.085,.006))
cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler()
cam.data.ortho_scale=.13
scene.render.resolution_x,scene.render.resolution_y=1200,900
scene.render.filepath=str(root/'TapeClips_detail.png');bpy.ops.render.render(write_still=True)
print('TAPE_CLIP_PREVIEWS_OK')
