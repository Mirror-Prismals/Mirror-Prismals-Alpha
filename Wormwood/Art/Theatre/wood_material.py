"""Editable Blender UV walnut material and matching desktop runtime map bake.
Original procedural material; no image-generation or external texture sources.
UV units cover 2 x .65 metres. Height relief is .4 mm peak-to-peak.
"""
import bpy
import numpy as np
from pathlib import Path

SIZE=1024
RUNTIME_SIZE=512
ART=Path(__file__).resolve().parent/'Materials'/'Walnut'
RUNTIME=Path(__file__).resolve().parents[2]/'Procedures/Assets/Theatre/table_material.rgba'
# N,T,B: right-handed tangent frames in engine coordinates.
FRAMES=[((0,1,0),(1,0,0),(0,0,-1)),((0,-1,0),(1,0,0),(0,0,1)),
        ((0,0,1),(1,0,0),(0,1,0)),((0,0,-1),(-1,0,0),(0,1,0)),
        ((1,0,0),(0,0,-1),(0,1,0)),((-1,0,0),(0,0,1),(0,1,0))]


def frame(normal):
    return max(range(6),key=lambda i:sum(a*b for a,b in zip(FRAMES[i][0],normal)))


def maps():
    y,x=np.mgrid[0:SIZE,0:SIZE]/SIZE
    tau=np.pi*2
    # All terms are periodic, so the material repeats without a hard seam.
    def noise(nx,ny,seed):
        grid=np.random.default_rng(seed).random((ny,nx))
        px=x*nx;py=y*ny;ix=np.floor(px).astype(int);iy=np.floor(py).astype(int)
        fx=px-ix;fy=py-iy;fx=fx**3*(fx*(fx*6-15)+10);fy=fy**3*(fy*(fy*6-15)+10)
        a=grid[iy%ny,ix%nx]*(1-fx)+grid[iy%ny,(ix+1)%nx]*fx
        b=grid[(iy+1)%ny,ix%nx]*(1-fx)+grid[(iy+1)%ny,(ix+1)%nx]*fx
        return a*(1-fy)+b*fy-.5
    bend=.075*noise(4,3,11)+.018*noise(11,7,19)
    growth=y+bend
    rings=np.sin(tau*(growth*24+.3*noise(3,9,31)))
    fine=np.sin(tau*(growth*151+.2*noise(13,19,41)))
    ribbon=noise(3,8,71)*2
    pores=np.maximum(0,noise(128,512,97)-.23)**2*13
    small=noise(384,384,113)
    height=np.clip(.52+.028*rings+.007*fine-.25*pores+.006*small,0,1)
    tone=.027*rings+.01*fine+.035*ribbon-.07*pores
    base=np.stack([.36+tone,.205+tone*.68,.104+tone*.40],axis=-1)
    rough=np.clip(.43+.035*ribbon+.025*rings+.10*pores,.34,.66)
    ao=np.clip(1-.12*pores,.86,1)
    du=(np.roll(height,-1,axis=1)-np.roll(height,1,axis=1))*SIZE/2*.0004/2
    dv=(np.roll(height,-1,axis=0)-np.roll(height,1,axis=0))*SIZE/2*.0004/.65
    normal=np.stack([-du,-dv,np.ones_like(du)],axis=-1)
    normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
    return np.clip(base,0,1),normal*.5+.5,rough,height,ao


def image(name,values,color=False):
    a=np.asarray(values,dtype=np.float32)
    if a.ndim==2:a=np.repeat(a[:,:,None],3,axis=2)
    rgba=np.concatenate([a,np.ones((SIZE,SIZE,1),dtype=np.float32)],axis=2)
    img=bpy.data.images.new(name,width=SIZE,height=SIZE,alpha=False)
    img.colorspace_settings.name='sRGB' if color else 'Non-Color'
    img.pixels.foreach_set(rgba.ravel());img.filepath_raw=str(ART/(name+'.png'));img.file_format='PNG';img.save();img.pack()
    return img


def author(col,h):
    ART.mkdir(parents=True,exist_ok=True)
    base,normal,rough,height,ao=maps()
    images={'BaseColor':image('Walnut_BaseColor',base,True),'Normal':image('Walnut_Normal',normal),
            'Roughness':image('Walnut_Roughness',rough),'Height':image('Walnut_Height',height),'AO':image('Walnut_AO',ao)}
    mat=bpy.data.materials.new('UV oiled walnut — satin pores');mat.use_nodes=True
    mat['source_rgb']=[.36,.205,.104];mat['runtime_material']='walnut_uv'
    nodes=mat.node_tree.nodes;links=mat.node_tree.links;p=nodes.get('Principled BSDF');p.inputs['Metallic'].default_value=0
    p.inputs['Coat Weight'].default_value=.08;p.inputs['Coat Roughness'].default_value=.3
    for name,img in images.items():
        n=nodes.new('ShaderNodeTexImage');n.name=name;n.label=name;n.image=img;n.extension='REPEAT'
        if name=='BaseColor':links.new(n.outputs['Color'],p.inputs['Base Color'])
        if name=='Roughness':links.new(n.outputs['Color'],p.inputs['Roughness'])
        if name=='Normal':
            nrm=nodes.new('ShaderNodeNormalMap');nrm.inputs['Strength'].default_value=1
            links.new(n.outputs['Color'],nrm.inputs['Color']);links.new(nrm.outputs['Normal'],p.inputs['Normal'])
    assign_authored_wood(col, h, mat)
    # Keep color data as sRGB bytes; normals and packed roughness/height are linear.
    runtime=[np.concatenate([base,ao[:,:,None]],axis=2),
             np.concatenate([normal,np.ones_like(ao)[:,:,None]],axis=2),
             np.stack([rough,height,np.zeros_like(ao),ao],axis=-1)]
    data=bytearray(np.array([0,8,-52,1],dtype='<f4').tobytes())
    for index,a in enumerate(runtime):
        # First reduce the 1K authoring map to the 512 native base level.
        a=a.reshape(512,2,512,2,4).mean(axis=(1,3))
        while True:
            level=a.copy()
            if index==1:
                n=level[:,:,:3]*2-1;n/=np.maximum(np.linalg.norm(n,axis=-1,keepdims=True),1e-8);level[:,:,:3]=n*.5+.5
            data.extend(np.rint(np.clip(level,0,1)*255).astype('uint8').tobytes())
            if a.shape[0]==1:break
            n=a.shape[0]//2;a=a.reshape(n,2,n,2,4).mean(axis=(1,3))
    data.extend(bytes(4)) # vec4-aligned storage tail
    RUNTIME.write_bytes(data)


WOOD_PARTS = ('FOH solid walnut desktop', 'Stage foundation',
              'Stage individual walnut board', 'Stage walnut diffuser fin',
              'Absorber bay walnut mullion', 'Ceiling longitudinal rib',
              'Ceiling cross rib')

def assign_authored_wood(col, h, mat):
    """Share the existing walnut map set with previously flat wood surfaces."""
    assigned=[]
    for obj in col.objects:
        if obj.type != 'MESH' or not obj.name.startswith(WOOD_PARTS):
            continue
        obj.data.materials.clear();obj.data.materials.append(mat)
        obj['runtime_table_uv']=True
        uv=obj.data.uv_layers.get('Walnut_metric_UV') or obj.data.uv_layers.new(name='Walnut_metric_UV')
        for poly in obj.data.polygons:
            n=h.engine(obj.matrix_world.to_3x3() @ poly.normal)
            face=frame(n);_,t,b=FRAMES[face]
            for loop in poly.loop_indices:
                pos=h.engine(obj.matrix_world @ obj.data.vertices[obj.data.loops[loop].vertex_index].co)
                uv.data[loop].uv=(sum(a*v for a,v in zip(t,pos))/2,sum(a*v for a,v in zip(b,pos))/.65)
        assigned.append(obj.name)
    return assigned
