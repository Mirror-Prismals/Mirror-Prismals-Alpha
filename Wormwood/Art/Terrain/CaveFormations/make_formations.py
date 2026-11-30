"""Blender offline authoring: editable convex meshes shared by rendering/contact."""
import bpy, bmesh, json, math, random
from mathutils import Vector
from pathlib import Path
OUT = Path(__file__).resolve().parent
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
colors = {'rock':(.2836261,.20529686,.12704249), 'ruby':(.66,.018,.075),
          'silver':(.68,.73,.78), 'blue_crystal':(.08,.48,.95), 'magenta_crystal':(.72,.06,.67)}
# Adapt only the author-selected Cardinal artwork, without importing its engine.
atlas_path=OUT.parents[3]/'Salamander137/Procedures/assets/atlas_v15_original.png'
atlas=bpy.data.images.load(str(atlas_path));atlas.colorspace_settings.name='Non-Color'
pixels=list(atlas.pixels); width=atlas.size[0]; height=atlas.size[1]
for name,tile in [('ruby',68),('silver',69),('blue_crystal',463),('magenta_crystal',466)]:
    rgb=[0.,0.,0.];weight=0.
    for y in range(24):
        for x in range(24):
            i=((height-1-(tile//8*24+y))*width+tile%8*24+x)*4
            alpha=pixels[i+3]
            for c in range(3):rgb[c]+=pixels[i+c]*alpha
            weight+=alpha
    colors[name]=tuple(v/max(weight,1) for v in rgb)
(OUT/'palette.json').write_text(json.dumps({'reference':str(atlas_path.name),'tiles':{'ruby':68,'silver':69,'blue_crystal':463,'magenta_crystal':466},'colors':colors},indent=2)+'\n')
bpy.data.images.remove(atlas)
materials={}
for name,color in colors.items():
    m=bpy.data.materials.new(name); m.diffuse_color=(*color,1); m.use_nodes=True
    p=m.node_tree.nodes.get('Principled BSDF'); p.inputs['Base Color'].default_value=(*color,1)
    p.inputs['Roughness'].default_value=.8 if name=='rock' else .24
    p.inputs['Metallic'].default_value=.85 if name=='silver' else 0
    materials[name]=m
# Rock uses the same baked BrownRock textures and 2m mapping as the cave walls.
rock=materials['rock']; nodes=rock.node_tree.nodes; links=rock.node_tree.links
tex=nodes.new('ShaderNodeTexImage'); tex.image=bpy.data.images.load(str(OUT.parent/'Rock/BrownRock_BaseColor.png')); tex.image.pack(); tex.projection='BOX'; tex.projection_blend=.15
coords=nodes.new('ShaderNodeTexCoord'); mapping=nodes.new('ShaderNodeVectorMath'); mapping.operation='SCALE'; mapping.inputs[3].default_value=.5
links.new(coords.outputs['Object'],mapping.inputs[0]); links.new(mapping.outputs[0],tex.inputs['Vector']); links.new(tex.outputs['Color'],nodes.get('Principled BSDF').inputs['Base Color'])
assets={}
for index,name in enumerate(['stalagmite_a','stalagmite_b','stalactite','ruby','silver','blue_crystal','magenta_crystal']):
    rng=random.Random(410+index); rock_shape=name.startswith('stala'); sides=9 if rock_shape else 6
    # Convex hull keeps an exact, bounded collision representation. +Y grows into air.
    profile=[(0,1),(.22,.92),(.62,.53),(1,.025)] if rock_shape else [(0,.72),(.72,1),(1,.04)]
    vertices=[]
    for y,r in profile:
        for i in range(sides):
            a=2*math.pi*i/sides; variation=1+rng.uniform(-.055,.055)
            vertices.append((r*math.cos(a)*variation,y,r*math.sin(a)*variation))
    bm=bmesh.new()
    for v in vertices: bm.verts.new(v)
    bmesh.ops.convex_hull(bm,input=list(bm.verts),use_existing_faces=False)
    bmesh.ops.triangulate(bm,faces=list(bm.faces)); bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces))
    mesh=bpy.data.meshes.new(name); bm.to_mesh(mesh); bm.free(); mesh.update()
    obj=bpy.data.objects.new(name,mesh); bpy.context.collection.objects.link(obj)
    material='rock' if rock_shape else name; obj.data.materials.append(materials[material])
    mesh.calc_loop_triangles()
    points=[list(v.co) for v in mesh.vertices]
    planes=[]
    for face in mesh.polygons:
        n=face.normal; d=n.dot(mesh.vertices[face.vertices[0]].co)
        plane=[*n,d]
        if not any(max(abs(a-b) for a,b in zip(plane,p))<1e-5 for p in planes): planes.append(plane)
    assets[name]={'vertices':points,'triangles':[list(t.vertices) for t in mesh.loop_triangles], 'planes':planes,'material':material,'color':colors[material]}
    bpy.ops.object.select_all(action='DESELECT'); obj.select_set(True); bpy.context.view_layer.objects.active=obj
    bpy.ops.export_scene.gltf(filepath=str(OUT/(name+'.glb')),use_selection=True,export_format='GLB',export_yup=False)
    obj.location=(index*2.8,0,0)
(OUT/'meshes.json').write_text(json.dumps({'schema_version':1,'assets':assets},separators=(',',':'))+'\n')
# Arrange specimens upright for a readable studio preview (Blender Z up).
for obj in [o for o in bpy.context.scene.objects if o.type=='MESH']:
    obj.rotation_euler.x=math.pi/2
    obj.scale=(.65,2.5,.65) if obj.name.startswith('stala') else (.45,1.7,.45)
    if obj.name=='stalactite':obj.scale.y=-2.5;obj.location.z=2.7
bpy.ops.object.camera_add(location=(9,-15,10)); camera=bpy.context.object
camera.rotation_euler=(Vector((8,0,.5))-camera.location).to_track_quat('-Z','Y').to_euler(); camera.data.type='ORTHO'; camera.data.ortho_scale=21; bpy.context.scene.camera=camera
for location,power,size in [((5,-6,10),1800,9),((14,4,7),1400,7)]:
    bpy.ops.object.light_add(type='AREA',location=location); light=bpy.context.object; light.data.energy=power; light.data.shape='DISK';light.data.size=size;light.rotation_euler=(Vector((8,0,0))-light.location).to_track_quat('-Z','Y').to_euler()
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=24;scene.render.resolution_x=1400;scene.render.resolution_y=500;scene.render.resolution_percentage=100;scene.world.color=(.13,.13,.13)
scene.render.filepath=str(OUT/'Preview.png')
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'CaveFormations.blend'));bpy.ops.render.render(write_still=True)
