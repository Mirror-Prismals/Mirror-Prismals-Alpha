"""Original seamless metric red wool. Run in Blender from the Wormwood root.
Creates a separate theatre master; native venue exports are deliberately unchanged.
"""
from pathlib import Path
import bpy
import numpy as np
from mathutils import Vector
ART=Path(__file__).resolve().parent
OUT=ART/'Materials/RedCarpet'
SIZE=1024
PERIOD=.256
RELIEF=.0012

def maps():
    y,x=np.mgrid[:SIZE,:SIZE]/SIZE
    rng=np.random.default_rng(110926)
    def noise(c):
        g=rng.random((c,c));xx=x*c;yy=y*c;ix=xx.astype(int);iy=yy.astype(int)
        fx=xx-ix;fy=yy-iy;fx=fx*fx*(3-2*fx);fy=fy*fy*(3-2*fy)
        return ((g[iy%c,ix%c]*(1-fx)+g[iy%c,(ix+1)%c]*fx)*(1-fy)+(g[(iy+1)%c,ix%c]*(1-fx)+g[(iy+1)%c,(ix+1)%c]*fx)*fy)-.5
    cloud=noise(8);yarn=noise(128);fibre=noise(512)
    u=x*128+.5*(np.floor(y*128)%2)
    crown=(.5-.5*np.cos(2*np.pi*u))*(.5-.5*np.cos(2*np.pi*y*128))
    height=np.clip(.42+.18*crown+.22*yarn+.12*fibre,0,1)
    tone=.035*cloud+.035*yarn+.018*fibre
    base=np.stack([.32+tone,.027+tone*.17,.044+tone*.24],-1)
    rough=np.clip(.94+.05*yarn+.025*fibre,.86,.99);ao=np.clip(.94+.06*crown+.025*yarn,.90,1)
    du=(np.roll(height,-1,1)-np.roll(height,1,1))*SIZE*.5*RELIEF/PERIOD
    dv=(np.roll(height,-1,0)-np.roll(height,1,0))*SIZE*.5*RELIEF/PERIOD
    n=np.stack([-du,-dv,np.ones_like(du)],-1);n/=np.linalg.norm(n,axis=-1,keepdims=True)
    return dict(BaseColor=base,Normal=n*.5+.5,Roughness=rough,Height=height,AO=ao)

def author(collection=None,h=None):
    OUT.mkdir(parents=True,exist_ok=True)
    mat=bpy.data.materials.new('Theatre — deep red tufted wool');mat.use_nodes=True;mat.diffuse_color=(.32,.027,.044,1)
    mat['source_rgb']=[.32,.027,.044];mat['physical_repeat_metres']=[PERIOD,PERIOD];mat['height_range_metres']=RELIEF
    mat['runtime_red_carpet']=True
    mat['runtime_status']='Native carpet tags 117..120; packed metric PBR maps'
    nodes=mat.node_tree.nodes;links=mat.node_tree.links;p=nodes.get('Principled BSDF');p.location=(400,120)
    p.inputs['Metallic'].default_value=0;p.inputs['Specular IOR Level'].default_value=.22
    p.inputs['Sheen Weight'].default_value=.08;p.inputs['Sheen Roughness'].default_value=.85
    for i,(name,a) in enumerate(maps().items()):
        if a.ndim==2:a=np.repeat(a[:,:,None],3,2)
        rgba=np.concatenate([a,np.ones((SIZE,SIZE,1))],2).astype(np.float32)
        im=bpy.data.images.new('RedCarpet_'+name,width=SIZE,height=SIZE,alpha=False)
        im.colorspace_settings.name='sRGB' if name=='BaseColor' else 'Non-Color'
        im.pixels.foreach_set(rgba.ravel());im.filepath_raw=str(OUT/(name+'.png'));im.file_format='PNG';im.save();im.pack()
        tex=nodes.new('ShaderNodeTexImage');tex.image=im;tex.name=name;tex.label=name;tex.location=(-560,400-i*250);tex.extension='REPEAT'
        if name=='BaseColor':links.new(tex.outputs['Color'],p.inputs['Base Color'])
        elif name=='Roughness':links.new(tex.outputs['Color'],p.inputs['Roughness'])
        elif name=='Normal':
            nm=nodes.new('ShaderNodeNormalMap');nm.location=(120,-120);links.new(tex.outputs['Color'],nm.inputs['Color']);links.new(nm.outputs['Normal'],p.inputs['Normal'])
    count=0
    for obj in (collection.objects if collection else bpy.data.objects):
        if obj.type!='MESH' or not obj.name.startswith(('Audience carpet terrace','Central carpet aisle','FOH aisle transition','Lobby carpet approach')):continue
        obj.data.materials.append(mat);slot=len(obj.data.materials)-1
        uv=obj.data.uv_layers.get('Carpet_metric_UV') or obj.data.uv_layers.new(name='Carpet_metric_UV')
        for poly in obj.data.polygons:
            normal=obj.matrix_world.to_3x3().inverted().transposed()@poly.normal
            if normal.z<.5:continue
            poly.material_index=slot;count+=1
            tangent=Vector((0,normal.z,-normal.y)).normalized()
            for li in poly.loop_indices:
                v=obj.matrix_world@obj.data.vertices[obj.data.loops[li].vertex_index].co;uv.data[li].uv=(v.x/PERIOD,v.dot(tangent)/PERIOD)
        obj.data.uv_layers.active=uv;uv.active_render=True
    return mat,count

def bake_runtime():
    fields=maps();a=fields['BaseColor'];n=fields['Normal'];h=fields['Height'];ao=fields['AO']
    layers=[np.concatenate([a,ao[:,:,None]],2),np.concatenate([n,np.ones_like(h)[:,:,None]],2),
            np.stack([fields['Roughness'],h,np.zeros_like(h),ao],-1)]
    raw=bytearray()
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
    assert len(raw)==4194304
    (ART.parents[1]/'Procedures/Assets/Theatre/carpet_material.rgba').write_bytes(raw)


def standalone():
    bpy.ops.wm.open_mainfile(filepath=str(ART/'TheatreInterior.blend'))
    mat,count=author();assert count>0
    scene=bpy.data.scenes.new('Red carpet — material review');bpy.context.window.scene=scene
    mesh=bpy.data.meshes.new('Metric wool sample');mesh.from_pydata([(-.32,-.32,0),(.32,-.32,0),(.32,.32,0),(-.32,.32,0)],[],[(0,1,2,3)]);mesh.materials.append(mat)
    obj=bpy.data.objects.new('Red carpet 64 cm swatch',mesh);scene.collection.objects.link(obj)
    uv=mesh.uv_layers.new(name='Carpet_metric_UV')
    for li in mesh.polygons[0].loop_indices:
        v=mesh.vertices[mesh.loops[li].vertex_index].co;uv.data[li].uv=(v.x/PERIOD,v.y/PERIOD)
    d=bpy.data.cameras.new('Carpet close review');cam=bpy.data.objects.new(d.name,d);scene.collection.objects.link(cam);cam.location=(.42,-.51,.49)
    cam.rotation_euler=(-cam.location).to_track_quat('-Z','Y').to_euler();d.lens=52;scene.camera=cam
    for name,pos,power,size in [('Soft grazing key',(-.35,-.25,.5),5,.45),('Soft fill',(.4,.3,.65),2,.6)]:
        light=bpy.data.lights.new(name,'AREA');light.energy=power;light.shape='DISK';light.size=size
        ob=bpy.data.objects.new(name,light);scene.collection.objects.link(ob);ob.location=pos;ob.rotation_euler=(-ob.location).to_track_quat('-Z','Y').to_euler()
    scene.world=bpy.data.worlds.new('Neutral review world');scene.world.use_nodes=True
    scene.world.node_tree.nodes['Background'].inputs[0].default_value=(.15,.15,.15,1);scene.world.node_tree.nodes['Background'].inputs[1].default_value=.3
    scene.render.engine='CYCLES';scene.cycles.samples=32;scene.cycles.use_denoising=True
    scene.render.resolution_x=1000;scene.render.resolution_y=800;scene.render.resolution_percentage=100
    scene.view_settings.view_transform='AgX';scene.render.image_settings.file_format='PNG';scene.render.filepath=str(OUT/'RedCarpet_preview.png')
    bpy.context.view_layer.objects.active=obj
    for o in scene.objects:o.select_set(o==obj)
    bpy.ops.export_scene.gltf(filepath=str(OUT/'RedCarpet.glb'),export_format='GLB',use_selection=True,use_active_scene=True,export_yup=True)
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/'TheatreCarpet.blend'))
    bpy.ops.render.render(write_still=True)
    assert len([n for n in mat.node_tree.nodes if n.type=='TEX_IMAGE' and n.image.packed_file])==5
    print('RED_CARPET verified packed maps; assigned floor faces',count)
if __name__=='__main__':standalone()
