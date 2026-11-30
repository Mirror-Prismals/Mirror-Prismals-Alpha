"""Bake Liquid Ink's carrier and fixed reflection response for material trials.

No runtime files are changed. The response is a photographed normal hemisphere;
any future display implementation only needs to sample these immutable pixels.
"""
import array, base64, bpy, hashlib, json, math, shutil, sys
from pathlib import Path
from mathutils import Vector
OUT=Path(__file__).resolve().parent
SOURCE=OUT.parent/'NewClipDirections.blend'
bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
s=bpy.context.scene
for o in list(s.objects):
    o.hide_render=True
    if o.type in {'CAMERA','LIGHT'}:bpy.data.objects.remove(o,do_unlink=True)
s.render.engine='CYCLES';s.cycles.samples=64;s.cycles.use_denoising=True
s.render.film_transparent=True;s.render.image_settings.file_format='PNG';s.render.image_settings.color_mode='RGBA'
s.render.resolution_percentage=100;s.view_settings.view_transform='AgX'
s.world=bpy.data.worlds.new('Fixed Liquid Ink studio');s.world.use_nodes=True
s.world.node_tree.nodes.get('Background').inputs['Color'].default_value=(.32,.35,.40,1)
s.world.node_tree.nodes.get('Background').inputs['Strength'].default_value=.35
for name,loc,power,size in [('Softbox',(-4,-3,8),1600,7),('Long reflection',(2,6,5),2000,6),('Front fill',(0,-2,6),500,5)]:
    d=bpy.data.lights.new(name,'AREA');d.energy=power;d.shape='RECTANGLE';d.size=size;d.size_y=size*.35
    o=bpy.data.objects.new(name,d);s.collection.objects.link(o);o.location=loc
    o.rotation_euler=(Vector((0,0,.1))-o.location).to_track_quat('-Z','Y').to_euler()
bpy.ops.object.camera_add(location=(0,0,20));camera=bpy.context.object
camera.data.type='ORTHO';s.camera=camera
entries=[];pixels=bytearray()
def render(name,width,height,scale):
    camera.data.ortho_scale=scale;s.render.resolution_x=width;s.render.resolution_y=height
    path=OUT/(name+'.png');s.render.filepath=str(path);bpy.ops.render.render(write_still=True)
    im=bpy.data.images.load(str(path),check_existing=False);im.colorspace_settings.name='Non-Color'
    data=array.array('f',[0])*(width*height*4);im.pixels.foreach_get(data)
    entries.append({'name':name,'width':width,'height':height,'offset':len(pixels)//4})
    for y in reversed(range(height)):
        pixels.extend(round(255*max(0,min(1,v)))for v in data[y*width*4:(y+1)*width*4])
    bpy.data.images.remove(im)
    print('BAKED',name,flush=True)

carrier=[]
for original in bpy.data.collections['01 Liquid Ink'].objects:
    if original.name.startswith(('Porcelain capsule','Glazed basin','Spectral datum')):
        o=original.copy();o.data=original.data.copy();o.hide_render=False
        s.collection.objects.link(o);o.scale.y*=.72;o.location.y*=.72;carrier.append(o)
render('liquid-ink-carrier',1536,288,10.7)
for o in carrier:o.hide_render=True

# Orthographic projection of a hemisphere makes image XY equal normal XY.
v=[(0,0,1)];faces=[];rings=64;sides=192
for j in range(1,rings+1):
    theta=math.pi*.5*j/rings
    for i in range(sides):
        a=math.tau*i/sides;v.append((math.sin(theta)*math.cos(a),math.sin(theta)*math.sin(a),math.cos(theta)))
for i in range(sides):faces.append((0,1+i,1+(i+1)%sides))
for j in range(rings-1):
    for i in range(sides):
        a=1+j*sides+i;b=1+j*sides+(i+1)%sides
        faces.append((a,a+sides,b+sides,b))
mesh=bpy.data.meshes.new('Reflection normal hemisphere');mesh.from_pydata(v,[],faces);mesh.update()
o=bpy.data.objects.new('Fixed studio response',mesh);s.collection.objects.link(o)
material=bpy.data.materials['Ferrofluid black chrome'].copy();material.name='Neutral dark ink response'
material.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.025,.028,.020,1)
mesh.materials.append(material)
for p in mesh.polygons:p.use_smooth=True
render('liquid-ink-response',256,256,2.02)
(OUT/'liquid-ink.rgba8').write_bytes(pixels)
(OUT/'manifest.json').write_text(json.dumps({'schema':1,'source_sha256':hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
    'color':'straight display RGBA8, top row first; fixed offline Blender AgX',
    'carrier_interior':[.065,.16,.935,.86],'entries':entries},indent=2)+'\n')
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'LiquidInkBake.blend'))
if '--publish' in sys.argv:
    root=OUT.parents[4];target=root/'Art/AudioWorkstation/Baked/LiquidInk';target.mkdir(exist_ok=True)
    for name in ['manifest.json','liquid-ink.rgba8','liquid-ink-carrier.png','liquid-ink-response.png']:
        shutil.copy2(OUT/name,target/name)
    (target/'carrier.base64').write_text(base64.b64encode((target/'liquid-ink-carrier.png').read_bytes()).decode())
    shutil.copy2(target/'liquid-ink-carrier.png',target.parent/'Drag/LiquidInkClip.png')
    bpy.ops.script.python_file_run(filepath=str(OUT/'bake_interior_color.py'))
