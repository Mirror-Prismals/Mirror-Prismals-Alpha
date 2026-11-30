"""Cardinal pedestrian arming signal as one mesh and one shared diode array."""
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
WHITE=(.96,.98,1)
ORANGE=(1,.30,.025)
UNLIT=(.026,.029,.031)


def pos(x,y,z):return ((x-80)*U,(80-y)*U,z*U)
def f32(x):return struct.unpack('f',struct.pack('f',x))[0]


def segment_distance(p,a,b):
    d=(b[0]-a[0],b[1]-a[1]);t=max(0,min(1,((p[0]-a[0])*d[0]+(p[1]-a[1])*d[1])/max(.001,d[0]**2+d[1]**2)))
    return math.hypot(p[0]-a[0]-t*d[0],p[1]-a[1]-t*d[1])


def masks(x,y):
    walk=math.hypot(x-54,y-16)<6.8 or any(segment_distance((x,y),(a,b),(c,d))<4.2 for a,b,c,d in
        [(51,29,46,52),(48,32,34,42),(34,42,23,40),(51,30,62,43),(62,43,74,47),(46,52,34,78),(46,52,66,78)])
    hand=(34<=x<=66 and 43<=y<=69) or (40<=x<=62 and 65<=y<=82) or any(segment_distance((x,y),(a,b),(c,d))<3.6 for a,b,c,d in
        [(36,47,36,25),(45,47,45,17),(54,47,54,14),(63,48,63,21),(36,61,23,44)])
    return walk,hand


def source_diodes():
    result=[];y=f32(8);pitch=f32(2.2)
    while y<=90:
        x=f32(12)
        while x<=86:
            walk,hand=masks(x,y)
            if walk or hand:result.append((x,y,walk,hand))
            x=f32(x+pitch)
        y=f32(y+pitch)
    return result


class Mesh:
    def __init__(self):self.v=[];self.f=[];self.mi=[]
    def face(self,ids,mat=0):self.f.append(ids);self.mi.append(mat)
    def disk(self,x,y,r,z0,z1,n=12):
        start=len(self.v)
        for z in (z0,z1):self.v.extend(pos(x+r*math.cos(i*math.tau/n),y+r*math.sin(i*math.tau/n),z) for i in range(n))
        self.face(list(range(start,start+n)));self.face(list(range(start+n,start+2*n)))
        for i in range(n):self.face([start+i,start+(i+1)%n,start+(i+1)%n+n,start+i+n])
    def diode(self,x,y,edge,crown):
        start=len(self.v);n=8
        for r,z in ((.74,4.31),(.74,4.6),(.58,4.76),(.35,4.88)):
            self.v.extend(pos(x+r*math.cos(i*math.tau/n),y+r*math.sin(i*math.tau/n),z) for i in range(n))
        self.face(list(range(start,start+n)),edge)
        for layer in range(3):
            for i in range(n):self.face([start+layer*n+i,start+layer*n+(i+1)%n,start+(layer+1)*n+(i+1)%n,start+(layer+1)*n+i],edge if layer<2 else crown)
        center=len(self.v);self.v.append(pos(x,y,4.92))
        for i in range(n):self.face([start+3*n+i,start+3*n+(i+1)%n,center],crown)
    def object(self,col,name,root,mats,smooth=False):
        obj=hw.object_mesh(col,name,self.v,self.f,None,root)
        bm=bmesh.new();bm.from_mesh(obj.data);bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces));bm.to_mesh(obj.data);bm.free()
        for mat in mats:obj.data.materials.append(mat)
        for face,mi in zip(obj.data.polygons,self.mi):face.material_index=mi;face.use_smooth=smooth
        return obj


def drive(socket,path,root,expression,index=None):
    fc=socket.driver_add(path) if index is None else socket.driver_add(path,index)
    d=fc.driver;d.type='SCRIPTED'
    for name,prop in [('mode','arming_mode'),('recording','recording')]:
        v=d.variables.new();v.name=name;v.type='SINGLE_PROP';v.targets[0].id=root;v.targets[0].data_path='["'+prop+'"]'
    for name,prop in [('fps','render.fps'),('base','render.fps_base')]:
        v=d.variables.new();v.name=name;v.type='SINGLE_PROP';v.targets[0].id_type='SCENE';v.targets[0].id=bpy.context.scene;v.targets[0].data_path=prop
    d.expression=expression


def led_material(root,group,walk,hand,value,edge=False):
    name='Crosswalk_LED_'+group+('_Edge' if edge else f'_Crown_{value:.3f}')
    mat=hw.material(name,UNLIT,.23)
    p=mat.node_tree.nodes.get('Principled BSDF');p.inputs['Coat Weight'].default_value=.4;p.inputs['Coat Roughness'].default_value=.14
    walk_condition='mode == 1' if walk else 'False'
    hand_condition='mode == 2 and (not recording or max(0,(frame-1)*base/fps)%1 < 0.5)' if hand else 'False'
    off=(.012,.016,.018) if edge else UNLIT
    for i in range(3):
        w=hw.linear(WHITE[i]*value);h=hw.linear(ORANGE[i]*value);o=hw.linear(off[i])
        expression=f'{w} if ({walk_condition}) else {h} if ({hand_condition}) else {o}'
        drive(p.inputs['Base Color'],'default_value',root,expression,i)
        drive(p.inputs['Emission Color'],'default_value',root,expression,i)
    strength=1.8 if edge else 2.6
    drive(p.inputs['Emission Strength'],'default_value',root,f'{strength} if ({walk_condition}) or ({hand_condition}) else 0')
    mat['role']='LED';mat['walk_mask']=walk;mat['hand_mask']=hand;mat['brightness']=value;mat['edge']=edge
    return mat


def box(col,name,root,bounds,z0,z1,mat):
    x0,y0,x1,y1=bounds
    outline=[pos(x0,y1,0)[:2],pos(x1,y1,0)[:2],pos(x1,y0,0)[:2],pos(x0,y0,0)[:2]]
    return hw.prism(col,name,outline,z0*U,z1*U,mat,root)


def housing(col,root,mats):
    mesh=Mesh();n=100
    for inset,z in ((0,-28),(0,0),(4,3),(4,1)):
        mesh.v.extend((x,y,z*U) for x,y in hw.rounded(0,0,(160-2*inset)*U,(160-2*inset)*U,10*U,24))
    mesh.face(list(range(n)))
    for layer in range(3):
        for i in range(n):mesh.face([layer*n+i,layer*n+(i+1)%n,(layer+1)*n+(i+1)%n,(layer+1)*n+i])
    mesh.face(list(range(3*n,4*n)),1)
    mesh.object(col,'Housing',root,[mats['wall'],mats['paint']])
    box(col,'Display_Rim',root,(17,17,143,143),1,3,mats['rim'])
    glass=box(col,'Glossy_Dark_Face',root,(20,20,140,140),2.9,4,mats['glass'])
    p=mats['glass'].node_tree.nodes.get('Principled BSDF');p.inputs['Coat Weight'].default_value=.8;p.inputs['Coat Roughness'].default_value=.12
    glass['source_note']='Opaque dark glass face; reflections supplied by physical lighting'
    # Full visor with source reach and lips; close its surfaces and attach the
    # short source z=8 rear gap to the housing face.
    box(col,'Visor_Top',root,(3,3,157,7),.9,52,mats['visor_top'])
    box(col,'Visor_Top_Lip',root,(3,3,157,7),52,53,mats['visor_lip'])
    for name,x0,x1,mat in [('Left',3,7,mats['visor_left']),('Right',153,157,mats['visor_right'])]:
        m=Mesh();m.v=[pos(x,y,z) for x in (x0,x1) for y,z in [(7,.9),(156,.9),(156,30),(7,52)]]
        m.face([0,1,2,3]);m.face([4,5,6,7])
        for i in range(4):m.face([i,(i+1)%4,(i+1)%4+4,i+4])
        m.object(col,'Visor_'+name,root,[mat])
        m=Mesh();m.v=[pos(x,y,z) for x in (x0,x1) for y,z in [(7,52),(156,30),(156,31),(7,53)]]
        m.face([0,1,2,3]);m.face([4,5,6,7])
        for i in range(4):m.face([i,(i+1)%4,(i+1)%4+4,i+4])
        m.object(col,'Visor_'+name+'_Lip',root,[mats['visor_sides']])
    for x in (12,148):
        for y in (12,148):
            m=Mesh();m.disk(x,y,2.2,1,3.2,12);screw=m.object(col,f'Screw_{x}_{y}',root,[mats['screws']])
            # Recess the original slot, instead of laying a line on the cap.
            outline=[pos(x-1.2,y+.3,0)[:2],pos(x+1.2,y+.3,0)[:2],pos(x+1.2,y-.3,0)[:2],pos(x-1.2,y-.3,0)[:2]]
            hw.cut(screw,col,outline,2.7*U,3.6*U,mats['screw_slot'])


def build_leds(col,root,mats):
    points=source_diodes();seats=Mesh();diodes=Mesh();ledmats=[];indices={}
    for group,walk,hand in [('WalkOnly',True,False),('HandOnly',False,True),('Shared',True,True)]:
        edge=len(ledmats);ledmats.append(led_material(root,group,walk,hand,.54,True));crowns=[]
        for bucket in range(8):
            crowns.append(len(ledmats));ledmats.append(led_material(root,group,walk,hand,.82+.18*bucket/7))
        indices[(walk,hand)]=(edge,crowns)
    counts={'walk':0,'hand':0,'shared':0,'unique':len(points)}
    for x,y,walk,hand in points:
        value=.91+.09*math.sin(x*7.7+y*13.1);bucket=min(7,max(0,round((value-.82)/.18*7)))
        edge,crowns=indices[(walk,hand)]
        seats.disk(30+x,30+y,1.16,4.01,4.3,8);diodes.diode(30+x,30+y,edge,crowns[bucket])
        counts['walk']+=walk;counts['hand']+=hand;counts['shared']+=walk and hand
    assert counts['unique']==counts['walk']+counts['hand']-counts['shared']
    seats.object(col,'LED_Seats',root,[mats['diode']],True)
    diodes.object(col,'Shared_LED_Array',root,ledmats,True)
    return counts


def check_states(root):
    scene=bpy.context.scene;original=(root['arming_mode'],root['recording'],scene.frame_current)
    checks=[]
    for mode,recording,frame,variant in [(0,False,1,0),(1,False,1,1),(2,False,1,2),(1,True,13,1),
                                         (2,True,1,2),(2,True,12,2),(2,True,13,0),(2,True,24,0),(2,True,25,2)]:
        root['arming_mode']=mode;root['recording']=recording;root.update_tag();scene.frame_set(frame);bpy.context.view_layer.update()
        for mat in root.data.materials:
            if mat.get('role')!='LED':continue
            p=mat.node_tree.nodes.get('Principled BSDF')
            lit=(variant==1 and mat['walk_mask']) or (variant==2 and mat['hand_mask'])
            assert (p.inputs['Emission Strength'].default_value>0)==lit,(mat.name,mode,recording,frame)
            expected=WHITE if variant==1 else ORANGE
            if lit:
                for a,b in zip(p.inputs['Emission Color'].default_value[:3],expected):assert abs(a-hw.linear(b*mat['brightness']))<1e-6
            assert all(fc.driver.is_valid for fc in mat.node_tree.animation_data.drivers)
        checks.append({'mode':mode,'recording':recording,'frame':frame,'visible_variant':variant})
    root['arming_mode'],root['recording']=original[:2];root.update_tag();scene.frame_set(original[2]);bpy.context.view_layer.update()
    return checks


def export(root):
    bpy.ops.object.select_all(action='DESELECT');root.select_set(True);bpy.context.view_layer.objects.active=root
    location=root.location.copy();root.location=(0,0,0);bpy.context.view_layer.update()
    path=ROOT/'CrosswalkArming.glb'
    bpy.ops.export_scene.gltf(filepath=str(path),export_format='GLB',use_selection=True,export_apply=True,
        export_extras=True,export_animations=False,export_cameras=False,export_lights=False,export_yup=True)
    root.location=location
    raw=path.read_bytes();length,tag=struct.unpack_from('<II',raw,12);assert tag==0x4e4f534a
    doc=json.loads(raw[20:20+length])
    assert len(doc['meshes'])==1 and len(doc['nodes'])==1 and doc['nodes'][0]['name']=='CrosswalkArming'
    assert doc['nodes'][0].get('translation',[0,0,0])==[0,0,0]
    for mat in doc['materials']:
        extras=mat.get('extras',{})
        if extras.get('role')=='LED':assert (max(mat.get('emissiveFactor',[0,0,0]))>0)==extras['hand_mask']
    return {'file':path.name,'one_mesh_one_node':True,'state':'Armed, steady orange hand','zero_origin':True}


def main():
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    for col in list(bpy.data.collections):
        if not col.objects:bpy.data.collections.remove(col)
    scene=bpy.context.scene;scene.name='Crosswalk Arming Button';scene.unit_settings.system='METRIC'
    scene.render.fps=24;scene.frame_start=1;scene.frame_end=48;scene.frame_set(1)
    col=bpy.data.collections.new('01_CrosswalkArming_Asset');scene.collection.children.link(col)
    root=bpy.data.objects.new('CrosswalkArming',bpy.data.meshes.new('CrosswalkArming_Mesh'));col.objects.link(root)
    root.location=(0,0,.015);root['arming_mode']=2;root['recording']=False
    root.id_properties_ui('arming_mode').update(min=0,max=2,description='0 Dormant, 1 Tracking / white walk, 2 Armed / orange hand')
    root.id_properties_ui('recording').update(description='Armed hand flashes 0.5 seconds on / off during timeline playback')
    root['source']='Salamander137/Host/UiPedestrianSignal.h';root['source_units_to_metres']=U
    root['source_arm_mode_mapping']='0 Dormant; 3 Tracking; 1 and 2 Armed'
    root['origin_description']='Centre of front housing plane; metres; +Y up, +Z outward'
    mats={}
    for name,rgb,rough,metal in [('wall',(.067*.9,.067*.97,.067),.48,0),('paint',(.038,.045,.048),.52,0),
        ('rim',(.09,.10,.105),.36,0),('glass',(.009,.013,.016),.22,0),('diode',(.006,.009,.01),.4,0),
        ('screws',(.17,.18,.18),.3,.7),('screw_slot',(.016,.02,.023),.65,0),('visor_top',(.082,.089,.093),.43,0),
        ('visor_left',(.025,.032,.036),.43,0),('visor_right',(.06,.066,.071),.43,0),
        ('visor_lip',(.105,.113,.118),.38,0),('visor_sides',(.052,.060,.064),.4,0)]:mats[name]=hw.material('Crosswalk_'+name,rgb,rough,metal)
    housing(col,root,mats);counts=build_leds(col,root,mats)
    components=[]
    bpy.ops.object.select_all(action='DESELECT')
    for obj in list(col.objects):
        if obj==root:continue
        components.append(hw.validate(obj))
        group=obj.vertex_groups.new(name=obj.name);group.add(list(range(len(obj.data.vertices))),1,'REPLACE')
        obj.select_set(True)
    root.select_set(True);bpy.context.view_layer.objects.active=root
    bpy.ops.object.join()
    # Joining into the initially empty root can retain its empty material slot.
    for i in range(len(root.data.materials)-1,-1,-1):
        if root.data.materials[i] is None:
            assert all(face.material_index!=i for face in root.data.polygons)
            root.data.materials.pop(index=i)
    assert len(col.objects)==1 and not root.children
    root['diode_count']=counts['unique'];root['walk_diode_count']=counts['walk'];root['hand_diode_count']=counts['hand'];root['shared_diode_count']=counts['shared']
    geometry=hw.validate(root);states=check_states(root);exported=export(root)
    root.asset_mark();root.asset_data.description='Single-mesh crosswalk arming button; shared white walk / orange hand LED array'
    for tag in ('Mirror','DAW','Arming','Crosswalk'):root.asset_data.tags.new(tag)
    hw.studio.setup_studio(scene)
    scene.camera.name='Camera_CrosswalkArming';scene.camera.location=(.10,-.15,.35);hw.studio.aim(scene.camera,(0,0,.024))
    scene.camera.data.ortho_scale=.132;scene.camera.data.clip_start=.0005
    for obj in bpy.data.objects:
        if obj.type=='LIGHT':
            obj.location*=.2;obj.data.size*=.2;obj.data.size_y*=.2;obj.data.energy*=.008
            hw.studio.aim(obj,(0,0,.02))
    scene.render.resolution_x,scene.render.resolution_y=1400,1400;scene.cycles.samples=40
    scene.render.filepath=str(ROOT/'CrosswalkArming_armed.png')
    bpy.ops.object.select_all(action='DESELECT');root.select_set(True);bpy.context.view_layer.objects.active=root
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                sp=area.spaces.active;sp.clip_start=.0001;sp.region_3d.view_perspective='CAMERA';sp.shading.type='MATERIAL';sp.overlay.show_overlays=False
    bpy.data.texts.new('READ_ME_CROSSWALK_ARMING').write((ROOT/'README.txt').read_text())
    (ROOT/'CrosswalkArming_manifest.json').write_text(json.dumps({'units':'metres','source_units_to_metres':U,'diodes':counts,
        'components_before_join':components,'single_mesh':geometry,'state_checks':states,'export':exported},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'CrosswalkArming.blend'))
    scene.render.engine='BLENDER_WORKBENCH';scene.display.shading.light='STUDIO';scene.display.shading.color_type='MATERIAL'
    scene.display.shading.show_cavity=True;scene.display.shading.cavity_type='BOTH'
    scene.render.filepath=str(ROOT/'CrosswalkArming_shape_check.png');bpy.ops.render.render(write_still=True)
    print('CROSSWALK_ARMING_OK: one mesh, one shared LED array; solids, modes, blink boundaries and GLB checked')


if __name__=='__main__':main()
