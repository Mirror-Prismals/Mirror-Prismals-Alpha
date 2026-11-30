"""Bake black/white interior responses and its material mask. Offline only."""
import array, bpy, json, shutil
from pathlib import Path

OUT=Path(__file__).resolve().parent
TARGET=OUT.parents[4]/'Art/AudioWorkstation/Baked/LiquidInk'
bpy.ops.wm.open_mainfile(filepath=str(OUT/'LiquidInkBake.blend'))
s=bpy.context.scene
carriers=[o for o in s.collection.objects if o.name.startswith(('Porcelain capsule','Glazed basin','Spectral datum'))]
for o in s.objects:o.hide_render=o.type not in {'CAMERA','LIGHT'} and o not in carriers
s.camera.data.ortho_scale=10.7
s.render.resolution_x=1536;s.render.resolution_y=288;s.render.resolution_percentage=100
s.render.film_transparent=True;s.render.image_settings.color_mode='RGBA';s.cycles.samples=64
well=bpy.data.materials['Glazed mulberry well'].node_tree.nodes.get('Principled BSDF')

def render(name):
    path=OUT/(name+'.png');s.render.filepath=str(path);bpy.ops.render.render(write_still=True)
    im=bpy.data.images.load(str(path),check_existing=False);im.colorspace_settings.name='Non-Color'
    rgba=array.array('f',[0])*(1536*288*4);im.pixels.foreach_get(rgba);bpy.data.images.remove(im)
    return bytearray(round(255*max(0,min(1,v))) for y in reversed(range(288)) for v in rgba[y*1536*4:(y+1)*1536*4])

well.inputs['Base Color'].default_value=(0,0,0,1);black=render('interior-black')
well.inputs['Base Color'].default_value=(1,1,1,1);white=render('interior-white')
def flat(name,value):
    m=bpy.data.materials.new(name);m.use_nodes=True;n=m.node_tree.nodes;n.clear()
    e=n.new('ShaderNodeEmission');e.inputs['Color'].default_value=(value,value,value,1)
    out=n.new('ShaderNodeOutputMaterial');m.node_tree.links.new(e.outputs[0],out.inputs[0]);return m
off=flat('Other materials mask',0);on=flat('Interior material mask',1)
for o in carriers:
    for slot in o.material_slots:slot.material=on if o.name.startswith('Glazed basin') else off
s.view_settings.view_transform='Standard';s.cycles.samples=16
mask=render('interior-mask')
for i in range(1536*288):black[i*4+3]=mask[i*4]
(OUT/'color-layers.rgba8').write_bytes(black+white)
manifest=json.loads((TARGET/'manifest.json').read_text())
manifest['interior_color']={'file':'color-layers.rgba8','width':1536,'height':288,
    'default_srgb':'371D2E','layers':['black-response-with-mask-alpha','white-response'],
    'meaning':'Only the glazed interior is recolorable; porcelain and waveform are separate.'}
(TARGET/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
for name in ['color-layers.rgba8','interior-black.png','interior-white.png','interior-mask.png']:
    shutil.copy2(OUT/name,TARGET/name)
print('INTERIOR_COLOR_LAYERS_BAKED',len(black+white),flush=True)
