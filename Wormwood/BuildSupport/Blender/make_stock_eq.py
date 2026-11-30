"""Build the Stock EQ's five authored ruby surfaces and a preview-only display.
Run: Blender --background --factory-startup --python <this file>
"""
import importlib.util
import json
from pathlib import Path
import bpy

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'Art/AudioWorkstation/StockEQ'
spec = importlib.util.spec_from_file_location('gem_source', ROOT / 'Art/AudioWorkstation/GemPanels/make_gem_panels.py')
gem = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gem)
OUT.mkdir(parents=True, exist_ok=True)
bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)
scene = bpy.context.scene
body = bpy.data.collections.new('01_StockEQ_Export')
scene.collection.children.link(body)
overlay = bpy.data.collections.new('03_Display_Preview_Only')
scene.collection.children.link(overlay)
# Logical points -> metres. Rectangles mirror StockEq.rs Controls::new.
S = .004
rects = [('Body', [0,0,230,132]), ('LowSlope',[10,108,103,18]),
         ('HighSlope',[117,108,103,18]), ('Bypass',[84,-36,28,28]),
         ('Remove',[118,-36,28,28])]
parts = []
checks = []
for name, (x,y,w,h) in rects:
    obj, check = gem.panel(body, 'StockEQ_'+name, w*S,h*S, ((x+w/2-115)*S,(66-y-h/2)*S))
    obj.location.z = 0 if name == 'Body' else (1.15*min(w,h)/2+.5)*S
    obj['logical_rect'] = [x,y,w,h]
    obj['role'] = name
    obj['purpose'] = 'Persistent offline-baked EQ surface; runtime display is separate'
    parts.append(obj)
    checks.append(check)

ink = bpy.data.materials.new('Display_Ivory_Unlit')
ink.use_nodes = True
nodes = ink.node_tree.nodes
nodes.clear()
e = nodes.new('ShaderNodeEmission'); e.inputs[0].default_value = (1,.84,.57,1)
out = nodes.new('ShaderNodeOutputMaterial'); ink.node_tree.links.new(e.outputs[0],out.inputs[0])
def line(name, coords, radius=.0006):
    c = bpy.data.curves.new(name,'CURVE'); c.dimensions='3D'; c.bevel_depth=radius; c.bevel_resolution=2
    p=c.splines.new('POLY'); p.points.add(len(coords)-1)
    for point, (x,y) in zip(p.points,coords): point.co=((x-115)*S,(66-y)*S,.0015,1)
    o=bpy.data.objects.new(name,c); overlay.objects.link(o); c.materials.append(ink)
def label(name,text,x,y,z,size):
    c=bpy.data.curves.new(name,'FONT'); c.body=text; c.align_x='CENTER'; c.align_y='CENTER'; c.size=size*S
    o=bpy.data.objects.new(name,c); overlay.objects.link(o); o.location=((x-115)*S,(66-y)*S,z); c.materials.append(ink)
label('Title','STOCK EQ',115,18,.0015,7)
for x in [30,65,100,135,170,200]: line('FrequencyGrid',[(x,35),(x,96)],.00018)
for y in [40,65,90]: line('GainGrid',[(24,y),(206,y)],.00018)
line('ExampleResponse',[(24,90),(45,90),(62,88),(74,78),(82,66),(95,60),(146,60),(157,65),(170,82),(184,90),(206,90)],.0011)
for name,text,x,y,z in [('LowSlope','12 dB/OCT',61.5,117,parts[1].location.z+.0015),('HighSlope','12 dB/OCT',168.5,117,parts[2].location.z+.0015),('Bypass','ON',98,-22,parts[3].location.z+.0015),('Remove','X',132,-22,parts[4].location.z+.0015)]:
    label(name+'_Label',text,x,y,z,5)
overlay['purpose']='Illustrative unlit display only. Not static optical geometry or a baked response curve.'
gem.setup_studio(scene)
bpy.data.objects["StudioFloor"].location.z = -.33
scene.camera.location=(.45,-.95,2.0)
gem.aim(scene.camera,(0,.06,-.06))
scene.camera.data.ortho_scale=1.22
scene.render.resolution_x=900; scene.render.resolution_y=750
scene.cycles.samples=24
# Export only the five functional surfaces; no studio or illustrative response.
bpy.ops.object.select_all(action='DESELECT')
for obj in parts: obj.select_set(True)
bpy.context.view_layer.objects.active=parts[0]
bpy.ops.export_scene.gltf(filepath=str(OUT/'StockEQ.glb'),export_format='GLB',use_selection=True,export_extras=True,export_yup=True)
scene['asset_notes']='Five StockEq.rs surfaces, exact shared 26-plane cut. Display collection is preview-only. Offline baking required for production.'
scene.render.filepath=str(OUT/'StockEQ_preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'StockEQ.blend'))
(OUT/'validation.json').write_text(json.dumps({'logical_size':[230,132],'metres_per_point':S,'parts':checks,'exported_meshes':len(parts),'display_exported':False},indent=2)+'\n')
bpy.ops.render.render(write_still=True)
