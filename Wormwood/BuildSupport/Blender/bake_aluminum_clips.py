"""Offline-only bake of the approved top-perforated aluminum clip variants.
Run with Blender --background --python this_file. Runtime only samples RGBA8.
"""
import array
import bpy
import hashlib
import json
from pathlib import Path
from mathutils import Vector
ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / 'Art/AudioWorkstation/ClipConcepts/BrushedAluminum.blend'
OUT = ROOT / 'Art/AudioWorkstation/Baked/Clips'
OUT.mkdir(parents=True, exist_ok=True)
bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
scene = bpy.context.scene
scene.render.film_transparent = True
scene.render.resolution_x = 1536
scene.render.resolution_y = 288
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.render.image_settings.color_depth = '8'
scene.cycles.samples = 96
scene.camera.rotation_euler = (0, 0, 0)
scene.camera.data.ortho_scale = 5.5
entries = []
data = bytearray()
for name, collection_name in [('aluminum','Honey_Long'), ('black-aluminum','Rose_Long')]:
    collection = bpy.data.collections[collection_name]
    objects = set(collection.objects)
    for obj in scene.objects:
        obj.hide_render = obj.type not in ('LIGHT', 'CAMERA') and obj not in objects
    scene.camera.location = (-1.65, 1.22 if name == 'aluminum' else -.48, 15)
    path = OUT / (name + '.png')
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)
    # Load display-encoded PNG as raw channels, not color-managed linear values.
    im = bpy.data.images.load(str(path), check_existing=False)
    im.colorspace_settings.name = 'Non-Color'
    rgba = array.array('f', [0.]) * (1536 * 288 * 4)
    im.pixels.foreach_get(rgba)
    entries.append(dict(name=name, offset=len(data)//4, width=1536, height=288))
    # The color surface must not repeat when only the hole mask repeats.
    # Reconstruct straight RGB behind the transparent holes, including the
    # narrow bevel halo. Preserve original alpha separately in the same texel.
    # Native drag PNGs retain the untouched rendered image.
    rgba = array.array('f', (v for y in reversed(range(288)) for v in rgba[y*1536*4:(y+1)*1536*4]))
    scan = 24
    holes=[]
    x=8
    while x<1528:
        if rgba[(scan*1536+x)*4+3]<.5:
            start=x
            while x<1528 and rgba[(scan*1536+x)*4+3]<.5:x+=1
            if x-start>8:holes.append((max(6,start-4),min(1529,x+4)))
        x+=1
    for y in range(47):
        for left,right in holes:
            a=(y*1536+left)*4;b=(y*1536+right)*4
            for x in range(left+1,right):
                t=(x-left)/(right-left)
                for c in range(3):rgba[(y*1536+x)*4+c]=rgba[a+c]*(1-t)+rgba[b+c]*t
    for v in rgba:data.append(round(255*max(0.,min(1.,v))))
    bpy.data.images.remove(im)
(OUT / 'images.rgba8').write_bytes(data)
(OUT / 'manifest.json').write_text(json.dumps(dict(schema=2, source_sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
    appearance='Approved brushed silver and black aluminum, top perforations only',
    color='straight display RGBA8, top row first; filled RGB behind holes; offline Blender AgX',
    perforation=[.595/5.5, .29/5.5, .22/19., .16],
    min=[0.,-.018,0.], max=[.22,.018,.00045], entries=entries), indent=2)+'\n')
# Native browser previews use the same display artwork.
drag = OUT.parent / 'Drag'
drag.mkdir(exist_ok=True)
import shutil
for name, target in [('aluminum','AluminumClip'),('black-aluminum','BlackAluminumClip')]:
    shutil.copyfile(OUT/(name+'.png'), drag/(target+'.png'))
print('ALUMINUM_CLIPS_BAKED', len(data))
