"""Opaque neutral paint response on authored Gem geometry; append-only bank."""
import bpy, importlib.util, json, array
from pathlib import Path
R=Path(__file__).resolve().parents[2]
O=R/'Art/AudioWorkstation/Baked/PanelMaterialPairs'
spec=importlib.util.spec_from_file_location('gem',R/'Art/AudioWorkstation/GemPanels/make_gem_panels.py')
g=importlib.util.module_from_spec(spec);spec.loader.exec_module(g)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
s=bpy.context.scene;g.setup_studio(s)
# The authored Gem front is at z=0; the preview floor intersects that face.
bpy.data.objects.remove(bpy.data.objects['StudioFloor'],do_unlink=True)
s.camera.location=(0,0,4);s.camera.rotation_euler=(0,0,0)
s.cycles.samples=48;s.render.film_transparent=True
s.render.image_settings.color_mode='RGBA';s.render.resolution_percentage=100
m=bpy.data.materials.new('Classic Painted opaque neutral');m.use_nodes=True
b=m.node_tree.nodes['Principled BSDF'];b.inputs['Base Color'].default_value=(.5,.5,.5,1)
b.inputs['Roughness'].default_value=.6;b.inputs['Metallic'].default_value=0
b.inputs['Transmission Weight'].default_value=0;b.inputs['Coat Weight'].default_value=0
d=json.loads((O/'manifest.json').read_text());raw=bytearray((O/'images.rgba8').read_bytes())
d['entries']=[e for e in d['entries'] if e['material']!='classic-painted']
# Repack referenced images so repeated bakes never retain abandoned pixels.
packed=bytearray()
for e in d['entries']:
 start=e['offset']*4;size=e['width']*e['height']*4
 e['offset']=len(packed)//4;packed.extend(raw[start:start+size])
raw=packed
for aspect in [.25,1.,4.]:
 w,h=(aspect,1.) if aspect<=1 else (1.,1/aspect)
 verts,faces,_=g.cut_polyhedron(w,h)
 mesh=bpy.data.meshes.new('Authored Gem cut');mesh.from_pydata(verts,[],faces);mesh.update()
 obj=bpy.data.objects.new('Opaque painted Gem',mesh);s.collection.objects.link(obj);mesh.materials.append(m)
 s.camera.data.ortho_scale=max(w,h)*1.02
 s.render.resolution_x=512 if aspect>=1 else round(512*aspect)
 s.render.resolution_y=512 if aspect<=1 else round(512/aspect)
 path=O/f'gem-classic-painted-{aspect}.png';s.render.filepath=str(path);bpy.ops.render.render(write_still=True)
 im=bpy.data.images.load(str(path));im.colorspace_settings.name='Non-Color';iw,ih=im.size
 pixels=array.array('f',[0.])*(iw*ih*4);im.pixels.foreach_get(pixels);offset=len(raw)//4
 for y in reversed(range(ih)):raw.extend(round(max(0,min(1,x))*255) for x in pixels[y*iw*4:(y+1)*iw*4])
 d['entries'].append(dict(geometry='gem',material='classic-painted',aspect=aspect,file=path.name,offset=offset,width=iw,height=ih))
 bpy.data.objects.remove(obj,do_unlink=True)
bpy.ops.wm.save_as_mainfile(filepath=str(O/'ClassicPainted.blend'))
(O/'images.rgba8').write_bytes(raw);(O/'manifest.json').write_text(json.dumps(d,indent=2)+'\n')
