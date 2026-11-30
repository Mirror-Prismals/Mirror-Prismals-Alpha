"""Close material review of the actual Blender desk, with a grazing softbox."""
import bpy
from mathutils import Vector
s=bpy.context.scene
s.camera.location=(2.8,48.8,8.75)
s.camera.rotation_euler=(Vector((1.6,47.1,7.4))-s.camera.location).to_track_quat('-Z','Y').to_euler()
s.camera.data.lens=48
lamp=bpy.data.lights.new('Table grazing review softbox','AREA');lamp.energy=140;lamp.size=1.4
obj=bpy.data.objects.new(lamp.name,lamp);s.collection.objects.link(obj);obj.location=(1.2,46.5,9)
obj.rotation_euler=(Vector((1.6,47.1,7.4))-obj.location).to_track_quat('-Z','Y').to_euler()
s.cycles.samples=32;s.render.resolution_x=1200;s.render.resolution_y=800
s.render.filepath=bpy.path.abspath('//TableMaterial_preview.png')
bpy.ops.render.render(write_still=True)
