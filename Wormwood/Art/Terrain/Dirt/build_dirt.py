"""Original periodic fine loam, grit, pebbles and fine roots, authored in Blender.
Half-metre tile; 1024 authoring maps, 512 runtime maps with full mip chains.
"""
from pathlib import Path
import bpy
import numpy as np
from mathutils import Vector

ART=Path(__file__).resolve().parent
ROOT=ART.parents[2]
SIZE=1024
rng=np.random.default_rng(47931)
y,x=np.mgrid[:SIZE,:SIZE]/SIZE
def noise(nx,ny):
    grid=rng.random((ny,nx));px=x*nx;py=y*ny
    ix=np.floor(px).astype(int);iy=np.floor(py).astype(int)
    fx=px-ix;fy=py-iy
    fx=fx**3*(fx*(fx*6-15)+10);fy=fy**3*(fy*(fy*6-15)+10)
    a=grid[iy%ny,ix%nx]*(1-fx)+grid[iy%ny,(ix+1)%nx]*fx
    b=grid[(iy+1)%ny,ix%nx]*(1-fx)+grid[(iy+1)%ny,(ix+1)%nx]*fx
    return a*(1-fy)+b*fy-.5

clods=noise(24,24);grain=noise(190,190);fine=noise(470,470)
patch=noise(5,5)
height=.43+.28*clods+.075*grain+.022*fine
tone=.12*clods+.055*grain+.025*fine+.025*patch
color=np.stack([.29+tone,.205+tone*.78,.115+tone*.49],-1)
for pebble in range(160):
    cx,cy=rng.integers(0,SIZE,2);rx=rng.uniform(3,20);ry=rx*rng.uniform(.5,1.)
    radius=int(rx+3);yy,xx=np.mgrid[-radius:radius+1,-radius:radius+1]
    angle=rng.uniform(0,6.283185307)
    u=xx*np.cos(angle)+yy*np.sin(angle);v=-xx*np.sin(angle)+yy*np.cos(angle)
    shape=np.clip(1-(u/rx)**2-(v/ry)**2,0,1)
    mask=np.clip(shape*8,0,1);dome=np.sqrt(shape)
    ix=(cx+xx)%SIZE;iy=(cy+yy)%SIZE
    tint=np.array([.32,.29,.23])*rng.uniform(.65,1.35)
    color[iy,ix]=color[iy,ix]*(1-mask[:,:,None])+tint*(.86+.14*dome[:,:,None])*mask[:,:,None]
    height[iy,ix]+=dome*rng.uniform(.12,.3)
# Buried fibrous roots, sparse enough that the soil remains the main material.
for root in range(75):
    cx,cy=rng.integers(0,SIZE,2);length=rng.uniform(15,90);angle=rng.uniform(0,6.283185307)
    radius=int(length+5);yy,xx=np.mgrid[-radius:radius+1,-radius:radius+1]
    u=(xx*np.cos(angle)+yy*np.sin(angle))/length+.5
    v=-xx*np.sin(angle)+yy*np.cos(angle)-4*np.sin(np.clip(u,0,1)*6.283185307)
    mask=np.clip(1-np.abs(v)/rng.uniform(.6,1.5),0,1)*((u>0)&(u<1))
    ix=(cx+xx)%SIZE;iy=(cy+yy)%SIZE
    color[iy,ix]=color[iy,ix]*(1-mask[:,:,None]) + np.array([.38,.30,.18])*mask[:,:,None]
    height[iy,ix]+=.045*mask
height=np.clip(height,0,1)
du=(np.roll(height,-1,1)-np.roll(height,1,1))*SIZE*.006/.5/2
dv=(np.roll(height,-1,0)-np.roll(height,1,0))*SIZE*.006/.5/2
normal=np.stack([-du,-dv,np.ones_like(du)],-1)
normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
ao=np.clip(.82+.18*height+.1*clods,.75,1)
rough=np.clip(.91-.10*height+.025*grain,.8,.95)
maps=[np.concatenate([np.clip(color,0,1),ao[:,:,None]],-1),
      np.concatenate([normal*.5+.5,height[:,:,None]],-1),
      np.stack([rough,height,np.zeros_like(height),ao],-1)]
images=[]
for name,values in zip(['BaseColor_AO','Normal_Height','Roughness_Height_AO'],maps):
    img=bpy.data.images.new('Loam_'+name,width=SIZE,height=SIZE,alpha=True)
    img.colorspace_settings.name='sRGB' if name.startswith('Base') else 'Non-Color'
    img.pixels.foreach_set(values.astype(np.float32).ravel())
    img.filepath_raw=str(ART/(name+'.png'));img.file_format='PNG';img.save();img.pack();images.append(img)
runtime=bytearray()
for index,values in enumerate(maps[:2]):
    a=values.reshape(512,2,512,2,4).mean(axis=(1,3))
    while True:
        level=a.copy()
        if index==1:
            n=level[:,:,:3]*2-1;n/=np.maximum(np.linalg.norm(n,axis=-1,keepdims=True),1e-8)
            level[:,:,:3]=n*.5+.5
        runtime.extend(np.rint(np.clip(level,0,1)*255).astype(np.uint8).tobytes())
        if len(a)==1:break
        s=len(a)//2;a=a.reshape(s,2,s,2,4).mean(axis=(1,3))
runtime.extend(bytes((-len(runtime))%16))
(ROOT/'Procedures/Assets/Terrain/dirt_material.rgba').write_bytes(runtime)

bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
bpy.ops.mesh.primitive_plane_add(size=.5)
obj=bpy.context.object;obj.name='Half-metre loam — normal relief, no displacement'
mat=bpy.data.materials.new('Fine loam, mineral grit and roots');mat.use_nodes=True
obj.data.materials.append(mat);nodes=mat.node_tree.nodes;links=mat.node_tree.links;p=nodes.get('Principled BSDF')
tex=[]
for i,img in enumerate(images):
    n=nodes.new('ShaderNodeTexImage');n.image=img;n.location=(-650,250-i*240);tex.append(n)
links.new(tex[0].outputs['Color'],p.inputs['Base Color'])
nrm=nodes.new('ShaderNodeNormalMap');nrm.location=(-250,0)
links.new(tex[1].outputs['Color'],nrm.inputs['Color']);links.new(nrm.outputs['Normal'],p.inputs['Normal'])
sep=nodes.new('ShaderNodeSeparateColor');links.new(tex[2].outputs['Color'],sep.inputs['Color']);links.new(sep.outputs['Red'],p.inputs['Roughness'])
mat['tile_metres']=.5;mat['relief_metres']=.006
bpy.ops.object.camera_add(location=(.35,-.45,.53));cam=bpy.context.object
cam.rotation_euler=(Vector((0,0,0))-cam.location).to_track_quat('-Z','Y').to_euler()
cam.data.type='ORTHO';cam.data.ortho_scale=.72
scene=bpy.context.scene;scene.camera=cam
bpy.ops.object.light_add(type='AREA',location=(-.3,-.2,.55))
bpy.context.object.data.energy=25;bpy.context.object.data.size=.3
scene.render.engine='CYCLES';scene.cycles.samples=32;scene.world.color=(.22,.22,.22)
scene.render.resolution_x=900;scene.render.resolution_y=700;scene.render.resolution_percentage=100
scene.render.filepath=str(ART/'Preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'FineLoam.blend'))
bpy.ops.render.render(write_still=True)
