"""Create the metre-scale Cardinal theatre hardware in Blender.

Run Blender --background --factory-startup --python <this file>.
Writes two editable masters, four GLBs, and the runtime triangle packet; no render.
Each runtime triangle comes from the same evaluated mesh exported to its GLB.
"""
import bpy
import json
import math
import hashlib
from pathlib import Path
from mathutils import Vector, Matrix

ART = Path(__file__).resolve().parent
ROOT = ART.parents[1]
RUNTIME = ROOT / 'Procedures/Assets/Theatre'
SPECS = {'array_element': ('FlownArray', (1.05, .34, .55)),
         'sub': ('Subwoofer', (1.8, 1.3, 1.6)),
         'computer': ('FohComputer', (1.05, 1.1, .7)),
         'architecture': ('TheatreInterior', (154, 38, 170))}
MATERIALS = {}


def e(p):
    """Engine X/Y/Z -> Blender X/-Z/Y; glTF's Y-up export reverses this."""
    return (p[0], -p[2], p[1])


def engine(p):
    return (p[0], p[2], -p[1])


def linear(v):
    return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4


def material(name, rgb, roughness, metallic=0, emission=0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    m.diffuse_color = (*[linear(v) for v in rgb], 1)
    p = m.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value = m.diffuse_color
    p.inputs['Roughness'].default_value = roughness
    p.inputs['Metallic'].default_value = metallic
    if emission:
        p.inputs['Emission Color'].default_value = m.diffuse_color
        p.inputs['Emission Strength'].default_value = emission
    m['source_rgb'] = list(rgb)
    MATERIALS[name] = m
    return m


def mesh(col, name, points, faces, mat):
    data = bpy.data.meshes.new(name + '_Mesh')
    data.from_pydata([e(p) for p in points], [], faces)
    data.update()
    obj = bpy.data.objects.new(name, data)
    col.objects.link(obj)
    data.materials.append(mat)
    return obj


def box(col, name, center, size, mat, bevel=0):
    points = [tuple(center[a] + size[a] * (.5 if i & (1 << a) else -.5)
                    for a in range(3)) for i in range(8)]
    obj = mesh(col, name, points,
               [(0, 4, 6, 2), (1, 3, 7, 5), (0, 1, 5, 4),
                (2, 6, 7, 3), (0, 2, 3, 1), (4, 5, 7, 6)], mat)
    if bevel:
        bpy.context.view_layer.objects.active = obj
        modifier = obj.modifiers.new('Manufactured edge radius', 'BEVEL')
        modifier.width = bevel
        modifier.segments = 1 if name.startswith("Keycap ") else 2
        modifier.affect = 'EDGES'
        bpy.ops.object.modifier_apply(modifier=modifier.name)
    return obj


def cylinder(col, name, center, radius, depth, mat, segments=12):
    # Cabinet driver/cone axis is forward (+Z in the engine).
    points = [(center[0] + radius * math.cos(math.tau * i / segments),
               center[1] + radius * math.sin(math.tau * i / segments),
               center[2] + side * depth / 2)
              for side in [-1, 1] for i in range(segments)]
    faces = [tuple(reversed(range(segments))), tuple(range(segments, 2 * segments))]
    faces += [(i, (i + 1) % segments, (i + 1) % segments + segments, i + segments)
              for i in range(segments)]
    return mesh(col, name, points, faces, mat)


def ring(col, name, center, radius, inner, depth, mat, segments=16):
    points = [(center[0] + r * math.cos(math.tau * i / segments),
               center[1] + r * math.sin(math.tau * i / segments),
               center[2] + side * depth / 2)
              for side, r in [(-1, radius), (1, radius), (1, inner), (-1, inner)]
              for i in range(segments)]
    faces = []
    for layer in range(4):
        other = (layer + 1) % 4
        for i in range(segments):
            j = (i + 1) % segments
            faces.append((layer * segments + i, layer * segments + j,
                          other * segments + j, other * segments + i))
    return mesh(col, name, points, faces, mat)


def grille(col, name, width, height, z, rows, columns):
    # Real thin mesh bars with openings; no procedural shader is lost at export.
    box(col, name + '_Recess', (0, 0, z - .018), (width, height, .012), MATERIALS['Acoustic black'])
    for i in range(rows):
        y = -height / 2 + height * i / (rows - 1)
        box(col, name + '_Horizontal_' + str(i), (0, y, z), (width, .005, .006), MATERIALS['Grille steel'])
    for i in range(columns):
        x = -width / 2 + width * i / (columns - 1)
        box(col, name + '_Vertical_' + str(i), (x, 0, z + .002), (.004, height, .005), MATERIALS['Grille steel'])


def handles(col, width, height, z):
    for side in [-1, 1]:
        x = side * (width / 2 + .003)
        box(col, 'Handle recess_' + str(side), (x, 0, z), (.008, height, .19), MATERIALS['Acoustic black'])
        box(col, 'Handle grip_' + str(side), (x + side * .015, 0, z), (.016, height * .68, .024), MATERIALS['Rubber'])
        for y in [-height * .4, height * .4]:
            box(col, 'Handle mount', (x + side * .007, y, z), (.024, .025, .13), MATERIALS['Steel'])


def array_element(col):
    shell = MATERIALS['Cabinet coating']
    box(col, 'Array enclosure', (0, 0, 0), (1.05, .34, .55), shell, .012)
    grille(col, 'Array grille', .966, .2788, .276, 7, 12)
    # A central waveguide and two compact cones remain visible behind the grille.
    for x in [-.28, .28]:
        cylinder(col, 'Array driver', (x, 0, .268), .1, .008, MATERIALS['Cone'], 10)
    box(col, 'Waveguide aperture', (0, 0, .268), (.16, .19, .012), MATERIALS['Cone'])
    handles(col, 1.05, .18, -.03)
    # Two exact rear rails use the original top/bottom mating coordinates.
    for side in [-1, 1]:
        x = side * .5
        box(col, 'Rear rig rail', (x, 0, -.268), (.035, .34, .014), MATERIALS['Steel'])
        for y in [-.14, .14]:
            cylinder(col, 'Rig pin', (x, y, -.28), .014, .025, MATERIALS['Pin'], 6)
    box(col, 'Rear connector well', (0, -.035, -.279), (.22, .13, .008), MATERIALS['Acoustic black'])
    for x in [-.055, .055]:
        ring(col, 'Signal connector', (x, -.035, -.285), .024, .015, .008, MATERIALS['Blue connector'], 6)
    box(col, 'Array badge', (0, -.106, .283), (.072, .018, .005), MATERIALS['Pin'])


def subwoofer(col):
    box(col, 'Sub enclosure', (0, 0, 0), (1.8, 1.3, 1.6), MATERIALS['Cabinet coating'], .025)
    # Two large driver outlines and ports, retained as geometry under the grille.
    box(col, 'Sub front recess', (0, 0, .799), (1.66, 1.15, .012), MATERIALS['Acoustic black'])
    for x in [-.42, .42]:
        cylinder(col, 'Sub cone', (x, .045, .808), .34, .012, MATERIALS['Cone'], 20)
        ring(col, 'Driver surround', (x, .045, .813), .36, .31, .012, MATERIALS['Rubber'], 16)
        cylinder(col, 'Driver cap', (x, .045, .819), .12, .012, MATERIALS['Acoustic black'], 12)
    for y in [-.575, .575]:
        box(col, 'Sub grille horizontal edge', (0, y, .831), (1.66, .025, .018), MATERIALS['Grille steel'])
    for i in range(12):
        x = -.81 + 1.62 * i / 11
        box(col, 'Sub grille vertical', (x, 0, .832), (.008, 1.15, .008), MATERIALS['Grille steel'])
    for i in range(8):
        y = -.56 + 1.12 * i / 7
        box(col, 'Sub grille horizontal', (0, y, .827), (1.66, .008, .008), MATERIALS['Grille steel'])
    for x in [-.42, .42]:
        box(col, 'Low tuned port', (x, -.46, .82), (.62, .085, .012), MATERIALS['Acoustic black'])
    handles(col, 1.8, .3, -.24)
    box(col, 'Sub connector well', (0, -.1, -.805), (.32, .24, .015), MATERIALS['Acoustic black'])
    for x in [-.07, .07]:
        ring(col, 'Sub connector', (x, -.1, -.818), .033, .023, .012, MATERIALS['Blue connector'], 10)
    # Flush feet stay within the specified 1.3m cabinet envelope.
    for x in [-.7, .7]:
        for z in [-.6, .6]:
            box(col, 'Rubber foot', (x, -.63, z), (.18, .04, .18), MATERIALS['Rubber'])


def computer(col):
    # Shorten the neck while retaining the display's local image coordinates.
    aluminium = MATERIALS['Computer aluminium']; black = MATERIALS['Rubber']
    steel = MATERIALS['Steel']; glass = MATERIALS['Display glass']
    box(col, 'Cast aluminium rear housing', (0,.16,-.018), (1,.64,.11), aluminium,.024)
    box(col, 'Floating black bezel', (0,.165,.041), (.954,.594,.024), black,.014)
    box(col, 'Inset display glass', (0,.175,.055), (.886,.51,.006), glass,.006)
    # A single unbroken glass surface receives the runtime screen image.
    # GUI controls belong to that image, never to physical relief meshes.
    for x in [-.468,.468]:
        box(col, 'Display side trim', (x,.165,.047), (.012,.535,.014),steel,.003)
    box(col, 'Display lower chin', (0,-.122,.047), (.88,.025,.014),aluminium,.004)
    # Rear vent slots, recessed I/O, sockets, hinge and real stand geometry.
    for i in range(19):
        box(col, 'Rear ventilation slot', (-.36+i*.04,.37,-.074), (.024,.055,.003),black)
    box(col, 'Rear I O recess', (0,-.025,-.076), (.48,.095,.012),black,.009)
    for x in [-.17,-.09,.02,.12,.19]:
        box(col, 'Metal socket rim', (x,-.025,-.085), (.048,.025,.008),steel)
        box(col, 'Socket opening', (x,-.025,-.09), (.034,.013,.004),black)
    cylinder(col, 'Tilt hinge', (0,-.095,-.075), .062,.075,steel,16)
    box(col, 'Stand spine', (0,-.305,-.07), (.13,.39,.10),aluminium,.016)
    box(col, 'Stand inset', (0,-.305,-.126), (.07,.17,.003),black,.008)
    box(col, 'Weighted stand foot', (0,-.527,-.07), (.46,.046,.30),aluminium,.018)
    for x in [-.17,.17]:
        box(col, 'Stand rubber sole', (x,-.548,-.07), (.06,.008,.22),black)
    box(col, 'Keyboard machined tray', (-.025,-.522,.245), (.81,.055,.22),aluminium,.012)
    box(col, 'Keyboard key well', (-.025,-.49,.245), (.775,.009,.19),black,.004)
    # Compact ANSI layout: 15 units, staggered alpha rows and dedicated space.
    legend = material('Key legends', (.83,.85,.81), .72)
    rows = [
        [('Esc',1), *[(c,1) for c in '1234567890-='], ('Back',2)],
        [('Tab',1.5), *[(c,1) for c in 'QWERTYUIOP[]'], ('\\',1.5)],
        [('Caps',1.75), *[(c,1) for c in "ASDFGHJKL;'"], ('Enter',2.25)],
        [('Shift',2.25), *[(c,1) for c in 'ZXCVBNM,./'], ('Shift',2.75)],
        [('Ctrl',1.25),('Alt',1.25),('Cmd',1.25),('Space',6.25),
         ('Cmd',1.25),('Alt',1.25),('Ctrl',1.25),('Fn',1.25)],
    ]
    pitch=.050; depth=.034
    for row, keys in enumerate(rows):
        assert sum(w for _,w in keys)==15
        cursor=-.400
        for label, units in keys:
            width=units*pitch-.006; x=cursor+units*pitch/2
            z=.169+row*.037
            cap=box(col, 'Keycap '+label, (x,-.477,z),
                    (width,.020,depth-.004),MATERIALS['Keycaps'],.0025)
            cap['legend']=label;cap['layout_row']=row;cap['width_units']=units
            # Flat filled glyph meshes survive the ordinary runtime color export.
            if label!='Space':
                curve=bpy.data.curves.new('Legend '+label,'FONT')
                curve.body=label;curve.align_x='CENTER';curve.align_y='CENTER'
                curve.size=.013 if len(label)==1 else .008
                curve.resolution_u=1;curve.fill_mode='BOTH'
                obj=bpy.data.objects.new('Legend '+label,curve);col.objects.link(obj)
                obj.location=e((x,-.4668,z));curve.materials.append(legend)
                bpy.context.view_layer.objects.active=obj
                obj.select_set(True);bpy.ops.object.convert(target='MESH');obj.select_set(False)
            cursor+=units*pitch
    for x in [-.400+5.25*pitch, -.400+8.25*pitch]:
        box(col,'Home key tactile bar',(x,-.4665,.253),(.012,.001,.002),legend)
    mouse(col)
    cylinder(col, 'Power indicator', (.44,-.105,.057), .006,.004,MATERIALS['Power LED'],8)
    shorten_computer_stand(col)


def shorten_computer_stand(col):
    # Raise the base and peripherals 20 cm in model space, shortening the neck.
    # At the 7.804 m runtime anchor their undersides rest on the 7.45 m desktop.
    for obj in col.objects:
        if obj.name.startswith(('Stand spine', 'Stand inset')):
            # Keep the neck's upper attachment fixed and lift its lower end.
            for vertex in obj.data.vertices:
                vertex.co.z = -.11 + (vertex.co.z + .11) * (.19 / .39)
        elif obj.name.startswith(('Weighted stand foot', 'Stand rubber sole',
                                  'Keyboard ', 'Keycap ', 'Legend ',
                                  'Home key tactile bar', 'Mouse ')):
            obj.location.z += .20
    # Wireless peripherals and an internally routed stand: no exposed cable stubs.


def mouse(col):
    aluminium = MATERIALS['Computer aluminium']; black = MATERIALS['Rubber']
    # Local -Z faces the monitor, like the keyboard's number row. The broad
    # rounded +Z end supports the palm; the wheel belongs between the fingertips.
    points=[]
    rings=[(-.548,.036,.061),(-.535,.047,.074),(-.511,.045,.070),
           (-.490,.035,.057),(-.480,.018,.036)]
    segments=16
    for y,rx,rz in rings:
        for i in range(segments):
            angle=math.tau*i/segments
            points.append((.47+rx*math.cos(angle),y,.245+rz*math.sin(angle)))
    faces=[tuple(reversed(range(segments)))]
    for ring_index in range(len(rings)-1):
        for i in range(segments):
            j=ring_index*segments+i;k=ring_index*segments+(i+1)%segments
            faces.append((j,k,k+segments,j+segments))
    faces.append(tuple(range((len(rings)-1)*segments,len(points))))
    mesh(col,'Mouse rounded palm shell',points,faces,aluminium)
    for x in [.449,.491]:
        box(col,'Mouse front button',(x,-.492,.202),(.036,.016,.050),aluminium,.007)
    box(col,'Mouse front button split',(.47,-.483,.199),(.003,.003,.050),black)
    box(col,'Mouse wheel recess',(.47,-.482,.208),(.017,.003,.028),black,.003)
    box(col,'Mouse scroll wheel',(.47,-.477,.208),(.010,.012,.021),black,.004)


def export(col, key):
    bpy.ops.object.select_all(action='DESELECT')
    objects = sorted((o for o in col.objects if o.type == 'MESH'), key=lambda o: o.name)
    rows = []
    deps = bpy.context.evaluated_depsgraph_get()
    for obj in objects:
        obj.select_set(True)
        evaluated = obj.evaluated_get(deps)
        data = evaluated.to_mesh()
        data.calc_loop_triangles()
        for triangle in data.loop_triangles:
            mat = data.materials[triangle.material_index]
            rgb = tuple(mat['source_rgb'])
            if mat.get('runtime_exterior_limestone'):
                for index in triangle.vertices:
                    p=engine(evaluated.matrix_world @ data.vertices[index].co)
                    rows.append([round(v,7) for v in (*p,*p,mat.get('runtime_planar_limestone',113 if mat.get('runtime_interior_limestone') else 112))])
            elif mat.get('runtime_red_carpet'):
                tag=118 if obj.name.startswith('Central carpet aisle') else 119 if obj.name.startswith('FOH aisle transition') else 120 if obj.name.startswith('Lobby carpet approach') else 117
                for index in triangle.vertices:
                    p=engine(evaluated.matrix_world @ data.vertices[index].co)
                    rows.append([round(v,7) for v in (*p,*p,tag)])
            elif mat.get('runtime_acoustic_foam'):
                for index in triangle.vertices:
                    p=engine(evaluated.matrix_world @ data.vertices[index].co)
                    rows.append([round(v,7) for v in (*p,0,0,0,114)])
            elif obj.get('runtime_table_uv'):
                import wood_material
                face=wood_material.frame(engine(triangle.normal))
                n,_,_=wood_material.FRAMES[face]
                for loop in triangle.loops:
                    index=data.loops[loop].vertex_index
                    p=engine(evaluated.matrix_world @ data.vertices[index].co)
                    uv=data.uv_layers.active.data[loop].uv
                    rows.append([round(v,7) for v in (*p,*uv,sum(a*b for a,b in zip(n,p)),106+face)])
            else:
                for index in triangle.vertices:
                    p = engine(evaluated.matrix_world @ data.vertices[index].co)
                    rows.append([round(v, 7) for v in (*p, *rgb)])
        evaluated.to_mesh_clear()
    assert 0 < len(rows) <= (90000 if key == 'architecture' else 30000 if key == 'computer' else 12000) and len(rows) % 3 == 0, (key, len(rows))
    path = ART / (SPECS[key][0] + '.glb')
    bpy.ops.export_scene.gltf(filepath=str(path), export_format='GLB', use_selection=True,
                              export_apply=True, export_yup=True, export_extras=True)
    return {'source_glb': path.name, 'source_sha256': hashlib.sha256(path.read_bytes()).hexdigest(),
            'dimensions_m': list(SPECS[key][1]), 'triangles': len(rows) // 3,
            'vertices': rows}


def setup_studio(collections):
    for key, offset in [('array_element', -2), ('sub', 0), ('computer', 2.5)]:
        for obj in collections[key].objects:
            obj.location.x += offset
    floor_mat = material('Studio floor', (.18, .19, .21), .65)
    stage = bpy.data.collections.new('Preview studio — excluded from exports')
    bpy.context.scene.collection.children.link(stage)
    box(stage, 'Studio floor', (0, -.68, 0), (10, .04, 7), floor_mat)
    camera_data = bpy.data.cameras.new('Theatre kit camera')
    camera = bpy.data.objects.new('Theatre kit camera', camera_data)
    stage.objects.link(camera)
    camera.location = (5, -7, 3.3)
    camera.rotation_euler = (Vector((0, 0, 0)) - camera.location).to_track_quat('-Z', 'Y').to_euler()
    camera_data.type = 'ORTHO'; camera_data.ortho_scale = 7.6
    bpy.context.scene.camera = camera
    for name, position, energy, size in [('Soft key', (0,-4,5), 1700, 5),
                                         ('Edge light', (1,3,4), 1400, 4),
                                         ('Fill', (-5,-1,2), 850, 3)]:
        data = bpy.data.lights.new(name, 'AREA');data.energy = energy;data.shape = 'DISK';data.size = size
        lamp = bpy.data.objects.new(name, data);stage.objects.link(lamp);lamp.location = position
        lamp.rotation_euler = (Vector((0,0,0))-lamp.location).to_track_quat('-Z','Y').to_euler()
    scene=bpy.context.scene
    scene.render.engine='CYCLES';scene.cycles.samples=24
    scene.render.resolution_x=1400;scene.render.resolution_y=900;scene.render.resolution_percentage=100
    scene.render.image_settings.file_format='PNG';scene.render.filepath=str(ART/'TheatreKit_preview.png')
    scene.world.color=(.12,.12,.12)
    scene.view_settings.view_transform='AgX'


def main():
    bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
    material('Cabinet coating', (.07,.08,.09), .65)
    material('Acoustic black', (.025,.028,.032), .9)
    material('Grille steel', (.22,.24,.25), .42, .65)
    material('Steel', (.45,.47,.5), .3, .8)
    material('Pin', (.6,.63,.67), .23, .85)
    material('Rubber', (.045,.048,.052), .88)
    material('Cone', (.11,.115,.12), .85)
    material('Blue connector', (.09,.19,.36), .48)
    material('Computer aluminium', (.63,.67,.7), .3, .65)
    material('Display glass', (.035,.055,.065), .2, .2)
    material('Ruby screen', (.43,.015,.045), .45, emission=.15)
    material('Timeline ivory', (.62,.59,.51), .55, emission=.1)
    material('Keycaps', (.18,.20,.22), .6)
    material('Power LED', (.08,.65,.38), .35, emission=1)
    collections={};exports={}
    for key,builder in [('array_element',array_element),('sub',subwoofer),('computer',computer)]:
        col=bpy.data.collections.new(SPECS[key][0]);bpy.context.scene.collection.children.link(col)
        builder(col);collections[key]=col;exports[key]=export(col,key)
    count=20*exports['array_element']['triangles']+4*exports['sub']['triangles']+exports['computer']['triangles']
    # Leave room for authored architecture for architecture and supports in the 30K scene budget.
    assert count<30000, ('Instanced hardware triangle budget',count)
    import sys
    sys.path.insert(0, str(ART))
    import make_interior
    architecture = make_interior.build(sys.modules[__name__])
    exports['architecture'] = export(architecture, 'architecture')
    assert count + exports['architecture']['triangles'] < 48000
    RUNTIME.mkdir(parents=True,exist_ok=True)
    packet={'schema_version':1,'coordinate_system':'metres_x_right_y_up_z_front',
            'provenance':'Cardinal theatre_line_array.json dimensions and rear-rail pivots; continuous Blender enclosure detail authored for Wormwood.',
            'instanced_hardware_triangles':count,'meshes':exports}
    (RUNTIME/'venue_mesh.json').write_text(json.dumps(packet,separators=(',',':'))+'\n')
    architecture.hide_render=True
    setup_studio(collections)
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/'TheatreHardware.blend'))
    architecture.hide_render=False
    # A separate editable master contains the entire room at its runtime placement.
    # Kit preview offsets must not leak into the architecture master.
    for key, offset in [('array_element', -2), ('sub', 0), ('computer', 2.5)]:
        for obj in collections[key].objects: obj.location.x -= offset
    for key in collections:
        for obj in collections[key].objects: obj.hide_render = True
    # Assemble hardware copies at the same pivots as the runtime; the source
    # collections remain hidden editable masters, never duplicate exports.
    bpy.context.view_layer.update()
    assembled=bpy.data.collections.new('Installed hardware')
    bpy.context.scene.collection.children.link(assembled)
    def install(key,position,yaw=0,tilt=0):
        transform=Matrix.Translation(Vector(e(position))) @ Matrix.Rotation(math.radians(yaw),4,'Z') @ Matrix.Rotation(math.radians(tilt),4,'X')
        for source in collections[key].objects:
            obj=source.copy();obj.data=source.data;assembled.objects.link(obj)
            obj.hide_render=False;obj.matrix_world=transform @ source.matrix_world
    def orient(p,yaw,tilt):
        st,ct=math.sin(math.radians(tilt)),math.cos(math.radians(tilt))
        sy,cy=math.sin(math.radians(yaw)),math.cos(math.radians(yaw))
        q=(p[0],ct*p[1]-st*p[2],st*p[1]+ct*p[2])
        return (cy*q[0]+sy*q[2],q[1],-sy*q[0]+cy*q[2])
    rig=json.loads((ROOT/'Procedures/theatre_line_array.json').read_text())
    for array in rig['arrays']:
        pivot=array['top_rear_pivot'];tilt=array['tilt'];yaw=array['yaw']
        for splay in array['splay_degrees']:
            tilt+=splay;offset=orient((0,.17,-.275),yaw,tilt)
            position=tuple(a-b for a,b in zip(pivot,offset));install('array_element',position,yaw,tilt)
            offset=orient((0,-.17,-.275),yaw,tilt);pivot=tuple(a+b for a,b in zip(position,offset))
    for stack in rig['ground_stacks']:
        x,y,z=stack['position'];install('sub',(x,y+.65,z),stack['yaw'])
        install('array_element',(x,y+1.3+.17,z),stack['yaw'],stack['fill_tilt'])
    install('computer',(0,7.804,-47),180)
    # Hide the kit's studio floor and lighting in the full venue master.
    for obj in bpy.data.collections['Preview studio — excluded from exports'].objects: obj.hide_render=True
    make_interior.studio(sys.modules[__name__], architecture)
    bpy.ops.wm.save_as_mainfile(filepath=str(ART/'TheatreInterior.blend'))
    print(json.dumps({'runtime':str(RUNTIME/'venue_mesh.json'),'instanced_triangles':count,
                      'meshes':{key:mesh['triangles'] for key,mesh in exports.items()}},indent=2))


if __name__=='__main__':
    main()
