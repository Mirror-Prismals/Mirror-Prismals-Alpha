"""Blender -b --factory-startup --python BuildSupport/Workstation/bake_panel_controls.py

Bake the additional right-panel workflow controls independently. This avoids
rewriting the approved workflow/piano bank or changing any existing offsets.
Tile order and size are shared with Render/WorkflowArt.rs.
"""
import math
import tempfile
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[2] / "Art/AudioWorkstation"
OUTPUT = ROOT / "Baked/WorkflowIcons/panel-controls.rgba8"
SOURCE = ROOT / "WorkflowIcons/Source/panel-controls.blend"
TILE = 192
STEP = 2.4
NAMES = ["Fit panels", "Animation", "Track top", "Track bottom", "Track free", "Edge hover"]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.samples = 32
scene.cycles.use_denoising = True
scene.render.film_transparent = True
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.render.resolution_x = TILE * len(NAMES)
scene.render.resolution_y = TILE
scene.render.resolution_percentage = 100
scene.world = bpy.data.worlds.new("Studio")
scene.world.color = (.36,.38,.42)


def material(name, color, metal=0., roughness=.28):
    m = bpy.data.materials.new(name)
    m.diffuse_color = (*color, 1)
    m.use_nodes = True
    bsdf = m.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*color, 1)
    bsdf.inputs["Metallic"].default_value = metal
    bsdf.inputs["Roughness"].default_value = roughness
    return m


ivory = material("Ivory", (.97,.87,.67))
brass = material("Brass", (.84,.48,.15), .78)
slate = material("Slate", (.035,.074,.087), .4)
carbon = material("Carbon", (.009,.014,.017), .24)
mint = material("Mint key", (.15,.79,.63), .08)
amber = material("Amber handle", (1.,.38,.06), .12)
blue = material("Blue enamel", (.105,.26,.36), .24)


def finish(obj, name, mat, bevel):
    obj.name = NAMES[index] + " / " + name
    obj.data.materials.append(mat)
    edge = obj.modifiers.new("Round edges",'BEVEL')
    edge.width = bevel
    edge.segments = 5
    obj.modifiers.new("Polished flats",'WEIGHTED_NORMAL')
    return obj


def box(name, x, y, z, w, h, d, mat, bevel=.035, angle=0.):
    bpy.ops.mesh.primitive_cube_add(size=1., location=(STEP*index+x,y-(.118 if index==1 else 0.),z))
    obj = bpy.context.object
    obj.dimensions = (w,h,d)
    bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
    obj.rotation_euler.z = angle
    return finish(obj,name,mat,bevel)


def stud(x,y,z):
    bpy.ops.mesh.primitive_cylinder_add(vertices=40,radius=.058,depth=.035,location=(STEP*index+x,y-(.118 if index==1 else 0.),z))
    finish(bpy.context.object,"Rivet",brass,.01)


index = 0
box("Frame",0,0,0,1.63,1.37,.2,brass,.095)
box("Window",0,0,.11,1.55,1.29,.15,slate,.07)
box("Canvas",0,0,.19,.8,.57,.14,mint,.065)
for side in (-1,1):
    box("Sidebar",.6*side,0,.2,.22,1.12,.12,blue)
    box("Shelf",0,.46*side,.2,.81,.19,.12,blue)
    for end in (-1,1):
        box("Bracket",side*.76,end*.82,.28,.6,.17,.14,ivory)
        box("Bracket",side*.975,end*.62,.284,.17,.51,.14,ivory)

index = 1
box("Slate",0,-.2,0,1.88,1.47,.2,slate,.09)
box("Inset",0,-.3,.105,1.68,.94,.09,blue,.042)
bpy.ops.mesh.primitive_cylinder_add(vertices=3, radius=.438, depth=.11,
    location=(STEP*index+.035,-.428,.19), rotation=(0,0,-math.pi/2))
finish(bpy.context.object,"Play",mint,.045)
for row, angle in [(0,0.), (1,.265)]:
    cx,cy = (-.04,.795) if row else (0.,.376)
    box("Clapper",cx,cy,.09,1.94,.30,.2,carbon,.04,angle)
    for stripe in range(-2,3):
        x = .365*stripe
        box("Stripe",cx+x*math.cos(angle),cy+x*math.sin(angle),.195,
            .184,.28,.05,ivory,.016,angle+(.45 if row else -.45))
box("Hinge",-.846,.47,.21,.23,.45,.1,slate)
stud(-.846,.47,.27)

for index,active in enumerate([1,-1,0],start=2):
    box("Chassis",0,0,0,2.02,1.72,.22,brass,.10)
    box("Lining",0,0,.114,1.93,1.63,.14,carbon,.066)
    for row in (1,0,-1):
        y = row*.502
        selected = row==active
        box("Lane",0,y,.203,1.77,.44,.14,mint if selected else blue,.064)
        box("Indicator",-.694,y,.28,.176,.24,.094,amber if selected else ivory)
        for k,d in enumerate((.12,.18,.25,.125,.22,.28,.16,.12)):
            box("Signal",-.42+.156*k,y,.275,.077,d,.046,slate if selected else ivory,.02)

# A mint edge slides open under an ivory mouse pointer.
index = 5
box("Chassis",0,0,0,1.98,1.67,.22,brass,.10)
box("Screen",0,0,.12,1.87,1.56,.16,slate,.08)
box("Rail",-.51,0,.23,.69,1.38,.13,mint,.055)
for y in (.43,.1,-.23):
    box("Row",-.53,y,.30,.40,.115,.07,blue,.03)
box("Pull",-.13,0,.33,.13,.48,.13,amber,.05)
outline=[(-.31,.36),(.10,-.60),(.25,-.31),(.56,-.68),(.77,-.49),(.45,-.15),(.80,-.055)]
for name,z,scale,mat in [("Cursor rim",.43,1.18,carbon),("Cursor",.54,1.,ivory)]:
    verts=[(STEP*index+.25+(x-.25)*scale,-.12+(y+.12)*scale,z+dz)
           for dz in (0.,.09) for x,y in outline]
    n=len(outline)
    faces=[list(reversed(range(n))),list(range(n,2*n))]
    faces.extend((i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n))
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(verts,[],faces)
    obj=bpy.data.objects.new(name,mesh)
    scene.collection.objects.link(obj)
    finish(obj,name,mat,.024)

middle = STEP*(len(NAMES)-1)*.5
bpy.ops.object.camera_add(location=(middle,-2.4,8.))
scene.camera = bpy.context.object
scene.camera.rotation_euler = Vector((0,2.4,-8.)).to_track_quat('-Z','Y').to_euler()
scene.camera.data.type='ORTHO'
scene.camera.data.ortho_scale = STEP*len(NAMES)
for offset,power,width in [((-3.,-4.,7.),1250,10),((4.,3.,5.),1100,9.)]:
    bpy.ops.object.light_add(type='AREA',location=Vector((middle,0.,0.))+Vector(offset))
    lamp=bpy.context.object
    lamp.data.energy=power
    lamp.data.shape='RECTANGLE'
    lamp.data.size=width
    lamp.data.size_y=4.
    lamp.rotation_euler=(-Vector(offset)).to_track_quat('-Z','Y').to_euler()

scene.render.filepath=str(Path(tempfile.gettempdir())/"wormwood-panel-controls.png")
bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE),compress=True)
bpy.ops.render.render(write_still=True)
image=bpy.data.images.load(scene.render.filepath)
pixels=np.empty(TILE*TILE*4*len(NAMES),dtype=np.float32)
image.pixels.foreach_get(pixels)
# Match the display-encoded, top-to-bottom RGBA8 layout of the original bank.
tiles=pixels.reshape(TILE,len(NAMES),TILE,4)[::-1].transpose(1,0,2,3)
rgba=np.uint8(np.clip(tiles,0.,1.)*255.+.5)
for tile in rgba:
    assert (tile[:,:,3]>128).sum()>5000 and tile[:4,:,3].max()==0
    assert tile[-4:,:,3].max()==tile[:,:4,3].max()==tile[:,-4:,3].max()==0
# Keep the approved first five tiles byte identical on incremental bakes.
if OUTPUT.exists():
    old=OUTPUT.read_bytes()
    prefix=5*TILE*TILE*4
    assert len(old) in (prefix,rgba.nbytes)
    OUTPUT.write_bytes(old[:prefix]+rgba[-1].tobytes())
else:
    OUTPUT.write_bytes(rgba.tobytes())
print("Baked controls:",scene.render.filepath)
