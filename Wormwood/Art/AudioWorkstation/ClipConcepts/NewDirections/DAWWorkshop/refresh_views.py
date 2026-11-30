"""Refresh the DAW presentations after editing geometry in the workshop blend."""
import bpy
from pathlib import Path
OUT = Path(__file__).resolve().parent
if not bpy.data.filepath.endswith('DAWClipWorkshop.blend'):
    bpy.ops.wm.open_mainfile(filepath=str(OUT/'DAWClipWorkshop.blend'))
for s in list(bpy.data.scenes):
    if not s.name.startswith('Edit geometry / '): continue
    bpy.context.window.scene=s
    bpy.ops.render.render(write_still=True)
    view=bpy.data.scenes['View / '+s.name.removeprefix('Edit geometry / ')]
    image=bpy.data.images.load(s.render.filepath,check_existing=False);image.pack()
    for node in view.compositing_node_group.nodes:
        if node.type=='IMAGE' and node.image and Path(node.image.filepath).parent.name=='layers':node.image=image
    bpy.context.window.scene=view
    bpy.ops.render.render(write_still=True)
bpy.context.window.scene=bpy.data.scenes['View / 00 Compare in the DAW']
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'DAWClipWorkshop.blend'))
