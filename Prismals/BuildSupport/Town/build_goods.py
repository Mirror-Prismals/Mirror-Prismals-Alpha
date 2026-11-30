"""Offline editable Blender starter pack. Run with Blender --background --python.
No animal products, leather, weapons or firearms. Metric z-up authoring; export y-up.
"""
import bpy, json, math, sys
sys.path.insert(0,str(__import__("pathlib").Path(__file__).resolve().parent))
from surface_textures import textured, colour
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
materials={}
def mat(name,color):
    if name not in materials:
        m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);materials[name]=textured(m)
    return materials[name]
forest=mat('Recycled forest canvas',(0.12,0.31,0.22));gold=mat('Ochre canvas',(0.72,0.37,0.1));dark=mat('Rubber and buckles',(0.055,0.065,0.07));silver=mat('Brushed camp metal',(0.5,0.57,0.56));cream=mat('Paper label',(0.85,0.79,0.61));wood=mat('Natural toy wood',(0.56,0.31,0.13));blue=mat('Blue woven cloth',(0.13,0.31,0.49));red=mat('Tomato red',(0.76,0.08,0.035));green=mat('Leaf green',(0.17,0.47,0.12))
meshes={}
def box(loc,size,m):
    bpy.ops.mesh.primitive_cube_add(size=1,location=loc);o=bpy.context.object;o.scale=size;o.data.materials.append(m);return o
def ball(loc,size,m):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=12,ring_count=6,radius=1,location=loc);o=bpy.context.object;o.scale=size;o.data.materials.append(m);return o
def cyl(loc,r,depth,m):
    bpy.ops.mesh.primitive_cylinder_add(vertices=12,radius=r,depth=depth,location=loc);o=bpy.context.object;o.data.materials.append(m);return o
def product(name,fn):
    before=set(bpy.data.objects);fn();objects=[o for o in bpy.data.objects if o not in before];bpy.context.view_layer.update();verts=[]
    for o in objects:
        o.name=name+'_'+o.name
        mesh=o.to_mesh();mesh.calc_loop_triangles();c=o.data.materials[0].diffuse_color[:3]
        for tri in mesh.loop_triangles:
            for j in tri.vertices:
                v=o.matrix_world @ mesh.vertices[j].co;verts.append([round(v.x,5),round(v.z,5),round(-v.y,5),*colour(o.data.materials[0],v),0])
        o.to_mesh_clear()
    meshes[name]=verts
    # Keep source collections separated, with a display layout in the .blend.
    col=bpy.data.collections.new(name);bpy.context.scene.collection.children.link(col)
    for o in objects:
        for c in list(o.users_collection):c.objects.unlink(o)
        col.objects.link(o);o.location.x+=len(meshes)*2

def pack():
    ball((0,0,0.36),(0.25,0.14,0.34),forest);box((0,-0.15,0.23),(0.33,0.11,0.23),gold)
    for x in [-0.16,0.16]:box((x,0.13,0.36),(0.045,0.05,0.5),dark);box((x,-0.2,0.29),(0.055,0.035,0.06),silver)
    cyl((0,0,0.72),0.08,0.045,dark)
def boots():
    for x in [-0.14,0.14]:
        box((x,-0.07,0.06),(0.22,0.38,0.1),dark);ball((x,-0.07,0.15),(0.105,0.18,0.1),gold);box((x,0.025,0.25),(0.19,0.18,0.26),gold)
        for z in [0.23,0.28,0.33]:box((x,-0.075,z),(0.15,0.02,0.014),cream)
def lantern():
    cyl((0,0,0.04),0.14,0.08,dark);cyl((0,0,0.21),0.11,0.27,cream);cyl((0,0,0.38),0.15,0.06,forest)
    for x in [-0.12,0.12]:box((x,0,0.23),(0.02,0.025,0.34),silver)
    bpy.ops.mesh.primitive_torus_add(major_segments=16,minor_segments=6,location=(0,0,0.48),major_radius=0.11,minor_radius=0.012,rotation=(math.pi/2,0,0));bpy.context.object.data.materials.append(silver)
def rope():
    for z in [0.025,0.06,0.095]:
        bpy.ops.mesh.primitive_torus_add(major_segments=20,minor_segments=6,location=(0,0,z),major_radius=0.2,minor_radius=0.025);bpy.context.object.data.materials.append(gold)
def jacket():
    box((0,0,0.4),(0.5,0.12,0.65),blue)
    for x in [-0.35,0.35]:o=box((x,0,0.45),(0.18,0.13,0.55),blue);o.rotation_euler.y=-math.copysign(0.3,x)
    box((0,-0.065,0.4),(0.018,0.01,0.63),cream);ball((0,0,0.79),(0.16,0.13,0.14),blue)
def bird():
    ball((0,0,0.18),(0.18,0.12,0.15),wood);ball((0.13,0,0.3),(0.09,0.08,0.09),wood);box((0.22,0,0.29),(0.1,0.045,0.03),gold)
    for y in [-0.09,0.09]:ball((0,y,0.02),(0.055,0.025,0.055),dark)
def oats():
    cyl((0,0,0.15),0.09,0.3,cream);cyl((0,0,0.305),0.095,0.015,forest);box((0,-0.091,0.16),(0.11,0.005,0.12),green)
def tofu():
    box((0,0,0.09),(0.24,0.16,0.18),cream);box((0,-0.082,0.09),(0.19,0.008,0.11),forest)
def tomato():
    ball((0,0,0.1),(0.11,0.1,0.095),red);box((0,0,0.205),(0.015,0.015,0.035),green)
def apple():
    ball((0,0,.11),(.11,.1,.11),red);cyl((0,0,.23),.012,.05,wood)
def aubergine():
    purple=mat('Aubergine purple skin',(.23,.055,.29));ball((0,0,.18),(.09,.09,.19),purple);cyl((0,0,.38),.025,.07,green)
def squash():
    ball((0,0,.12),(.15,.12,.12),gold);ball((0,0,.26),(.08,.08,.12),gold)
def greens():
    for x in [-.08,0,.08]:ball((x,0,.12),(.06,.12,.16),green)
def berries():
    box((0,0,.03),(.24,.2,.05),wood)
    for x in [-.07,0,.07]:
        for y in [-.05,.04]:ball((x,y,.09),(.035,.035,.035),blue)
def packet(name,m,size=(.18,.1,.28)):
    box((0,0,size[2]/2),size,m);box((0,-size[1]/2-.003,size[2]*.55),(size[0]*.8,.006,size[2]*.45),cream)
    for z in [.35,.5,.65]:box((0,-size[1]/2-.008,size[2]*z),(size[0]*.6,.004,.009),forest)
def milk():
    packet('Oat milk',blue,(.13,.13,.28));cyl((.035,0,.30),.025,.035,cream)
for n,fn in [('apple',apple),('aubergine',aubergine),('squash',squash),('leafy_greens',greens),('berries',berries),('rice_bag',lambda:packet('Rice',forest)),('pasta_box',lambda:packet('Pasta',gold)),('bean_tin',oats),('oat_milk',milk),('soap_bar',lambda:packet('Soap',blue,(.13,.07,.05))),('tea_box',lambda:packet('Tea',green)),('coffee_bag',lambda:packet('Coffee',wood))]:product(n,fn)
for n,fn in [('trail_pack',pack),('vegan_hiking_boots',boots),('camp_lantern',lantern),('rope_coil',rope),('rain_jacket',jacket),('wooden_bird_toy',bird),('oat_canister',oats),('tofu_packet',tofu),('tomato',tomato)]:product(n,fn)
out=ROOT/'Assets/Procedures/Assets/Town';out.mkdir(parents=True,exist_ok=True)
(out/'goods.json').write_text(json.dumps({'schema_version':1,'coordinate_system':'metres_x_right_y_up_z_front','meshes':meshes},separators=(',',':')))
art=ROOT/'Art/Town';art.mkdir(parents=True,exist_ok=True)
bpy.ops.wm.save_as_mainfile(filepath=str(art/'commissary_goods.blend'))
print('TOWN_GOODS',len(meshes),sum(len(v)//3 for v in meshes.values()))
