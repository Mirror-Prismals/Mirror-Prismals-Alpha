"""Full-solid optical bake for native Classic Minimal's projected profile.
All faces share one closed dielectric volume. No isolated face responses.
The compositor preserves native pixel geometry while sampling this fixed bake.
"""
import bpy,importlib.util,json,array
from collections import Counter
from pathlib import Path
R=Path(__file__).resolve().parents[2];O=R/'Art/AudioWorkstation/Baked/PanelMaterialPairs'
spec=importlib.util.spec_from_file_location('gem',R/'Art/AudioWorkstation/GemPanels/make_gem_panels.py');g=importlib.util.module_from_spec(spec);spec.loader.exec_module(g)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
s=bpy.context.scene;g.setup_studio(s)
# Preserve the original gem's complete optics and studio. Orthographic front
# projection is required to match the native Classic Minimal screen polygons.
s.camera.location=(0,0,4);s.camera.rotation_euler=(0,0,0)
s.cycles.samples=96;s.render.image_settings.color_mode='RGBA';s.render.resolution_percentage=100
manifest=json.loads((O/'manifest.json').read_text());previous=[e['offset'] for e in manifest['entries'] if e['geometry'] in ('classic-native','classic-native-button')];manifest['entries']=[e for e in manifest['entries'] if e['geometry'] not in ('classic-native','classic-native-button')];bank=bytearray((O/'images.rgba8').read_bytes())
if previous:bank=bank[:min(previous)*4]
for geometry,aspect in [('classic-native',.25),('classic-native',1.),('classic-native',4.),('classic-native-button',1.)]:
 # 12 logical-pixel offset, exactly as cardinalClassicDepth for panels.
 w,h=(256.,256./aspect) if aspect<=1 else (256.*aspect,256.)
 if geometry=='classic-native-button':w=h=128.
 d=15. if geometry=='classic-native-button' else 12.;unit=1/max(w,h);W,H,D=w*unit,h*unit,d*unit
 # Front, top and left project to the native polygons. The back closes
 # the volume: internal paths and adjoining faces are solved together.
 front=[(-W/2,-H/2,.12),(W/2,-H/2,.12),(W/2,H/2,.12),(-W/2,H/2,.12)]
 back=[(x-D,y+D,z-D) for x,y,z in front]
 mesh=bpy.data.meshes.new('Native Classic Minimal closed solid');mesh.from_pydata(front+back,[],[(0,1,2,3),(7,6,5,4),(0,4,5,1),(1,5,6,2),(2,6,7,3),(3,7,4,0)]);mesh.update()
 edges=Counter(tuple(sorted((face.vertices[i],face.vertices[(i+1)%len(face.vertices)]))) for face in mesh.polygons for i in range(len(face.vertices)))
 assert all(count==2 for count in edges.values()), 'Glass must be one watertight solid'
 obj=bpy.data.objects.new('Classic Minimal whole ruby solid',mesh);s.collection.objects.link(obj);mesh.materials.append(g.ruby_material('Original gem dielectric and absorption',min(W,H)*.5))
 # Frame the full projected extent, including native top/left extrusion.
 s.camera.location.x=-D/2;s.camera.location.y=D/2;s.camera.data.ortho_scale=max(W+D,H+D)
 s.render.resolution_x=512 if aspect>=1 else round(512*(W+D)/(H+D));s.render.resolution_y=512 if aspect<=1 else round(512*(H+D)/(W+D))
 path=O/f'{geometry}-solid-gem-{aspect}.png';s.render.filepath=str(path);bpy.ops.render.render(write_still=True)
 bpy.ops.wm.save_as_mainfile(filepath=str(O/f'{geometry}-Solid-{aspect}.blend'))
 im=bpy.data.images.load(str(path));im.colorspace_settings.name='Non-Color';iw,ih=im.size;p=array.array('f',[0.])*(iw*ih*4);im.pixels.foreach_get(p);offset=len(bank)//4
 for y in reversed(range(ih)):bank.extend(round(max(0,min(1,v))*255) for v in p[y*iw*4:(y+1)*iw*4])
 manifest['entries'].append(dict(geometry=geometry,material='gem',aspect=aspect,offset=offset,width=iw,height=ih,file=path.name,front_width=w,front_height=h,extrusion=d,optics='whole closed dielectric; original gem studio'))
 bpy.data.objects.remove(obj,do_unlink=True)
(O/'images.rgba8').write_bytes(bank);(O/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
