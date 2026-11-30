"""Render all monitoring states and an optical close-up from the saved master."""
from pathlib import Path
import importlib.util
import bpy
from mathutils import Vector

root=Path(__file__).resolve().parent;scene=bpy.context.scene
spec=importlib.util.spec_from_file_location('monitor_checks',root/'make_input_monitor.py')
checks=importlib.util.module_from_spec(spec);spec.loader.exec_module(checks)
for name in ('InputMonitor_Off','InputMonitor_Auto','InputMonitor_In'):
    checks.check_states(bpy.data.objects[name])
print('INPUT_MONITOR_SAVED_DRIVERS_OK')
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='METAL';prefs.get_devices()
    if any(d.type=='METAL' for d in prefs.devices):
        for d in prefs.devices:d.use=d.type=='METAL'
        scene.cycles.device='GPU'
except Exception as error:print('Using default render device:',error)
scene.render.engine='CYCLES';scene.render.filepath=str(root/'InputMonitor_preview.png')
bpy.ops.render.render(write_still=True)
for name in ('InputMonitor_Off','InputMonitor_In'):
    for obj in bpy.data.collections[name].objects:obj.hide_render=True
camera=scene.camera;camera.location=(.07,-.045,.23)
target=Vector((0,-.003,.025));camera.rotation_euler=(target-camera.location).to_track_quat('-Z','Y').to_euler()
camera.data.ortho_scale=.092
scene.render.resolution_x,scene.render.resolution_y=1400,1200
scene.render.filepath=str(root/'InputMonitor_detail.png');bpy.ops.render.render(write_still=True)
print('INPUT_MONITOR_PREVIEWS_OK')
