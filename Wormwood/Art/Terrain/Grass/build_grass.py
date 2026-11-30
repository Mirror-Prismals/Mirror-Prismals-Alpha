"""Original periodic meadow turf; run with Blender --background --python.
No external artwork. Half-metre tile, bounded runtime mip chains, editable .blend.
"""
from pathlib import Path
import bpy
import numpy as np

ART = Path(__file__).resolve().parent
ROOT = ART.parents[2]
SIZE = 512
rng = np.random.default_rng(73191)
y, x = np.mgrid[:SIZE, :SIZE] / SIZE
height = np.full((SIZE, SIZE), .04)
color = np.zeros((SIZE, SIZE, 3)) + [.115, .105, .052]
# Periodic curved, tapered leaves at multiple orientations and stages of growth.
# Local raster bounds keep authoring work independent of total image area/blade.
for blade in range(3400):
    cx, cy = rng.random(2) * SIZE
    angle = rng.uniform(0, np.pi * 2)
    length = rng.uniform(18, 85)
    width = rng.uniform(1.0, 3.8)
    bend = rng.uniform(-12, 12)
    radius = int(length + abs(bend) + 5)
    yy, xx = np.mgrid[-radius:radius+1, -radius:radius+1]
    u = (xx * np.cos(angle) + yy * np.sin(angle)) / length + .5
    v = -xx * np.sin(angle) + yy * np.cos(angle) - bend * np.sin(np.clip(u, 0, 1)*np.pi)
    taper = np.maximum(.05, np.sin(np.clip(u, 0, 1)*np.pi)**.65)
    mask = np.clip(1 - np.abs(v)/(width*taper), 0, 1) * ((u > 0) & (u < 1))
    leaf_height = rng.uniform(.18, .95) * np.sin(np.clip(u, 0, 1)*np.pi)**.7
    h = .06 + leaf_height * np.sqrt(mask)
    ix = (xx + int(cx)) % SIZE
    iy = (yy + int(cy)) % SIZE
    visible = (h > height[iy, ix]) & (mask > 0)
    dry = rng.random() < .19
    tint = np.array([.34, .285, .12] if dry else [.16, .255, .065]) * rng.uniform(.72, 1.35)
    leaf_color = tint[None, None, :] * (.66 + .34*mask[:,:,None])
    color[iy[visible], ix[visible]] = leaf_color[visible]
    height[iy[visible], ix[visible]] = h[visible]

ao = .68 + .32 * np.sqrt(height)
rough = np.clip(.92 - .20*height, .7, .95)
du = (np.roll(height,-1,1)-np.roll(height,1,1)) * SIZE * .003 / .5 / 2
dv = (np.roll(height,-1,0)-np.roll(height,1,0)) * SIZE * .003 / .5 / 2
normal = np.stack([-du,-dv,np.ones_like(du)],-1)
normal /= np.linalg.norm(normal,axis=-1,keepdims=True)
maps = [np.concatenate([color, ao[:,:,None]],-1),
        np.concatenate([normal*.5+.5, height[:,:,None]],-1),
        np.stack([rough,height,np.zeros_like(height),ao],-1)]
images = []
for name, values in zip(['BaseColor_AO','Normal_Height','Roughness_Height_AO'],maps):
    img = bpy.data.images.new('Meadow_'+name,width=SIZE,height=SIZE,alpha=True)
    img.colorspace_settings.name = 'sRGB' if name.startswith('Base') else 'Non-Color'
    img.pixels.foreach_set(values.astype(np.float32).ravel())
    img.filepath_raw = str(ART/(name+'.png')); img.file_format='PNG'; img.save(); img.pack()
    images.append(img)
runtime=bytearray()
for index, values in enumerate(maps[:2]):
    a=values.reshape(256,2,256,2,4).mean(axis=(1,3))
    while True:
        level=a.copy()
        if index==1:
            n=level[:,:,:3]*2-1
            n/=np.maximum(np.linalg.norm(n,axis=-1,keepdims=True),1e-8)
            level[:,:,:3]=n*.5+.5
        runtime.extend(np.rint(np.clip(level,0,1)*255).astype(np.uint8).tobytes())
        if len(a)==1: break
        s=len(a)//2; a=a.reshape(s,2,s,2,4).mean(axis=(1,3))
runtime.extend(bytes((-len(runtime)) % 16))
(ROOT/'Procedures/Assets/Terrain/grass_material.rgba').write_bytes(runtime)

bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
bpy.ops.mesh.primitive_plane_add(size=.5)
obj=bpy.context.object; obj.name='Half metre meadow turf — no displacement geometry'
mat=bpy.data.materials.new('Meadow turf · 3mm normal relief'); mat.use_nodes=True
obj.data.materials.append(mat)
nodes=mat.node_tree.nodes; links=mat.node_tree.links; p=nodes.get('Principled BSDF')
tex=[]
for i,img in enumerate(images):
    n=nodes.new('ShaderNodeTexImage'); n.image=img; n.location=(-650,250-i*240); tex.append(n)
links.new(tex[0].outputs['Color'],p.inputs['Base Color'])
nrm=nodes.new('ShaderNodeNormalMap'); nrm.location=(-250,0)
links.new(tex[1].outputs['Color'],nrm.inputs['Color']); links.new(nrm.outputs['Normal'],p.inputs['Normal'])
sep=nodes.new('ShaderNodeSeparateColor'); links.new(tex[2].outputs['Color'],sep.inputs['Color'])
links.new(sep.outputs['Red'],p.inputs['Roughness'])
mat['tile_metres']=.5; mat['relief_metres']=.003
bpy.ops.object.camera_add(location=(.35,-.45,.53))
cam=bpy.context.object
from mathutils import Vector
cam.rotation_euler=(Vector((0,0,0))-cam.location).to_track_quat('-Z','Y').to_euler()
bpy.context.scene.camera=cam; cam.data.type='ORTHO'; cam.data.ortho_scale=.72
bpy.ops.object.light_add(type='AREA', location=(-.3,-.2,.55))
bpy.context.object.data.energy=25; bpy.context.object.data.shape='DISK'; bpy.context.object.data.size=.3
scene=bpy.context.scene; scene.render.engine='CYCLES'; scene.cycles.samples=32
scene.world.color=(.22,.22,.22)
scene.render.resolution_x=900; scene.render.resolution_y=700; scene.render.resolution_percentage=100
scene.render.filepath=str(ART/'Preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'MeadowGrass.blend'))
bpy.ops.render.render(write_still=True)
