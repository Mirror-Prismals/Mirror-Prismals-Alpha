"""Model Cardinal's perforated magnetic tape clip language as real solids."""
import bpy
import bmesh
import importlib.util
import json
import math
import struct
from pathlib import Path
from mathutils import Vector
from mathutils.bvhtree import BVHTree

ROOT=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('gem_studio',ROOT.parent/'GemPanels/make_gem_panels.py')
studio=importlib.util.module_from_spec(spec);spec.loader.exec_module(studio)
HEIGHT=.036
THICKNESS=.00045
SPECS=[('Short',.055,(-.070,.095),False),('Medium',.110,(.045,.035),False),
       ('Long',.220,(-.012,-.025),False),('Audio',.165,(.010,-.085),True)]


def linear(c):
    return c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4


def stock_material(name,rgb,roughness,grain=True):
    mat=bpy.data.materials.new(name);mat.use_nodes=True
    color=tuple(linear(c) for c in rgb)
    mat.diffuse_color=(*color,1)
    n,l=mat.node_tree.nodes,mat.node_tree.links
    p=n.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,1)
    p.inputs['Metallic'].default_value=0;p.inputs['Roughness'].default_value=roughness
    p.inputs['IOR'].default_value=1.47
    p.inputs['Coat Weight'].default_value=.16;p.inputs['Coat Roughness'].default_value=.28
    if p.inputs.get('Anisotropic IOR Level'):
        p.inputs['Anisotropic IOR Level'].default_value=.32
    if grain:
        tc=n.new('ShaderNodeTexCoord');tc.location=(-900,0)
        scale=n.new('ShaderNodeVectorMath');scale.operation='MULTIPLY';scale.location=(-700,0)
        scale.inputs[1].default_value=(35,3200,2200)
        l.new(tc.outputs['Object'],scale.inputs[0])
        noise=n.new('ShaderNodeTexNoise');noise.location=(-500,0)
        noise.inputs['Scale'].default_value=1;noise.inputs['Detail'].default_value=2
        noise.inputs['Roughness'].default_value=.65;l.new(scale.outputs[0],noise.inputs['Vector'])
        r=n.new('ShaderNodeMapRange');r.location=(-250,50)
        r.inputs['From Min'].default_value=0;r.inputs['From Max'].default_value=1
        r.inputs['To Min'].default_value=roughness-.045;r.inputs['To Max'].default_value=roughness+.045
        l.new(noise.outputs['Fac'],r.inputs['Value']);l.new(r.outputs['Result'],p.inputs['Roughness'])
        bump=n.new('ShaderNodeBump');bump.location=(-230,-160)
        bump.inputs['Strength'].default_value=.16;bump.inputs['Distance'].default_value=.000004
        l.new(noise.outputs['Fac'],bump.inputs['Height']);l.new(bump.outputs['Normal'],p.inputs['Normal'])
    mat['gltf_roughness']=roughness
    mat['source_color_srgb']=list(rgb)
    return mat


def newmesh(col,name,verts,faces,mats,parent=None):
    mesh=bpy.data.meshes.new(name+'_Mesh');mesh.from_pydata(verts,[],faces);mesh.update()
    obj=bpy.data.objects.new(name,mesh);col.objects.link(obj);obj.parent=parent
    for mat in mats:mesh.materials.append(mat)
    return obj


def add_prism(verts,faces,outline,z0,z1):
    offset=len(verts);count=len(outline)
    verts.extend([(x,y,z) for z in (z0,z1) for x,y in outline])
    faces.append(tuple(offset+i for i in reversed(range(count))))
    faces.append(tuple(offset+count+i for i in range(count)))
    faces.extend([(offset+i,offset+(i+1)%count,offset+(i+1)%count+count,offset+i+count) for i in range(count)])


def parameters(length):
    # All pixel-space clamps from AppendTapeStrip, converted at 1 mm per unit.
    mm=.001;h=HEIGHT/mm
    rail=max(5,min(10,h*.19))*mm
    hole_h=max(2.8,min(5,rail/mm*.5))*mm
    hole_w=max(4.2,min(7.2,hole_h/mm*1.45))*mm
    pitch=max(10,min(17,hole_w/mm*2.25))*mm
    corner=min(1.5*mm,hole_h*.28)
    centers=[];x=.55*pitch
    while x+hole_w/2<=length-mm and len(centers)<512:
        centers.append(x);x+=pitch
    return rail,hole_h,hole_w,pitch,corner,centers


def validate(obj,holes=None):
    bm=bmesh.new();bm.from_mesh(obj.data)
    assert all(e.is_manifold for e in bm.edges),obj.name+' nonmanifold'
    min_area=min(f.calc_area() for f in bm.faces)
    assert min_area>1e-16,(obj.name+' degenerate face',min_area)
    volume=bm.calc_volume(signed=True);assert volume>0,obj.name+' winding'
    assert all(math.isfinite(c) for v in bm.verts for c in v.co)
    euler=len(bm.verts)-len(bm.edges)+len(bm.faces)
    if holes is not None:assert euler==2-2*holes,(obj.name,euler,holes)
    bm.free();obj.data.calc_loop_triangles()
    return dict(name=obj.name,vertices=len(obj.data.vertices),triangles=len(obj.data.loop_triangles),
                closed_manifold=True,volume_m3=volume,euler_characteristic=euler,min_face_area_m2=min_area)


def add_curl(obj,length):
    obj.shape_key_add(name='Flat')
    key=obj.shape_key_add(name='Lift_Right_End')
    key.value=0.0
    start=length*.66;span=length-start;angle=1.13;radius=span/angle
    for v in key.data:
        x,y,z=v.co
        if x<=start:continue
        a=(x-start)/radius
        v.co=(start+(radius-z)*math.sin(a),y,radius*(1-math.cos(a))+z*math.cos(a))
    obj['curl_note']='Optional art pose; Flat is the timing-aligned footprint. No physical simulation.'
    return key


def tape(col,root,length):
    rail,hh,hw,pitch,corner,centers=parameters(length)
    ys=[-HEIGHT/2,-HEIGHT/2+rail,HEIGHT/2-rail,HEIGHT/2]
    # Regular cross-sections keep the optional curl smooth without an expensive
    # isotropic subdivision of the whole face. Shared rails remain one solid.
    sections=math.ceil(length/.0012)
    xs=[length*i/sections for i in range(sections+1)]
    top_offset=4*len(xs)
    vs=[(x,y,z) for z in (0,THICKNESS) for x in xs for y in ys]
    fs=[];indices=[]
    for k in range(sections):
        i=k*4;t=i+top_offset
        for j in range(3):
            fs += [(i+j,i+j+1,i+j+5,i+j+4),(t+j,t+j+4,t+j+5,t+j+1)]
            indices += [2,0 if j==1 else 1]
        fs += [(i,i+4,t+4,t),(i+3,t+3,t+7,i+7)];indices += [2,2]
    end=4*sections
    for j in range(3):
        fs += [(j,j+top_offset,j+1+top_offset,j+1),
               (end+j,end+j+1,end+j+1+top_offset,end+j+top_offset)]
        indices += [2,2]
    body=newmesh(col,root.name+'_Tape',vs,fs,[OXIDE,RAIL,BACKING],root)
    for f,i in zip(body.data.polygons,indices):f.material_index=i
    cutters_v,cutters_f=[],[];hole_positions=[]
    for x in centers:
        for y in (-HEIGHT/2+rail/2,HEIGHT/2-rail/2):
            a,b=hw/2,hh/2;c=corner
            outline=[(x-a+c,y-b),(x+a-c,y-b),(x+a,y-b+c),(x+a,y+b-c),
                     (x+a-c,y+b),(x-a+c,y+b),(x-a,y+b-c),(x-a,y-b+c)]
            add_prism(cutters_v,cutters_f,outline,-.001,.002)
            hole_positions.append((x,y))
    cutter=newmesh(col,'Temporary_Perforation_Cutter',cutters_v,cutters_f,[OXIDE,RAIL,BACKING],root)
    for f in cutter.data.polygons:f.material_index=2
    bpy.context.view_layer.objects.active=body
    mod=body.modifiers.new('Genuine perforations through the tape','BOOLEAN')
    mod.operation='DIFFERENCE';mod.solver='EXACT';mod.object=cutter
    bpy.ops.object.modifier_apply(modifier=mod.name);bpy.data.objects.remove(cutter,do_unlink=True)
    # Refine the curved end to a bounded edge length. A coarse chord would
    # otherwise cut above the much finer, separately modeled waveform.
    bm=bmesh.new();bm.from_mesh(body.data)
    bmesh.ops.triangulate(bm,faces=list(bm.faces))
    for _ in range(12):
        long_edges=[e for e in bm.edges if abs(e.verts[1].co.x-e.verts[0].co.x)>.0012 and max(v.co.x for v in e.verts)>length*.66-.002]
        if not long_edges:break
        bmesh.ops.subdivide_edges(bm,edges=long_edges,cuts=1,use_grid_fill=True)
        bmesh.ops.triangulate(bm,faces=list(bm.faces))
    assert not [e for e in bm.edges if abs(e.verts[1].co.x-e.verts[0].co.x)>.001201 and max(v.co.x for v in e.verts)>length*.66-.002]
    bm.to_mesh(body.data);bm.free();body.data.update()
    bevel=body.modifiers.new('Forty micron cut edge','BEVEL')
    bevel.width=.00004;bevel.segments=2;bevel.limit_method='ANGLE';bevel.angle_limit=.45
    bpy.ops.object.modifier_apply(modifier=bevel.name)
    # Boolean intersections and a micrometre bevel can leave submicron slivers.
    # Weld them before deforming, where float precision would collapse them.
    bm=bmesh.new();bm.from_mesh(body.data)
    bmesh.ops.remove_doubles(bm,verts=list(bm.verts),dist=.0000002)
    bmesh.ops.dissolve_degenerate(bm,edges=list(bm.edges),dist=.0000002)
    bm.to_mesh(body.data);bm.free();body.data.update()
    report=validate(body,len(hole_positions))
    # Mesh-local ray tests ensure the dark shapes are actual holes, not decals.
    for x,y in hole_positions:
        assert not body.ray_cast(Vector((x,y,.004)),Vector((0,0,-1)),distance=.008)[0]
    assert body.ray_cast(Vector((length*.5,0,.004)),Vector((0,0,-1)),distance=.008)[0]
    uv=body.data.uv_layers.new(name='ClipSurface')
    for poly in body.data.polygons:
        for li in poly.loop_indices:
            v=body.data.vertices[body.data.loops[li].vertex_index].co
            uv.data[li].uv=(v.x/length,v.y/HEIGHT+.5)
    body['reference']='Salamander137/BaseSystem/DawClipUISystem.cpp:57-113'
    body['length_m']=length;body['height_m']=HEIGHT;body['thickness_m']=THICKNESS
    body['content_bounds_m']=[0,length,-HEIGHT/2+rail+.001,HEIGHT/2-rail-.001]
    body['through_holes']=len(hole_positions);body['hole_pitch_m']=pitch
    add_curl(body,length)
    report.update(length_m=length,height_m=HEIGHT,thickness_m=THICKNESS,rail_height_m=rail,
                  hole_dimensions_m=[hw,hh],hole_pitch_m=pitch,holes=len(hole_positions),
                  ray_checked_through_holes=True,content_bounds_m=list(body['content_bounds_m']))
    return body,report


def waveform(col,root,length):
    # A removable, illustrative stereo waveform. No user audio is represented.
    vs,fs=[],[]
    for channel,cy in enumerate((-.0045,.0045)):
        for i in range(150):
            t=i/149;x=.004+t*(length-.008)
            envelope=.16+.55*math.exp(-((t-.21)/.11)**2)+.48*math.exp(-((t-.61)/.20)**2)
            detail=.38+.62*abs(math.sin(i*1.93+channel*.7)*math.cos(i*.39))
            a=.0031*envelope*detail+.00008;w=.00022
            add_prism(vs,fs,[(x-w/2,cy-a),(x+w/2,cy-a),(x+w/2,cy+a),(x-w/2,cy+a)],THICKNESS+.000018,THICKNESS+.000065)
    obj=newmesh(col,root.name+'_Waveform_Example',vs,fs,[INK],root)
    obj['purpose']='Separate removable example graphic; not extracted from audio'
    add_curl(obj,length)
    validate(obj)
    return obj


def export(col,root):
    bpy.ops.object.select_all(action='DESELECT')
    for obj in col.objects:
        obj.select_set(True)
        if obj.type=='MESH' and obj.data.shape_keys:
            obj.data.shape_keys.key_blocks['Lift_Right_End'].value=0.0
    position=root.location.copy();root.location=(0,0,0)
    bpy.context.view_layer.update()
    path=ROOT/(root.name+'.glb')
    bpy.ops.export_scene.gltf(filepath=str(path),export_format='GLB',use_selection=True,export_extras=True,
        export_apply=False,export_animations=False,export_cameras=False,export_lights=False,export_yup=True)
    root.location=position
    # glTF cannot encode native Noise/Bump nodes; preserve the intended mean
    # roughness explicitly rather than allowing an unconnected socket fallback.
    data=path.read_bytes();length,kind=struct.unpack_from('<II',data,12)
    assert kind==0x4e4f534a;doc=json.loads(data[20:20+length])
    for mat in doc.get('materials',[]):
        original=bpy.data.materials.get(mat['name'])
        if original and 'gltf_roughness' in original:
            mat.setdefault('pbrMetallicRoughness',{})['roughnessFactor']=original['gltf_roughness']
    payload=json.dumps(doc,separators=(',',':')).encode();payload+=b' '*(-len(payload)%4)
    rest=data[20+length:]
    path.write_bytes(struct.pack('<III',0x46546c67,2,20+len(payload)+len(rest))+struct.pack('<II',len(payload),0x4e4f534a)+payload+rest)
    assert len(doc['meshes'])==len([o for o in col.objects if o.type=='MESH'])
    assert all(len(p.get('targets',[]))==1 for m in doc['meshes'] for p in m['primitives'])
    assert all(not any(m.get('weights',[])) for m in doc['meshes'])
    return dict(file=path.name,mesh_count=len(doc['meshes']),flat_default=True,morph_target='Lift_Right_End')


def main():
    global OXIDE,RAIL,BACKING,INK
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    for c in list(bpy.data.collections):
        if not c.objects:bpy.data.collections.remove(c)
    scene=bpy.context.scene;scene.name='Magnetic Tape Clip Kit';scene.unit_settings.system='METRIC'
    assets=bpy.data.collections.new('01_Tape_Clip_Assets');scene.collection.children.link(assets)
    brown=(138/255,87/255,51/255)
    OXIDE=stock_material('Warm_Brown_Magnetic_Oxide',brown,.34)
    RAIL=stock_material('Darker_Perforated_Rails',tuple(c*.72 for c in brown),.29)
    BACKING=stock_material('Dark_Acetate_Backing',tuple(c*.43 for c in brown),.24)
    INK=stock_material('Waveform_Warm_Ink',(.77,.68,.51),.55,False)
    reports=[]
    for suffix,length,center,audio in SPECS:
        name='TapeClip_'+suffix
        col=bpy.data.collections.new(name);assets.children.link(col)
        root=bpy.data.objects.new(name,None);col.objects.link(root);root.empty_display_size=.006
        root.location=(center[0]-length/2,center[1],.002)
        root['origin_description']='Left edge at time zero; lane centre; underside. Metres, +X time, +Z outward.'
        body,report=tape(col,root,length)
        overlay=waveform(col,root,length) if audio else None
        report['export']=export(col,root)
        if audio:
            body.data.shape_keys.key_blocks['Lift_Right_End'].value=.65
            overlay.data.shape_keys.key_blocks['Lift_Right_End'].value=.65
            # Evaluate the art pose as well as the flat master before saving.
            bpy.context.view_layer.update()
            for obj in (body,overlay):
                evaluated=obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
                mesh=bpy.data.meshes.new_from_object(evaluated)
                check=bpy.data.objects.new('Temporary_Curl_Check',mesh)
                validate(check,len(parameters(length)[-1])*2 if obj==body else None)
                bpy.data.objects.remove(check);bpy.data.meshes.remove(mesh)
            depsgraph=bpy.context.evaluated_depsgraph_get()
            tape_mesh=body.evaluated_get(depsgraph).to_mesh()
            wave_mesh=overlay.evaluated_get(depsgraph).to_mesh()
            tree=BVHTree.FromPolygons([v.co for v in tape_mesh.vertices],[list(f.vertices) for f in tape_mesh.polygons])
            clearances=[]
            for v in wave_mesh.vertices:
                hit,_,_,_=tree.ray_cast(v.co+Vector((0,0,.05)),Vector((0,0,-1)),.1)
                assert hit is not None
                clearances.append(v.co.z-hit.z)
            assert min(clearances)>.000002,('Waveform intersects curled tape',min(clearances))
            body.evaluated_get(depsgraph).to_mesh_clear();overlay.evaluated_get(depsgraph).to_mesh_clear()
            report['lifted_waveform_min_clearance_m']=min(clearances)
            report['presentation_curl']=.65
        col.asset_mark();col.asset_data.description='Perforated magnetic tape clip, editable flat master and optional end-lift shape key'
        for tag in ('Mirror','Audio Workstation','Tape','Clip'):col.asset_data.tags.new(tag)
        reports.append(report)
    studio.setup_studio(scene)
    camera=scene.camera;camera.name='Camera_Tape_Clips'
    camera.location=(.12,-.30,.55);studio.aim(camera,(0,0,.004));camera.data.ortho_scale=.36;camera.data.clip_start=.001
    for obj in bpy.data.objects:
        if obj.type=='LIGHT':
            obj.location*=.20;obj.data.size*=.20;obj.data.size_y*=.20;obj.data.energy*=.008
            studio.aim(obj,(0,0,.003))
    scene.render.resolution_x,scene.render.resolution_y=1440,1320
    scene.render.filepath=str(ROOT/'TapeClips_preview.png')
    scene.cycles.samples=40
    bpy.ops.object.select_all(action='DESELECT')
    active=bpy.data.objects['TapeClip_Long'];active.select_set(True);bpy.context.view_layer.objects.active=active
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                sp=area.spaces.active;sp.clip_start=.0001;sp.region_3d.view_perspective='CAMERA'
                sp.shading.type='SOLID';sp.shading.color_type='MATERIAL';sp.shading.show_cavity=True;sp.overlay.show_overlays=False
    bpy.data.texts.new('READ_ME_TAPE_CLIPS').write((ROOT/'README.txt').read_text())
    (ROOT/'TapeClips_manifest.json').write_text(json.dumps({'units':'metres','source_color':'8A5733','assets':reports},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'TapeClips.blend'))
    scene.render.engine='BLENDER_WORKBENCH';scene.display.shading.light='STUDIO';scene.display.shading.color_type='MATERIAL'
    scene.display.shading.show_cavity=True;scene.display.shading.cavity_type='BOTH';scene.display.shading.show_shadows=True
    scene.display.shading.background_type='WORLD';scene.world.color=(.05,.06,.075)
    scene.render.filepath=str(ROOT/'TapeClips_shape_check.png');bpy.ops.render.render(write_still=True)
    print('TAPE_CLIPS_OK: four assets; manifold solids, true perforations, curl poses and flat GLB morph exports validated')


if __name__=='__main__':main()
