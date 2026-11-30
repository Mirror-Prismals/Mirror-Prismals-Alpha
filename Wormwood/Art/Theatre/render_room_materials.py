"""Close reviews of the actual room surfaces; does not alter the saved master."""
from pathlib import Path
import bpy
from mathutils import Vector
ART=Path(__file__).resolve().parent
bpy.ops.wm.open_mainfile(filepath=str(ART/'TheatreInterior.blend'))
s=bpy.context.scene;s.render.engine='CYCLES';s.cycles.samples=32
s.render.resolution_x=900;s.render.resolution_y=700;s.render.resolution_percentage=100
s.camera.data.lens=48
for name,eye,target in [('Foam_closeup',(31.7,8,-34),(33.68,8,-33.6)),('Interior_stone_closeup',(19,10,18),(23,10,22.63))]:
    def e(p):return Vector((p[0],-p[2],p[1]))
    s.camera.location=e(eye);s.camera.rotation_euler=(e(target)-e(eye)).to_track_quat('-Z','Y').to_euler()
    s.render.filepath=str(ART/'Materials/AcousticFoam'/(name+'.png'))
    bpy.ops.render.render(write_still=True)
