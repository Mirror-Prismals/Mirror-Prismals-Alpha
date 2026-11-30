"""Bind file-backed surface images to existing theatre/fixture meshes.
Preserves vertex positions, order, collision, and existing mapped walnut/stone/carpet.
"""
from pathlib import Path
import sys,json,copy,hashlib
import bpy
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2];ART=ROOT/'Art/Theatre';SURFACE=ROOT/'Art/Materials/ObjectSurfaces'
sys.path.insert(0,str(SURFACE));from materials import SLOTS,METRES,family,uv
OUT=ROOT/'output/object-texture-upgrade';OUT.mkdir(parents=True,exist_ok=True)
report=[]

def material_kind(mat,obj):
 name=mat.name.lower();ob=obj.name.lower()
 if 'tactile' in ob:return 'ivory'
 if mat.get('runtime_material')=='walnut_uv' or any(mat.get(k) for k in ['runtime_red_carpet','runtime_exterior_limestone','runtime_acoustic_foam']):return None
 if any(x in ob for x in ['luminaire diffuser','ceiling light','service light','route marker','signal meter','display glass','lens','legend','power led']):return None
 if any(x in ob for x in ['foundation','structural roof','entry landing','landing support']):return 'concrete'
 if any(x in ob for x in ['stage wing','limestone platform','pier stone','proscenium','header lower']):return 'plaster'
 bs=mat.node_tree.nodes.get('Principled BSDF') if mat.node_tree else None
 if bs and bs.inputs.get('Emission Strength') and bs.inputs['Emission Strength'].default_value>.1:return None
 if 'wine wool' in name:return 'upholstery'
 if name.startswith('cone'):return 'powdercoat'
 if 'blue connector' in name:return 'ceramic'
 if 'keycap' in name:return 'rubber'
 return mat.get('runtime_object_family') or family(mat.name,'powdercoat')

cache={}
def image_material(original,kind):
 key=(original.name,kind)
 if key in cache:return cache[key]
 if original.get('runtime_object_family')==kind:return original
 m=original.copy();m.name=original.name+' [image '+kind+']';m.use_nodes=True
 # Preserve provenance and old palette for non-textured exports/reference.
 if 'source_rgb' not in m:m['source_rgb']=list(original.diffuse_color[:3])
 m['runtime_object_family']=kind;m['runtime_object_tag']=300+SLOTS[kind]
 nt=m.node_tree;nt.nodes.clear();out=nt.nodes.new('ShaderNodeOutputMaterial');bs=nt.nodes.new('ShaderNodeBsdfPrincipled');nt.links.new(bs.outputs['BSDF'],out.inputs['Surface'])
 bs.inputs['Metallic'].default_value=.82 if kind in ['brass','aluminium'] else 0.
 bs.inputs['Roughness'].default_value=.35 if kind in ['brass','aluminium','ceramic'] else .78
 for suffix,socket in [('BaseColor','Base Color'),('Roughness','Roughness'),('Normal',None)]:
  path=SURFACE/f'{SLOTS[kind]:02d}_{kind}_{suffix}.png';im=bpy.data.images.load(str(path),check_existing=True);im.colorspace_settings.name='sRGB' if suffix=='BaseColor' else 'Non-Color';im.pack();node=nt.nodes.new('ShaderNodeTexImage');node.image=im
  if socket:nt.links.new(node.outputs['Color'],bs.inputs[socket])
  else:
   norm=nt.nodes.new('ShaderNodeNormalMap');nt.links.new(node.outputs['Color'],norm.inputs['Color']);nt.links.new(norm.outputs['Normal'],bs.inputs['Normal'])
 cache[key]=m;return m

def process_collection(col,rows,context):
 surfaces=[];offset=0;counts={};deps=bpy.context.evaluated_depsgraph_get()
 objects=sorted((o for o in col.objects if o.type=='MESH'),key=lambda o:o.name)
 for ob in objects:
  # Capture original slots before replacement; shared references keep mapping stable.
  kinds=[material_kind(m,ob) if m else None for m in ob.data.materials]
  for i,k in enumerate(kinds):
   if k:ob.data.materials[i]=image_material(ob.data.materials[i],k)
  uv_layer=ob.data.uv_layers.get('Runtime_image_UV') or ob.data.uv_layers.new(name='Runtime_image_UV');ob.data.uv_layers.active=uv_layer
  # These masters have applied topology. Evaluation order exactly matches their runtime packet.
  ev=ob.evaluated_get(deps);me=ev.to_mesh();me.calc_loop_triangles();n=len(me.loop_triangles)*3
  assert offset+n<=len(rows),(context,ob.name,offset,n,len(rows))
  local_surfaces=[];loop_uv={}
  for tri in me.loop_triangles:
   k=kinds[tri.material_index];points=[rows[offset+len(local_surfaces)+i][:3] for i in range(3)]
   normal=(Vector(points[1])-Vector(points[0])).cross(Vector(points[2])-Vector(points[0]))
   for i,loop in enumerate(tri.loops):
    pos=points[i]
    mapped=uv(pos,normal,k) if k else [0.,0.]
    local_surfaces.append([*mapped,300+SLOTS[k] if k else 0.])
    if k:loop_uv[loop]=mapped
  assert len(local_surfaces)==n
  # Loop indices agree with original meshes in these applied/triangulated masters.
  for loop,mapped in loop_uv.items():
   if loop<len(uv_layer.data):uv_layer.data[loop].uv=mapped
  if any(kinds):counts[ob.name]=sorted({k for k in kinds if k})
  surfaces+=local_surfaces;offset+=n;ev.to_mesh_clear()
 assert offset==len(rows),(context,offset,len(rows))
 report.append({'context':context,'objects':counts,'textured_vertices':sum(s[2]!=0 for s in surfaces),'total_vertices':len(surfaces),'positions_unchanged':True})
 return surfaces

packet_path=ROOT/'Procedures/Assets/Theatre/venue_mesh.json';before=json.loads(packet_path.read_text());packet=copy.deepcopy(before)
for filename,keys in [('TheatreInterior.blend',[('TheatreArchitecture','architecture')]),('TheatreHardware.blend',[('FlownArray','array_element'),('Subwoofer','sub'),('FohComputer','computer')])]:
 cache.clear();bpy.ops.wm.open_mainfile(filepath=str(ART/filename),load_ui=False,use_scripts=False)
 for collection,key in keys:
  rows=packet['meshes'][key]['vertices'];packet['meshes'][key]['object_surfaces']=process_collection(bpy.data.collections[collection],rows,key)
 bpy.ops.wm.save_as_mainfile(filepath=str(ART/filename))
assert all(before['meshes'][k]['vertices']==packet['meshes'][k]['vertices'] for k in packet['meshes'])
packet_path.write_text(json.dumps(packet,separators=(',',':'))+'\n')
# Source duplicates of room remain consistent without exporting unrelated packets.
for filename in ['TheatreExterior.blend','TheatreCarpet.blend']:
 cache.clear();bpy.ops.wm.open_mainfile(filepath=str(ART/filename),load_ui=False,use_scripts=False)
 if 'TheatreArchitecture' in bpy.data.collections:process_collection(bpy.data.collections['TheatreArchitecture'],packet['meshes']['architecture']['vertices'],filename)
 bpy.ops.wm.save_as_mainfile(filepath=str(ART/filename))
# Dynamic chair and basement already retain per-part vertex ranges; use those exact ranges.
for folder,filename in [('OfficeChair','office_chair.json'),('Basement','basement_visual.json')]:
 cache.clear();path=ROOT/'Procedures/Assets/Theatre'/filename;data=json.loads(path.read_text());rows=data['vertices'];surfaces=[[0.,0.,0.] for _ in rows]
 bpy.ops.wm.open_mainfile(filepath=str(ART/folder/(folder+'.blend')),load_ui=False,use_scripts=False)
 counts={}
 for part in data['parts']:
  ob=bpy.data.objects.get(part['name']);assert ob is not None,part['name']
  kinds=[material_kind(m,ob) if m else None for m in ob.data.materials]
  # Each part has one authored material in these two models.
  k=next((k for k in kinds if k),None)
  if k:
   for i,kind in enumerate(kinds):
    if kind:ob.data.materials[i]=image_material(ob.data.materials[i],kind)
   begin=part['start'];end=begin+part['count'];uv_layer=ob.data.uv_layers.get('Runtime_image_UV') or ob.data.uv_layers.new(name='Runtime_image_UV');ob.data.uv_layers.active=uv_layer
   me=ob.data;me.calc_loop_triangles();j=begin
   for tri in me.loop_triangles:
    points=[rows[j+i][:3] for i in range(3)];normal=(Vector(points[1])-Vector(points[0])).cross(Vector(points[2])-Vector(points[0]))
    for i,li in enumerate(tri.loops):
     mapped=uv(points[i],normal,k);surfaces[j+i]=[*mapped,300+SLOTS[k]]
     if li<len(uv_layer.data):uv_layer.data[li].uv=mapped
    j+=3
   assert j==end,(folder,ob.name,j,end)
   counts[ob.name]=k
 data['object_surfaces']=surfaces;data['surface_atlas']='Procedures/Assets/Materials/object_surfaces.rgba';path.write_text(json.dumps(data,separators=(',',':'))+'\n')
 bpy.ops.wm.save_as_mainfile(filepath=str(ART/folder/(folder+'.blend')))
 report.append({'context':folder,'objects':counts,'textured_vertices':sum(s[2]!=0 for s in surfaces),'total_vertices':len(rows),'positions_unchanged':True})
 manifest=ART/folder/'manifest.json'
 if manifest.exists():
  d=json.loads(manifest.read_text());d['runtime_sha256']=hashlib.sha256(path.read_bytes()).hexdigest();d['runtime']='Authored UVs sample object_surfaces.rgba in the native shader; no vertex-color substitute.';manifest.write_text(json.dumps(d,indent=2)+'\n')
(OUT/'theatre-bindings.json').write_text(json.dumps(report,indent=2)+'\n')
print('IMAGE_BOUND_OBJECTS',sum(len(r['objects']) for r in report))
