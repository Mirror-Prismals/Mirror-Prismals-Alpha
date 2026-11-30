"""Editable soap-film MIDI notes and placement animation for Blender 5.0.

Run Blender --background --factory-startup --python make_bubble_notes.py.
Optical previews are rendered separately; this script builds and checks assets.
"""
import bpy
import bmesh
import json
import math
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parent
FPS = 24
HEIGHT, DEPTH = .018, .0108
SPECS = [
    ('Short', .0225, (-.111, .059, 0), 1),
    ('Medium', .045, (-.065, .029, 0), 15),
    ('Long', .090, (-.015, -.001, 0), 29),
    ('Sustained', .180, (-.105, -.044, 0), 43),
]


def node(nodes, kind, name, xy):
    n = nodes.new(kind)
    n.name = name
    n.label = name
    n.location = xy
    return n


def math_node(nodes, operation, name, xy, value=None):
    n = node(nodes, 'ShaderNodeMath', name, xy)
    n.operation = operation
    if value is not None:
        n.inputs[1].default_value = value
    return n


def film_material(index):
    mat = bpy.data.materials.new('SoapFilm_Continuous_' + str(index))
    mat.use_nodes = True
    mat.diffuse_color = (.55, .77, .87, 1)
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    output = node(nodes, 'ShaderNodeOutputMaterial', 'Soap membrane / air interior', (1160,150))
    shader = node(nodes, 'ShaderNodeBsdfPrincipled', 'Thin film interference', (830,180))
    shader.inputs['Base Color'].default_value = (1,1,1,1)
    shader.inputs['Metallic'].default_value = 0
    shader.inputs['Roughness'].default_value = .012
    shader.inputs['IOR'].default_value = 1.0
    shader.inputs['Transmission Weight'].default_value = 1
    shader.inputs['Thin Film IOR'].default_value = 1.333
    shader.inputs['Coat Weight'].default_value = 0
    shader.inputs['Emission Strength'].default_value = 0
    links.new(shader.outputs['BSDF'], output.inputs['Surface'])

    # This is a moving scalar thickness field, not a painted rainbow.
    # Time runs beyond the placement animation and beyond the preview range.
    time = node(nodes, 'ShaderNodeValue', 'Time seconds / always running', (-1180,-300))
    time.outputs[0].driver_add('default_value').driver.expression = f'frame/{FPS}.0'
    speed = math_node(nodes, 'MULTIPLY', 'Film flow speed', (-970,-300), .24)
    links.new(time.outputs[0], speed.inputs[0])
    phase = math_node(nodes, 'ADD', 'Independent film phase', (-770,-300), index*1.719)
    links.new(speed.outputs[0], phase.inputs[0])
    coords = node(nodes, 'ShaderNodeTexCoord', 'Local membrane coordinates', (-1200,280))
    scale = node(nodes, 'ShaderNodeVectorMath', 'Physical flow scale / per metre', (-990,280))
    scale.operation = 'SCALE'
    scale.inputs[3].default_value = 155
    links.new(coords.outputs['Object'], scale.inputs[0])
    drift = node(nodes, 'ShaderNodeCombineXYZ', 'Slow film advection', (-770,-90))
    links.new(speed.outputs[0], drift.inputs['X'])
    drift_y = math_node(nodes, 'MULTIPLY', 'Upward film drift', (-970,-510), -.37)
    links.new(speed.outputs[0], drift_y.inputs[0])
    links.new(drift_y.outputs[0], drift.inputs['Y'])
    moved = node(nodes, 'ShaderNodeVectorMath', 'Advected membrane position', (-560,260))
    moved.operation = 'ADD'
    links.new(scale.outputs['Vector'], moved.inputs[0])
    links.new(drift.outputs[0], moved.inputs[1])
    currents = node(nodes, 'ShaderNodeTexNoise', 'Broad flowing currents / 4D', (-330,300))
    currents.noise_dimensions = '4D'
    currents.inputs['Scale'].default_value = 1
    currents.inputs['Detail'].default_value = 2
    currents.inputs['Roughness'].default_value = .58
    currents.inputs['Distortion'].default_value = .35
    links.new(moved.outputs['Vector'], currents.inputs['Vector'])
    links.new(phase.outputs[0], currents.inputs['W'])
    warped = node(nodes, 'ShaderNodeVectorMath', 'Curving film currents', (-90,70))
    warped.operation = 'ADD'
    links.new(moved.outputs['Vector'], warped.inputs[0])
    links.new(currents.outputs['Color'], warped.inputs[1])
    fine = node(nodes, 'ShaderNodeTexNoise', 'Film thickness variation / 4D', (125,180))
    fine.noise_dimensions = '4D'
    fine.inputs['Scale'].default_value = 1.25
    fine.inputs['Detail'].default_value = 2.3
    fine.inputs['Roughness'].default_value = .48
    links.new(warped.outputs['Vector'], fine.inputs['Vector'])
    links.new(phase.outputs[0], fine.inputs['W'])
    thickness = node(nodes, 'ShaderNodeMapRange', 'Film thickness / nanometres', (400,190))
    thickness.clamp = True
    thickness.inputs['From Min'].default_value = .24
    thickness.inputs['From Max'].default_value = .76
    thickness.inputs['To Min'].default_value = 260
    thickness.inputs['To Max'].default_value = 780
    links.new(fine.outputs['Fac'], thickness.inputs['Value'])
    links.new(thickness.outputs['Result'], shader.inputs['Thin Film Thickness'])
    mat['film_ior'] = 1.333
    mat['interior_ior'] = 1.0
    mat['thickness_range_nm'] = [260,780]
    mat['idle_behavior'] = 'Time-driven advection and evolving 4D thickness field; never stops with geometry'
    mat['optical_reference'] = 'Blender 5.0 Principled BSDF thin-film interference'
    mat['flow_model'] = 'Art-directed advection/noise; not a fluid drainage solver'
    return mat


def rounded_boundary(length, height):
    a, b = length*.5, height*.5
    radius = min(length*.46, height*.28)
    corners = [(a-radius,b-radius),(-a+radius,b-radius),
               (-a+radius,-b+radius),(a-radius,-b+radius)]
    result = []
    for k, (cx,cy) in enumerate(corners):
        for j in range(13):
            angle = (k+j/12)*math.pi/2
            result.append((cx+radius*math.cos(angle), cy+radius*math.sin(angle)))
        end = result[-1]
        ncx,ncy = corners[(k+1)%4]
        next_angle = (k+1)*math.pi/2
        start = (ncx+radius*math.cos(next_angle), ncy+radius*math.sin(next_angle))
        count = max(1, math.ceil(math.dist(end,start)/(height/6)))
        for j in range(1,count):
            result.append(tuple(end[d]+(start[d]-end[d])*j/count for d in range(2)))
    return result


def membrane_mesh(name, length):
    boundary = rounded_boundary(length, HEIGHT)
    around, rings = len(boundary), 24
    vertices = [(length*.5,0,DEPTH)]
    for j in range(1,rings):
        phi = math.pi*j/rings
        r, z = math.sin(phi), DEPTH*.5*(1+math.cos(phi))
        vertices.extend((length*.5+x*r,y*r,z) for x,y in boundary)
    bottom = len(vertices)
    vertices.append((length*.5,0,0))
    faces = []
    for i in range(around):
        nxt = (i+1)%around
        faces.append((0,1+i,1+nxt))
        for j in range(rings-2):
            upper, lower = 1+j*around, 1+(j+1)*around
            faces.append((upper+i,lower+i,lower+nxt,upper+nxt))
        last = 1+(rings-2)*around
        faces.append((last+i,bottom,last+nxt))
    mesh = bpy.data.meshes.new(name+'_Membrane')
    mesh.from_pydata(vertices,[],faces)
    mesh.update()
    for face in mesh.polygons:
        face.use_smooth = True
    uv = mesh.uv_layers.new(name='Note_Face_Projection')
    for face in mesh.polygons:
        for li in face.loop_indices:
            v = mesh.vertices[mesh.loops[li].vertex_index].co
            uv.data[li].uv = (v.x/length,v.y/HEIGHT+.5)
    return mesh


def curve_linear(action):
    if action is None:
        return
    for layer in action.layers:
        for strip in layer.strips:
            for bag in strip.channelbags:
                for curve in bag.fcurves:
                    for point in curve.keyframe_points:
                        point.interpolation = 'LINEAR'


def placement(obj, length, start):
    obj.shape_key_add(name='Rest')
    squash = obj.shape_key_add(name='Plop_Squash_Stretch')
    squash.slider_min, squash.slider_max = -1, 1
    wobble = obj.shape_key_add(name='Settling_Surface_Wave')
    wobble.slider_min, wobble.slider_max = -1, 1
    for i, vertex in enumerate(obj.data.vertices):
        x,y,z = vertex.co
        u, v = x/length, y/(HEIGHT*.5)
        end_weight = math.sin(math.pi*u)**2
        squash.data[i].co = (x, y+.10*y*(1-v*v)*end_weight, z*.68)
        wobble.data[i].co = (x, y+.00075*math.sin(math.tau*u)*(1-v*v)*end_weight,
            z+.00135*math.sin(math.tau*u)*end_weight*(z/DEPTH))
    for frame in range(1,146):
        t = (frame-start)/FPS
        tau = max(0,t-.125)
        active = 0 <= t < 1.35
        squash.value = math.exp(-6.0*tau)*math.cos(20*tau) if active and t>=.125 else 0
        wobble.value = math.exp(-4.9*tau)*math.sin(25*tau) if active and t>=.125 else 0
        squash.keyframe_insert('value',frame=frame)
        wobble.keyframe_insert('value',frame=frame)
        obj.location.z = .009*(1-t/.125)**2 if 0 <= t < .125 else 0
        obj.keyframe_insert('location',frame=frame)
    obj.hide_render = True
    obj.hide_viewport = True
    if start>1:
        obj.keyframe_insert('hide_render',frame=start-1)
        obj.keyframe_insert('hide_viewport',frame=start-1)
    obj.hide_render = False
    obj.hide_viewport = False
    obj.keyframe_insert('hide_render',frame=start)
    obj.keyframe_insert('hide_viewport',frame=start)
    obj.data.shape_keys.animation_data.action.name = obj.name+'_Plop_Then_Rest'
    obj.animation_data.action.name = obj.name+'_Placement'
    curve_linear(obj.data.shape_keys.animation_data.action)
    curve_linear(obj.animation_data.action)
    obj['placement_start_frame'] = start
    obj['settle_duration_seconds'] = 1.35
    obj['film_remains_animated_after_settling'] = True


def validate(obj, length):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    assert all(e.is_manifold for e in bm.edges), obj.name
    assert all(f.calc_area()>1e-13 for f in bm.faces)
    assert bm.calc_volume(signed=True)>0
    assert len(bm.verts)-len(bm.edges)+len(bm.faces)==2
    for shape in obj.data.shape_keys.key_blocks:
        assert all(math.isfinite(x) for v in shape.data for x in v.co)
        assert all(abs(v.co.x-obj.data.vertices[i].co.x)<1e-8 for i,v in enumerate(shape.data))
    mesh = obj.data
    mesh.calc_loop_triangles()
    report = {'name':obj.name,'length_m':length,'pitch_height_m':HEIGHT,'depth_m':DEPTH,
              'vertices':len(mesh.vertices),'triangles':len(mesh.loop_triangles),
              'closed_manifold':True,'positive_volume':True,'onset_and_end_fixed_during_wiggle':True,
              'origin':'note onset / pitch center / underside; +X time, +Y pitch, +Z outward',
              'placement_frame':obj['placement_start_frame'],'settle_seconds':1.35}
    bm.free()
    return report


def aim(obj,target):
    obj.rotation_euler = (Vector(target)-obj.location).to_track_quat('-Z','Y').to_euler()


def light(collection,name,location,target,energy,width,height):
    data = bpy.data.lights.new(name,'AREA')
    data.energy, data.shape, data.size, data.size_y = energy,'RECTANGLE',width,height
    obj = bpy.data.objects.new(name,data)
    collection.objects.link(obj)
    obj.location = location
    aim(obj,target)
    return obj


def studio(scene):
    collection = bpy.data.collections.new('02_Plain_Background_And_Studio')
    scene.collection.children.link(collection)
    mesh = bpy.data.meshes.new('Plain_Background_Mesh')
    mesh.from_pydata([(-2,-2,-.004),(2,-2,-.004),(2,2,-.004),(-2,2,-.004)],[],[(0,1,2,3)])
    background = bpy.data.objects.new('Plain_Background',mesh)
    collection.objects.link(background)
    mat = bpy.data.materials.new('Plain_Deep_Slate')
    mat.use_nodes = True
    mat.diffuse_color = (.025,.033,.048,1)
    bsdf = mat.node_tree.nodes.get('Principled BSDF')
    bsdf.inputs['Base Color'].default_value = (.025,.033,.048,1)
    bsdf.inputs['Roughness'].default_value = .86
    background.data.materials.append(mat)
    light(collection,'Long_White_Reflection',(-.07,.12,.26),(0,0,0),6,.32,.018)
    light(collection,'Tall_White_Reflection',(-.20,-.08,.18),(0,0,0),3,.025,.22)
    light(collection,'Soft_Fill',(.17,-.02,.27),(0,0,0),2,.20,.11)
    camera = bpy.data.objects.new('Camera_BubbleNotes',bpy.data.cameras.new('Camera_BubbleNotes'))
    collection.objects.link(camera)
    camera.location = (.015,-.20,.47)
    aim(camera,(-.014,.003,.003))
    camera.data.type, camera.data.ortho_scale, camera.data.clip_start = 'ORTHO',.29,.001
    scene.camera = camera
    scene.world = bpy.data.worlds.new('Neutral_Studio_Air')
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes['Background']
    bg.inputs['Color'].default_value = (.45,.49,.55,1)
    bg.inputs['Strength'].default_value = .22
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 48
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 12
    scene.cycles.transmission_bounces = 10
    scene.cycles.transparent_max_bounces = 12
    scene.cycles.glossy_bounces = 8
    scene.render.resolution_x, scene.render.resolution_y, scene.render.resolution_percentage = 1440,960,100
    scene.render.fps = FPS
    scene.render.image_settings.file_format = 'PNG'
    scene.view_settings.view_transform = 'AgX'
    scene.render.film_transparent = False


def animation_checks(scene,objects):
    samples = []
    for frame in (10,120,240):
        scene.frame_set(frame)
        deps = bpy.context.evaluated_depsgraph_get()
        time = bpy.data.materials['SoapFilm_Continuous_0'].node_tree.nodes['Time seconds / always running'].outputs[0].default_value
        errors = []
        for obj in objects:
            evaluated = obj.evaluated_get(deps)
            mesh = evaluated.to_mesh()
            error = max((a.co-b.co).length for a,b in zip(mesh.vertices,obj.data.vertices))
            errors.append(error)
            if frame>=120:
                assert error<1e-8 and abs(obj.location.z)<1e-8
            evaluated.to_mesh_clear()
        samples.append({'frame':frame,'film_time_seconds':time,'max_deformation_m':max(errors)})
    assert samples[2]['film_time_seconds']>samples[1]['film_time_seconds']
    assert samples[0]['max_deformation_m']>1e-5
    return samples


def main():
    ROOT.mkdir(parents=True,exist_ok=True)
    bpy.ops.object.select_all(action='SELECT')
    bpy.ops.object.delete(use_global=False)
    for c in list(bpy.data.collections):
        if not c.objects:
            bpy.data.collections.remove(c)
    scene = bpy.context.scene
    scene.name = 'Soap Bubble Piano Notes'
    scene.unit_settings.system = 'METRIC'
    scene.frame_start, scene.frame_end = 1,144
    assets = bpy.data.collections.new('01_Bubble_Note_Assets')
    scene.collection.children.link(assets)
    objects, reports = [], []
    for i,(suffix,length,position,start) in enumerate(SPECS):
        name = 'BubbleNote_'+suffix
        obj = bpy.data.objects.new(name,membrane_mesh(name,length))
        assets.objects.link(obj)
        obj.location = position
        obj.data.materials.append(film_material(i))
        obj['note_length_m'] = length
        obj['pitch_height_m'] = HEIGHT
        obj['onset_origin'] = '+X length / +Y pitch / +Z outward'
        obj['reference'] = 'Cardinal Host/UiJellyNote.h; rounded shoulders retained, soap film newly authored'
        placement(obj,length,start)
        obj.asset_mark()
        obj.asset_data.description = 'Hollow soap-film MIDI note. Continuous thickness flow plus separate finite placement wobble. Cycles optical material.'
        for tag in ('Mirror','Audio Workstation','Piano Roll','Bubble','Animated'):
            obj.asset_data.tags.new(tag)
        reports.append(validate(obj,length))
        objects.append(obj)
    studio(scene)
    checks = animation_checks(scene,objects)
    for frame,label in [(1,'Place short'),(15,'Place medium'),(29,'Place long'),(43,'Place sustained'),
                        (78,'Geometry settled / film keeps flowing'),(120,'Idle soap-film motion')]:
        scene.timeline_markers.new(label,frame=frame)
    scene.frame_set(120)
    bpy.ops.object.select_all(action='DESELECT')
    objects[2].select_set(True)
    bpy.context.view_layer.objects.active = objects[2]
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type == 'VIEW_3D':
                space = area.spaces.active
                space.clip_start = .001
                space.region_3d.view_perspective = 'CAMERA'
                space.shading.type = 'SOLID'
                space.shading.color_type = 'MATERIAL'
                space.overlay.show_overlays = False
    note = bpy.data.texts.new('READ_ME_BUBBLE_NOTES')
    note.write((ROOT/'README.txt').read_text())
    manifest = {'schema_version':1,'blender_version':bpy.app.version_string,'fps':FPS,
                'assets':reports,'animation_checks':checks,
                'idle_film_continues_indefinitely':True,
                'optics':{'air_ior':1.0,'film_ior':1.333,'thickness_nm':[260,780]},
                'scope':'Blender asset/animation study, no runtime piano-roll integration'}
    (ROOT/'BubbleNotes_manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'BubbleNotes.blend'))
    print('BUBBLE_NOTES_OK '+json.dumps(manifest))


if __name__=='__main__':
    main()
