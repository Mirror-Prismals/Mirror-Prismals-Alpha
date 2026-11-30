"""Author the Prismals-only backrooms kit and export its baked triangle scene.

Blender --background --python this_file.  The 9 m room rhythm, green carpet,
ochre wall covering and fluorescent ceiling reference Cardinal's backrooms;
no Cardinal voxel runtime, terrain data or texture atlas is required at runtime.
"""
import bpy
import json
import math
import sys
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[2]
ART = ROOT / 'Art/Nightworld/Backrooms'
OUT = ROOT / 'Assets/Procedures/Assets/Nightworld'
ART.mkdir(parents=True, exist_ok=True)
OUT.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_backrooms_materials import build_material_bank, SIZE, LEVELS, BANK_BYTES
from author_backrooms_materials import author, audit_runtime, contact_sheet

authored = author(ROOT, ART)
runtime_maps = build_material_bank(ROOT, ART, OUT)
audit_runtime(ART, runtime_maps)
contact_sheet(ART, runtime_maps)
bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)
objects = []
boxes = []
wall_footprints = []
FLOOR = -94.4
CEILING = FLOOR + 3.2
X0, Z0, NX, NZ, SPAN = 12., -9., 5, 4, 9.

def xyz(p):
    return (p[0], -p[2], p[1])

def material(name, color, noise_scale, bump_distance, roughness=(.82, .96), source_name=None):
    m = bpy.data.materials.new(name)
    if source_name:
        srgb = [value/255. for value in authored[source_name]['mean_srgb']]
        m['albedo_mean_srgb'] = srgb
        color = [value/12.92 if value <= .04045 else ((value+.055)/1.055)**2.4 for value in srgb]
    m.diffuse_color = (*color, 1.)
    m.use_nodes = True
    ns, ls = m.node_tree.nodes, m.node_tree.links
    bs = ns.get('Principled BSDF')
    bs.inputs['Base Color'].default_value = (*color, 1.)
    bs.inputs['Roughness'].default_value = sum(roughness)/2
    if source_name:
        return m
    coordinates = ns.new('ShaderNodeTexCoord')
    noise = ns.new('ShaderNodeTexNoise')
    noise.inputs['Scale'].default_value = noise_scale
    noise.inputs['Detail'].default_value = 3.
    ls.new(coordinates.outputs['UV'], noise.inputs['Vector'])
    roughness_map = ns.new('ShaderNodeMapRange')
    roughness_map.inputs['To Min'].default_value = roughness[0]
    roughness_map.inputs['To Max'].default_value = roughness[1]
    ls.new(noise.outputs['Fac'], roughness_map.inputs['Value'])
    ls.new(roughness_map.outputs['Result'], bs.inputs['Roughness'])
    bump = ns.new('ShaderNodeBump')
    bump.name = 'Fibre-scale surface relief'
    bump.inputs['Distance'].default_value = bump_distance
    bump.inputs['Strength'].default_value = .23
    ls.new(noise.outputs['Fac'], bump.inputs['Height'])
    ls.new(bump.outputs[0], bs.inputs['Normal'])
    return m

carpet = material('Original olive checker-pile carpet', (), 260., .003, (.9, .99), 'carpet')
wall = material('Original gold and brown striped wallcovering', (), 180., .0014, (.73, .89), 'wallpaper')
ceiling = material('Original cream stippled ceiling', (), 145., .0007, (.85, .98), 'ceiling')
trim = material('Warm grey skirting and ceiling rails', (.27, .26, .19), 40., .002)
metal = material('Fluorescent fixture housing', (.41, .42, .37), 65., .0005, (.42, .60))
light = material('Original cool mint fluorescent diffuser', (), 230., .0004, (.25, .43), 'fluorescent')
light.node_tree.nodes.get('Principled BSDF').inputs['Emission Strength'].default_value = 1.1

def authored_map(mat, name, slot, relief):
    def image_node(kind, non_color=False):
        path = authored[name]['paths'][kind]
        image = bpy.data.images.load(str(path), check_existing=True)
        image.colorspace_settings.name = 'Non-Color' if non_color else 'sRGB'
        image.pack()
        image.filepath = '//Materials/'+path.name
        node = mat.node_tree.nodes.new('ShaderNodeTexImage')
        node.image = image
        node.extension = 'REPEAT'
        node.interpolation = 'Linear'
        node.label = 'Procedural '+kind+'; one repeat per metre'
        return node
    tex = image_node('albedo')
    bs = mat.node_tree.nodes.get('Principled BSDF')
    mat.node_tree.links.new(tex.outputs['Color'], bs.inputs['Base Color'])
    roughness = image_node('roughness', True)
    mat.node_tree.links.new(roughness.outputs['Color'], bs.inputs['Roughness'])
    normals = image_node('normal', True)
    normal_node = mat.node_tree.nodes.new('ShaderNodeNormalMap')
    normal_node.inputs['Strength'].default_value = 1.
    mat.node_tree.links.new(normals.outputs['Color'], normal_node.inputs['Color'])
    height = image_node('height', True)
    relief_node = mat.node_tree.nodes.new('ShaderNodeBump')
    relief_node.name = 'Additional shallow material relief'
    relief_node.inputs['Distance'].default_value = relief
    relief_node.inputs['Strength'].default_value = .06
    mat.node_tree.links.new(height.outputs['Color'], relief_node.inputs['Height'])
    mat.node_tree.links.new(normal_node.outputs['Normal'], relief_node.inputs['Normal'])
    mat.node_tree.links.new(relief_node.outputs['Normal'], bs.inputs['Normal'])
    if slot == 3:
        mat.node_tree.links.new(tex.outputs['Color'], bs.inputs['Emission Color'])
    mat['mirror_surface'] = 316+slot

authored_map(carpet, 'carpet', 0, .0018)
authored_map(wall, 'wallpaper', 1, .00065)
authored_map(ceiling, 'ceiling', 2, .00035)
authored_map(light, 'fluorescent', 3, .00008)


def box_surface_mesh(size, subdivide=False):
    corners = [(-.5,-.5,-.5),(.5,-.5,-.5),(.5,.5,-.5),(-.5,.5,-.5),
               (-.5,-.5,.5),(.5,-.5,.5),(.5,.5,.5),(-.5,.5,.5)]
    faces = [(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]
    if not subdivide:
        return corners, faces
    scale = (size[0], size[2], size[1])
    vertices, quads = [], []

    def cuts(edge):
        axis = next(index for index, component in enumerate(edge) if abs(component) > .5)
        length = scale[axis]
        # Spend detail only on long walls, where two-metre spans visibly
        # improve the baked light gradient. Three height strips retain contact
        # shading without exhausting the shared Site + interiors mesh budget.
        if axis == 2:
            return [0., .16/length, 1.-.16/length, 1.]
        count = max(1, math.ceil(length / 2.))
        return [index/count for index in range(count+1)]

    for face in faces:
        origin = Vector(corners[face[0]])
        horizontal = Vector(corners[face[1]])-origin
        vertical = Vector(corners[face[3]])-origin
        us, vs = cuts(horizontal), cuts(vertical)
        start = len(vertices)
        vertices.extend(tuple(origin+horizontal*u+vertical*v) for v in vs for u in us)
        for j in range(len(vs)-1):
            for i in range(len(us)-1):
                a = start+j*len(us)+i
                quads.append((a, a+1, a+1+len(us), a+len(us)))
    return vertices, quads

def cube(name, center, size, mat, collision=True):
    # Direct datablock creation avoids thousands of per-object dependency-graph
    # evaluations from Blender operators during this offline export.
    mesh = bpy.data.meshes.new(name)
    vertices, faces = box_surface_mesh(size, subdivide=(mat == wall and max(size[0],size[2]) > 2.5))
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    o = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(o)
    o.location = xyz(center)
    o.scale = (size[0], size[2], size[1])
    o.data.materials.append(mat)
    o['collision'] = collision
    objects.append(o)
    if collision:
        boxes.append({'min': [center[i] - size[i] / 2 for i in range(3)],
                      'max': [center[i] + size[i] / 2 for i in range(3)]})
    if mat == wall and center[1]-size[1]/2 < FLOOR+.01:
        wall_footprints.append((center[0]-size[0]/2, center[2]-size[2]/2,
                                center[0]+size[0]/2, center[2]+size[2]/2))
    return o

def segment(name, a, b, along_x):
    # Door openings remain genuinely open in both render and collision meshes.
    length = b - a
    if length <= 0.:
        return
    if along_x:
        center, size = [(a+b)/2, (FLOOR+CEILING)/2, name], [length, CEILING-FLOOR, .22]
    else:
        center, size = [name, (FLOOR+CEILING)/2, (a+b)/2], [.22, CEILING-FLOOR, length]
    cube('Striped backroom partition', center, size, wall)
    center[1] = FLOOR + .09
    size[1] = .18
    size[2 if along_x else 0] = .26
    cube('Partition skirting', center, size, trim, False)

def partition(fixed, start, boundary, seed, along_x):
    if boundary:
        segment(fixed, start, start+SPAN, along_x)
        return
    # Stable two-metre passages, as in the original nine-cell room generator.
    door = start + 1.5 + ((seed * 1103515245 + 12345) & 0xffff) / 65535 * 4.
    segment(fixed, start, door, along_x)
    segment(fixed, door+2., start+SPAN, along_x)
    center = [door+1., CEILING-.32, fixed] if along_x else [fixed, CEILING-.32, door+1.]
    size = [2., .64, .22] if along_x else [.22, .64, 2.]
    cube('Doorway lintel', center, size, wall)

# Separate one-metre carpet squares and ceiling coffers retain surface relief.
# Authored material maps are exported separately; lighting is still offline.
for x in range(int(NX*SPAN)):
    for z in range(int(NZ*SPAN)):
        cube('Carpet', [X0+x+.5, FLOOR-.09, Z0+z+.5], [1., .18, 1.], carpet)
for x in range(int(NX*SPAN/1.5)):
    for z in range(int(NZ*SPAN/1.5)):
        cube('Aged ceiling tile', [X0+(x+.5)*1.5, CEILING+.05, Z0+(z+.5)*1.5], [1.492, .1, 1.492], ceiling)
for ix in range(NX+1):
    for iz in range(NZ):
        # A side corridor connects the existing spiral landing with the rooms.
        if ix == 0 and iz == 0:
            segment(X0, Z0, -1., False)
        elif ix == 0 and iz == 1:
            segment(X0, 1., Z0+2*SPAN, False)
        else:
            partition(X0+ix*SPAN, Z0+iz*SPAN, ix in (0, NX), ix*191+iz*47, False)
for iz in range(NZ+1):
    for ix in range(NX):
        partition(Z0+iz*SPAN, X0+ix*SPAN, iz in (0, NZ), iz*193+ix*43, True)

fixtures = []
for ix in range(NX):
    for iz in range(NZ):
        c = [X0+(ix+.5)*SPAN, CEILING-.06, Z0+(iz+.5)*SPAN]
        cube('Fluorescent frame', c, [1.7, .12, .65], metal, False)
        c[1] -= .072
        cube('Fluorescent diffuser', c, [1.52, .025, .49], light, False)
        fixtures.append(c)
        bpy.ops.object.light_add(type='AREA', location=xyz([c[0], c[1]-.03, c[2]]))
        lamp = bpy.context.object
        lamp.name = 'Fluorescent room light'
        lamp.data.energy = 290.
        lamp.data.color = (.94, 1., .98)
        lamp.data.shape = 'RECTANGLE'
        lamp.data.size = 1.5
        lamp.data.size_y = .5

# Real connection from the existing landing; gentle step heights are below the
# ordinary walking controller's limit. Geometry stays clear of the spiral tube.
for x in range(6, 12):
    y = -94.65 + .25 * (x-6) / 5
    cube('Landing to backrooms walkway', [x+.5, y-.1, 0.], [1., .2, 2.], carpet)

def baked_color(p, base, name, normal=None):
    if name == 'Fluorescent diffuser':
        return [.93, .96, .79]
    # Fixed local illumination belongs to the authored scene. It must remain
    # readable in Nightworld's midnight setting, independent of the outdoor sun.
    fixture = min(fixtures, key=lambda c: (p[0]-c[0])**2+(p[2]-c[2])**2)
    dist2 = (p[0]-fixture[0])**2+(p[2]-fixture[2])**2
    lit = .59 + .33 * math.exp(-dist2 / 23.)
    if normal is not None:
        direction = Vector(fixture)-Vector(p)
        direction.normalize()
        lit *= .90 + .10*max(0., Vector(normal).dot(direction))
    if name in ('Striped backroom partition', 'Doorway lintel'):
        height = max(0., p[1]-FLOOR)
        ceiling_distance = max(0., CEILING-p[1])
        lit *= 1.-.16*math.exp(-height/.12)-.10*math.exp(-ceiling_distance/.09)
    elif name == 'Carpet':
        distance = min(math.hypot(max(x0-p[0], 0., p[0]-x1), max(z0-p[2], 0., p[2]-z1))
                       for x0, z0, x1, z1 in wall_footprints)
        lit *= 1.-.11*math.exp(-distance/.32)
    return [round(min(1., max(.015, c*lit)), 5) for c in base]

bpy.context.view_layer.update()
print('Backrooms geometry authored; exporting', len(objects), 'objects', flush=True)
data = {'schema_version': 1, 'night': [], 'night_surfaces': [], 'night_surface_gains': [], 'material_atlas': 'Backrooms/backrooms_materials.rgba', 'collision_night': [], 'bounds': [[6., FLOOR-.5, Z0-.5], [X0+NX*SPAN+.5, CEILING+.5, Z0+NZ*SPAN+.5]], 'boxes': boxes}
for o in objects:
    mat = o.data.materials[0]
    tag = int(mat.get('mirror_surface', 0))
    uv_layer = o.data.uv_layers.new(name='Authored material repeat')
    for polygon in o.data.polygons:
        for index in polygon.loop_indices:
            local = o.data.vertices[o.data.loops[index].vertex_index].co
            v = o.matrix_world @ local
            if tag == 319:
                uv = (local.x+.5, local.y+.5)
            elif abs(polygon.normal.z) > .5:
                uv = (v.x-X0, -v.y-Z0)
            elif abs(polygon.normal.x) > .5:
                uv = (-v.y-Z0, v.z-FLOOR)
            else:
                uv = (v.x-X0, v.z-FLOOR)
            uv_layer.data[index].uv = uv
    o.data.calc_loop_triangles()
    for t in o.data.loop_triangles:
        tri = []
        blender_normal = (o.matrix_world.to_3x3().inverted().transposed() @ t.normal).normalized()
        normal = [blender_normal.x, blender_normal.z, -blender_normal.y]
        for vi, li in zip(t.vertices, t.loops):
            v = o.matrix_world @ o.data.vertices[vi].co
            p = [round(v.x, 5), round(v.z, 5), round(-v.y, 5)]
            data['night'].append(p + baked_color(p, mat.get('albedo_mean_srgb', mat.diffuse_color[:3]), o.name.split('.')[0], normal) + [1.])
            uv = uv_layer.data[li].uv
            # Blender PNG UVs point up; the raw RGBA mip bank is top-down.
            data['night_surfaces'].append([round(uv.x,6),round(-uv.y,6),tag])
            gain = 1. if tag == 319 else baked_color(p,[1.,1.,1.], o.name.split('.')[0], normal)[0]
            data['night_surface_gains'].append(round(gain,5))
            tri.append(p)
        if o['collision'] and mat != wall:
            data['collision_night'].append(tri)
    if o['collision'] and mat == wall:
        # Additional shading vertices are visual detail. Preserve the original
        # six-face collision box instead of duplicating every wall subdivision.
        corners, faces = box_surface_mesh((o.scale.x, o.scale.z, o.scale.y))
        points = [o.matrix_world @ Vector(corner) for corner in corners]
        for face in faces:
            for indices in ((face[0], face[1], face[2]), (face[0], face[2], face[3])):
                data['collision_night'].append([[round(points[i].x,5), round(points[i].z,5), round(-points[i].y,5)] for i in indices])
site_path = OUT / 'site.json'
site = json.loads(site_path.read_text())
combined_vertices = len(site.get('night', [])) + len(data['night'])
if combined_vertices > 180_000 or combined_vertices//3 > 60_000:
    raise ValueError(f'Site + Backrooms exceed their shared export budget: {combined_vertices} vertices')
(OUT / 'backrooms.json').write_text(json.dumps(data, separators=(',', ':')))
site['interiors'] = ['backrooms.json']
site_path.write_text(json.dumps(site, separators=(',', ':')))

scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.samples = 32
scene.world.use_nodes = True
scene.world.node_tree.nodes['Background'].inputs[0].default_value = (.02, .022, .014, 1.)
bpy.ops.object.camera_add(location=xyz([16.2, FLOOR+1.65, -4.8]))
camera = bpy.context.object
target = Vector(xyz([34., FLOOR+1.65, 5.4]))
camera.rotation_euler = (target-camera.location).to_track_quat('-Z', 'Y').to_euler()
camera.data.lens = 22.
scene.camera = camera
scene.render.resolution_x = 1280
scene.render.resolution_y = 720
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'
scene.render.filepath = str(ART/'backrooms-preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Backrooms.blend'))
scene.cycles.device = 'CPU'
if '--skip-preview' not in sys.argv:
    bpy.ops.render.render(write_still=True)
(ART/'manifest.json').write_text(json.dumps({'format':2,'module':'prismals','source':'Backrooms.blend','runtime':'Procedures/Assets/Nightworld/backrooms.json','material_bank':'Backrooms/backrooms_materials.rgba','material_pixels':[SIZE,SIZE],'material_mip_sizes':list(LEVELS),'material_bank_bytes':BANK_BYTES,'material_provenance':'Procedural Blender masters in Materials; Cardinal crops in References are inspection-only','uv_repeat_metres':1,'room_span_m':9,'rooms':[NX,NZ],'render_triangles':len(data['night'])//3,'collision_triangles':len(data['collision_night']),'combined_site_interior_vertices':combined_vertices,'combined_site_interior_triangles':combined_vertices//3,'title_camera':[16.2,FLOOR+1.65,-4.8],'title_target':[34.,FLOOR+1.65,5.4]}, indent=2)+'\n')
print('PRISMALS_BACKROOMS', len(data['night'])//3, len(data['collision_night']))
