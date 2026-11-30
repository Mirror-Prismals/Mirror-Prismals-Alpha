"""Deterministic open-cell charcoal foam; 8 cm repeat, submillimetre pores.
Native finish tile four carries the albedo; modeled wedges retain their geometry
and per-vertex room lighting. Blender additionally uses pore bump and roughness.
"""
from pathlib import Path
import bpy
import numpy as np
ART=Path(__file__).resolve().parent
OUT=ART/'Materials/AcousticFoam'
SIZE=128

def author(col,h):
    OUT.mkdir(parents=True,exist_ok=True)
    rng=np.random.default_rng(2914)
    y,x=np.mgrid[:SIZE,:SIZE]/SIZE
    depth=np.zeros((SIZE,SIZE))
    for px,py,radius in rng.uniform(0,1,(420,3)):
        dx=(x-px+.5)%1-.5;dy=(y-py+.5)%1-.5
        d=np.sqrt(dx*dx+dy*dy)/(.008+.013*radius)
        depth=np.maximum(depth,np.clip(1-d*d,0,1))
    grain=rng.random((SIZE,SIZE))
    tone=.12-.075*depth+.014*(grain-.5)
    base=np.stack([tone*.94,tone,tone*1.05],-1)
    height=1-depth
    rough=np.clip(.94+.05*depth,0,1)
    mat=bpy.data.materials.new('Open-cell graphite acoustic foam');mat.use_nodes=True
    mat['source_rgb']=[.1128,.12,.126];mat['runtime_acoustic_foam']=True
    mat['physical_repeat_metres']=.08
    n=mat.node_tree.nodes;l=mat.node_tree.links;p=n.get('Principled BSDF')
    p.inputs['Specular IOR Level'].default_value=.18
    for name,a in [('BaseColor',base),('Height',height),('Roughness',rough)]:
        if a.ndim==2:a=np.repeat(a[:,:,None],3,2)
        im=bpy.data.images.new('AcousticFoam_'+name,width=SIZE,height=SIZE,alpha=False)
        im.colorspace_settings.name='sRGB' if name=='BaseColor' else 'Non-Color'
        im.pixels.foreach_set(np.concatenate([a,np.ones((SIZE,SIZE,1))],2).astype(np.float32).ravel())
        im.filepath_raw=str(OUT/(name+'.png'));im.file_format='PNG';im.save();im.pack()
        tex=n.new('ShaderNodeTexImage');tex.image=im;tex.label=name
        if name=='BaseColor':l.new(tex.outputs['Color'],p.inputs['Base Color'])
        elif name=='Roughness':l.new(tex.outputs['Color'],p.inputs['Roughness'])
        else:
            bump=n.new('ShaderNodeBump');bump.inputs['Distance'].default_value=.0008
            l.new(tex.outputs['Color'],bump.inputs['Height']);l.new(bump.outputs['Normal'],p.inputs['Normal'])
    for obj in col.objects:
        if obj.type!='MESH' or 'wedge absorbers' not in obj.name:continue
        obj.data.materials.clear();obj.data.materials.append(mat)
        uv=obj.data.uv_layers.get('Foam_metric_UV') or obj.data.uv_layers.new(name='Foam_metric_UV')
        for poly in obj.data.polygons:
            poly.material_index=0
            normal=h.engine(poly.normal);axes=[abs(v) for v in normal]
            for li in poly.loop_indices:
                pos=h.engine(obj.matrix_world@obj.data.vertices[obj.data.loops[li].vertex_index].co)
                a,b=(pos[0],pos[2]) if axes[1]>=max(axes[0],axes[2]) else ((pos[2],-pos[1]) if axes[0]>=axes[2] else (pos[0],-pos[1]))
                uv.data[li].uv=(a/.08,b/.08)
        uv.active_render=True
    path=ART.parents[1]/'Procedures/Assets/Theatre/finishes.rgba'
    raw=bytearray(path.read_bytes())
    rgba=np.concatenate([base,np.ones((SIZE,SIZE,1))],2)
    raw[4*SIZE*SIZE*4:]=np.rint(np.clip(rgba,0,1)*255).astype('uint8').tobytes()
    path.write_bytes(raw)
    return mat
