"""Render the saved Blender panel kit, then an opaque underside study."""
from pathlib import Path
import bpy
from mathutils import Vector

root = Path(__file__).resolve().parent
scene = bpy.context.scene
assert len(bpy.data.collections['01_Gem_Panel_Assets'].objects) == 4
try:
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'METAL'
    prefs.get_devices()
    metal = [d for d in prefs.devices if d.type == 'METAL']
    if metal:
        for d in prefs.devices:
            d.use = d.type == 'METAL'
        scene.cycles.device = 'GPU'
except Exception as error:
    print('Using default Cycles device:', error)
scene.render.filepath = str(root / 'GemPanels_preview.png')
bpy.ops.render.render(write_still=True)

# A separate clay study exposes the underside; do not save over the asset file.
scene.render.engine = 'BLENDER_WORKBENCH'
scene.display.shading.light = 'STUDIO'
scene.display.shading.color_type = 'SINGLE'
scene.display.shading.single_color = (.34,.39,.46)
scene.display.shading.show_shadows = True
scene.display.shading.show_cavity = True
scene.display.shading.cavity_type = 'BOTH'
scene.display.shading.background_type = 'WORLD'
scene.world.color = (.035,.045,.065)
bpy.data.objects['StudioFloor'].hide_render = True
scene.camera.location = (1.2,-2.25,-2.75)
scene.camera.rotation_euler = (Vector((-.04,.015,.09)) - scene.camera.location).to_track_quat('-Z','Y').to_euler()
scene.render.filepath = str(root / 'GemPanels_underside.png')
bpy.ops.render.render(write_still=True)
print('GEM_PANEL_PREVIEWS_OK')
