"""Original Blender woodland flora and decorative PA sedimentary stones.
Reuses the established mesh/material and runtime export conventions.
"""
from pathlib import Path
exec((Path(__file__).parent/'make_understory.py').read_text().split('assets=[];prototypes={}')[0])

def sorrel(seed):
 r=random.Random(seed);m=Mesh()
 for i in range(12):
  a=Vector((r.uniform(-.22,.22),r.uniform(-.22,.22),0));b=a+Vector((0,0,r.uniform(.07,.16)));m.tube(a,b,.0018,2)
  for k in range(3):
   az=k*math.tau/3+i;d=Vector((math.cos(az),math.sin(az),0));u=Vector((-d.y,d.x,0));tip=b+d*.055
   # Three folded heart-shaped leaflets, each with a terminal notch.
   points=[b,b+d*.025+u*.025,tip+u*.012,tip-d*.009,tip-u*.012,b+d*.025-u*.025]
   for j in range(1,len(points)-1):m.face([points[0],points[j],points[j+1]],0)
 return m

def sedge(seed):
 r=random.Random(seed);m=Mesh()
 for i in range(42):
  az=r.random()*math.tau;d=Vector((math.cos(az),math.sin(az),0));u=Vector((-d.y,d.x,0))*.003;h=r.uniform(.16,.38);base=d*r.uniform(0,.045)
  points=[base,base+d*h*.18+Vector((0,0,h*.55)),base+d*h*.6+Vector((0,0,h*.8)),base+d*h+Vector((0,0,h*.62))]
  for a,b in zip(points,points[1:]):m.face([a-u,a+u,b+u*.5,b-u*.5],i%2)
 return m

def witch(seed):
 r=random.Random(seed);m=Mesh()
 for i in range(6):
  az=i*math.tau/6;start=Vector((0,0,0));tip=Vector((math.cos(az)*.65,math.sin(az)*.65,r.uniform(1.1,1.8)));m.tube(start,tip,.018)
  for j in range(2,9):
   a=tip*(j/9);ang=az+(-1 if j%2 else 1)*1.2;b=a+Vector((math.cos(ang)*.25,math.sin(ang)*.25,.10));m.tube(a,b,.004);m.leaf(b,b+Vector((math.cos(ang)*.15,math.sin(ang)*.15,.02)),.065,7)
 return m

def stone(seed,kind):
 r=random.Random(seed);m=Mesh();color=[(.36,.31,.25),(.23,.25,.28),(.48,.46,.39)][kind];slot=len(mats);mats.append(mat(['sandstone','shale','streamstone'][kind],color,.93))
 # Layered irregular rings; bottom sunk below root for terrain contact.
 n=9;size=[.42,.32,.12][kind];height=[.35,.12,.15][kind];rings=[]
 for z,scale in [(-.035,.78),(height*.35,1),(height,.57)]:
  rings.append([Vector((math.cos(i*math.tau/n)*size*scale*r.uniform(.85,1.12),math.sin(i*math.tau/n)*size*scale*r.uniform(.8,1.1),z*r.uniform(.88,1.12))) for i in range(n)])
 for a,b in zip(rings,rings[1:]):
  for i in range(n):m.face([a[i],a[(i+1)%n],b[(i+1)%n],b[i]],slot)
 for i in range(n):m.face([Vector((0,0,height*1.05)),rings[-1][i],rings[-1][(i+1)%n]],slot)
 m.face(list(reversed(rings[0])),slot);return m

names=[('witch_hazel',witch),('wood_sorrel',sorrel),('pennsylvania_sedge',sedge),('sandstone',lambda s:stone(s,0)),('shale',lambda s:stone(s,1)),('streamstone',lambda s:stone(s,2))]
manifest=[];runtime=json.loads((ROOT/'runtime.json').read_text());runtime=[a for a in runtime if a['species'] not in [n for n,f in names]]
for name,fn in names:
 for variant in range(3):
  ob=fn(780+variant).obj(f'{name}_{variant+1:02}');bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob
  bpy.ops.export_scene.gltf(filepath=str(ROOT/(ob.name+'.glb')),use_selection=True,export_format='GLB')
  scene=bpy.data.scenes.new(ob.name);scene.collection.objects.link(ob);bpy.data.libraries.write(str(ROOT/(ob.name+'.blend')),{scene},compress=True);bpy.data.scenes.remove(scene)
  lods=[]
  for ratio in ([.8,.45,.22] if name=='witch_hazel' else [1,.6,.3]):
   mod=ob.modifiers.new('bounded runtime mesh','DECIMATE');mod.ratio=ratio;ev=ob.evaluated_get(bpy.context.evaluated_depsgraph_get());me=ev.to_mesh();me.calc_loop_triangles();vertices=[]
   for tri in me.loop_triangles:
    material=me.materials[me.polygons[tri.polygon_index].material_index];c=material.diffuse_color[:3]
    for vi in tri.vertices:
     v=me.vertices[vi].co;n=tri.normal;vertices.append([v.x,v.z,-v.y,n.x,n.z,-n.y,.5,.5,*c,1.,0. if name in ['sandstone','shale','streamstone'] else .08,.9,.9,0.])
   ev.to_mesh_clear();ob.modifiers.remove(mod);lods.append(dict(vertices=vertices,indices=list(range(len(vertices)))))
  runtime.append(dict(name=ob.name,species=name,lods=lods));manifest.append(dict(name=ob.name,triangles=[len(l['indices'])//3 for l in lods]));ob.hide_render=True
(ROOT/'runtime.json').write_text(json.dumps(runtime,separators=(',',':'))+'\n');(ROOT/'expansion_manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('EXPANSION_COMPLETE',manifest)
