"""Original central-PA trees. Blender authoring and branch/leaf export to Wormwood.
Run: Blender --background --python Art/Trees/make_trees.py
Coordinates in JSON are engine Y-up, metres normalized to tree height.
"""
import bpy, math, random, json
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parent
SPECIES=[('sugar_maple',27,.34,.39,(.18,.33,.07),(.34,.31,.27)),('black_cherry',25,.25,.50,(.12,.27,.08),(.22,.18,.16)),('yellow_birch',23,.32,.30,(.22,.35,.10),(.48,.39,.24))]
def outline(k):
    if k==0:
        # Rounded oak lobes, narrow sinuses and short petiole.
        left=[(0,0),(.12,-.08),(.22,-.31),(.30,-.33),(.34,-.18),(.44,-.46),(.54,-.44),(.56,-.24),(.67,-.43),(.75,-.37),(.76,-.19),(.88,-.25),(1,0)]
    elif k==1:
        left=[(0,0),(.13,-.06),(.23,-.42),(.37,-.29),(.43,-.50),(.56,-.31),(.67,-.38),(1,0)]
    elif k==2:
        left=[(0,0)]+[(u,v) for i in range(1,12) for u,v in [(i/12-.025,-.08),(i/12,-.46*(1-i/14))]]+[(1,0)]
    else:
        left=[(0,0)]+[(u,v) for i in range(1,10) for u,v in [(i/10-.035,-.06),(i/10,-.45*(1-i/12))]]+[(1,0)]
    return left+[(u,-v) for u,v in reversed(left[1:-1])]
def branches(k,spread,rise):
    rng=random.Random(820+k); result=[]
    def add(parent,a,b,r,order):
        result.append(dict(id=len(result),parent=parent,start=a,end=b,radius=r,order=order))
    for i in range(4):add(None if i==0 else i-1,[0,i/4,0],[.012*((i+1)/4)**2,(i+1)/4,.008*((i+1)/4)**2],.019*(1-i/4*.83),0)
    # Parent-before-child IDs remain stable within each authored species graph.
    for tier in range(7 if k>=2 else 3):
        for arm in range(4 if k>=2 else 3):
            angle=tier*1.19+arm*math.tau/(4 if k>=2 else 3)+rng.uniform(-.32,.32)
            y=(.43+tier*.073 if k==2 else .20+tier*.115 if k==3 else .36+(tier*3+arm)*.052)+rng.uniform(-.025,.025)
            radius=spread*((.84-max(0,tier-3)*.14) if k==2 else (1-y)**.75 if k==3 else math.sqrt(max(.1,1-((y-.57)/.44)**2)))*rng.uniform(.85,1.12)
            a=[0,y,0]; b=[math.cos(angle)*radius,y+radius*rise,math.sin(angle)*radius]
            parent=len(result); add(min(3,int(y*4)),a,b,.007*(1-tier*(.12 if k>=2 else .18)),1)
            for twig in range(2):
                t=.48+twig*.32; p=[a[j]+(b[j]-a[j])*t for j in range(3)]
                az=angle+(-.65 if twig==0 else .65)
                q=[p[0]+math.cos(az)*radius*.45,p[1]+radius*(.10 if k>=2 else .32),p[2]+math.sin(az)*radius*.45]
                add(parent,p,q,.0025,2)
    return result
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
assets=[]
def material(name,color,bark=False):
    m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
    nt=m.node_tree;bs=nt.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*color,1);bs.inputs['Roughness'].default_value=.86
    if bark:
        tex=nt.nodes.new('ShaderNodeTexNoise');tex.inputs['Scale'].default_value=7;tex.inputs['Detail'].default_value=5
        bump=nt.nodes.new('ShaderNodeBump');bump.inputs['Strength'].default_value=.55;bump.inputs['Distance'].default_value=.09;nt.links.new(tex.outputs['Fac'],bump.inputs['Height']);nt.links.new(bump.outputs['Normal'],bs.inputs['Normal'])
    else: bs.inputs['Subsurface Weight'].default_value=.06
    return m
for k,(name,height,spread,rise,green,brown) in enumerate(SPECIES):
    shape=1 if k==0 else 0; graph=branches(shape,spread,rise); leaf=outline(shape);
    if k>0: leaf=[(0,0),(.2,-.30),(.48,-.50),(.78,-.32),(1,0),(.78,.32),(.48,.50),(.2,.30)];
    assets.append(dict(name=name,branches=graph,outline=leaf))
    coll=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(coll)
    bark=material(name+'_bark',brown,True);foliage=material(name+'_foliage',green)
    verts=[];faces=[];slots=[]
    offset=(k-1)*24
    def engine(p):return Vector((p[0]*height+offset,-p[2]*height,p[1]*height))
    def face(points,slot):
        start=len(verts);verts.extend(points);faces.append(tuple(range(start,start+len(points))));slots.append(slot)
    rng=random.Random(140+k)
    for b in graph:
        a=engine(b['start']);c=engine(b['end']);axis=(c-a).normalized();e=axis.cross(Vector((0,1,0))).normalized();n=axis.cross(e).normalized()
        for i in range(10):
            def ring(p,r,j):return p+(e*math.cos(j*math.tau/10)+n*math.sin(j*math.tau/10))*r*height
            face([ring(a,b['radius'],i),ring(a,b['radius'],i+1),ring(c,b['radius']*.36,i+1),ring(c,b['radius']*.36,i)],0)
        if b['order']!=2:continue
        # Individually modeled leaves/needles on twig-bearing crown volumes.
        for j in range(4800 if k<2 else 950):
            t=rng.random();center=a.lerp(c,t)+Vector((rng.gauss(0,height*.045),rng.gauss(0,height*.045),rng.gauss(0,height*.035)))
            az=rng.random()*math.tau;e=Vector((math.cos(az),math.sin(az),rng.uniform(-.5,.5))).normalized();n=Vector((-math.sin(az),math.cos(az),rng.uniform(-.7,.7))).normalized()
            length=(.22 if k<2 else (.65 if k==2 else .40))*rng.uniform(.8,1.2);width=(.17 if k<2 else (.42 if k==2 else .30))
            points=[center+e*((u-.5)*length)+n*(v*width)+Vector((0,0,.02*(u-.5)**2)) for u,v in leaf]
            face(points,1)
    mesh=bpy.data.meshes.new(name);mesh.from_pydata(verts,[],faces);mesh.materials.append(bark);mesh.materials.append(foliage);mesh.update()
    obj=bpy.data.objects.new(name,mesh);coll.objects.link(obj)
    for poly,slot in zip(mesh.polygons,slots):poly.material_index=slot;poly.use_smooth=slot==0
    obj['scientific_name']=['Acer saccharum','Prunus serotina','Betula alleghaniensis'][k]
    obj['runtime_export']='species.json: branch graph and leaf outline; runtime supplies wind, LOD and season'
    bpy.ops.object.select_all(action='DESELECT');obj.select_set(True);bpy.context.view_layer.objects.active=obj
    # Standalone export uses a ground-root pivot rather than lineup coordinates.
    for v in mesh.vertices:v.co.x-=offset
    standalone=bpy.data.scenes.new(name)
    standalone.collection.objects.link(obj)
    bpy.data.libraries.write(str(ROOT/(name+'.blend')),{standalone},compress=True)
    bpy.data.scenes.remove(standalone)
    bpy.ops.export_scene.gltf(filepath=str(ROOT/(name+'.glb')),use_selection=True,export_format='GLB')
    for v in mesh.vertices:v.co.x+=offset
previous=json.loads((ROOT/'species.json').read_text()); names={a['name'] for a in assets}; (ROOT/'species.json').write_text(json.dumps([a for a in previous if a['name'] not in names]+assets,separators=(',',':'))+'\n')
# Lineup: soft daylight with ground and an orthographic full-tree view.
ground=material('ground',(.19,.21,.16));bpy.ops.mesh.primitive_plane_add(size=220);bpy.context.object.data.materials.append(ground)
bpy.ops.object.light_add(type='AREA',location=(0,-25,48));bpy.context.object.data.energy=5500;bpy.context.object.data.shape='DISK';bpy.context.object.data.size=35
bpy.ops.object.light_add(type='SUN',location=(0,-20,40));bpy.context.object.rotation_euler=(.4,-.5,-.4);bpy.context.object.data.energy=2.2
bpy.ops.object.camera_add(location=(55,-125,43));cam=bpy.context.object;cam.rotation_euler=(Vector((0,0,13))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=110
scene=bpy.context.scene;scene.camera=cam;scene.render.engine='CYCLES';scene.cycles.samples=12;scene.render.resolution_x=1400;scene.render.resolution_y=900;scene.render.resolution_percentage=100;scene.world.color=(.35,.35,.35)
scene.render.filepath=str(ROOT/'Pennsylvania_Hardwoods.png');bpy.ops.wm.save_as_mainfile(filepath=str(ROOT/'Pennsylvania_Hardwoods.blend'),compress=True);bpy.ops.render.render(write_still=True)
# Convert isolated library scenes into ordinary .blend project files.
for name, *_ in SPECIES:
    path=ROOT/(name+'.blend')
    bpy.ops.wm.open_mainfile(filepath=str(path))
    bpy.ops.wm.save_as_mainfile(filepath=str(path),compress=True)
for name in [s[0] for s in SPECIES]+['Pennsylvania_Hardwoods']:
    backup=ROOT/(name+'.blend1')
    if backup.exists(): backup.unlink()
