"""Author the compact Mirror phone and its matching runtime triangle packet.

Blender --background --factory-startup --python <this file>
No render is started. The saved master contains a lit front/back preview scene.
Engine coordinates are metres, +X right, +Y up, +Z toward the screen viewer.
"""
import bpy
import hashlib
import json
import math
from pathlib import Path
from mathutils import Vector

ART = Path(__file__).resolve().parent
ROOT = ART.parents[1]
RUNTIME = ROOT / 'Procedures/Assets/Phone'
BODY = (.078, .126, .0096)
SCREEN = {'min': [-.032, -.048], 'max': [.032, .048], 'z': .0051,
          'normal': [0, 0, 1], 'uv_origin': 'top_left',
          'reference_pixels': [800, 1200], 'corner_radius': 0.0}
GRIP = [0.0, -.032, -.002]
M = {}


def e(p):
    return (p[0], -p[2], p[1])


def engine(p):
    return (p[0], p[2], -p[1])


def linear(c):
    return c / 12.92 if c <= .04045 else ((c + .055) / 1.055) ** 2.4


def material(name, rgb, roughness=.4, metal=0, coat=0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.diffuse_color = (*[linear(c) for c in rgb], 1)
    p = mat.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value = mat.diffuse_color
    p.inputs['Roughness'].default_value = roughness
    p.inputs['Metallic'].default_value = metal
    p.inputs['Coat Weight'].default_value = coat
    p.inputs['Coat Roughness'].default_value = .14
    mat['source_rgb'] = list(rgb)
    M[name] = mat
    return mat


def mesh(col, name, points, faces, mat, role='hardware'):
    data = bpy.data.meshes.new(name + '_Mesh')
    data.from_pydata([e(v) for v in points], [], faces)
    data.update()
    obj = bpy.data.objects.new(name, data)
    col.objects.link(obj)
    data.materials.append(mat)
    obj['role'] = role
    return obj


def outline(width, height, radius, segments=7):
    r = min(radius, width / 2, height / 2)
    points = []
    for x, y, angle in [(width / 2-r, height / 2-r, 0),
                        (-width / 2+r, height / 2-r, 90),
                        (-width / 2+r, -height / 2+r, 180),
                        (width / 2-r, -height / 2+r, 270)]:
        for i in range(segments + 1):
            a = math.radians(angle + 90 * i / segments)
            points.append((x + r * math.cos(a), y + r * math.sin(a)))
    return points


def rounded(col, name, center, width, height, radius, depth, mat,
            edge=.00025, segments=7, role='hardware', axis='z'):
    # Four concentric rings give both faces a physical shoulder. This avoids
    # spending a modifier's dense fillets on the largely hidden panel backs.
    edge = min(edge, depth * .45)
    profiles = [(-depth/2, edge), (-depth/2+edge, 0),
                (depth/2-edge, 0), (depth/2, edge)]
    if edge == 0:
        profiles = [(-depth/2, 0), (depth/2, 0)]
    points = []
    for z, inset in profiles:
        for x, y in outline(width-2*inset, height-2*inset,
                            max(.00001, radius-inset), segments):
            p = (x, y, z) if axis == 'z' else ((x, z, -y) if axis == 'y' else (z, y, -x))
            points.append(tuple(center[i]+p[i] for i in range(3)))
    n = len(points)//len(profiles)
    faces = [tuple(reversed(range(n))), tuple(range((len(profiles)-1)*n, len(profiles)*n))]
    for layer in range(len(profiles)-1):
        faces += [(layer*n+i, layer*n+(i+1)%n, (layer+1)*n+(i+1)%n, (layer+1)*n+i)
                  for i in range(n)]
    return mesh(col, name, points, faces, mat, role)


def disc(col, name, center, radius, depth, mat, segments=20, axis='z'):
    points=[]
    for z in [-depth/2, depth/2]:
        for i in range(segments):
            x=radius*math.cos(math.tau*i/segments);y=radius*math.sin(math.tau*i/segments)
            p=(x,y,z) if axis=='z' else (x,z,-y)
            points.append(tuple(center[a]+p[a] for a in range(3)))
    faces=[tuple(reversed(range(segments))),tuple(range(segments,2*segments))]
    faces += [(i,(i+1)%segments,(i+1)%segments+segments,i+segments) for i in range(segments)]
    return mesh(col,name,points,faces,mat)


def ring(col,name,center,outer,inner,depth,mat,segments=24):
    points=[(center[0]+r*math.cos(math.tau*i/segments),
             center[1]+r*math.sin(math.tau*i/segments),center[2]+z)
            for z,r in [(-depth/2,outer),(depth/2,outer),(depth/2,inner),(-depth/2,inner)]
            for i in range(segments)]
    faces=[]
    for layer in range(4):
        other=(layer+1)%4
        faces.extend((layer*segments+i,layer*segments+(i+1)%segments,
                      other*segments+(i+1)%segments,other*segments+i) for i in range(segments))
    return mesh(col,name,points,faces,mat)


def cut(target, cutter):
    bpy.context.view_layer.objects.active=target
    mod=target.modifiers.new('Physical port cavity','BOOLEAN')
    mod.operation='DIFFERENCE';mod.solver='EXACT';mod.object=cutter
    bpy.ops.object.modifier_apply(modifier=mod.name)
    bpy.data.objects.remove(cutter,do_unlink=True)


def build(col):
    frame=rounded(col,'Anodized metal frame',(0,0,0),.078,.126,.010,.0088,M['Titanium'],edge=.00055)
    rounded(col,'Frosted slate back',(0,0,-.0045),.0758,.1238,.009,.0006,M['Slate ceramic'],edge=.00018)
    glass=rounded(col,'Front glass',(0,0,.0045),.0758,.1238,.009,.0006,M['Obsidian glass'],edge=.00018)
    # The only live display face is independent of the body mesh. It carries a
    # full top-left UV rectangle, matching Cardinal's 800x1200 UI coordinates.
    x0,y0=SCREEN['min'];x1,y1=SCREEN['max'];z=SCREEN['z']
    screen=mesh(col,'Screen_Surface',[(x0,y0,z),(x1,y0,z),(x1,y1,z),(x0,y1,z)],
                [(0,1,2),(0,2,3)],M['Idle display'],'dynamic_screen')
    uv=screen.data.uv_layers.new(name='ScreenUV')
    # Blender UVs point up; its glTF exporter flips V to top-left image space.
    uvs=[(0,0),(1,0),(1,1),(0,1)]
    for polygon in screen.data.polygons:
        for loop_index in polygon.loop_indices:
            uv.data[loop_index].uv=uvs[screen.data.loops[loop_index].vertex_index]

    # The earpiece is actually cut into the cover glass and chassis. Its dark
    # bottom sits behind a separate thin metal grille with open slots.
    for target in [frame,glass]:
        cutter=rounded(col,'Earpiece cutter',(0,.055,.00455),.018,.0017,.0008,.003,
                       M['Recess black'],edge=0,segments=4)
        cut(target,cutter)
    rounded(col,'Earpiece cavity floor',(0,.055,.00315),.018,.0017,.0008,.0002,
            M['Recess black'],edge=0,segments=4)
    for i in range(9):
        rounded(col,'Earpiece grille bar',(-.0072+i*.0018,.055,.00435),.00045,.00125,
                .00012,.00018,M['Speaker mesh'],edge=0,segments=1)
    # Front camera and proximity window are inset lens assemblies above the display.
    ring(col,'Front camera rim',(-.024,.055,.00495),.0024,.0018,.00045,M['Polished edge'],16)
    disc(col,'Front camera glass',(-.024,.055,.00505),.00175,.00025,M['Optical blue'],16)
    disc(col,'Front camera pupil',(-.024,.055,.00520),.0008,.00008,M['Recess black'],12)
    rounded(col,'Proximity sensor',(.024,.055,.00494),.0045,.0017,.0008,.00022,
            M['Optical blue'],edge=0,segments=4)
    # A restrained tactile key sits in the chin and leaves the entire UI clear.
    rounded(col,'Home key gasket',(0,-.055,.00493),.018,.0048,.0023,.0003,
            M['Recess black'],edge=0,segments=4)
    rounded(col,'Home key',(0,-.055,.00515),.0168,.0038,.0018,.0005,
            M['Titanium'],edge=.00012,segments=4)

    # Rear optics add actual rings, glass surfaces and a diffuser to the slab.
    rounded(col,'Rear camera island',(-.014,.042,-.00505),.033,.024,.006,.0011,
            M['Obsidian glass'],edge=.00025,segments=5)
    for name,x,y,r in [('Main',-.021,.043,.006),('Secondary',-.006,.043,.0038)]:
        ring(col,name+' lens barrel',(x,y,-.00615),r,r-.0008,.0014,M['Polished edge'],20)
        disc(col,name+' lens glass',(x,y,-.0069),r-.001,.00025,M['Optical blue'],20)
        disc(col,name+' aperture',(x,y,-.00705),(r-.001)*.48,.00008,M['Recess black'],16)
    disc(col,'Rear flash bezel',(.006,.046,-.00502),.0025,.00045,M['Polished edge'],16)
    disc(col,'Rear flash diffuser',(.006,.046,-.00528),.0019,.00015,M['Flash diffuser'],16)
    disc(col,'Rear microphone',(.006,.038,-.00493),.0007,.00015,M['Recess black'],10)

    # USB opening: a real cavity through the bottom frame, with tongue and
    # contacts recessed from the opening. No painted rectangle substitutes it.
    cutter=rounded(col,'USB-C cutter',(0,-.0624,0),.009,.0031,.0015,.003,
                   M['Recess black'],edge=0,segments=5,axis='y')
    cut(frame,cutter)
    rounded(col,'USB cavity back',(0,-.06105,0),.009,.0031,.0015,.00025,
            M['Recess black'],edge=0,segments=5,axis='y')
    rounded(col,'USB tongue',(0,-.0623,0),.0062,.00065,.0002,.00065,
            M['Connector graphite'],edge=0,segments=2,axis='y')
    for i in range(6):
        rounded(col,'USB contact',(-.0022+i*.00088,-.06265,.00036),.00028,.00011,
                .00004,.00015,M['Contact gold'],edge=0,segments=1,axis='y')
    # Two narrow bottom grille slots are also cut into the frame. Interior bars
    # provide physical detail without adding dozens of dense Boolean holes.
    for x in [-.020,.020]:
        cutter=rounded(col,'Speaker slot cutter',(x,-.0625,0),.010,.0018,.00085,.0025,
                       M['Recess black'],edge=0,segments=3,axis='y')
        cut(frame,cutter)
        rounded(col,'Bottom speaker well',(x,-.0614,0),.010,.0018,.00085,.0002,
                M['Recess black'],edge=0,segments=3,axis='y')
        for i in range(4):
            rounded(col,'Speaker grille bridge',(x-.0033+i*.0022,-.0628,0),.00055,.0015,
                    .0002,.00025,M['Speaker mesh'],edge=0,segments=1,axis='y')
    # Sculpted side controls and a SIM tray: every part survives GLB/packet export.
    rounded(col,'Power key',(.03935,.020,0),.0038,.017,.0018,.0012,
            M['Polished edge'],edge=.0002,segments=4,axis='x')
    for y in [.027,.011]:
        rounded(col,'Volume key',(-.03935,y,0),.0037,.010,.0017,.0012,
                M['Titanium'],edge=.0002,segments=4,axis='x')
    rounded(col,'SIM tray seam',(-.03905,-.025,0),.0036,.019,.0014,.00018,
            M['Recess black'],edge=0,segments=3,axis='x')
    rounded(col,'SIM tray',(-.03917,-.025,0),.00315,.0182,.0012,.00018,
            M['Titanium'],edge=0,segments=3,axis='x')
    # Four polymer antenna breaks stop just short of the glass shoulders.
    for x in [-.03905,.03905]:
        for y in [-.042,.042]:
            rounded(col,'Antenna break',(x,y,0),.007,.00075,.0002,.00015,
                    M['Polymer'],edge=0,segments=2,axis='x')
    return screen


def glyphs():
    """Bake the real font outlines, independently of the handset and its GLB."""
    candidates=[ROOT/'Procedures/Fonts/AlegreyaSans-Regular.ttf',
                ROOT.parent/'Salamander137/Procedures/Fonts/AlegreyaSans-Regular.ttf']
    path=next((p for p in candidates if p.is_file()),None)
    font=bpy.data.fonts.load(str(path)) if path else bpy.data.fonts.get('Bfont')
    col=bpy.data.collections.new('Temporary glyph extraction')
    bpy.context.scene.collection.children.link(col)
    def outlines(body):
        curve=bpy.data.curves.new('Temporary glyph','FONT')
        curve.body=body;curve.size=1.0;curve.resolution_u=6
        curve.align_x='LEFT';curve.align_y='TOP_BASELINE'
        curve.extrude=0;curve.bevel_depth=0;curve.fill_mode='BOTH'
        if font:curve.font=font
        obj=bpy.data.objects.new('Temporary glyph',curve);col.objects.link(obj)
        bpy.context.view_layer.update()
        evaluated=obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
        data=evaluated.to_mesh();data.calc_loop_triangles()
        rows=[]
        for triangle in data.loop_triangles:
            for index in triangle.vertices:
                p=data.vertices[index].co
                rows.append([round(p.x,7),round(p.y,7)])
        evaluated.to_mesh_clear();bpy.data.objects.remove(obj,do_unlink=True)
        bpy.data.curves.remove(curve)
        return rows
    marker=outlines('|')
    marker_right=max(v[0] for v in marker)
    result={}
    for code in range(32,127):
        char=chr(code);rows=outlines(char)
        # The trailing vertical bar reveals the glyph's advance (including the
        # space) instead of confusing an ink bounding box with layout metrics.
        advance=max(v[0] for v in outlines(char+'|'))-marker_right
        assert math.isfinite(advance) and 0<advance<2.5, (char,advance)
        assert len(rows)%3==0 and len(rows)<12000
        result[char]={'advance':round(advance,7),'vertices':rows}
    bpy.data.collections.remove(col)
    metadata={'name':font.name if font else 'Bfont','coordinates':'baseline_up_xy_em',
              'size_em':1,'line_height':1.2,
              'cap_height':max(v[1] for v in result['H']['vertices']),
              'source':str(path.relative_to(ROOT.parent)) if path else 'Blender built-in Bfont',
              'source_sha256':hashlib.sha256(path.read_bytes()).hexdigest() if path else None,
              'ascii_range':[32,126]}
    return metadata,result


def export(col):
    bpy.context.view_layer.update()
    bpy.ops.object.select_all(action='DESELECT')
    deps=bpy.context.evaluated_depsgraph_get()
    vertices=[];normals=[];components=[];screen_vertices=[]
    for obj in sorted((o for o in col.objects if o.type=='MESH'),key=lambda o:o.name):
        obj.select_set(True)
        evaluated=obj.evaluated_get(deps);data=evaluated.to_mesh();data.calc_loop_triangles()
        dynamic=obj.get('role')=='dynamic_screen'
        first=len(vertices)//3;count=0
        for tri in data.loop_triangles:
            rgb=tuple(data.materials[tri.material_index]['source_rgb'])
            for index in tri.vertices:
                p=engine(evaluated.matrix_world @ data.vertices[index].co)
                row=[round(v,8) for v in (*p,*rgb)]
                (screen_vertices if dynamic else vertices).append(row)
                if not dynamic:
                    n=Vector(engine(evaluated.matrix_world.to_3x3() @ tri.normal)).normalized()
                    normals.append([round(v,8) for v in n])
            count+=1
        if not dynamic:
            components.append({'name':obj.name,'first_triangle':first,'triangles':count})
        evaluated.to_mesh_clear()
    assert len(screen_vertices)==6
    assert 0<len(vertices)//3<5000, ('Phone triangle budget',len(vertices)//3)
    assert len(normals)==len(vertices)
    for v in vertices:
        assert all(math.isfinite(n) for n in v)
    glb=ART/'Phone.glb'
    bpy.ops.export_scene.gltf(filepath=str(glb),export_format='GLB',use_selection=True,
                              export_apply=True,export_yup=True,export_extras=True)
    lo=[min(v[i] for v in vertices+screen_vertices) for i in range(3)]
    hi=[max(v[i] for v in vertices+screen_vertices) for i in range(3)]
    font,glyph_data=glyphs()
    packet={'schema_version':1,'coordinate_system':'metres_x_right_y_up_z_front',
            'source_glb':'Phone.glb','source_sha256':hashlib.sha256(glb.read_bytes()).hexdigest(),
            'dimensions_m':list(BODY),'bounds_min':lo,'bounds_max':hi,
            'grip_local':GRIP,'screen':SCREEN,'triangles':len(vertices)//3,
            'screen_triangles':2,'vertices':vertices,'normals':normals,
            'screen_vertices':screen_vertices,'components':components,
            'font':font,'glyphs':glyph_data,
            'rear_flash_local':[.006,.046,-.00535],
            'rear_camera_local':[-.021,.043,-.00710],
            'front_camera_local':[-.024,.055,.00525],
            'materials':[{'name':m.name,'rgb':list(m['source_rgb']),
                          'roughness':m.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value,
                          'metallic':m.node_tree.nodes.get('Principled BSDF').inputs['Metallic'].default_value}
                         for m in M.values()],
            'reference':{'screen_aspect':[4,6],
                         'source':'Salamander137/BaseSystem/PhoneSystem.cpp:476; MiniModels/System/phone4x6.json',
                         'adaptation':'New continuous compact handset; Cardinal screen aspect and graphite palette retained.'}}
    RUNTIME.mkdir(parents=True,exist_ok=True)
    (RUNTIME/'phone_mesh.json').write_text(json.dumps(packet,separators=(',',':'))+'\n')
    return packet


def studio(col):
    preview=bpy.data.collections.new('Preview only — front and back')
    bpy.context.scene.collection.children.link(preview)
    for obj in list(col.objects):
        back=obj.copy();preview.objects.link(back)
        back.location.x=.050
        back.rotation_euler.z=math.radians(165)
        obj.location.x=-.05
        obj.rotation_euler.z=math.radians(-12)
    floor_mat=material('Studio warm slate',(.19,.205,.22),.7)
    rounded(preview,'Studio plinth',(0,-.068,0),.36,.25,.025,.012,
            floor_mat,edge=.003,segments=8,axis='y')
    camera_data=bpy.data.cameras.new('Phone product camera')
    camera=bpy.data.objects.new('Phone product camera',camera_data);preview.objects.link(camera)
    camera.location=(.21,-.45,.20)
    target=Vector((0,0,.006))
    camera.rotation_euler=(target-camera.location).to_track_quat('-Z','Y').to_euler()
    camera_data.type='ORTHO';camera_data.ortho_scale=.25;bpy.context.scene.camera=camera
    for name,position,power,size in [('Tall key',(-.18,-.18,.24),12,.22),
                                     ('Cool edge',(.18,.13,.18),15,.18),
                                     ('Face fill',(.05,-.25,.02),5,.15)]:
        data=bpy.data.lights.new(name,'AREA');data.energy=power;data.shape='DISK';data.size=size
        lamp=bpy.data.objects.new(name,data);preview.objects.link(lamp);lamp.location=position
        lamp.rotation_euler=(target-lamp.location).to_track_quat('-Z','Y').to_euler()
    scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48
    scene.render.resolution_x=1600;scene.render.resolution_y=1200;scene.render.resolution_percentage=100
    scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ART/'Phone_preview.png')
    scene.world.color=(.08,.08,.08);scene.view_settings.view_transform='AgX'
    scene.unit_settings.system='METRIC';scene.unit_settings.scale_length=1


def main():
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    material('Titanium',(.34,.39,.44),.26,.78)
    material('Polished edge',(.63,.70,.76),.18,.82)
    material('Slate ceramic',(.14,.16,.19),.36,.12,.3)
    material('Obsidian glass',(.028,.037,.049),.11,.12,.55)
    material('Idle display',(.025,.075,.085),.16,.05,.35)
    material('Recess black',(.008,.012,.016),.7)
    material('Optical blue',(.065,.16,.22),.075,.3,.65)
    material('Speaker mesh',(.18,.21,.24),.38,.6)
    material('Connector graphite',(.11,.12,.13),.6)
    material('Contact gold',(.73,.55,.20),.28,.8)
    material('Polymer',(.19,.22,.25),.68)
    material('Flash diffuser',(.91,.93,.86),.34,.0,.2)
    col=bpy.data.collections.new('Phone');bpy.context.scene.collection.children.link(col)
    build(col);packet=export(col);studio(col)
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Phone.blend'))
    print(json.dumps({'asset':str(RUNTIME/'phone_mesh.json'),'triangles':packet['triangles'],
                      'bounds_min':packet['bounds_min'],'bounds_max':packet['bounds_max'],
                      'screen':packet['screen'],'grip_local':packet['grip_local']},indent=2))


if __name__=='__main__':
    main()
