import bpy
from mathutils import Vector
s=bpy.context.scene
bpy.data.objects["Studio floor"].location.z += .11
s.cycles.samples=24
for name,position,power,size in [('Computer key',(2,-2,2),350,2),('Computer rim',(3.5,1,1.6),250,1.5)]:
    d=bpy.data.lights.new(name,'AREA');d.energy=power;d.size=size
    o=bpy.data.objects.new(name,d);s.collection.objects.link(o);o.location=position
    o.rotation_euler=(Vector((2.5,0,0))-o.location).to_track_quat('-Z','Y').to_euler()
for name in ['FlownArray','Subwoofer']:
    for o in bpy.data.collections[name].objects:o.hide_render=True
s.camera.location=(3.6,-1.7,.72)
s.camera.rotation_euler=(Vector((2.5,-.03,.0))-s.camera.location).to_track_quat('-Z','Y').to_euler()
s.camera.data.ortho_scale=1.95
s.render.resolution_x=1200;s.render.resolution_y=900
s.render.filepath=bpy.path.abspath('//FohComputer_preview.png')
bpy.ops.render.render(write_still=True)
