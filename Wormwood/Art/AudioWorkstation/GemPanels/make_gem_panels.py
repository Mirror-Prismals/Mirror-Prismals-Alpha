"""Build the Cardinal gem panel cut as actual Blender meshes.

Run with Blender --background --factory-startup --python <this file>.
Only writes assets in this script's directory. Rendering is a separate step.
"""
import bpy
import bmesh
import itertools
import json
import math
import struct
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parent
DEPTH, CROWN, IOR, ABSORPTION = .85, .31, 1.766, 1.15
SPECS = [
    ("GemPanel_Broad", .960, .450, (-.225, .075)),
    ("GemPanel_Tall", .300, .660, (.525, .015)),
    ("GemPanel_Compact", .400, .300, (-.505, -.420)),
    ("GemPanel_Strip", .960, .120, (-.225, .620)),
]
SOURCE = "Salamander137/Procedures/Shaders/DawGem.frag.wgsl:13-34"


def planes(width, height):
    unit = min(width, height)
    half = (width / unit, height / unit)
    result = [(Vector((0, 0, 1)), .30), (Vector((0, 0, -1)), DEPTH)]
    for ring in range(3):
        for side in range(8):
            angle = side * math.pi / 4 + (math.pi / 8 if ring == 2 else 0)
            x, y = math.cos(angle), math.sin(angle)
            support = abs(x) * half[0] + abs(y) * half[1] - .18 * min(abs(x), abs(y))
            slope = support * .86 / (DEPTH - .07)
            normal = Vector((x, y, 0 if ring == 0 else CROWN / .30 if ring == 1 else -slope))
            result.append((normal, support + slope * .07 if ring == 2 else support))
    return result


def cut_polyhedron(width, height):
    boundaries = planes(width, height)
    vertices = []
    for (a, da), (b, db), (c, dc) in itertools.combinations(boundaries, 3):
        determinant = a.dot(b.cross(c))
        if abs(determinant) < 1e-9:
            continue
        p = (da * b.cross(c) + db * c.cross(a) + dc * a.cross(b)) / determinant
        if any(n.dot(p) > d + 2e-6 for n, d in boundaries):
            continue
        if not any((p - q).length < 2e-5 for q in vertices):
            vertices.append(p)
    faces, face_planes = [], []
    for plane_id, (normal, distance) in enumerate(boundaries):
        indices = [i for i, p in enumerate(vertices) if abs(normal.dot(p) - distance) < 3e-5]
        if len(indices) < 3:
            continue
        center = sum((vertices[i] for i in indices), Vector()) / len(indices)
        n = normal.normalized()
        tangent = n.cross(Vector((0, 0, 1)) if abs(n.z) < .9 else Vector((0, 1, 0))).normalized()
        bitangent = n.cross(tangent)
        indices.sort(key=lambda i: math.atan2((vertices[i] - center).dot(bitangent), (vertices[i] - center).dot(tangent)))
        faces.append(indices)
        face_planes.append(plane_id)
    scale = min(width, height) * .5
    return [(p.x * scale, p.y * scale, (p.z - .30) * scale) for p in vertices], faces, face_planes


def ruby_material(name, scale):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (.65, .006, .015, 1)
    mat.use_nodes = True
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    nodes.clear()
    output = nodes.new("ShaderNodeOutputMaterial")
    output.location = (480, 50)
    glass = nodes.new("ShaderNodeBsdfPrincipled")
    glass.location = (-30, 180)
    glass.label = "Polished dielectric / original IOR 1.766"
    glass.inputs["Base Color"].default_value = (1, 1, 1, 1)
    glass.inputs["Roughness"].default_value = .018
    glass.inputs["Metallic"].default_value = 0
    glass.inputs["IOR"].default_value = IOR
    glass.inputs["Transmission Weight"].default_value = 1
    links.new(glass.outputs["BSDF"], output.inputs["Surface"])
    # Blender absorption is (1-color)*density. Preserve the shader's RGB
    # extinction in its local units after converting the mesh into metres.
    sigma = [(-math.log(max(.015, min(.98, t))) * 1.7 + .03) * ABSORPTION for t in (1, 0, 0)]
    volume = nodes.new("ShaderNodeVolumeAbsorption")
    volume.location = (30, -130)
    volume.label = "RubyDaw Beer-Lambert absorption / metres"
    volume.inputs["Color"].default_value = tuple(1 - s / max(sigma) for s in sigma) + (1,)
    volume.inputs["Density"].default_value = max(sigma) / scale
    links.new(volume.outputs["Volume"], output.inputs["Volume"])
    mat["source_tint_rgba_hex"] = "FF0000D6"
    mat["source_ior"] = IOR
    mat["source_sigma_per_local_unit"] = sigma
    mat["local_unit_metres"] = scale
    return mat


def validate(obj, plane_ids):
    mesh = obj.data
    bm = bmesh.new()
    bm.from_mesh(mesh)
    assert all(e.is_manifold for e in bm.edges), obj.name + ": open or non-manifold mesh"
    assert len(bm.verts) - len(bm.edges) + len(bm.faces) == 2
    assert all(f.calc_area() > 1e-10 for f in bm.faces)
    volume = bm.calc_volume(signed=True)
    assert volume > 0, obj.name + ": inward winding"
    assert all(math.isfinite(x) for v in mesh.vertices for x in v.co)
    width, height = obj["nominal_width_m"], obj["nominal_height_m"]
    scale = min(width, height) * .5
    boundaries = planes(width, height)
    for vertex in mesh.vertices:
        p = vertex.co / scale + Vector((0, 0, .30))
        assert all(n.dot(p) <= d + 1e-5 for n, d in boundaries)
    for face, plane_id in zip(mesh.polygons, plane_ids):
        assert face.normal.dot(boundaries[plane_id][0].normalized()) > .999
    mesh.calc_loop_triangles()
    info = dict(name=obj.name, vertices=len(mesh.vertices), faces=len(mesh.polygons),
                triangles=len(mesh.loop_triangles), manifold=True, outward_normals=True,
                source_halfspaces_verified=True, volume_m3=volume,
                nominal_dimensions_m=[width, height, (DEPTH + .30) * scale],
                table_safe_rectangle_m=list(obj["table_safe_rectangle_m"]),
                origin="center of flat table", face_axis="+Z", units="metres")
    bm.free()
    return info


def panel(collection, name, width, height, xy):
    vertices, faces, face_ids = cut_polyhedron(width, height)
    mesh = bpy.data.meshes.new(name + "_Cut")
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    collection.objects.link(obj)
    scale = min(width, height) * .5
    obj.data.materials.append(ruby_material(name + "_Ruby", scale))
    obj["reference"] = SOURCE
    obj["nominal_width_m"], obj["nominal_height_m"] = width, height
    obj["source_depth"], obj["source_crown"], obj["pavilion_rotation_deg"] = DEPTH, CROWN, 22.5
    inset = max(CROWN, (.18 + math.sqrt(2) * CROWN) * .5) * scale
    obj["table_safe_rectangle_m"] = [width - 2 * inset, height - 2 * inset]
    obj["origin_description"] = "Flat table center; +X right, +Y along panel, +Z outward; metres"
    obj["purpose"] = "Reusable panel body; no controls or application behavior"
    attr = mesh.attributes.new(name="source_plane", type="INT", domain="FACE")
    for item, value in zip(attr.data, face_ids):
        item.value = value
    for group, ids in [("Table", [0]), ("Culet", [1]), ("Girdle", range(2, 10)),
                       ("Crown", range(10, 18)), ("Pavilion", range(18, 26))]:
        vg = obj.vertex_groups.new(name=group)
        used = {i for face, pid in zip(faces, face_ids) if pid in ids for i in face}
        if used:
            vg.add(sorted(used), 1, "REPLACE")
    uv = mesh.uv_layers.new(name="PanelProjection")
    for face in mesh.polygons:
        face.use_smooth = False
        for li in face.loop_indices:
            v = mesh.vertices[mesh.loops[li].vertex_index].co
            uv.data[li].uv = (v.x / width + .5, v.y / height + .5)
    obj.asset_mark()
    obj.asset_data.description = "RubyDaw split-cut gem panel, exact 26-plane source shape. Flat table origin. Metres."
    for tag in ("Mirror", "Audio Workstation", "Gem", "Panel", "Ruby"):
        obj.asset_data.tags.new(tag)
    obj.location = (*xy, (DEPTH + .30) * scale + .025)
    return obj, validate(obj, face_ids)


def aim(obj, target):
    obj.rotation_euler = (Vector(target) - obj.location).to_track_quat("-Z", "Y").to_euler()


def area(collection, name, location, target, energy, size, size_y, color):
    data = bpy.data.lights.new(name, "AREA")
    data.energy, data.shape, data.size, data.size_y, data.color = energy, "RECTANGLE", size, size_y, color
    obj = bpy.data.objects.new(name, data)
    collection.objects.link(obj)
    obj.location = location
    aim(obj, target)
    return obj


def setup_studio(scene):
    studio = bpy.data.collections.new("02_Studio_Preview_Only")
    scene.collection.children.link(studio)
    floor_mesh = bpy.data.meshes.new("StudioFloor")
    floor_mesh.from_pydata([(-100,-100,0), (100,-100,0), (100,100,0), (-100,100,0)], [], [(0,1,2,3)])
    floor = bpy.data.objects.new("StudioFloor", floor_mesh)
    studio.objects.link(floor)
    mat = bpy.data.materials.new("Studio_Charcoal")
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (.045, .055, .07, 1)
    bsdf.inputs["Roughness"].default_value = .38
    floor.data.materials.append(mat)
    area(studio, "Key_Warm_Strip", (-1, -.8, 2.2), (0,0,.1), 210, 2.8, .30, (1,.94,.86))
    area(studio, "Fill_Cool_Card", (1.4,.3,1.8), (0,0,.1), 130, .45, 2.0, (.8,.89,1))
    area(studio, "Rim_White_Strip", (-.1,1.4,1.3), (0,0,.1), 180, 2.2, .12, (1,.98,.94))
    cam = bpy.data.objects.new("Camera_GemPanels", bpy.data.cameras.new("Camera_GemPanels"))
    studio.objects.link(cam)
    cam.location = (1.2, -2.25, 2.75)
    aim(cam, (-.04, .015, .09))
    cam.data.type, cam.data.ortho_scale, cam.data.lens = "ORTHO", 2.20, 52
    scene.camera = cam
    scene.world = bpy.data.worlds.new("Gem_Studio_World")
    scene.world.use_nodes = True
    scene.world.node_tree.nodes["Background"].inputs["Color"].default_value = (.14,.17,.22,1)
    scene.world.node_tree.nodes["Background"].inputs["Strength"].default_value = .32
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 48
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 16
    scene.cycles.transmission_bounces = 12
    scene.cycles.glossy_bounces = 12
    scene.render.resolution_x, scene.render.resolution_y, scene.render.resolution_percentage = 1400, 1100, 100
    scene.render.image_settings.file_format = "PNG"
    scene.view_settings.view_transform = "AgX"
    scene.render.filepath = str(ROOT / "GemPanels_preview.png")


def export_glb(obj):
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    location = obj.location.copy()
    obj.location = (0,0,0)
    bpy.ops.export_scene.gltf(filepath=str(ROOT / (obj.name + ".glb")), export_format="GLB",
                              use_selection=True, export_apply=True, export_extras=True,
                              export_cameras=False, export_lights=False, export_yup=True)
    obj.location = location
    # Blender's exporter omits Volume Absorption without an exporter-specific
    # thickness node. Supply the exact extinction conversion in the GLB,
    # preserving its BIN chunk and accessor offsets. Khronos volume defines
    # sigma=-log(attenuationColor)/attenuationDistance.
    path = ROOT / (obj.name + ".glb")
    data = path.read_bytes()
    length, kind = struct.unpack_from("<II", data, 12)
    assert kind == 0x4e4f534a
    document = json.loads(data[20:20 + length])
    material = obj.data.materials[0]
    scale = material["local_unit_metres"]
    document["materials"][0].setdefault("extensions", {})["KHR_materials_volume"] = {
        "thicknessFactor": (DEPTH + .30) * scale,
        "attenuationDistance": scale,
        "attenuationColor": [math.exp(-s) for s in material["source_sigma_per_local_unit"]],
    }
    document.setdefault("extensionsUsed", []).append("KHR_materials_volume")
    payload = json.dumps(document, separators=(",", ":")).encode()
    payload += b" " * (-len(payload) % 4)
    rest = data[20 + length:]
    path.write_bytes(struct.pack("<III", 0x46546c67, 2, 20 + len(payload) + len(rest))
                     + struct.pack("<II", len(payload), 0x4e4f534a) + payload + rest)


def main():
    ROOT.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete(use_global=False)
    for collection in list(bpy.data.collections):
        if not collection.objects:
            bpy.data.collections.remove(collection)
    scene = bpy.context.scene
    scene.name = "Gem Panel Kit"
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 1
    assets = bpy.data.collections.new("01_Gem_Panel_Assets")
    scene.collection.children.link(assets)
    results, objects = [], []
    for name, width, height, xy in SPECS:
        obj, report = panel(assets, name, width, height, xy)
        objects.append(obj)
        results.append(report)
        export_glb(obj)
    setup_studio(scene)
    bpy.ops.object.select_all(action="DESELECT")
    objects[0].select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    for screen in bpy.data.screens:
        for area_ui in screen.areas:
            if area_ui.type == "VIEW_3D":
                area_ui.spaces.active.region_3d.view_perspective = "CAMERA"
                area_ui.spaces.active.shading.type = "SOLID"
                area_ui.spaces.active.shading.color_type = "MATERIAL"
                area_ui.spaces.active.shading.show_cavity = True
                area_ui.spaces.active.overlay.show_overlays = False
    note = bpy.data.texts.new("READ_ME_GEM_PANELS")
    note.write((ROOT / "README.txt").read_text())
    report = dict(schema_version=1, reference=SOURCE, blender_version=bpy.app.version_string,
                  material="RubyDaw RGB FF0000, IOR 1.766, split pavilion", assets=results,
                  scope="Blender panel assets; not integrated into Wormwood rendering or interaction")
    (ROOT / "GemPanels_manifest.json").write_text(json.dumps(report, indent=2) + "\n")
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / "GemPanels.blend"))
    print("GEM_PANEL_ASSETS_OK " + json.dumps(results))


if __name__ == "__main__":
    main()
