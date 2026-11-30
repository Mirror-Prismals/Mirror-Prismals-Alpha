"""Offline-only bake of the approved light DAW studio background.

Blender --background --factory-startup --python this-file
The reference panels are removed so moved panels never leave ghost shapes.
The interactive renderer only samples the resulting display-color image.
"""
import array
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

import bpy

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "Art/AudioWorkstation/StudioBackdrop"
WORK = ROOT / "output/studio-backdrop-bake"
WORK.mkdir(parents=True, exist_ok=True)
spec = importlib.util.spec_from_file_location("reference", Path(__file__).with_name("render_workstation_reference.py"))
reference = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reference)
sys.argv = [sys.argv[0], "--", str(ASSETS / "scene.json"), str(WORK / "studio.png"), "--prepare-only", "--samples", "128"]
reference.main()
scene = bpy.context.scene
for obj in scene.objects:
    if obj.name.startswith("Panel_"):
        obj.hide_render = True
scene.render.resolution_x = 1024
scene.render.resolution_y = 768
scene.render.filepath = str(ASSETS / "studio.png")
bpy.ops.render.render(write_still=True)
# Reload the color-managed PNG as data: the runtime must not apply AgX twice.
image = bpy.data.images.load(scene.render.filepath, check_existing=False)
image.colorspace_settings.name = "Non-Color"
pixels = array.array("f", [0.0]) * (image.size[0] * image.size[1] * 4)
image.pixels.foreach_get(pixels)
# Blender image rows start at the bottom; the runtime image starts at the top.
stride = image.size[0] * 4
rgba = bytearray()
for y in range(image.size[1] - 1, -1, -1):
    rgba.extend(round(max(0.0, min(1.0, v)) * 255) for v in pixels[y * stride:(y + 1) * stride])
(ASSETS / "studio.rgba8").write_bytes(rgba)
(ASSETS / "manifest.json").write_text(json.dumps({
    "source": "October 29, 2026 approved workstation studio",
    "dimensions": list(image.size[:]),
    "format": "RGBA8, top-left origin, display sRGB values",
    "offline_only": True,
    "panels_in_bake": False,
    "scene_sha256": hashlib.sha256((ASSETS / "scene.json").read_bytes()).hexdigest(),
    "image_sha256": hashlib.sha256(rgba).hexdigest(),
}, indent=2) + "\n")
print("STUDIO_BACKDROP_BAKED", image.size[:], len(rgba))
