"""Offline geometry/material combinations. Run with Blender --background --python.
No runtime lighting; original meshes and source material files remain untouched.
"""
import bpy, importlib.util, json, math, array
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'Art/AudioWorkstation/Baked/PanelMaterialPairs'
spec=importlib.util.spec_from_file_location('gem_source',ROOT/'Art/AudioWorkstation/GemPanels/make_gem_panels.py')
gem=importlib.util.module_from_spec(spec);spec.loader.exec_module(gem)
OUT.mkdir(parents=True,exist_ok=True)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48
scene.render.film_transparent=True;scene.render.resolution_x=512;scene.render.resolution_y=512;scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG';scene.render.image_settings.color_mode='RGBA'
world=bpy.data.worlds.new('Material studio');world.use_nodes=True;world.node_tree.nodes['Background'].inputs[0].default_value=(.07,.08,.10,1);world.node_tree.nodes['Background'].inputs[1].default_value=.35;scene.world=world
for name,location,power,size in [('Key',(-1.2,1.5,3.5),220,1.1),('Fill',(2,-1,2.5),160,1.7),('Rim',(-2,-2,1.5),90,1.0)]:
 data=bpy.data.lights.new(name,'AREA');data.energy=power;data.shape='DISK';data.size=size
 obj=bpy.data.objects.new(name,data);scene.collection.objects.link(obj);obj.location=location;obj.rotation_euler=(-obj.location).to_track_quat('-Z','Y').to_euler()
cam=bpy.data.objects.new('Camera',bpy.data.cameras.new('Camera'));scene.collection.objects.link(cam);cam.location=(0,0,4);cam.rotation_euler=(0,0,0);cam.data.type='ORTHO';scene.camera=cam
# Reuse the authored waveform material, including its coating and thin film.
with bpy.data.libraries.load(str(ROOT/'Art/AudioWorkstation/ClipConcepts/NewDirections/NewClipDirections.blend'),link=False) as (available, loaded):
 loaded.materials=['Ferrofluid black chrome']
ink_source=loaded.materials[0]
entries=[];pixels=bytearray()
for geometry,finish in [('classic','gem'),('gem','ink'),('gem','matte-plum'),('gem','metal'),('porcelain','porcelain'),('porcelain','porcelain-colored'),('porcelain','ink'),('porcelain','ink-black')]:
 material='ink' if finish=='ink-black' else finish
 for aspect in [.25,1.,4.]:
  width,height=(aspect,1.) if aspect<=1 else (1.,1/aspect)
  # Grazing softboxes expose Classic Minimal's two projected side faces.
  for light_name,location in ([('Key',(0,3,1.5)),('Fill',(-3,0,1.5))] if geometry=='classic' else [('Key',(-1.2,1.5,3.5)),('Fill',(2,-1,2.5))]):
   studio=bpy.data.objects[light_name];studio.location=location;studio.rotation_euler=(-studio.location).to_track_quat('-Z','Y').to_euler()
  if geometry=='gem':
   verts,faces,_=gem.cut_polyhedron(width,height);mesh=bpy.data.meshes.new('Authored gem cut');mesh.from_pydata(verts,[],faces);mesh.update();obj=bpy.data.objects.new('Panel',mesh);scene.collection.objects.link(obj)
  elif geometry=='classic':
   # Classic Minimal's front plus projected top and left quads
   # (Render/CardinalTheme.wgsl cardinalClassicFragment), not a box bevel.
   d=min(width,height)*.065
   front=[(-width/2+d,-height/2,.04),(width/2,-height/2,.04),(width/2,height/2-d,.04),(-width/2+d,height/2-d,.04)]
   back=[(x-d,y+d,-.025) for x,y,z in front]
   mesh=bpy.data.meshes.new('Classic Minimal projected housing')
   mesh.from_pydata(front+back,[],[(0,1,2,3),(7,6,5,4),(0,4,5,1),(1,5,6,2),(2,6,7,3),(3,7,4,0)]);mesh.update()
   obj=bpy.data.objects.new('Classic Minimal front, top and left',mesh);scene.collection.objects.link(obj)
  else:
   bpy.ops.mesh.primitive_cube_add(size=1);obj=bpy.context.object;obj.name='Panel';obj.dimensions=(width,height,.07 if geometry=='classic' else .10);bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
   bevel=obj.modifiers.new('Housing edge','BEVEL');bevel.width=.004 if geometry=='classic' else min(width,height)*.08;bevel.segments=1 if geometry=='classic' else 8
   obj.modifiers.new('Weighted surface normals','WEIGHTED_NORMAL')
  if material=='gem':mat=gem.ruby_material('Ruby on rectangular housing',min(width,height)*.5)
  else:
   mat=bpy.data.materials.new(material);mat.use_nodes=True;bsdf=mat.node_tree.nodes.get('Principled BSDF')
   bsdf.inputs['Base Color'].default_value={'ink':(.025,.028,.020,1),'matte-plum':(.038,.012,.03,1),'metal':(.55,.58,.60,1),'porcelain':(.82,.78,.72,1),'porcelain-colored':(.82,.78,.72,1)}[material]
   bsdf.inputs['Roughness'].default_value={'ink':.14,'matte-plum':.14,'metal':.27,'porcelain':.19,'porcelain-colored':.19}[material]
   bsdf.inputs['Metallic'].default_value=1 if material=='metal' else 0
   bsdf.inputs['Coat Weight'].default_value=.45 if material in ('ink','matte-plum','porcelain','porcelain-colored') else 0
   if material=='metal':
    
    if 'Anisotropic' in bsdf.inputs: bsdf.inputs['Anisotropic'].default_value=.65
    noise=mat.node_tree.nodes.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=180
    mapping=mat.node_tree.nodes.new('ShaderNodeVectorMath');mapping.operation='MULTIPLY';mapping.inputs[1].default_value=(1,60,1)
    tex=mat.node_tree.nodes.new('ShaderNodeTexCoord');mat.node_tree.links.new(tex.outputs['Generated'],mapping.inputs[0]);mat.node_tree.links.new(mapping.outputs[0],noise.inputs['Vector'])
    bump=mat.node_tree.nodes.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.12;bump.inputs['Distance'].default_value=.001;mat.node_tree.links.new(noise.outputs['Fac'],bump.inputs['Height']);mat.node_tree.links.new(bump.outputs['Normal'],bsdf.inputs['Normal'])
  if material=='ink':
   mat=ink_source.copy();mat.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.025,.028,.020,1)
  if material=='ink' and 'Thin Film Thickness' in mat.node_tree.nodes.get('Principled BSDF').inputs:mat.node_tree.nodes.get('Principled BSDF').inputs['Thin Film Thickness'].default_value=0
  obj.data.materials.clear();obj.data.materials.append(mat)
  insert=None
  if geometry=='porcelain':
   # Separate raised glazed center, above the rounded outer casing.
   bpy.ops.mesh.primitive_cube_add(size=1,location=(0,0,.065));insert=bpy.context.object;insert.name='Raised porcelain center'
   inset=min(width,height)*.11;insert.dimensions=(width-2*inset,height-2*inset,.065)
   bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
   bevel=insert.modifiers.new('Glazed insert edge','BEVEL');bevel.width=min(width,height)*.045;bevel.segments=8
   insert.modifiers.new('Insert normals','WEIGHTED_NORMAL')
   glaze=mat.copy();glaze.name='Colored center' if material=='porcelain-colored' else 'White center'
   glaze.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.16,.34,.44,1) if material=='porcelain-colored' else (.92,.90,.85,1)
   insert.data.materials.append(mat if finish=='ink-black' else glaze)
  # Bake each silhouette in the same normalized rectangle used by the compositor.
  cam.data.ortho_scale=max(width,height)*1.02
  scene.render.resolution_x=512 if aspect>=1 else round(512*aspect)
  scene.render.resolution_y=512 if aspect<=1 else round(512/aspect)
  reflection=None
  if material=='ink':
   light=bpy.data.lights.new('Narrow gloss reflection','AREA');light.shape='RECTANGLE';light.size=.6;light.size_y=.07;light.energy=2 if material=='ink' else 10
   reflection=bpy.data.objects.new('Narrow gloss reflection',light);scene.collection.objects.link(reflection);reflection.location=(.15,0,3.5)
  path=OUT/f'{geometry}-{finish}-{aspect}.png';scene.render.filepath=str(path)
  if not path.exists(): bpy.ops.render.render(write_still=True)
  if reflection:bpy.data.objects.remove(reflection,do_unlink=True)
  entries.append(dict(geometry=geometry,material=finish,aspect=aspect,file=path.name))
  bpy.data.objects.remove(obj,do_unlink=True)
  if insert:bpy.data.objects.remove(insert,do_unlink=True)
(OUT/'manifest.json').write_text(json.dumps({'schema':1,'entries':entries},indent=2)+'\n')
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'PanelMaterialPairs.blend'))

# Store display-encoded top-down RGBA8 alongside the editable Blender scene.
p=OUT
d=json.loads((p/'manifest.json').read_text());raw=bytearray()
for e in d['entries']:
 im=bpy.data.images.load(str(p/e['file']),check_existing=False);im.colorspace_settings.name='Non-Color';w,h=im.size;pixels=array.array('f',[0.])*(w*h*4);im.pixels.foreach_get(pixels)
 e.update(offset=len(raw)//4,width=w,height=h)
 for y in reversed(range(h)):raw.extend(max(0,min(255,round(v*255))) for v in pixels[y*w*4:(y+1)*w*4])
 bpy.data.images.remove(im)
(p/'images.rgba8').write_bytes(raw);(p/'manifest.json').write_text(json.dumps(d,indent=2)+'\n')
print('Packed',len(raw),'bytes')

# Native Classic Minimal keeps its exact runtime polygons; optics are baked from the complete solid.
import runpy
runpy.run_path(str(ROOT/"BuildSupport/Blender/bake_classic_glass_response.py"),run_name="__main__")
