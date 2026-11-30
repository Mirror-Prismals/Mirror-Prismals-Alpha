"""Author and bake Mirror's silicone drum pads in Blender, explicitly offline.

    /Applications/Blender.app/Contents/MacOS/Blender --background --python \
        BuildSupport/Blender/bake_drum_pads.py

The .blend remains editable. Runtime reads only manifest.json + images.rgba8;
it never opens Blender, traces lighting, or re-bakes when a pad is pressed.
Tiles are display-sRGB, straight-alpha RGBA8, top-down row order. Labels are
intentionally absent: the DAW draws their changing content separately.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct
import sys
import zlib

import bpy
import numpy as np
from mathutils import Vector


ROOT = Path(__file__).resolve().parents[2]
PALETTE = [
    ("coral", (1.0, 0.095, 0.065)),
    ("amber", (1.0, 0.36, 0.035)),
    ("gold", (1.0, 0.72, 0.11)),
    ("lime", (0.40, 0.88, 0.055)),
    ("mint", (0.025, 0.88, 0.53)),
    ("cyan", (0.025, 0.62, 1.0)),
    ("violet", (0.39, 0.12, 1.0)),
    ("rose", (1.0, 0.065, 0.39)),
]


def options():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "Art/AudioWorkstation/DrumPads")
    parser.add_argument("--samples", type=int, default=48)
    parser.add_argument("--edge", type=int, default=256)
    return parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])


def png_bytes(width, height, rgba):
    """Store exact display bytes, avoiding a second color transform."""
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data) & 0xffffffff)
    rows = b"".join(b"\0" + rgba[y * width * 4:(y + 1) * width * 4] for y in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"sRGB", b"\0") + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


def read_rgba(path):
    """Read Blender's 8-bit RGBA PNG without linearizing its display pixels."""
    data = path.read_bytes()
    at, packed, width, height = 8, bytearray(), 0, 0
    while at < len(data):
        length = struct.unpack_from(">I", data, at)[0]
        kind, body = data[at + 4:at + 8], data[at + 8:at + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", body)
            if (depth, color, compression, filtering, interlace) != (8, 6, 0, 0, 0):
                raise ValueError("Expected noninterlaced Blender RGBA8 PNG")
        elif kind == b"IDAT":
            packed.extend(body)
        at += length + 12
    stream = zlib.decompress(packed)
    stride, previous, pixels = width * 4, bytearray(width * 4), bytearray()
    for y in range(height):
        at = y * (stride + 1)
        kind, row = stream[at], bytearray(stream[at + 1:at + 1 + stride])
        for x in range(stride):
            left = row[x - 4] if x >= 4 else 0
            up, diagonal = previous[x], previous[x - 4] if x >= 4 else 0
            if kind == 1:
                predict = left
            elif kind == 2:
                predict = up
            elif kind == 3:
                predict = (left + up) // 2
            elif kind == 4:
                estimate = left + up - diagonal
                distance = (abs(estimate - left), abs(estimate - up), abs(estimate - diagonal))
                predict = (left, up, diagonal)[distance.index(min(distance))]
            elif kind == 0:
                predict = 0
            else:
                raise ValueError("Unsupported PNG filter")
            row[x] = (row[x] + predict) & 255
        pixels.extend(row)
        previous = row
    rgba = np.frombuffer(pixels, dtype=np.uint8).reshape(height, width, 4).copy()
    rgba[rgba[:, :, 3] == 0, :3] = 0
    return rgba


def material(name, color, roughness, metal=0):
    result = bpy.data.materials.new(name)
    result.use_nodes = True
    shader = result.node_tree.nodes.get("Principled BSDF")
    shader.inputs["Base Color"].default_value = (*color, 1)
    shader.inputs["Roughness"].default_value = roughness
    shader.inputs["Metallic"].default_value = metal
    return result, shader


def rounded_box(name, center, dimensions, bevel, mat):
    bpy.ops.mesh.primitive_cube_add(size=1, location=center)
    obj = bpy.context.object
    obj.name = name
    obj.dimensions = dimensions
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    obj.data.materials.append(mat)
    rounded = obj.modifiers.new("Soft molded edges", "BEVEL")
    rounded.width = bevel
    rounded.segments = 8
    rounded.harden_normals = True
    obj.modifiers.new("Planar face normals", "WEIGHTED_NORMAL")
    for face in obj.data.polygons:
        face.use_smooth = True
    return obj


def area(name, location, color, energy, size):
    bpy.ops.object.light_add(type="AREA", location=location)
    obj = bpy.context.object
    obj.name = name
    obj.data.color = color
    obj.data.energy = energy
    obj.data.shape = "DISK"
    obj.data.size = size
    obj.rotation_euler = (Vector((0, 0, 0.08)) - obj.location).to_track_quat("-Z", "Y").to_euler()
    return obj


def build_scene(edge, samples):
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete(use_global=False)
    graphite, _ = material("Charcoal molded socket", (0.018, 0.024, 0.030), 0.39, 0.15)
    recess, _ = material("Deep soft rubber recess", (0.004, 0.006, 0.009), 0.67)
    silicone, shader = material("Frosted translucent silicone", (0.79, 0.83, 0.83), 0.42)
    shader.inputs["IOR"].default_value = 1.40
    shader.inputs["Transmission Weight"].default_value = 0.12
    shader.inputs["Subsurface Weight"].default_value = 0.18
    shader.inputs["Subsurface Radius"].default_value = (1, 0.75, 0.50)
    shader.inputs["Subsurface Scale"].default_value = 0.08
    shader.inputs["Coat Weight"].default_value = 0.05
    shader.inputs["Coat Roughness"].default_value = 0.45
    nodes = silicone.node_tree.nodes
    noise = nodes.new("ShaderNodeTexNoise")
    noise.name = "Almost invisible fine molded texture"
    noise.inputs["Scale"].default_value = 190
    noise.inputs["Detail"].default_value = 2
    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.11
    bump.inputs["Distance"].default_value = 0.0008
    silicone.node_tree.links.new(noise.outputs["Fac"], bump.inputs["Height"])
    silicone.node_tree.links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    led, lamp = material("Internal RGB diffusion plate", (0.05, 0.6, 0.36), 0.5)
    rounded_box("Socket outer molded lip", (0, 0, -0.045), (1.11, 1.11, 0.15), 0.072, graphite)
    rounded_box("Recess around the pad", (0, 0, 0.011), (1.014, 1.014, 0.066), 0.068, recess)
    plate = rounded_box("LED light guide inside silicone", (0, 0, 0.057), (0.895, 0.895, 0.045), 0.061, led)
    pad = rounded_box("Replaceable square silicone pad", (0, 0, 0.110), (0.955, 0.955, 0.135), 0.064, silicone)
    # This is a real optical authoring surface. Only its rendered image is used
    # in production; the scene never enters the application's interaction loop.
    pad["material_intent"] = "Soft milky translucent molded silicone over an RGB diffuser"
    pad["interaction"] = "Select offline state image; no runtime lighting"
    for name, color in PALETTE:
        pad[f"led_{name}"] = color
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 8
    scene.cycles.transparent_max_bounces = 8
    scene.render.resolution_x = edge
    scene.render.resolution_y = edge
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.color_depth = "8"
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = 0
    scene.world.use_nodes = True
    scene.world.node_tree.nodes["Background"].inputs["Color"].default_value = (0.13, 0.17, 0.21, 1)
    scene.world.node_tree.nodes["Background"].inputs["Strength"].default_value = 0.24
    area("Broad softbox upper left", (-2.2, -1.0, 3.8), (0.86, 0.93, 1.0), 155, 3.8)
    area("Gentle warm opposing fill", (2.4, 1.5, 2.8), (1.0, 0.91, 0.81), 72, 3.4)
    area("Socket rim separator", (0.4, 2.7, 2.1), (0.69, 0.80, 1.0), 48, 2.5)
    bpy.ops.object.camera_add(location=(0, -0.72, 4.5))
    camera = bpy.context.object
    camera.name = "Fixed pad artwork camera"
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = 1.22
    camera.rotation_euler = (Vector((0, 0, 0.035)) - camera.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = camera
    return scene, pad, plate, shader, lamp


def set_state(pad, plate, shader, lamp, color, state):
    # The quiet pad is pale unlit silicone; illuminated states mix the internal
    # diffuser through it. Pressed geometry is baked too, including its shadow.
    tint = 0 if state == 0 else (0.68 if state == 1 else 0.52)
    white = (0.78, 0.83, 0.84)
    base = tuple(white[i] * (1 - tint) + color[i] * tint for i in range(3))
    shader.inputs["Base Color"].default_value = (*base, 1)
    shader.inputs["Emission Color"].default_value = (*color, 1)
    shader.inputs["Emission Strength"].default_value = (0, 0.30, 1.55)[state]
    lamp.inputs["Base Color"].default_value = (*color, 1)
    lamp.inputs["Emission Color"].default_value = (*color, 1)
    lamp.inputs["Emission Strength"].default_value = (0, 1.8, 4.0)[state]
    pad.location.z = 0.110 - (0.035 if state == 2 else 0)
    pad.scale.z = 0.86 if state == 2 else 1
    plate.location.z = 0.045 if state == 2 else 0.057


def main():
    args = options()
    if not 64 <= args.edge <= 512 or not 8 <= args.samples <= 512:
        raise ValueError("Expected edge 64..512 and samples 8..512")
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    scene, pad, plate, shader, lamp = build_scene(args.edge, args.samples)
    set_state(pad, plate, shader, lamp, PALETTE[4][1], 1)
    scene["Mirror authoring"] = "Offline drum pad source. Bake script regenerates all color/state variants."
    bpy.ops.wm.save_as_mainfile(filepath=str(out / "DrumPads.blend"))
    tiles, entries, tile_map = [], [], {}
    for state in range(3):
        for color_index, (name, color) in enumerate(PALETTE):
            key = (0, 0) if state == 0 else (color_index, state)
            if key not in tile_map:
                set_state(pad, plate, shader, lamp, color, state)
                stem = "off" if state == 0 else f"{name}-{'lit' if state == 1 else 'pressed'}"
                path = out / (stem + ".png")
                scene.render.filepath = str(path)
                bpy.ops.render.render(write_still=True)
                rgba = read_rgba(path)
                if rgba.shape != (args.edge, args.edge, 4):
                    raise ValueError("Unexpected rendered dimensions")
                tile_map[key] = len(tiles)
                tiles.append(rgba)
            entries.append(dict(name=f"{name}_{['off', 'lit', 'pressed'][state]}", color=color_index,
                                state=state, offset=tile_map[key] * args.edge * args.edge,
                                width=args.edge, height=args.edge))
    raw = b"".join(tile.tobytes() for tile in tiles)
    (out / "images.rgba8").write_bytes(raw)
    manifest = dict(schema=1, width=args.edge, height=args.edge, colors=8, states=3,
                    images="images.rgba8", alpha="straight", color_space="display-sRGB",
                    row_order="top-down", model="DrumPads.blend", offline_only=True,
                    source="Blender Cycles; molded silicone over an internal RGB diffuser",
                    model_sha256=hashlib.sha256((out / "DrumPads.blend").read_bytes()).hexdigest(),
                    images_sha256=hashlib.sha256(raw).hexdigest(),
                    palette=[dict(name=name, linear_rgb=color) for name, color in PALETTE], entries=entries)
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    # An actual 4x4 sampler arrangement, on a neutral studio surface, for review.
    gap, margin = 12, 24
    span = args.edge + gap
    size = margin * 2 + span * 4 - gap
    board = np.full((size, size, 4), (25, 29, 34, 255), dtype=np.uint8)
    for i in range(16):
        color, state = i % 8, (0 if i in (3, 7, 11, 14) else 2 if i == 5 else 1)
        tile = tiles[tile_map[(0, 0) if state == 0 else (color, state)]]
        x, y = margin + i % 4 * span, margin + i // 4 * span
        target = board[y:y + args.edge, x:x + args.edge]
        alpha = tile[:, :, 3:4].astype(np.float32) / 255
        target[:, :, :3] = np.round(tile[:, :, :3] * alpha + target[:, :, :3] * (1 - alpha)).astype(np.uint8)
    (out / "preview.png").write_bytes(png_bytes(size, size, board.tobytes()))
    # Contact sheet rows: unlit, illuminated, and physically pressed. Columns
    # follow the manifest palette, with no new material or rendering treatment.
    sw, sh = margin * 2 + span * 8 - gap, margin * 2 + span * 3 - gap
    sheet = np.full((sh, sw, 4), (25, 29, 34, 255), dtype=np.uint8)
    for state in range(3):
        for color in range(8):
            tile = tiles[tile_map[(0, 0) if state == 0 else (color, state)]]
            x, y = margin + color * span, margin + state * span
            target = sheet[y:y + args.edge, x:x + args.edge]
            alpha = tile[:, :, 3:4].astype(np.float32) / 255
            target[:, :, :3] = np.round(tile[:, :, :3] * alpha + target[:, :, :3] * (1 - alpha)).astype(np.uint8)
    (out / "contact-sheet.png").write_bytes(png_bytes(sw, sh, sheet.tobytes()))
    print(f"Baked {len(tiles)} independent pad images ({len(raw)} bytes) to {out}")


if __name__ == "__main__":
    main()
