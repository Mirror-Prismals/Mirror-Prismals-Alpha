"""Create matching editable gem button assets using the accepted panel cut."""
import bpy
import bmesh
import importlib.util
import json
import math
import struct
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('gem_panel_cut', ROOT.parent / 'GemPanels/make_gem_panels.py')
gem = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gem)
SPECS = [
    ('Mini', .022, .022, (-.112, .065), None),
    ('Square', .040, .040, (-.065, .065), None),
    ('Wide', .080, .030, (.010, .065), None),
    ('Tall', .028, .058, (.090, .065), None),
    ('Rewind', .040, .040, (-.090, -.025), 'rewind'),
    ('Stop', .040, .040, (-.030, -.025), 'stop'),
    ('Record', .040, .040, (.030, -.025), 'record'),
    ('Play', .040, .040, (.090, -.025), 'play'),
]


def glyph_material():
    mat = bpy.data.materials.new('Transport_Charcoal')
    mat.diffuse_color = (.012, .014, .018, 1)
    mat.use_nodes = True
    shader = mat.node_tree.nodes.get('Principled BSDF')
    shader.inputs['Base Color'].default_value = (.0056, .0056, .0056, 1)
    shader.inputs['Roughness'].default_value = .28
    return mat


def glyph_polygons(kind):
    if kind == 'play':
        return [[(-.0046,-.007), (.0074,0), (-.0046,.007)]]
    if kind == 'stop':
        return [[(-.0055,-.0055), (.0055,-.0055), (.0055,.0055), (-.0055,.0055)]]
    if kind == 'record':
        return [[(.006 * math.cos(i*math.tau/32), .006 * math.sin(i*math.tau/32)) for i in range(32)]]
    # Rewind: two left-facing triangles, kept as separate closed solids.
    return [[(x+.0035,-.006), (x+.0035,.006), (x-.0045,0)] for x in (-.0045,.0045)]


def make_glyph(collection, parent, kind, material):
    objects = []
    for number, outline in enumerate(glyph_polygons(kind)):
        count = len(outline)
        vertices = [(x,y,z) for z in (.00005,.00075) for x,y in outline]
        faces = [list(reversed(range(count))), list(range(count,2*count))]
        faces.extend([(i, (i+1)%count, (i+1)%count+count, i+count) for i in range(count)])
        mesh = bpy.data.meshes.new(parent.name + '_SymbolMesh_' + str(number))
        mesh.from_pydata(vertices, [], faces)
        mesh.update()
        obj = bpy.data.objects.new(parent.name + '_Symbol_' + str(number), mesh)
        collection.objects.link(obj)
        obj.parent = parent
        mesh.materials.append(material)
        bpy.context.view_layer.objects.active = obj
        bevel = obj.modifiers.new('Tiny symbol edge bevel', 'BEVEL')
        bevel.width, bevel.segments = .00010, 1
        bpy.ops.object.modifier_apply(modifier=bevel.name)
        bm = bmesh.new()
        bm.from_mesh(mesh)
        assert all(e.is_manifold for e in bm.edges)
        assert bm.calc_volume(signed=True) > 0
        bm.free()
        obj['role'] = 'Separate removable raised transport symbol'
        objects.append(obj)
    return objects


def export_button(parent, cap, symbols):
    bpy.ops.object.select_all(action='DESELECT')
    for obj in [parent, cap] + symbols:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = cap
    original = parent.location.copy()
    parent.location = (0,0,0)
    path = ROOT / (parent.name + '.glb')
    bpy.ops.export_scene.gltf(filepath=str(path), export_format='GLB', use_selection=True,
                              export_apply=True, export_extras=True, export_cameras=False,
                              export_lights=False, export_yup=True)
    parent.location = original
    data = path.read_bytes()
    length, tag = struct.unpack_from('<II', data, 12)
    assert tag == 0x4e4f534a
    document = json.loads(data[20:20+length])
    material = cap.data.materials[0]
    target = next(m for m in document['materials'] if m['name'] == material.name)
    scale = material['local_unit_metres']
    target.setdefault('extensions', {})['KHR_materials_volume'] = {
        'thicknessFactor': (gem.DEPTH+.30)*scale,
        'attenuationDistance': scale,
        'attenuationColor': [math.exp(-s) for s in material['source_sigma_per_local_unit']],
    }
    document.setdefault('extensionsUsed', []).append('KHR_materials_volume')
    payload = json.dumps(document, separators=(',',':')).encode()
    payload += b' ' * (-len(payload)%4)
    rest = data[20+length:]
    path.write_bytes(struct.pack('<III',0x46546c67,2,20+len(payload)+len(rest))
                     + struct.pack('<II',len(payload),0x4e4f534a) + payload + rest)
    assert len(document['nodes']) == 2 + len(symbols)
    assert len(document['meshes']) == 1 + len(symbols)
    assert all(not n.get('translation') or n['translation'] == [0,0,0] for n in document['nodes'])


def studio(scene):
    gem.setup_studio(scene)
    camera = scene.camera
    camera.name = 'Camera_GemButtons'
    camera.location = (.11,-.27,.42)
    gem.aim(camera, (0,.020,.015))
    camera.data.ortho_scale = .34
    camera.data.clip_start = .001
    for light in bpy.data.lights:
        light.energy *= .04
    for obj in bpy.data.objects:
        if obj.type == 'LIGHT':
            obj.location *= .2
            obj.data.size *= .2
            obj.data.size_y *= .2
            gem.aim(obj, (0,.02,.015))
    scene.render.resolution_x, scene.render.resolution_y = 1400, 1050
    scene.render.filepath = str(ROOT / 'GemButtons_preview.png')


def main():
    ROOT.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action='SELECT')
    bpy.ops.object.delete(use_global=False)
    for c in list(bpy.data.collections):
        if not c.objects:
            bpy.data.collections.remove(c)
    scene = bpy.context.scene
    scene.name = 'Gem Button Kit'
    scene.unit_settings.system = 'METRIC'
    top = bpy.data.collections.new('01_Gem_Button_Assets')
    scene.collection.children.link(top)
    charcoal = glyph_material()
    manifest = []
    roots = []
    for suffix,width,height,xy,icon in SPECS:
        name = 'GemButton_' + suffix
        collection = bpy.data.collections.new(name)
        top.children.link(collection)
        parent = bpy.data.objects.new(name, None)
        collection.objects.link(parent)
        parent.empty_display_size = .006
        parent.location = (*xy,.032)
        parent['origin_description'] = 'Resting face center, metres; +Z outward'
        parent['control_id'] = 'transport_' + icon if icon else 'unassigned'
        parent['suggested_press_travel_m'] = .0015
        parent['suggested_press_axis'] = '-Z in Blender; -Y in glTF'
        cap, report = gem.panel(collection, name+'_Cap', width, height, (0,0))
        cap.location = (0,0,0)
        cap.parent = parent
        cap['purpose'] = 'Movable gem button cap'
        cap.asset_clear()
        symbols = make_glyph(collection,parent,icon,charcoal) if icon else []
        safe = cap['table_safe_rectangle_m']
        for obj in symbols:
            assert all(abs(v.co.x)<safe[0]/2 and abs(v.co.y)<safe[1]/2 for v in obj.data.vertices)
        collection.asset_mark()
        collection.asset_data.description = 'Ruby gem button with separately editable cap and symbol. Table-centered root. Metres.'
        for tag in ('Mirror','Audio Workstation','Gem','Button','Ruby'):
            collection.asset_data.tags.new(tag)
        export_button(parent,cap,symbols)
        report.update(name=name, symbol=icon, symbol_meshes=len(symbols),
                      export=parent.name+'.glb', suggested_press_travel_m=.0015)
        manifest.append(report)
        roots.append(parent)
    studio(scene)
    bpy.ops.object.select_all(action='DESELECT')
    roots[-1].select_set(True)
    bpy.context.view_layer.objects.active = roots[-1]
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type == 'VIEW_3D':
                area.spaces.active.clip_start = .001
                area.spaces.active.region_3d.view_perspective = 'CAMERA'
                area.spaces.active.shading.type = 'SOLID'
                area.spaces.active.shading.color_type = 'MATERIAL'
                area.spaces.active.shading.show_cavity = True
                area.spaces.active.overlay.show_overlays = False
    bpy.data.texts.new('READ_ME_GEM_BUTTONS').write((ROOT/'README.txt').read_text())
    (ROOT/'GemButtons_manifest.json').write_text(json.dumps({'assets':manifest,'units':'metres',
        'scope':'Blender models; no engine behavior', 'reference':gem.SOURCE},indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'GemButtons.blend'))
    # Fast geometry proof. The .blend retains Cycles and its dielectric materials.
    scene.render.engine = 'BLENDER_WORKBENCH'
    scene.display.shading.light = 'STUDIO'
    scene.display.shading.color_type = 'MATERIAL'
    scene.display.shading.show_cavity = True
    scene.display.shading.cavity_type = 'BOTH'
    scene.display.shading.show_shadows = True
    scene.display.shading.background_type = 'WORLD'
    scene.world.color = (.055,.065,.08)
    bpy.ops.render.render(write_still=True)
    print('GEM_BUTTONS_OK: eight assets, closed caps/symbols, source halfspaces and GLB structure validated')


if __name__ == '__main__':
    main()
