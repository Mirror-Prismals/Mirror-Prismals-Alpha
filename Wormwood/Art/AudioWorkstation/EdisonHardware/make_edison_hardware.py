"""Build real 3D hardware from Cardinal's UiOutlet 2D geometry."""
import bpy
import bmesh
import importlib.util
import json
import math
import struct
from pathlib import Path
from mathutils import Vector

ROOT=Path(__file__).resolve().parent
U=.0005
SOCKET_SIZE=112*U
SOCKET_DEPTH=SOCKET_SIZE
SOCKET_ROUND=14*U
SOCKET_FACE_Z=SOCKET_DEPTH+.002
PLUG_DEPTH=.034
PLUG_CORD_Z=PLUG_DEPTH*.55
PLUG_BOOT_THICKNESS=.011
spec=importlib.util.spec_from_file_location('hardware_studio',ROOT.parent/'GemPanels/make_gem_panels.py')
studio=importlib.util.module_from_spec(spec);spec.loader.exec_module(studio)
M={}


def linear(c):
    return c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4


def material(name,rgb,roughness=.4,metal=0):
    mat=bpy.data.materials.new(name);mat.use_nodes=True
    color=tuple(linear(v) for v in rgb)
    mat.diffuse_color=(*color,1)
    p=mat.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value=(*color,1)
    p.inputs['Roughness'].default_value=roughness;p.inputs['Metallic'].default_value=metal
    p.inputs['IOR'].default_value=1.48
    mat['source_rgb']=list(rgb)
    return mat


def xy(x,y,plug=False):
    # Resolve the source's fake extrusion into actual depth, keeping its face
    # details and cable registered to the same unprojected plug body.
    if plug:x-=18;y-=18
    return ((x-72)*U,(72-y)*U)


def rounded(cx,cy,width,height,radius,segments=8):
    r=min(radius,width/2,height/2);out=[]
    for x,y,a in [(cx+width/2-r,cy+height/2-r,0),(cx-width/2+r,cy+height/2-r,90),
                  (cx-width/2+r,cy-height/2+r,180),(cx+width/2-r,cy-height/2+r,270)]:
        for i in range(segments+1):
            t=math.radians(a+90*i/segments);out.append((x+r*math.cos(t),y+r*math.sin(t)))
    return out


def d_shape(cx,cy,radius,flat):
    # An arched crown and flat bottom, matching the source ground silhouette.
    theta=math.asin(flat/radius)
    return [(cx+radius*math.cos(-theta+(math.pi+2*theta)*i/40),
             cy+radius*math.sin(-theta+(math.pi+2*theta)*i/40)) for i in range(41)]


def object_mesh(col,name,vertices,faces,mat,parent=None):
    mesh=bpy.data.meshes.new(name+'_Mesh');mesh.from_pydata(vertices,[],faces);mesh.update()
    obj=bpy.data.objects.new(name,mesh);col.objects.link(obj);obj.parent=parent
    if mat:mesh.materials.append(mat)
    return obj


def prism(col,name,outline,z0,z1,mat,parent):
    n=len(outline)
    verts=[(x,y,z) for z in (z0,z1) for x,y in outline]
    faces=[list(reversed(range(n))),list(range(n,2*n))]
    faces.extend([(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)])
    return object_mesh(col,name,verts,faces,mat,parent)


def molded(col,name,center,width,height,radius,z0,z1,shoulder,mat,parent):
    # Side wall plus rounded top shoulder; planar top retains the source cut.
    layers=[(0,z0),(0,z1-shoulder)]
    for i in range(1,7):
        a=math.pi/2*i/6
        layers.append((shoulder*(1-math.cos(a)),z1-shoulder+shoulder*math.sin(a)))
    verts=[]
    for inset,z in layers:
        verts.extend([(x,y,z) for x,y in rounded(*center,width-2*inset,height-2*inset,max(.00005,radius-inset))])
    n=len(verts)//len(layers)
    faces=[list(reversed(range(n))),list(range((len(layers)-1)*n,len(verts)))]
    for j in range(len(layers)-1):
        faces.extend([(j*n+i,j*n+(i+1)%n,(j+1)*n+(i+1)%n,(j+1)*n+i) for i in range(n)])
    obj=object_mesh(col,name,verts,faces,mat,parent)
    for poly in obj.data.polygons:poly.use_smooth=poly.index>1
    return obj


def bevel(obj,width=.00012):
    bpy.context.view_layer.objects.active=obj
    mod=obj.modifiers.new('Small manufactured edge','BEVEL');mod.width=width;mod.segments=2
    mod.limit_method='ANGLE';mod.angle_limit=.5
    bpy.ops.object.modifier_apply(modifier=mod.name)


def cut(obj,col,outline,z0,z1,inside):
    cutter=prism(col,'Temporary_Cavity',outline,z0,z1,inside,obj.parent)
    # Match material indices explicitly: Boolean INDEX maps into target slots.
    if inside.name not in obj.data.materials:obj.data.materials.append(inside)
    inside_index=obj.data.materials.find(inside.name)
    cutter.data.materials.clear()
    for mat in obj.data.materials:cutter.data.materials.append(mat)
    for face in cutter.data.polygons:face.material_index=inside_index
    bpy.context.view_layer.objects.active=obj
    mod=obj.modifiers.new('Physical recess','BOOLEAN');mod.operation='DIFFERENCE';mod.solver='EXACT';mod.object=cutter
    if hasattr(mod,'material_mode'):mod.material_mode='INDEX'
    bpy.ops.object.modifier_apply(modifier=mod.name)
    bpy.data.objects.remove(cutter,do_unlink=True)


def lip(col,name,outer,inner,mat,parent):
    assert len(outer)==len(inner)
    n=len(outer)
    verts=[(x,y,z) for outline,z in [(outer,.00006),(inner,-.00028),(inner,-.0005),(outer,-.0005)] for x,y in outline]
    faces=[]
    for a,b in [(0,1),(1,2),(2,3),(3,0)]:
        for i in range(n):faces.append((a*n+i,a*n+(i+1)%n,b*n+(i+1)%n,b*n+i))
    obj=object_mesh(col,name,verts,faces,mat,parent)
    for p in obj.data.polygons:p.use_smooth=True
    return obj


def curve_mesh(obj):
    mesh=bpy.data.meshes.new_from_object(obj.evaluated_get(bpy.context.evaluated_depsgraph_get()))
    # Blender's curve caps duplicate rim vertices; weld the coincident seams
    # on conversion while leaving the editable source Bezier untouched.
    bm=bmesh.new();bm.from_mesh(mesh)
    bmesh.ops.remove_doubles(bm,verts=list(bm.verts),dist=1e-7)
    bm.to_mesh(mesh);bm.free();mesh.update()
    return mesh


def validate(obj):
    mesh=curve_mesh(obj) if obj.type=='CURVE' else obj.data
    bm=bmesh.new();bm.from_mesh(mesh)
    assert all(e.is_manifold for e in bm.edges),obj.name+' nonmanifold'
    assert all(f.calc_area()>1e-15 for f in bm.faces),obj.name+' degenerate face'
    volume=bm.calc_volume(signed=True);assert volume>0,(obj.name,volume)
    assert all(math.isfinite(c) for v in bm.verts for c in v.co)
    bm.free();mesh.calc_loop_triangles()
    report={'name':obj.name,'vertices':len(mesh.vertices),'triangles':len(mesh.loop_triangles),'closed_manifold':True,'volume_m3':volume}
    if obj.type=='CURVE':bpy.data.meshes.remove(mesh)
    return report


def socket_housing(col,root):
    # UiOutlet's 11-unit offset is a painted oblique extrusion, not a physical
    # enclosure depth. The requested solid is a rounded cube, including its
    # rear edges; keep Z=0 as the unchanged plug mating plane.
    r=SOCKET_ROUND;layers=[]
    for i in range(9):
        a=math.pi*.5*i/8
        layers.append((r*(1-math.sin(a)),-SOCKET_DEPTH+r*(1-math.cos(a))))
    layers.append((0,-r))
    for i in range(1,9):
        a=math.pi*.5*i/8
        layers.append((r*(1-math.cos(a)),-r+r*math.sin(a)))
    verts=[]
    for inset,z in layers:
        verts.extend((x,y,z) for x,y in rounded(0,0,SOCKET_SIZE-2*inset,
            SOCKET_SIZE-2*inset,max(.00005,r-inset)))
    n=len(verts)//len(layers)
    faces=[list(reversed(range(n))),list(range((len(layers)-1)*n,len(verts)))]
    for j in range(len(layers)-1):
        faces.extend((j*n+i,j*n+(i+1)%n,(j+1)*n+(i+1)%n,(j+1)*n+i) for i in range(n))
    shell=object_mesh(col,'EdisonSocket_Housing',verts,faces,M['ivory'],root)
    for poly in shell.data.polygons:poly.use_smooth=poly.index>1
    shell['housing_dimensions_m']=[SOCKET_SIZE,SOCKET_SIZE,SOCKET_DEPTH]
    shell['edge_rounding_m']=r
    return shell


def socket(col,root):
    shell=socket_housing(col,root)
    sockets=[]
    for name,x,y,w,h,r in [('Neutral',49,59,9,29,1.5),('Live',95,59,7.4,23.4,1.3)]:
        cx,cy=xy(x,y)
        opening=rounded(cx,cy,w*U,h*U,r*U)
        mouth=rounded(cx,cy,(w+1.2)*U,(h+1.2)*U,(r+.6)*U)
        cut(shell,col,mouth,-.0047,.002,M['inside'])
        rim=lip(col,'EdisonSocket_'+name+'_Lip',rounded(cx,cy,(w+2.6)*U,(h+2.6)*U,(r+1.3)*U),opening,M['lip'],root)
        rim['source_center_xy']=[x,y];rim['source_opening_wh']=[w,h]
        sockets.append((name,cx,cy,w*U,h*U))
    cx,cy=xy(72,99.8)
    cut(shell,col,d_shape(cx,cy,9.5*U,3.7*U),-.0047,.002,M['ground'])
    lip(col,'EdisonSocket_Ground_Lip',d_shape(cx,cy,10.2*U,4.2*U),d_shape(cx,cy,8.9*U,3.3*U),M['lip'],root)
    shell['reference']='Salamander137/Host/UiOutlet.h:177-192'
    shell['source_size']=112;shell['source_projected_depth']=11
    shell['design_note']='Rounded cube requested for the 3D port; source projected depth is not physical thickness'
    # Source slot interiors are now genuine recessed volumes, not face decals.
    bpy.context.view_layer.update()
    for _,x,y,_,_ in sockets:
        found,where,_,face=shell.ray_cast(Vector((x,y,.005)),Vector((0,0,-1)),distance=.02)
        assert found and abs(where.z+.0047)<1e-6,(x,y,where)
        assert shell.data.materials[shell.data.polygons[face].material_index]==M['inside']
    found,where,_,face=shell.ray_cast(Vector((cx,cy,.005)),Vector((0,0,-1)),distance=.02)
    assert found and abs(where.z+.0047)<1e-6
    assert shell.data.materials[shell.data.polygons[face].material_index]==M['ground']
    found,where,_,_=shell.ray_cast(Vector((0,0,.005)),Vector((0,0,-1)),distance=.02)
    assert found and abs(where.z)<1e-6
    return shell


def cable(col,root):
    data=bpy.data.curves.new('EdisonPlug_SourceCablePath','CURVE');data.dimensions='3D'
    data.resolution_u=64;data.bevel_depth=6.3*U;data.bevel_resolution=5;data.use_fill_caps=True
    spline=data.splines.new('BEZIER');spline.bezier_points.add(1)
    z=PLUG_CORD_Z
    # Retain the original front-view curve while letting the free cord descend
    # from the deeper housing to the table instead of floating at face height.
    a,c1,c2,b=[Vector((*xy(x,y,True),depth)) for x,y,depth in
        [(90,153,z),(90,221,z),(166,445,-SOCKET_DEPTH+.006),(214,345,-SOCKET_DEPTH+.006)]]
    first,last=spline.bezier_points
    for p in (first,last):p.handle_left_type='FREE';p.handle_right_type='FREE'
    first.co=a;first.handle_right=c1;first.handle_left=a-(c1-a)*.1
    last.co=b;last.handle_left=c2;last.handle_right=b+(b-c2)*.1
    obj=bpy.data.objects.new('EdisonPlug_Cable',data);col.objects.link(obj);obj.parent=root;data.materials.append(M['cable'])
    obj['reference']='UiOutlet::Painter::cable cubic, radius 6.3 source units'
    return obj


def plug(col,root):
    # The source's 18-unit diagonal is projected depth, not a 9 mm physical
    # shell. Give the broad molded plug a substantial hand-sized volume.
    body_top=PLUG_DEPTH
    backing=molded(col,'EdisonPlug_Backing',xy(74,76),90*U,96*U,11*U,0,.0012,.0005,M['back'],root)
    body=molded(col,'EdisonPlug_RubberBody',xy(90,91,True),86*U,92*U,11*U,.001,body_top,6*U,M['rubber'],root)
    for x,side in [(57,'Left'),(123,'Right')]:
        cx,cy=xy(x,88,True)
        cut(body,col,rounded(cx,cy,4.8*U,40*U,2.3*U),body_top-.00065,body_top+.002,M['grip'])
        prism(col,'EdisonPlug_'+side+'_GripFloor',rounded(cx,cy,4.2*U,39.2*U,1.9*U),body_top-.00064,body_top-.00059,M['grip'],root)
    cx,cy=xy(90,83,True)
    cut(body,col,rounded(cx,cy,42*U,24*U,3*U),body_top-.00065,body_top+.002,M['inset'])
    insert=prism(col,'EdisonPlug_FaceInsert',rounded(*xy(90,83.5,True),40.6*U,23*U,2.5*U),body_top-.00060,body_top-.00030,M['face'],root)
    insert['purpose']='Separate blank face insert, matching the old plug'
    boot_top=PLUG_CORD_Z+PLUG_BOOT_THICKNESS*.5
    boot=molded(col,'EdisonPlug_FlatStrainRelief',xy(90,139,True),26*U,34*U,5*U,
        PLUG_CORD_Z-PLUG_BOOT_THICKNESS*.5,boot_top,.0015,M['boot'],root)
    for i in range(4):
        cx,cy=xy(90,130+i*5.5,True)
        cut(boot,col,rounded(cx,cy,21.4*U,2*U,.9*U),boot_top-.0008,boot_top+.004,M['grip'])
    cable_obj=cable(col,root)
    contacts=[]
    for name,x,y,w,h,depth in [('Neutral',49,59,.0026,.011,.0038),('Live',95,59,.0022,.0086,.0038)]:
        cx,cy=xy(x,y)
        obj=prism(col,'EdisonPlug_'+name+'_Blade',rounded(cx,cy,w,h,.00035),-depth,.0015,M['brass'],root)
        bevel(obj,.00012);obj['purpose']='New rear contact matched to the original slot';contacts.append(obj)
    cx,cy=xy(72,98.2)
    outline=[(cx+.0024*math.cos(i*math.tau/32),cy+.0024*math.sin(i*math.tau/32)) for i in range(32)]
    ground=prism(col,'EdisonPlug_GroundPin',outline,-.0042,.0015,M['brass'],root)
    bevel(ground,.00025)
    for p in ground.data.polygons:p.use_smooth=len(p.vertices)==4
    contacts.append(ground)
    body['reference']='Salamander137/Host/UiOutlet.h:195-215'
    body['body_dimensions_m']=[86*U,92*U,PLUG_DEPTH-.001]
    body['source_projected_depth']=18
    root['connection_clearance_z_m']=.0003
    root['contact_note']='Rear blades and ground pin are authored additions; absent from source front drawing'
    return contacts,cable_obj


def export(col,root):
    bpy.ops.object.select_all(action='DESELECT');temporary=[]
    for obj in col.objects:
        if obj.type=='CURVE':
            mesh=curve_mesh(obj)
            copy=bpy.data.objects.new(obj.name+'_Export',mesh);col.objects.link(copy)
            copy.parent=obj.parent;copy.matrix_basis=obj.matrix_basis.copy();copy.select_set(True);temporary.append(copy)
        else:obj.select_set(True)
    loc=root.location.copy();root.location=(0,0,0);bpy.context.view_layer.update()
    path=ROOT/(root.name+'.glb')
    bpy.ops.export_scene.gltf(filepath=str(path),export_format='GLB',use_selection=True,export_extras=True,
        export_apply=True,export_animations=False,export_cameras=False,export_lights=False,export_yup=True)
    root.location=loc
    for obj in temporary:
        mesh=obj.data;bpy.data.objects.remove(obj,do_unlink=True);bpy.data.meshes.remove(mesh)
    b=path.read_bytes();length,tag=struct.unpack_from('<II',b,12);assert tag==0x4e4f534a
    doc=json.loads(b[20:20+length])
    roots=[doc['nodes'][i] for i in doc['scenes'][doc.get('scene',0)]['nodes']]
    assert len(roots)==1 and roots[0]['name']==root.name
    assert roots[0].get('translation',[0,0,0])==[0,0,0]
    assert len(doc['meshes'])==len([o for o in col.objects if o.type in ('MESH','CURVE')])
    return {'file':path.name,'nodes':len(doc['nodes']),'meshes':len(doc['meshes']),'root_at_mating_origin':True}


def main():
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    for c in list(bpy.data.collections):
        if not c.objects:bpy.data.collections.remove(c)
    scene=bpy.context.scene;scene.name='Edison Plug and Socket';scene.unit_settings.system='METRIC'
    for name,rgb,rough,metal in [
        ('ivory',(.91,.895,.84),.30,0),('lip',(.98,.97,.91),.28,0),('inside',(.038,.041,.038),.65,0),
        ('ground',(.045,.048,.043),.65,0),('rubber',(.17,.19,.20),.48,0),('back',(.40,.395,.36),.5,0),
        ('grip',(.065,.075,.08),.6,0),('inset',(.12,.135,.14),.52,0),('face',(.155,.175,.18),.45,0),
        ('boot',(.1462,.1634,.172),.52,0),('cable',(.075,.085,.09),.38,0),('brass',(.67,.48,.20),.30,.85)]:
        M[name]=material('Edison_'+name,rgb,rough,metal)
    assets=bpy.data.collections.new('01_Edison_Hardware_Assets');scene.collection.children.link(assets)
    cols={};roots={}
    for name,location in [('EdisonSocket',(-.058,.055,SOCKET_FACE_Z)),('EdisonPlug',(.025,.055,SOCKET_FACE_Z+.0003))]:
        col=bpy.data.collections.new(name);assets.children.link(col)
        root=bpy.data.objects.new(name,None);col.objects.link(root);root.location=location;root.empty_display_size=.006
        root['origin_description']='Mating plane centre, metres; +Z outward, +Y up the socket'
        root['source_units_to_metres']=U
        cols[name]=col;roots[name]=root
    shell=socket(cols['EdisonSocket'],roots['EdisonSocket'])
    contacts,cable_obj=plug(cols['EdisonPlug'],roots['EdisonPlug'])
    bpy.context.view_layer.update()
    # Every contact boundary must remain within a cavity with depth to spare.
    minimum_clearance=1
    for contact in contacts:
        for v in contact.data.vertices:
            if v.co.z>=0:continue
            p=v.co.copy();p.z+=.0003
            found,hit,_,_=shell.ray_cast(Vector((p.x,p.y,.015)),Vector((0,0,-1)),distance=.03)
            assert found and hit.z<-.0046,(contact.name,p,hit)
            minimum_clearance=min(minimum_clearance,p.z-hit.z)
    assert minimum_clearance>.0005,minimum_clearance
    reports=[]
    for name,col in cols.items():
        components=[validate(o) for o in col.objects if o.type in ('MESH','CURVE')]
        result=export(col,roots[name])
        col.asset_mark();col.asset_data.description='Cardinal DAW '+name+', separate editable parts, matched mating origin'
        for tag in ('Mirror','Audio Workstation','Edison','Hardware'):col.asset_data.tags.new(tag)
        reports.append({'name':name,'components':components,'export':result})
    # Linked second socket shows the exact source empty/plugged silhouettes.
    preview=bpy.data.collections.new('02_Connected_Socket_Preview_Copy');scene.collection.children.link(preview)
    parent=bpy.data.objects.new('Preview_ConnectedSocket',None);preview.objects.link(parent)
    parent.location=(.025,.055,SOCKET_FACE_Z)
    for obj in cols['EdisonSocket'].objects:
        if obj.type!='MESH':continue
        copy=obj.copy();copy.data=obj.data;preview.objects.link(copy);copy.parent=parent;copy.name='Preview_'+obj.name
    studio.setup_studio(scene)
    scene.camera.name='Camera_EdisonHardware';scene.camera.location=(.17,-.30,.39)
    studio.aim(scene.camera,(.010,-.020,.030));scene.camera.data.ortho_scale=.300;scene.camera.data.clip_start=.0005
    for obj in bpy.data.objects:
        if obj.type=='LIGHT':
            obj.location*=.20;obj.data.size*=.20;obj.data.size_y*=.20;obj.data.energy*=.008
            studio.aim(obj,(.01,-.02,.01))
    scene.render.resolution_x,scene.render.resolution_y=1400,1350
    scene.cycles.samples=40;scene.render.filepath=str(ROOT/'EdisonHardware_preview.png')
    bpy.ops.object.select_all(action='DESELECT');roots['EdisonPlug'].select_set(True);bpy.context.view_layer.objects.active=roots['EdisonPlug']
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                sp=area.spaces.active;sp.clip_start=.0001;sp.region_3d.view_perspective='CAMERA'
                sp.shading.type='SOLID';sp.shading.color_type='MATERIAL';sp.shading.show_cavity=True;sp.overlay.show_overlays=False
    bpy.data.texts.new('READ_ME_EDISON_HARDWARE').write((ROOT/'README.txt').read_text())
    (ROOT/'EdisonHardware_manifest.json').write_text(json.dumps({'units':'metres','source':'Salamander137/Host/UiOutlet.h',
        'housing_dimensions_m':[SOCKET_SIZE,SOCKET_SIZE,SOCKET_DEPTH],'edge_rounding_m':SOCKET_ROUND,
        'plug_front_depth_m':PLUG_DEPTH,'plug_cord_center_z_m':PLUG_CORD_Z,
        'contact_minimum_floor_clearance_m':minimum_clearance,'assets':reports},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'EdisonHardware.blend'))
    scene.render.engine='BLENDER_WORKBENCH';scene.display.shading.light='STUDIO';scene.display.shading.color_type='MATERIAL'
    scene.display.shading.show_cavity=True;scene.display.shading.cavity_type='BOTH';scene.display.shading.show_shadows=True
    scene.display.shading.background_type='WORLD';scene.world.color=(.04,.05,.07)
    scene.render.filepath=str(ROOT/'EdisonHardware_shape_check.png');bpy.ops.render.render(write_still=True)
    print('EDISON_HARDWARE_OK: socket/plug solids, true cavities, contact clearance and both GLBs validated')


if __name__=='__main__':main()
