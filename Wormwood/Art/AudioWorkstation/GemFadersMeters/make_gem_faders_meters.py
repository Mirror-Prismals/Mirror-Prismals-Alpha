"""Actual gem fader/meter geometry, editable controls, and static glTF snapshots."""
import bpy
import bmesh
import importlib.util
import json
import math
import struct
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('gem_cut', ROOT.parent/'GemPanels/make_gem_panels.py')
gem = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gem)
PALETTE = [(0,0,1), (0,1,1), (0,1,0), (1,1,0), (1,166/255,0), (1,0,0)]
REPORT = []


def material(name, color, rough=.3, emission=0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.diffuse_color = (*color,1)
    p = mat.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value = (*color,1)
    p.inputs['Roughness'].default_value = rough
    p.inputs['Emission Color'].default_value = (*color,1)
    p.inputs['Emission Strength'].default_value = emission
    return mat


def finish(obj, ivory=False):
    if not ivory:
        return
    mat = obj.data.materials[0]
    mat.name = obj.name+'_CardinalIvory'
    tint = (230/255,224/255,212/255)
    sigma = [(-math.log(max(.015,min(.98,t)))*1.7+.03)*gem.ABSORPTION for t in tint]
    mat.diffuse_color = (*tint,1)
    vol = next(n for n in mat.node_tree.nodes if n.type == 'VOLUME_ABSORPTION')
    vol.inputs['Color'].default_value = tuple(1-s/max(sigma) for s in sigma)+(1,)
    vol.inputs['Density'].default_value = max(sigma)/mat['local_unit_metres']
    vol.label = 'Cardinal fader ivory / original RGB extinction'
    mat['source_tint_rgba_hex'] = 'E6E0D4D9'
    mat['source_sigma_per_local_unit'] = sigma


def mesh_object(col, name, vertices, faces, parent=None, mat=None):
    mesh = bpy.data.meshes.new(name+'_Mesh')
    mesh.from_pydata(vertices,[],faces)
    mesh.update()
    obj = bpy.data.objects.new(name,mesh)
    col.objects.link(obj)
    obj.parent = parent
    if mat:
        mesh.materials.append(mat)
    return obj


def prism(col, name, width, height, bottom, top, parent, mat, xy=(0,0), corner=0):
    x,y = width/2,height/2
    c = min(corner,x*.9,y*.9)
    outline = [(-x+c,-y),(x-c,-y),(x,-y+c),(x,y-c),(x-c,y),(-x+c,y),(-x,y-c),(-x,-y+c)] if c else [(-x,-y),(x,-y),(x,y),(-x,y)]
    n = len(outline)
    vs = [(px+xy[0],py+xy[1],z) for z in (bottom,top) for px,py in outline]
    fs = [list(reversed(range(n))),list(range(n,n*2))]
    fs += [(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)]
    return mesh_object(col,name,vs,fs,parent,mat)


def solid_check(obj):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    assert all(e.is_manifold for e in bm.edges),obj.name
    assert all(f.calc_area()>1e-12 for f in bm.faces),obj.name
    assert bm.calc_volume(signed=True)>0,obj.name
    bm.free()
    obj.data.calc_loop_triangles()
    return {'name':obj.name,'vertices':len(obj.data.vertices),'triangles':len(obj.data.loop_triangles),'closed_manifold':True}


def cut_well(col, housing, width, height, cy):
    cutter = prism(col,'Temporary_Well',width,height,-.0018,.003,housing.parent,None,(0,cy),.0012)
    bpy.context.view_layer.objects.active = housing
    mod = housing.modifiers.new('Real recessed control well','BOOLEAN')
    mod.operation,mod.solver,mod.object = 'DIFFERENCE','EXACT',cutter
    bpy.ops.object.modifier_apply(modifier=mod.name)
    bpy.data.objects.remove(cutter,do_unlink=True)
    housing['adaptation'] = 'Original gem exterior with a new physical 1.8 mm recess'
    solid_check(housing)
    return prism(col,housing.name+'_WellLiner',width-.0003,height-.0003,-.0017,-.0012,housing.parent,DARK,(0,cy),.0011)


def prop_driver(socket_or_obj, path, root, prop, expression, index=None):
    bpy.context.view_layer.update()
    fc = socket_or_obj.driver_add(path) if index is None else socket_or_obj.driver_add(path,index)
    d = fc.driver
    d.type = 'SCRIPTED'
    var = d.variables.new()
    var.name,var.type = 'v','SINGLE_PROP'
    var.targets[0].id = root
    var.targets[0].data_path = '["'+prop+'"]'
    d.expression = expression


def control_property(obj,name,value,lo,hi,description):
    obj[name] = value
    obj.id_properties_ui(name).update(min=lo,max=hi,soft_min=lo,soft_max=hi,description=description)


def housing(col,root,width,height,ivory):
    obj,source_report = gem.panel(col,root.name+'_Housing',width,height,(0,0))
    obj.parent = root
    obj.location = (0,0,0)
    obj.asset_clear()
    finish(obj,ivory)
    obj['purpose'] = 'Faceted control housing'
    return obj


def make_fader(col, root, ivory):
    h = .180
    body = housing(col,root,.040,h,ivory)
    track_low,track_high = -h/2+.034,h/2-.012
    cy,span = (track_low+track_high)/2,track_high-track_low
    cut_well(col,body,.020,span,cy)
    low,high = track_low+.0125,track_high-.0125
    control_property(root,'value',.72 if not ivory else .44,0,1,'0 bottom, 1 top; moves the separate slider carrier')
    root['slider_travel_y_m'] = [low,high]
    slider = bpy.data.objects.new(root.name+'_Slider',None)
    col.objects.link(slider)
    slider.parent = root
    slider.empty_display_size = .004
    prop_driver(slider,'location',root,'value',f'{low} + min(1,max(0,v))*{high-low}',1)
    cap,_ = gem.panel(col,root.name+'_Cap',.025,.025,(0,0))
    cap.parent = slider
    cap.location = (0,0,.025*.575+.0006)
    cap.asset_clear()
    finish(cap,True)
    cap['purpose'] = 'Independent movable 25 mm square gem cap'
    prism(col,root.name+'_Stem',.0035,.0035,-.001,.001,slider,DARK)
    prism(col,root.name+'_Index',.011,.00045,cap.location.z+.00004,cap.location.z+.00024,slider,DARK)
    # The bottom reserve is intentionally plain for the later UI readout.
    root['readout_reserve_m'] = .022
    cap_bottom = min(v.co.z for v in cap.data.vertices)+cap.location.z
    assert cap_bottom>.0005
    assert abs(low-.0125-track_low)<1e-8 and abs(high+.0125-track_high)<1e-8
    root['cap_clearance_m'] = cap_bottom
    root['preview_value'] = root['value']
    return []


def meter_material(root, channel):
    mat = material(root.name+'_'+channel+'_LiveSpectrum',(0,1,.2),.22,.85)
    nodes,links = mat.node_tree.nodes,mat.node_tree.links
    p = nodes.get('Principled BSDF')
    tex = nodes.new('ShaderNodeTexCoord')
    tex.location = (-1000,0)
    sep = nodes.new('ShaderNodeSeparateXYZ')
    links.new(tex.outputs['Generated'],sep.inputs[0])
    sep.location = (-800,0)
    def mathnode(op,a,b=None):
        n=nodes.new('ShaderNodeMath');n.operation=op
        if isinstance(a,(int,float)): n.inputs[0].default_value=a
        else: links.new(a,n.inputs[0])
        if b is not None:
            if isinstance(b,(int,float)):n.inputs[1].default_value=b
            else:links.new(b,n.inputs[1])
        return n.outputs[0]
    step = mathnode('MINIMUM',mathnode('FLOOR',mathnode('MULTIPLY',sep.outputs['Y'],60)),59)
    center = mathnode('DIVIDE',mathnode('ADD',step,.5),60)
    ramp=nodes.new('ShaderNodeValToRGB');ramp.location=(-300,150)
    ramp.label='Cardinal primary palette, sixty contiguous 1 dB samples'
    for i,color in enumerate(PALETTE):
        e=ramp.color_ramp.elements[i] if i<2 else ramp.color_ramp.elements.new(i/5)
        e.position=i/5;e.color=(*color,1)
    links.new(center,ramp.inputs['Fac'])
    level=nodes.new('ShaderNodeValue');level.label='Fill level / independent channel';level.location=(-600,-250)
    prop_driver(level.outputs[0],'default_value',root,'level_'+channel+'_db','min(1,max(0,(v+60)/60))')
    lit=mathnode('LESS_THAN',sep.outputs['Y'],level.outputs[0])
    strength=mathnode('ADD',mathnode('MULTIPLY',lit,.75),.25)
    mix=nodes.new('ShaderNodeMixRGB');mix.blend_type='MULTIPLY';mix.inputs[0].default_value=1
    mix.location=(0,150)
    links.new(ramp.outputs['Color'],mix.inputs[1]);links.new(strength,mix.inputs[2])
    links.new(mix.outputs[0],p.inputs['Base Color']);links.new(mix.outputs[0],p.inputs['Emission Color'])
    p.location=(250,150)
    mat['runtime_note']='Native material driver; GLB contains a static level snapshot'
    return mat


def make_meter(col,root,ivory):
    body=housing(col,root,.030,.180,ivory)
    cut_well(col,body,.013,.158,0)
    channels=[]
    for channel,x,level in [('L',-.0025,-12.4 if not ivory else -5.6),('R',.0025,-20.2 if not ivory else -9.3)]:
        control_property(root,'level_'+channel+'_db',level,-60,0,'Native material fill level; independent preview channel')
        obj=prism(col,root.name+'_'+channel+'_Spectrum',.005,.156,-.0010,-.00045,root,meter_material(root,channel),(x,0))
        obj['channel']=channel;obj['range_db']=[-60,0];obj['one_db_steps']=60
        obj['preview_db']=level
        channels.append(obj)
    window=prism(col,root.name+'_Window',.0114,.1568,-.00020,.00030,root,WINDOW,corner=.0005)
    window['purpose']='Separate removable clear protective window above both spectra'
    return channels


def palette_color(t):
    v=min(5,max(0,t*5));i=min(4,int(v));f=v-i
    return tuple(PALETTE[i][c]*(1-f)+PALETTE[i+1][c]*f for c in range(3))


def bake_channel(col,obj,root):
    # Export an exact split of the active 1 dB row, not a rounded level.
    level=root['level_'+obj['channel']+'_db']
    boundary=(level+60)/60
    out=mesh_object(col,obj.name+'_Export',[],[],root)
    verts,faces=[],[]
    mids=[]
    x=-.0025 if obj['channel']=='L' else .0025
    for i in range(60):
        a,b=i/60,(i+1)/60
        stops=[a]+([boundary] if a<boundary<b else [])+[b]
        for a,b in zip(stops,stops[1:]):
            lit=(a+b)/2<boundary
            color=tuple(c*(1 if lit else .25) for c in palette_color((i+.5)/60))
            mat=material(out.name+'_'+str(i)+('_On' if lit else '_Dim'),color,.22,.85)
            mid=len(out.data.materials);out.data.materials.append(mat)
            first=len(verts);ya,yb=-.078+.156*a,-.078+.156*b
            verts.extend([(xx,yy,zz) for zz in (-.001,-.00045) for xx,yy in [(x-.0025,ya),(x+.0025,ya),(x+.0025,yb),(x-.0025,yb)]])
            faces.extend([tuple(first+j for j in f) for f in [(3,2,1,0),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]])
            mids.extend([mid]*6)
    out.data.from_pydata(verts,[],faces);out.data.update()
    for p,i in zip(out.data.polygons,mids):p.material_index=i
    out['channel']=obj['channel'];out['snapshot_db']=level
    solid_check(out)
    return out


def export_asset(col,root,channels):
    temporary=[bake_channel(col,c,root) for c in channels]
    bpy.ops.object.select_all(action='DESELECT')
    for obj in col.objects:
        if obj not in channels:obj.select_set(True)
    original=root.location.copy();root.location=(0,0,0)
    bpy.context.view_layer.update()
    path=ROOT/(root.name+'.glb')
    bpy.ops.export_scene.gltf(filepath=str(path),export_format='GLB',use_selection=True,export_apply=True,
        export_extras=True,export_animations=False,export_cameras=False,export_lights=False,export_yup=True)
    root.location=original
    for obj in temporary:bpy.data.objects.remove(obj,do_unlink=True)
    data=path.read_bytes();length,tag=struct.unpack_from('<II',data,12)
    assert tag==0x4e4f534a
    doc=json.loads(data[20:20+length])
    for m in doc.get('materials',[]):
        source=bpy.data.materials.get(m['name'])
        if source and 'source_sigma_per_local_unit' in source:
            scale=source['local_unit_metres']
            m.setdefault('extensions',{})['KHR_materials_volume']={
                'thicknessFactor':1.15*scale,'attenuationDistance':scale,
                'attenuationColor':[math.exp(-s) for s in source['source_sigma_per_local_unit']]}
    if 'KHR_materials_volume' not in doc.setdefault('extensionsUsed',[]):doc['extensionsUsed'].append('KHR_materials_volume')
    payload=json.dumps(doc,separators=(',',':')).encode();payload+=b' '*(-len(payload)%4)
    rest=data[20+length:]
    path.write_bytes(struct.pack('<III',0x46546c67,2,20+len(payload)+len(rest))+struct.pack('<II',len(payload),0x4e4f534a)+payload+rest)
    assert all(n.get('name') not in [c.name for c in channels] for n in doc['nodes'])
    return {'file':path.name,'nodes':len(doc['nodes']),'meshes':len(doc['meshes']),'static_snapshot':True}


def main():
    global DARK,WINDOW
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    for col in list(bpy.data.collections):
        if not col.objects:bpy.data.collections.remove(col)
    scene=bpy.context.scene;scene.name='Gem Faders and Meters';scene.unit_settings.system='METRIC'
    assets=bpy.data.collections.new('01_Gem_Fader_Meter_Assets');scene.collection.children.link(assets)
    DARK=material('Graphite_Recess_and_Index',(.012,.016,.021),.3)
    WINDOW=material('Optical_Meter_Window',(1,1,1),.035)
    p=WINDOW.node_tree.nodes.get('Principled BSDF')
    p.inputs['Transmission Weight'].default_value=1;p.inputs['IOR'].default_value=1.45
    for kind,ivory,x in [('Fader',False,-.105),('Meter',False,-.055),('Fader',True,.035),('Meter',True,.085)]:
        name='Gem'+kind+('_Ivory' if ivory else '_Ruby')
        col=bpy.data.collections.new(name);assets.children.link(col)
        root=bpy.data.objects.new(name,None);col.objects.link(root);root.empty_display_size=.008
        root.location=(x,0,.030)
        root['origin_description']='Housing table centre, metres; +Y increases level, +Z outward'
        root['finish']='Cardinal ivory E6E0D4' if ivory else 'Matching ruby kit variant'
        channels=make_fader(col,root,ivory) if kind=='Fader' else make_meter(col,root,ivory)
        bpy.context.view_layer.update()
        reports=[solid_check(o) for o in col.objects if o.type=='MESH']
        if kind=='Fader':
            saved=root['value'];slider=bpy.data.objects[name+'_Slider']
            for v in (0,1):
                root['value']=float(v)
                for fc in slider.animation_data.drivers:fc.driver.is_valid=True;fc.driver.expression=fc.driver.expression
                root.update_tag();slider.update_tag();bpy.context.scene.frame_set(v+1);bpy.context.view_layer.update()
                actual=slider.evaluated_get(bpy.context.evaluated_depsgraph_get()).location.y
                assert abs(actual-root['slider_travel_y_m'][v])<1e-7,(actual,v)
            root['value']=saved;root.update_tag();bpy.context.view_layer.update()
        export=export_asset(col,root,channels)
        col.asset_mark();col.asset_data.description='Gem '+kind.lower()+', separate editable parts, metres; native controls on root'
        for tag in ('Mirror','Audio Workstation','Gem',kind):col.asset_data.tags.new(tag)
        REPORT.append({'asset':name,'components':reports,'export':export,'controls':{k:root[k] for k in ('value','level_L_db','level_R_db') if k in root}})
    # Remove orphan temporary export datablocks before saving the editable master.
    bpy.data.orphans_purge(do_recursive=True)
    gem.setup_studio(scene)
    scene.camera.location=(.11,-.32,.56);gem.aim(scene.camera,(-.010,0,.020));scene.camera.data.ortho_scale=.37
    scene.camera.data.clip_start=.001
    for obj in bpy.data.objects:
        if obj.type=='LIGHT':
            obj.location*=.20;obj.data.size*=.20;obj.data.size_y*=.20;obj.data.energy*=.04
            gem.aim(obj,(0,0,.025))
    scene.render.resolution_x,scene.render.resolution_y=1500,1200
    scene.render.filepath=str(ROOT/'GemFadersMeters_preview.png')
    bpy.ops.object.select_all(action='DESELECT')
    selected=bpy.data.objects['GemFader_Ruby'];selected.select_set(True);bpy.context.view_layer.objects.active=selected
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                sp=area.spaces.active;sp.clip_start=.001;sp.region_3d.view_perspective='CAMERA'
                sp.shading.type='SOLID';sp.shading.color_type='MATERIAL';sp.shading.show_cavity=True;sp.overlay.show_overlays=False
    bpy.data.texts.new('READ_ME_GEM_FADERS_METERS').write((ROOT/'README.txt').read_text())
    (ROOT/'GemFadersMeters_manifest.json').write_text(json.dumps({'units':'metres','assets':REPORT},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'GemFadersMeters.blend'))
    scene.render.engine='BLENDER_WORKBENCH';scene.display.shading.light='STUDIO';scene.display.shading.color_type='MATERIAL'
    scene.display.shading.show_cavity=True;scene.display.shading.cavity_type='BOTH';scene.display.shading.show_shadows=True
    scene.display.shading.background_type='WORLD';scene.world.color=(.045,.055,.075)
    scene.render.filepath=str(ROOT/'GemFadersMeters_shape_check.png')
    bpy.ops.render.render(write_still=True)
    print('GEM_FADERS_METERS_OK: four assets, closed meshes, slider endpoints, cap clearance, GLB snapshots checked')


if __name__=='__main__':main()
