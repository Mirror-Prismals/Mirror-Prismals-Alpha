"""Original, periodic dressed limestone. Run in Blender to author and review.
Standalone writes TheatreExterior.blend and the native map bake; export_exterior.py publishes the runtime mesh.
"""
import math
from pathlib import Path
import bpy
import numpy as np
from mathutils import Vector

ART=Path(__file__).resolve().parent
OUT=ART/'Materials'/'ExteriorLimestone'
SIZE=1024
PERIOD_X=2*math.pi*76/100
PERIOD_Y=2.4

def maps():
    y,x=np.mgrid[:SIZE,:SIZE]/SIZE
    rng=np.random.default_rng(827)
    def noise(nx,ny):
        grid=rng.random((ny,nx));px=x*nx;py=y*ny
        ix=px.astype(int);iy=py.astype(int);fx=px-ix;fy=py-iy
        fx=fx**3*(fx*(fx*6-15)+10);fy=fy**3*(fy*(fy*6-15)+10)
        return ((grid[iy%ny,ix%nx]*(1-fx)+grid[iy%ny,(ix+1)%nx]*fx)*(1-fy)
                +(grid[(iy+1)%ny,ix%nx]*(1-fx)+grid[(iy+1)%ny,(ix+1)%nx]*fx)*fy)-.5
    row=np.floor(y*4).astype(int)
    u=x*4+(row%2)*.5;col=np.floor(u).astype(int)%4
    stones=rng.random((4,4))-.5
    variation=stones[row,col]
    dx=np.minimum(u%1,1-u%1)*PERIOD_X/4
    dy=np.minimum((y*4)%1,1-(y*4)%1)*PERIOD_Y/4
    distance=np.minimum(dx,dy)
    edge=np.clip((distance-.003)/.009,0,1);edge=edge*edge*(3-2*edge)
    cloud=noise(8,8);grain=noise(160,160);fine=noise(480,480)
    pits=np.clip((noise(280,280)-.23)*5,0,1)**2
    tone=.045*variation+.025*cloud+.018*grain+.008*fine-.022*pits
    stone=np.stack([.67+tone,.625+tone*.94,.535+tone*.83],axis=-1)
    mortar=np.array([.43,.415,.37])
    base=mortar[None,None,:]*(1-edge[:,:,None])+stone*edge[:,:,None]
    height=np.clip(.22+.58*edge+.022*grain+.008*fine-.06*pits,0,1)
    rough=np.clip(.87-.10*edge+.045*grain+.07*pits,.68,.96)
    ao=.90+.10*edge-.07*pits
    du=(np.roll(height,-1,1)-np.roll(height,1,1))*SIZE/2*.006/PERIOD_X
    dv=(np.roll(height,-1,0)-np.roll(height,1,0))*SIZE/2*.006/PERIOD_Y
    normal=np.stack([-du,-dv,np.ones_like(du)],-1)
    normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
    return dict(BaseColor=base,Normal=normal*.5+.5,Roughness=rough,Height=height,AO=ao)

def author(collection=None,h=None):
    OUT.mkdir(parents=True,exist_ok=True)
    mat=bpy.data.materials.new('Exterior — warm dressed limestone');mat.use_nodes=True
    mat.diffuse_color=(.48,.45,.39,1)
    mat['source_rgb']=[.48,.45,.39]
    mat['runtime_exterior_limestone']=True
    mat['physical_repeat_metres']=[PERIOD_X,PERIOD_Y]
    mat['height_range_metres']=.006
    mat['runtime_status']='Native tag 112; cylindrical PBR exterior; desktop validation in output/checks/exterior-limestone'
    n=mat.node_tree.nodes;l=mat.node_tree.links;p=n.get('Principled BSDF')
    p.location=(500,100);n.get('Material Output').location=(800,100)
    p.inputs['Metallic'].default_value=0
    p.inputs['Specular IOR Level'].default_value=.28
    for i,(name,a) in enumerate(maps().items()):
        if a.ndim==2:a=np.repeat(a[:,:,None],3,2)
        rgba=np.concatenate([a,np.ones((SIZE,SIZE,1))],2).astype(np.float32)
        im=bpy.data.images.new('ExteriorLimestone_'+name,width=SIZE,height=SIZE,alpha=False)
        im.colorspace_settings.name='sRGB' if name=='BaseColor' else 'Non-Color'
        im.pixels.foreach_set(rgba.ravel());im.filepath_raw=str(OUT/(name+'.png'))
        im.file_format='PNG';im.save();im.pack()
        tex=n.new('ShaderNodeTexImage');tex.image=im;tex.name=name;tex.label=name;tex.location=(-550,350-i*260)
        if name=='BaseColor':l.new(tex.outputs['Color'],p.inputs['Base Color'])
        elif name=='Roughness':l.new(tex.outputs['Color'],p.inputs['Roughness'])
        elif name=='Normal':
            nm=n.new('ShaderNodeNormalMap');nm.location=(180,-180)
            l.new(tex.outputs['Color'],nm.inputs['Color']);l.new(nm.outputs['Normal'],p.inputs['Normal'])
        # Height and AO remain packed, inspectable maps; no duplicate bump or painted shadows.
    objects=collection.objects if collection else bpy.data.objects
    faces=0
    for obj in objects:
        if obj.type!='MESH' or not obj.name.startswith('Dressed perimeter wall'):continue
        obj.data.materials.append(mat);slot=len(obj.data.materials)-1
        uv=obj.data.uv_layers.get('Exterior_metric_UV') or obj.data.uv_layers.new(name='Exterior_metric_UV')
        for poly in obj.data.polygons:
            center=obj.matrix_world@poly.center
            normal=obj.matrix_world.to_3x3().inverted().transposed()@poly.normal
            # Blender Z is vertical. Only the outward wall receives the new finish.
            radial = normal.x*center.x+normal.y*center.y
            if abs(radial) < 50:continue
            if radial < 0:
                inner = bpy.data.materials.get('Interior — warm dressed limestone')
                if inner is None:
                    inner = mat.copy();inner.name='Interior — warm dressed limestone'
                    inner['runtime_interior_limestone']=True
                if inner.name not in obj.data.materials:obj.data.materials.append(inner)
                poly.material_index=obj.data.materials.find(inner.name)
            else:
                poly.material_index=slot
            faces+=1
            angles=[]
            for li in poly.loop_indices:
                v=obj.matrix_world@obj.data.vertices[obj.data.loops[li].vertex_index].co
                angles.append(math.atan2(v.y,v.x))
            if max(angles)-min(angles)>math.pi:angles=[a+math.tau if a<0 else a for a in angles]
            for li,a in zip(poly.loop_indices,angles):
                v=obj.matrix_world@obj.data.vertices[obj.data.loops[li].vertex_index].co
                uv.data[li].uv=(a/math.tau*100,v.z/PERIOD_Y)
        uv.active_render=True
    # Flat proscenium walls share the same courses and physical scale.
    for obj in objects:
        if obj.type!='MESH' or not obj.name.startswith(('Proscenium pier','Pier stone reveal','Proscenium header')):continue
        uv=obj.data.uv_layers.get('Limestone_metric_UV') or obj.data.uv_layers.new(name='Limestone_metric_UV')
        for poly in obj.data.polygons:
            normal=obj.matrix_world.to_3x3().inverted().transposed()@poly.normal
            if abs(normal.y)<.9:continue
            tag=115 if normal.y>0 else 116
            name='Interior limestone planar '+str(tag)
            planar=bpy.data.materials.get(name)
            if planar is None:
                planar=mat.copy();planar.name=name;planar['runtime_planar_limestone']=tag
            if planar.name not in obj.data.materials:obj.data.materials.append(planar)
            poly.material_index=obj.data.materials.find(planar.name)
            for li in poly.loop_indices:
                v=obj.matrix_world@obj.data.vertices[obj.data.loops[li].vertex_index].co
                uv.data[li].uv=(v.x/PERIOD_X,v.z/PERIOD_Y)
        uv.active_render=True
    mat.update_tag()
    bpy.context.view_layer.update()
    bake_runtime()
    print('EXTERIOR_MATERIAL outward faces:',faces)
    return mat

def bake_runtime():
    fields=maps()
    a=fields['BaseColor'];n=fields['Normal'];h=fields['Height'];ao=fields['AO'];rough=fields['Roughness']
    layers=[np.concatenate([a,ao[:,:,None]],2),np.concatenate([n,np.ones_like(h)[:,:,None]],2),
            np.stack([rough,h,np.zeros_like(h),ao],-1)]
    # Two vec4 lighting header, followed by three 512..1 RGBA8 map pyramids.
    import struct
    raw=bytearray(struct.pack('<8f',.3,.8,-.5,1.,1.,.95,.85,0.))
    for index,a in enumerate(layers):
        a=a.reshape(512,2,512,2,4).mean(axis=(1,3))
        while True:
            level=a.copy()
            if index==1:
                nn=level[:,:,:3]*2-1;nn/=np.maximum(np.linalg.norm(nn,axis=-1,keepdims=True),1e-8)
                level[:,:,:3]=nn*.5+.5
            raw.extend(np.rint(np.clip(level,0,1)*255).astype('uint8').tobytes())
            if a.shape[0]==1:break
            k=a.shape[0]//2;a=a.reshape(k,2,k,2,4).mean(axis=(1,3))
    raw.extend(bytes(4))
    assert len(raw)==4194336
    (ART.parents[1]/'Procedures/Assets/Theatre/exterior_material.rgba').write_bytes(raw)


def standalone():
    bpy.ops.wm.open_mainfile(filepath=str(ART/'TheatreInterior.blend'))
    author()
    s=bpy.context.scene
    # Full-scale entry review; shell is 18 metres tall, camera at human height.
    cam=s.camera;cam.location=(13, 91, 2.5)
    target=Vector((0,75,7));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler()
    cam.data.lens=30;cam.data.clip_end=500
    world=bpy.data.worlds.new('Exterior daylight');world.use_nodes=True;s.world=world
    nodes=world.node_tree.nodes;links=world.node_tree.links
    sky=nodes.new('ShaderNodeTexSky');sky.sky_type='MULTIPLE_SCATTERING';sky.sun_elevation=math.radians(32);sky.sun_rotation=math.radians(125)
    links.new(sky.outputs['Color'],nodes.get('Background').inputs['Color'])
    nodes.get('Background').inputs['Strength'].default_value=.35
    sun=bpy.data.lights.new('Exterior warm afternoon sun','SUN');sun.energy=2;sun.angle=math.radians(5);sun.color=(1,.89,.73)
    light=bpy.data.objects.new(sun.name,sun);s.collection.objects.link(light);light.location=(-30,120,40)
    light.rotation_euler=(target-light.location).to_track_quat('-Z','Y').to_euler()
    s.render.engine='CYCLES';s.cycles.samples=24;s.cycles.use_denoising=True
    s.render.resolution_x=1200;s.render.resolution_y=850;s.render.resolution_percentage=100
    s.render.image_settings.file_format='PNG';s.render.filepath=str(OUT/'Exterior_preview.png')
    s.view_settings.view_transform='AgX'
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/'TheatreExterior.blend'))
    bpy.ops.render.render(write_still=True)

if __name__=='__main__':standalone()
