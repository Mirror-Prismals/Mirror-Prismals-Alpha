"""Render the faithful front view and a separate detached-contact detail."""
from pathlib import Path
import math
import bpy
from mathutils import Vector

root=Path(__file__).resolve().parent;scene=bpy.context.scene
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='METAL';prefs.get_devices()
    if any(d.type=='METAL' for d in prefs.devices):
        for d in prefs.devices:d.use=d.type=='METAL'
        scene.cycles.device='GPU'
except Exception as error:print('Using default render device:',error)
scene.render.engine='CYCLES';scene.render.filepath=str(root/'EdisonHardware_preview.png')
bpy.ops.render.render(write_still=True)
# Display the back of the plug next to the open socket. Do not save this pose.
for obj in bpy.data.collections['02_Connected_Socket_Preview_Copy'].objects:obj.hide_render=True
bpy.data.objects['EdisonPlug_Cable'].hide_render=True
plug=bpy.data.objects['EdisonPlug'];plug.location=(.018,.055,.072);plug.rotation_euler=(math.pi,0,0)
cam=scene.camera;cam.location=(.09,-.10,.20)
cam.rotation_euler=(Vector((-.020,.055,.040))-cam.location).to_track_quat('-Z','Y').to_euler()
cam.data.ortho_scale=.18
scene.render.resolution_x,scene.render.resolution_y=1400,1050
scene.render.filepath=str(root/'EdisonHardware_contacts.png');bpy.ops.render.render(write_still=True)
print('EDISON_HARDWARE_PREVIEWS_OK')
