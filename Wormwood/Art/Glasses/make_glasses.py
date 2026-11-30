"""New metric Mirror eyewear. Blender --background --factory-startup --python this.py."""
import bpy, json, math, sys
from pathlib import Path
from mathutils import Vector
ART=Path(__file__).resolve().parent
ROOT=ART.parents[1]
sys.path.insert(0,str(ART.parent/'Phone'))
from make_phone import material, rounded, disc, engine, mesh
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
metal=material('Graphite anodized alloy',(.22,.25,.28),.28,.8)
black=material('Soft graphite polymer',(.065,.075,.085),.48)
foam=material('Woven charcoal cushion',(.105,.115,.125),.94)
glass=material('Smoked optical glass',(.10,.20,.24),.09,.35,.8)
brass=material('Warm metal trim',(.66,.53,.32),.29,.8)
rubber=material('Silicone nose pads',(.24,.25,.26),.83)
glass.node_tree.nodes.get('Principled BSDF').inputs['Transmission Weight'].default_value=.48
for mat,scale,strength in [(foam,650,.38),(rubber,900,.12)]:
    nodes=mat.node_tree.nodes;links=mat.node_tree.links
    noise=nodes.new('ShaderNodeTexNoise');noise.inputs['Scale'].default_value=scale
    bump=nodes.new('ShaderNodeBump');bump.inputs['Strength'].default_value=strength;bump.inputs['Distance'].default_value=.00035
    links.new(noise.outputs['Fac'],bump.inputs['Height']);links.new(bump.outputs['Normal'],nodes.get('Principled BSDF').inputs['Normal'])
packets={}
for kind in ['VR','AR']:
    col=bpy.data.collections.new(kind+' glasses');bpy.context.scene.collection.children.link(col)
    def r(name,c,w,h,rad,d,mat,axis='z'):
        return rounded(col,name,c,w,h,rad,d,mat,edge=min(.0008,d*.2),segments=5,axis=axis)
    if kind=='VR':
        r('Rounded visor enclosure',(0,0,0),.182,.082,.026,.051,metal)
        r('Continuous smoked front',(0,.001,.027),.171,.071,.023,.004,glass)
        r('Upper warm trim',(0,.038,.023),.135,.002,.001,.002,brass)
        # Four independent cushions leave an actual open eye chamber.
        for x in [-.073,.073]:r('Side facial cushion',(x,0,-.036),.022,.062,.010,.023,foam)
        for y in [-.032,.032]:r('Brow cheek cushion',(0,y,-.036),.132,.016,.007,.023,foam)
        for x in [-.033,.033]:
            disc(col,'Rear ocular bezel',(x,0,-.027),.026,.005,black,24)
            disc(col,'Rear ocular glass',(x,0,-.031),.022,.003,glass,24)
        for x in [-.069,.069]:
            disc(col,'Passthrough camera housing',(x,.009,.030),.008,.006,black,20)
            disc(col,'Passthrough optical aperture',(x,.009,.034),.005,.002,glass,20)
        for x in [-.088,.088]:
            r('Strap adjuster',(x,.006,-.082),.015,.034,.004,.017,metal)
        points=[];faces=[]
        for i in range(33):
            a=math.pi*i/32
            for radial,y in [(-.002,-.010),(.002,-.010),(.002,.022),(-.002,.022)]:
                points.append(((.088+radial)*math.cos(a),y,-.035-(.12+radial)*math.sin(a)))
        for i in range(32):
            for k in range(4):faces.append((4*i+k,4*i+(k+1)%4,4*(i+1)+(k+1)%4,4*(i+1)+k))
        faces.extend([(3,2,1,0),(128,129,130,131)])
        mesh(col,'Curved woven head band',points,faces,foam)
        points=[];faces=[]
        for i in range(25):
            t=i/24;y=.044+.039*math.sin(math.pi*t)-.025*t;z=-.014-.141*t
            for x,dy in [(-.013,-.002),(.013,-.002),(.013,.002),(-.013,.002)]:points.append((x,y+dy,z))
        for i in range(24):
            for k in range(4):faces.append((4*i+k,4*i+(k+1)%4,4*(i+1)+(k+1)%4,4*(i+1)+k))
        faces.extend([(3,2,1,0),(96,97,98,99)])
        mesh(col,'Curved crown strap',points,faces,foam)
        r('Crown control',(.051,.044,0),.024,.006,.002,.014,brass)
    else:
        # Lens rims are actual hollow rings, with a recessed optical plate.
        for x in [-.036,.036]:
            for y in [-.022,.022]:r('Lens rim horizontal',(x,y,0),.061,.005,.0025,.008,metal)
            for dx in [-.030,.030]:r('Lens rim vertical',(x+dx,0,0),.005,.044,.0025,.008,metal)
            r('Recessed coated lens',(x,0,0),.056,.038,.005,.002,glass)
            r('Silicone nose pad',(x*.26,-.013,-.009),.007,.015,.003,.007,rubber)
        r('Bridge',(0,.010,0),.016,.005,.002,.008,brass)
        for x in [-.069,.069]:
            r('Temple hinge',(x,.012,-.007),.008,.012,.003,.017,brass)
            r('Electronic temple',(x,.012,-.068),.012,.016,.004,.122,metal)
            r('Soft ear tip',(x,.005,-.137),.011,.024,.005,.035,rubber)
            disc(col,'Forward camera',(x,.012,.004),.004,.003,black,16)
            disc(col,'Camera glass',(x,.012,.006),.0025,.001,glass,16)
        r('Temple touch control',(.076,.012,-.056),.002,.008,.001,.034,black)
    bpy.context.view_layer.update();bpy.ops.object.select_all(action='DESELECT')
    verts=[];components=[];deps=bpy.context.evaluated_depsgraph_get()
    for o in col.objects:
        o.select_set(True);ev=o.evaluated_get(deps);me=ev.to_mesh();me.calc_loop_triangles();first=len(verts)//3
        for t in me.loop_triangles:
            rgb=me.materials[t.material_index]['source_rgb']
            for idx in t.vertices:verts.append([round(v,8) for v in (*engine(ev.matrix_world@me.vertices[idx].co),*rgb)])
        components.append({'name':o.name,'first_triangle':first,'triangles':len(verts)//3-first});ev.to_mesh_clear()
    bpy.ops.export_scene.gltf(filepath=str(ART/(kind+'Glasses.glb')),export_format='GLB',use_selection=True,export_extras=True)
    packets[kind.lower()]={'vertices':verts,'components':components,'triangles':len(verts)//3,
        'bounds_min':[min(v[i] for v in verts) for i in range(3)],'bounds_max':[max(v[i] for v in verts) for i in range(3)]}
    # Product review placement only, after metric export.
    for o in col.objects:o.location.x+=-.13 if kind=='VR' else .13
out=ROOT/'Procedures/Assets/Glasses';out.mkdir(parents=True,exist_ok=True)
(out/'glasses_mesh.json').write_text(json.dumps({'schema_version':1,'coordinate_system':'metres_x_right_y_up_z_front','models':packets},separators=(',',':'))+'\n')
# Studio review, shared graphite, warm alloy, glass, rubber and textile materials.
bpy.ops.object.camera_add(location=(.39,-.62,.34));camera=bpy.context.object
camera.rotation_euler=(Vector((0,.02,0))-camera.location).to_track_quat('-Z','Y').to_euler()
camera.data.type='ORTHO';camera.data.ortho_scale=.53;bpy.context.scene.camera=camera
for pos,power,size in [((-.25,-.35,.5),45,.4),((.35,.1,.3),35,.3),((0,.35,.4),50,.3)]:
    bpy.ops.object.light_add(type='AREA',location=pos);light=bpy.context.object;light.data.energy=power;light.data.shape='DISK';light.data.size=size
    light.rotation_euler=(-light.location).to_track_quat('-Z','Y').to_euler()
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=48
scene.world.color=(.17,.17,.17);scene.render.resolution_x=1400;scene.render.resolution_y=950;scene.render.resolution_percentage=100
bpy.ops.wm.save_as_mainfile(filepath=str(ART/'Glasses.blend'))
scene.render.filepath=str(ART/'Glasses_preview.png');bpy.ops.render.render(write_still=True)
print({k:v['triangles'] for k,v in packets.items()})
