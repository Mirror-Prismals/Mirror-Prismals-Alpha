"""Recover Cardinal's input-monitor signal before its 2D projection."""
import bpy
import bmesh
import importlib.util
import json
import math
import struct
from pathlib import Path
from mathutils import Vector

ROOT=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('hardware',ROOT.parent/'EdisonHardware/make_edison_hardware.py')
hw=importlib.util.module_from_spec(spec);spec.loader.exec_module(hw)
U=.0005
COLORS=[(1,.19,.13),(1,.65,.09),(.18,.91,.43)]
MODES=['Off','Auto','In']


def position(x,y,z):return (x*U,(171-y)*U,z*U)


class Mesh:
    def __init__(self):self.verts=[];self.faces=[];self.materials=[]
    def face(self,indices,material=0):self.faces.append(indices);self.materials.append(material)
    def disk(self,x,y,r,z0,z1,n=72,material=0):
        start=len(self.verts)
        for z in (z0,z1):
            self.verts.extend(position(x+r*math.cos(i*math.tau/n),y+r*math.sin(i*math.tau/n),z) for i in range(n))
        self.face(list(range(start,start+n)),material);self.face(list(range(start+n,start+2*n)),material)
        for i in range(n):self.face([start+i,start+(i+1)%n,start+(i+1)%n+n,start+i+n],material)
    def ring(self,cy,inner,outer,z0,z1,n=96,material=0):
        start=len(self.verts)
        for r,z in ((outer,z0),(outer,z1),(inner,z1),(inner,z0)):
            self.verts.extend(position(r*math.cos(i*math.tau/n),cy+r*math.sin(i*math.tau/n),z) for i in range(n))
        for a,b in ((0,1),(1,2),(2,3),(3,0)):
            for i in range(n):self.face([start+a*n+i,start+a*n+(i+1)%n,start+b*n+(i+1)%n,start+b*n+i],material)
    def hood(self,cy):
        n=65
        # Close the original open shell at its tips, back and front. The short
        # rear collar extends to the face so it is physically attached.
        for radius in (51,48.5):
            for layer in range(10):
                for i in range(n):
                    a=-3.38+i*3.57/(n-1);reach=59-9*math.cos(a)
                    z=.9 if layer==0 else 9+(layer-1)/8*(reach-9)
                    self.verts.append(position(radius*math.cos(a),cy+radius*math.sin(a),z))
        def idx(side,layer,i):return side*10*n+layer*n+i
        for side in range(2):
            for layer in range(9):
                for i in range(n-1):self.face([idx(side,layer,i),idx(side,layer,i+1),idx(side,layer+1,i+1),idx(side,layer+1,i)],side)
        for layer in (0,9):
            for i in range(n-1):self.face([idx(0,layer,i),idx(0,layer,i+1),idx(1,layer,i+1),idx(1,layer,i)],0)
        for i in (0,n-1):
            for layer in range(9):self.face([idx(0,layer,i),idx(0,layer+1,i),idx(1,layer+1,i),idx(1,layer,i)],0)
    def diode(self,x,y,bucket):
        n=8;start=len(self.verts)
        # Octagonal source diode, with a shallow rounded optical crown.
        for r,z in ((1.35,6.24),(1.35,6.4),(1.12,6.7),(.72,6.9)):
            self.verts.extend(position(x+r*math.cos(i*math.tau/n),y+r*math.sin(i*math.tau/n),z) for i in range(n))
        self.face(list(range(start,start+n)),0)
        for layer in range(3):
            for i in range(n):self.face([start+layer*n+i,start+layer*n+(i+1)%n,start+(layer+1)*n+(i+1)%n,start+(layer+1)*n+i],0 if layer<2 else 1+bucket)
        center=len(self.verts);self.verts.append(position(x,y,6.97))
        for i in range(n):self.face([start+3*n+i,start+3*n+(i+1)%n,center],1+bucket)
    def object(self,col,name,root,mats,smooth=True):
        obj=hw.object_mesh(col,name,self.verts,self.faces,None,root)
        bm=bmesh.new();bm.from_mesh(obj.data);bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces));bm.to_mesh(obj.data);bm.free()
        for mat in mats:obj.data.materials.append(mat)
        for face,mi in zip(obj.data.polygons,self.materials):face.material_index=mi;face.use_smooth=smooth
        return obj


def driver(socket,path,root,expression,index=None):
    fc=socket.driver_add(path) if index is None else socket.driver_add(path,index)
    d=fc.driver;d.type='SCRIPTED';v=d.variables.new();v.name='mode';v.type='SINGLE_PROP'
    v.targets[0].id=root;v.targets[0].data_path='["monitor_mode"]';d.expression=expression


def state_material(root,name,mode,on,off,strength=0,rough=.25):
    mat=hw.material(root.name+'_'+name,off,rough)
    p=mat.node_tree.nodes.get('Principled BSDF')
    p.inputs['Coat Weight'].default_value=.35 if strength else .12
    p.inputs['Coat Roughness'].default_value=.15
    p.inputs['Emission Color'].default_value=tuple(hw.linear(c) for c in on)+(1,)
    for i in range(3):driver(p.inputs['Base Color'],'default_value',root,f'{hw.linear(on[i])} if mode == {mode} else {hw.linear(off[i])}',i)
    driver(p.inputs['Emission Strength'],'default_value',root,f'{strength} if mode == {mode} else 0')
    mat['lamp_mode']=mode;mat['source_rgb']=list(COLORS[mode]);mat['role']=name
    return mat


def shell(col,root,mats):
    mesh=Mesh();n=100
    for inset,z in ((0,-34),(0,0),(3,2),(3,1)):
        mesh.verts.extend((x,y,z*U) for x,y in hw.rounded(0,0,(118-2*inset)*U,(342-2*inset)*U,9*U,24))
    mesh.face(list(range(n)),0)
    for layer in range(3):
        for i in range(n):mesh.face([layer*n+i,layer*n+(i+1)%n,(layer+1)*n+(i+1)%n,(layer+1)*n+i],0)
    mesh.face(list(range(3*n,4*n)),1)
    obj=mesh.object(col,root.name+'_Housing',root,[mats['wall'],mats['paint']],False)
    # A real shallow side access seam, in the original position.
    cutter=hw.prism(col,'Temporary_Seam',[(58.5*U,-156*U),(60*U,-156*U),(60*U,157*U),(58.5*U,157*U)],-25*U,-23*U,None,root)
    obj.data.materials.append(mats['seam'])
    for mat in obj.data.materials:cutter.data.materials.append(mat)
    for p in cutter.data.polygons:p.material_index=2
    bpy.context.view_layer.objects.active=obj
    mod=obj.modifiers.new('Inset access seam','BOOLEAN');mod.operation='DIFFERENCE';mod.solver='EXACT';mod.object=cutter
    if hasattr(mod,'material_mode'):mod.material_mode='INDEX'
    bpy.ops.object.modifier_apply(modifier=mod.name);bpy.data.objects.remove(cutter,do_unlink=True)
    obj['source_dimensions_units']=[118,342,34];obj['source_corner_radius']=9
    for y in (119,229):
        outline=[(-54*U,(171-y-1)*U),(54*U,(171-y-1)*U),(54*U,(171-y)*U),(-54*U,(171-y)*U)]
        hw.prism(col,root.name+f'_Divider_{y}',outline,1.95*U,2.1*U,mats['seam'],root)


def build(col,root,mats):
    shell(col,root,mats);counts=[]
    for mode,cy in enumerate((65,175,285)):
        name=root.name+'_'+MODES[mode];color=COLORS[mode]
        m=Mesh();m.disk(0,cy,49,1,3);m.object(col,name+'_Recess',root,[mats['recess']])
        m=Mesh();m.ring(cy,45,49,2.9,5);m.object(col,name+'_Rim',root,[mats['rim']])
        backing=state_material(root,MODES[mode]+'_Backing',mode,tuple(v*.12 for v in color),tuple(v*.016 for v in color),0,.38)
        m=Mesh();m.disk(0,cy,44.7,2.9,6);m.object(col,name+'_LensBacking',root,[backing])
        rings=state_material(root,MODES[mode]+'_ConcentricRings',mode,tuple(v*.17 for v in color),tuple(v*.025 for v in color),0,.3)
        m=Mesh()
        for band in range(1,11):m.ring(cy,band*4.2,band*4.2+.28,6.01,6.1,96)
        m.object(col,name+'_LensRidges',root,[rings])
        leds=Mesh();seats=Mesh();count=0
        for row in range(-10,11):
            for column in range(-10,11):
                x=column*4+(2 if row%2 else 0);y=row*4;distance=math.hypot(x,y)
                if distance>42:continue
                falloff=(1-.24*distance/44)*(.94+.06*math.sin(column*13.1+row*7.7))
                bucket=min(7,max(0,round((falloff-.64)/.36*7)))
                seats.disk(x,cy+y,1.83,6.11,6.23,8)
                leds.diode(x,cy+y,bucket);count+=1
        ledmats=[state_material(root,MODES[mode]+'_DiodeEdge',mode,tuple(v*.68 for v in color),tuple(v*.02 for v in color),2.3)]
        mix=.64 if mode==1 else .27
        warm=(1,.98,.73)
        for bucket in range(8):
            value=.64+.36*bucket/7
            rgb=tuple(((1-mix)*color[i]+mix*warm[i])*value for i in range(3))
            ledmats.append(state_material(root,MODES[mode]+f'_DiodeCrown_{bucket}',mode,rgb,tuple(v*.05 for v in color),3.2))
        seats.object(col,name+'_DiodeSeats',root,[mats['diode']])
        obj=leds.object(col,name+'_IndividualLEDs',root,ledmats)
        obj['diode_count']=count;obj['source_pitch_units']=4;obj['source_diode_radius_units']=1.35
        counts.append(count)
        m=Mesh();m.hood(cy);obj=m.object(col,name+'_OpenSunHood',root,[mats['hood'],mats['hood_inside']])
        obj['source_arc_radians']=[-3.38,.19];obj['source_inner_outer_radii']=[48.5,51]
        obj['source_tip_reach']='59 - 9*cos(angle)';obj['added_rear_collar']='Face 0.9 to source hood root 9'
        m=Mesh()
        for x in (-51,51):m.disk(x,cy+48,1.6,2.1,3,8)
        m.object(col,name+'_Fasteners',root,[mats['screws']],False)
    return counts


def check_states(root):
    initial=root['monitor_mode'];results=[]
    for mode in range(3):
        root['monitor_mode']=mode;root.update_tag();bpy.context.view_layer.update();bpy.context.scene.frame_set(1)
        for mat in bpy.data.materials:
            if not mat.name.startswith(root.name+'_') or 'lamp_mode' not in mat:continue
            p=mat.node_tree.nodes.get('Principled BSDF');strength=p.inputs['Emission Strength'].default_value
            if 'Diode' in mat['role']:assert (strength>0)==(mat['lamp_mode']==mode),(mat.name,mode,strength)
            if mat.node_tree.animation_data:
                assert all(fc.driver.is_valid for fc in mat.node_tree.animation_data.drivers),mat.name
        results.append({'mode':mode,'lamp':MODES[mode],'only_selected_lamp_emits':True})
    root['monitor_mode']=initial;root.update_tag();bpy.context.view_layer.update();bpy.context.scene.frame_set(1)
    return results


def export(col,root):
    bpy.ops.object.select_all(action='DESELECT')
    for o in col.objects:o.select_set(True)
    loc=root.location.copy();root.location=(0,0,0);bpy.context.view_layer.update()
    path=ROOT/(root.name+'.glb')
    bpy.ops.export_scene.gltf(filepath=str(path),export_format='GLB',use_selection=True,export_apply=True,
        export_extras=True,export_animations=False,export_cameras=False,export_lights=False,export_yup=True)
    root.location=loc
    raw=path.read_bytes();length,tag=struct.unpack_from('<II',raw,12);assert tag==0x4e4f534a
    doc=json.loads(raw[20:20+length]);nodes=[doc['nodes'][i] for i in doc['scenes'][doc.get('scene',0)]['nodes']]
    assert len(nodes)==1 and nodes[0]['name']==root.name and nodes[0].get('translation',[0,0,0])==[0,0,0]
    assert len(doc['meshes'])==len([o for o in col.objects if o.type=='MESH'])
    for mat in doc['materials']:
        extras=mat.get('extras',{})
        if 'Diode' not in extras.get('role',''):continue
        emits=max(mat.get('emissiveFactor',[0,0,0]))>0
        assert emits==(extras['lamp_mode']==root['monitor_mode']),(mat['name'],emits)
    return {'file':path.name,'static_mode':root['monitor_mode'],'meshes':len(doc['meshes']),'state_and_root_verified':True}


def main():
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    for col in list(bpy.data.collections):
        if not col.objects:bpy.data.collections.remove(col)
    scene=bpy.context.scene;scene.name='Cardinal Input Monitoring Traffic Light';scene.unit_settings.system='METRIC'
    mats={}
    for name,rgb,rough,metal in [
        ('wall',(.063,.0679,.07),.48,0),('paint',(.039,.046,.049),.52,0),('seam',(.023,.028,.03),.65,0),
        ('recess',(.012,.016,.018),.6,0),('rim',(.07,.078,.079),.4,0),('diode',(.009,.013,.014),.4,0),
        ('hood',(.065*.91,.065*.98,.065),.43,0),('hood_inside',(.016,.019,.021),.65,0),('screws',(.14,.15,.15),.3,.7)]:
        mats[name]=hw.material('Monitor_'+name,rgb,rough,metal)
    parent=bpy.data.collections.new('01_InputMonitor_Assets');scene.collection.children.link(parent)
    reports=[];roots=[]
    for mode in range(3):
        name='InputMonitor_'+MODES[mode];col=bpy.data.collections.new(name);parent.children.link(col)
        root=bpy.data.objects.new(name,None);col.objects.link(root);root.location=((mode-1)*.080,0,.018)
        root.empty_display_size=.008;root['monitor_mode']=mode
        root.id_properties_ui('monitor_mode').update(min=0,max=2,description='0 Off (red), 1 Auto (amber), 2 In (green); one lamp selected')
        root['origin_description']='Front face centre; metres; +Y up, +Z outward'
        root['source_units_to_metres']=U;root['source']='Salamander137/BaseSystem/DawInputMonitoringSystem.cpp:80-174'
        root['audio_note']='Appearance only; In monitors always, Auto when armed, Off never. No host behavior included.'
        counts=build(col,root,mats)
        states=check_states(root)
        components=[hw.validate(o) for o in col.objects if o.type=='MESH']
        result=export(col,root)
        col.asset_mark();col.asset_data.description='Original Cardinal input monitor traffic light; editable Off/Auto/In lamp property'
        for tag in ('Mirror','DAW','Input monitoring','Traffic light'):col.asset_data.tags.new(tag)
        reports.append({'name':name,'diodes_per_lamp':counts,'states':states,'components':components,'export':result})
        roots.append(root)
    hw.studio.setup_studio(scene)
    scene.camera.name='Camera_InputMonitor';scene.camera.location=(.17,-.24,.60);hw.studio.aim(scene.camera,(0,0,.023))
    scene.camera.data.ortho_scale=.31;scene.camera.data.clip_start=.0005
    for obj in bpy.data.objects:
        if obj.type=='LIGHT':
            obj.location*=.25;obj.data.size*=.25;obj.data.size_y*=.25;obj.data.energy*=.014
            hw.studio.aim(obj,(0,0,.02))
    scene.render.resolution_x,scene.render.resolution_y=1650,1450;scene.cycles.samples=48
    scene.render.filepath=str(ROOT/'InputMonitor_preview.png')
    bpy.ops.object.select_all(action='DESELECT');roots[1].select_set(True);bpy.context.view_layer.objects.active=roots[1]
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                sp=area.spaces.active;sp.clip_start=.0001;sp.region_3d.view_perspective='CAMERA'
                sp.shading.type='MATERIAL';sp.overlay.show_overlays=False
    bpy.data.texts.new('READ_ME_INPUT_MONITOR').write((ROOT/'README.txt').read_text())
    (ROOT/'InputMonitor_manifest.json').write_text(json.dumps({'units':'metres','source_units_to_metres':U,'assets':reports},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'InputMonitor.blend'))
    scene.render.engine='BLENDER_WORKBENCH';scene.display.shading.light='STUDIO';scene.display.shading.color_type='MATERIAL'
    scene.display.shading.show_cavity=True;scene.display.shading.cavity_type='BOTH'
    scene.render.filepath=str(ROOT/'InputMonitor_shape_check.png');bpy.ops.render.render(write_still=True)
    print('INPUT_MONITOR_OK: all solids closed; each of 3 states selects one lamp; GLB states and roots verified')


if __name__=='__main__':main()
