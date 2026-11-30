"""Original periodic rock substance, palette inspired by Cardinal's configured atlas.
Run Blender --background --python Art/Terrain/Rock/make_rock.py.
Authoring maps are 1K; native mip pyramids are 256..1. No baked lighting.
"""
import bpy, numpy as np, json, math
from pathlib import Path
ART=Path(__file__).resolve().parent
ROOT=ART.parents[2]
N=1024
PALETTES={'BrownRock':[.2836261,.20529686,.12704249], 'DepthsBlue':[.09831836,.15777506,.2661084]}

def field(seed):
    y,x=np.mgrid[0:N,0:N]/N
    def noise(nx,ny,s):
        a=np.random.default_rng(s).random((ny,nx));px=x*nx;py=y*ny
        ix=px.astype(int);iy=py.astype(int);u=px-ix;v=py-iy
        u=u*u*u*(u*(u*6-15)+10);v=v*v*v*(v*(v*6-15)+10)
        return ((a[iy%ny,ix%nx]*(1-u)+a[iy%ny,(ix+1)%nx]*u)*(1-v)
                +(a[(iy+1)%ny,ix%nx]*(1-u)+a[(iy+1)%ny,(ix+1)%nx]*u)*v)-.5
    warp=noise(5,5,seed)+.32*noise(19,17,seed+19)
    # Periodic warped cellular boundaries form stone joints, not painted bricks.
    px=(x+.04*warp)*7;py=(y+.04*noise(5,5,seed+1))*7
    ix=np.floor(px).astype(int);iy=np.floor(py).astype(int)
    nearest=np.full((N,N),100.);second=nearest.copy()
    rng=np.random.default_rng(seed+2);sites=rng.uniform(.18,.82,(7,7,2))
    for dy in [-1,0,1]:
        for dx in [-1,0,1]:
            q=sites[(iy+dy)%7,(ix+dx)%7]
            d=(px-(ix+dx+q[:,:,0]))**2+(py-(iy+dy+q[:,:,1]))**2
            second=np.minimum(second,np.maximum(nearest,d));nearest=np.minimum(nearest,d)
    edge=np.sqrt(second)-np.sqrt(nearest)
    fissure=np.exp(-edge*65)
    broad=noise(8,7,seed+3);mid=noise(32,29,seed+4);grain=noise(256,256,seed+5)
    strata=np.sin(2*np.pi*(y*13+.12*warp))
    height=np.clip(.54+.38*broad+.16*mid+.07*grain+.022*strata-.36*fissure,0,1)
    tone=.60*broad+.28*mid+.10*grain+.06*strata-.40*fissure
    ao=np.clip(1-.42*fissure-.12*np.maximum(0,-mid),.5,1)
    rough=np.clip(.79+.10*mid+.10*fissure,.64,.94)
    # 24 mm full height range across a 2 m repeating surface.
    du=(np.roll(height,-1,1)-np.roll(height,1,1))*N/2*.024/2
    dv=(np.roll(height,-1,0)-np.roll(height,1,0))*N/2*.024/2
    normal=np.stack([-du,-dv,np.ones_like(du)],-1);normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
    return tone,normal*.5+.5,rough,height,ao

def image(name,a,color=False):
    if a.ndim==2:a=np.repeat(a[:,:,None],3,2)
    rgba=np.concatenate([a,np.ones((N,N,1))],2).astype(np.float32)
    im=bpy.data.images.new(name,N,N,alpha=False)
    im.colorspace_settings.name='sRGB' if color else 'Non-Color'
    im.pixels.foreach_set(rgba.ravel());im.filepath_raw=str(ART/(name+'.png'));im.file_format='PNG';im.save();im.pack()
    return im

def look(obj,p):
    from mathutils import Vector
    obj.rotation_euler=(Vector(p)-obj.location).to_track_quat('-Z','Y').to_euler()

bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
blob=bytearray();metadata={}
for index,(name,palette) in enumerate(PALETTES.items()):
    tone,normal,rough,height,ao=field(1947+index*67)
    base=np.clip(np.array(palette)[None,None,:]*(1+tone[:,:,None]),0,1)
    # Preserve the measured atlas mean; tone supplies new continuous detail.
    base*=np.array(palette)/base.mean((0,1))
    maps={'BaseColor':base,'Normal':normal,'Roughness':rough,'Height':height,'AO':ao}
    ims={k:image(name+'_'+k,a,k=='BaseColor') for k,a in maps.items()}
    mat=bpy.data.materials.new(name);mat.use_nodes=True
    nodes=mat.node_tree.nodes;links=mat.node_tree.links;bs=nodes.get('Principled BSDF')
    bs.inputs['Metallic'].default_value=0
    for j,(k,im) in enumerate(ims.items()):
        n=nodes.new('ShaderNodeTexImage');n.name=k;n.label=k;n.image=im;n.extension='REPEAT';n.location=(-650,350-j*220)
        if k=='BaseColor':links.new(n.outputs['Color'],bs.inputs['Base Color'])
        if k=='Roughness':links.new(n.outputs['Color'],bs.inputs['Roughness'])
        if k=='Normal':
            nm=nodes.new('ShaderNodeNormalMap');nm.location=(-300,-50);links.new(n.outputs['Color'],nm.inputs['Color']);links.new(nm.outputs['Normal'],bs.inputs['Normal'])
    mat['metric_repeat_metres']=2.;mat['height_range_metres']=.024
    mat['palette_reference']='atlas_v15_original.png / '+('StoneExternal tile 34' if index==0 else '24x24CrystalCaveWallDarkTileableNospotsV003 tile 461')
    # Closed rounded specimen; normals provide fine relief over modeled form.
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96,ring_count=64,location=(-1.5+index*3,0,1.05))
    obj=bpy.context.object;obj.name=name+' specimen';obj.scale=(1.05,.8,1.05);obj.data.materials.append(mat)
    for p in obj.data.polygons:p.use_smooth=True
    # Curved cave-wall swatch: actual 24 mm geometric relief in the editable asset.
    vertices=[];faces=[];count=128
    for iy in range(count+1):
        for ix in range(count+1):
            u=ix/count;v=iy/count;a=(u-.5)*1.9
            h=float(height[min(int(v*(N-1)),N-1),min(int(u*(N-1)),N-1)]-.5)*.024
            vertices.append((-1.5+index*3+math.sin(a)*(1.4+h), .85+math.cos(a)*(1.4+h),.1+v*2.8))
    for iy in range(count):
        for ix in range(count):
            a=iy*(count+1)+ix;faces.append((a,a+1,a+count+2,a+count+1))
    mesh=bpy.data.meshes.new(name+' curved relief wall');mesh.from_pydata(vertices,[],faces);mesh.update()
    wall=bpy.data.objects.new(name+' modeled wall relief',mesh);bpy.context.collection.objects.link(wall);mesh.materials.append(mat)
    uv=mesh.uv_layers.new(name='Metric rock UV')
    for poly in mesh.polygons:
        poly.use_smooth=True
        for li in poly.loop_indices:
            vi=mesh.loops[li].vertex_index;uv.data[li].uv=((vi%(count+1))/count,(vi//(count+1))/count)
    # Runtime order: albedo/AO, tangent normal/one, roughness/height/zero/AO.
    native=[np.concatenate([base,ao[:,:,None]],2),np.concatenate([normal,np.ones((N,N,1))],2),np.stack([rough,height,np.zeros_like(ao),ao],-1)]
    for map_index,a in enumerate(native):
        a=a.reshape(256,4,256,4,4).mean((1,3))
        while True:
            level=a.copy()
            if map_index==1:
                n=level[:,:,:3]*2-1;n/=np.maximum(np.linalg.norm(n,axis=-1,keepdims=True),1e-8);level[:,:,:3]=n*.5+.5
            blob.extend(np.round(np.clip(level,0,1)*255).astype(np.uint8).tobytes())
            if a.shape[0]==1:break
            s=a.shape[0]//2;a=a.reshape(s,2,s,2,4).mean((1,3))
    metadata[name]={'albedo_srgb_mean':palette,'tile':34 if index==0 else 461,'repeat_metres':2,'height_range_metres':.024,'height_min':float(height.min()),'height_max':float(height.max()),'roughness_min':float(rough.min()),'roughness_max':float(rough.max())}
blob.extend(bytes(8));assert len(blob)==2097152
(ROOT/'Procedures/Assets/Terrain/rock_materials.rgba').write_bytes(blob)
(ART/'materials.json').write_text(json.dumps(metadata,indent=2)+'\n')
# Studio preview lighting is external to the maps.
bpy.ops.mesh.primitive_plane_add(size=200);floor=bpy.context.object;floor.name='Preview floor';fm=bpy.data.materials.new('Studio charcoal');fm.diffuse_color=(.035,.04,.05,1);floor.data.materials.append(fm)
bpy.ops.object.camera_add(location=(4,-9,4.3));cam=bpy.context.object;look(cam,(0,.7,1.35));cam.data.type='ORTHO';cam.data.ortho_scale=7.3;bpy.context.scene.camera=cam
for loc,power,size in [((-3,-4,6),1700,5),((4,-1,5),1300,4),((0,4,5),1900,3)]:
    bpy.ops.object.light_add(type='AREA',location=loc);light=bpy.context.object;light.data.energy=power;light.data.shape='DISK';light.data.size=size;look(light,(0,0,1))
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48;scene.cycles.use_denoising=True
scene.world.color=(.18,.18,.18);scene.render.resolution_x=1400;scene.render.resolution_y=850;scene.render.resolution_percentage=100
scene.view_settings.view_transform='AgX';scene.view_settings.exposure=-.5;scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ART/'RockPreview.png')
bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'CaveRock.blend'))
bpy.ops.render.render(write_still=True)
