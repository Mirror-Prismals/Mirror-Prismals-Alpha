"""Render the single crosswalk button in armed, tracking and dormant states."""
from pathlib import Path
import importlib.util
import bpy

root=Path(__file__).resolve().parent;scene=bpy.context.scene;button=bpy.data.objects['CrosswalkArming']
spec=importlib.util.spec_from_file_location('crosswalk_checks',root/'make_crosswalk_arming.py')
checks=importlib.util.module_from_spec(spec);spec.loader.exec_module(checks)
checks.check_states(button);print('CROSSWALK_SAVED_DRIVERS_OK')
try:
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='METAL';prefs.get_devices()
    if any(d.type=='METAL' for d in prefs.devices):
        for d in prefs.devices:d.use=d.type=='METAL'
        scene.cycles.device='GPU'
except Exception as error:print('Using default render device:',error)
scene.render.engine='CYCLES'
for mode,name in [(2,'armed'),(1,'tracking'),(0,'dormant')]:
    button['arming_mode']=mode;button['recording']=False;button.update_tag();scene.frame_set(1);bpy.context.view_layer.update()
    scene.render.filepath=str(root/f'CrosswalkArming_{name}.png');bpy.ops.render.render(write_still=True)
print('CROSSWALK_ARMING_PREVIEWS_OK')
