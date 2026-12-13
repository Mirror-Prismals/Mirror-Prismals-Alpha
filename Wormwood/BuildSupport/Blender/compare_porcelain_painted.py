"""Matched geometry, pigment and studio comparison of the two real BSDFs."""
import bpy,importlib.util
from pathlib import Path
R=Path(__file__).resolve().parents[2]
O=R/'output/porcelain-painted-comparison';O.mkdir(parents=True,exist_ok=True)
spec=importlib.util.spec_from_file_location('gem',R/'Art/AudioWorkstation/GemPanels/make_gem_panels.py')
g=importlib.util.module_from_spec(spec);spec.loader.exec_module(g)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
s=bpy.context.scene;g.setup_studio(s);bpy.data.objects.remove(bpy.data.objects['StudioFloor'],do_unlink=True)
s.camera.location=(0,0,4);s.camera.rotation_euler=(0,0,0);s.camera.data.ortho_scale=2.5
s.render.resolution_x=1600;s.render.resolution_y=650;s.render.resolution_percentage=100
s.cycles.samples=96
for x,label,roughness,coat in [(-.62,'GEM / CLASSIC PAINTED',.6,0),(.62,'PORCELAIN / CLASSIC PAINTED',.6,0)]:
 verts,faces,_=g.cut_polyhedron(1.,.55)
 mesh=bpy.data.meshes.new(label);mesh.from_pydata(verts,[],faces);mesh.update()
 obj=bpy.data.objects.new(label,mesh);s.collection.objects.link(obj);obj.location.x=x
 m=bpy.data.materials.new(label);m.use_nodes=True;b=m.node_tree.nodes['Principled BSDF']
 b.inputs['Base Color'].default_value=(.035,.08,.32,1)
 b.inputs['Roughness'].default_value=roughness;b.inputs['Metallic'].default_value=0
 b.inputs['Transmission Weight'].default_value=0;b.inputs['Coat Weight'].default_value=coat
 if x<0: mesh.materials.append(m)
 else:
  bpy.data.objects.remove(obj,do_unlink=True)
  for name,dimensions,z,bevel in [('Housing',(1.,.55,.10),0.,.044),('Raised center',(.879,.429,.065),.065,.02475)]:
   bpy.ops.mesh.primitive_cube_add(size=1,location=(x,0,z));part=bpy.context.object;part.name=name;part.dimensions=dimensions
   bpy.ops.object.transform_apply(location=False,rotation=False,scale=True)
   mod=part.modifiers.new('Rounded porcelain edge','BEVEL');mod.width=bevel;mod.segments=8
   part.modifiers.new('Weighted normals','WEIGHTED_NORMAL');part.data.materials.append(m)
 bpy.ops.object.text_add(location=(x,-.39,.03));t=bpy.context.object;t.data.body=label;t.data.align_x='CENTER';t.data.size=.043
 white=bpy.data.materials.new(label+' lettering');white.use_nodes=True
 nodes=white.node_tree.nodes;nodes.clear();e=nodes.new('ShaderNodeEmission');e.inputs[0].default_value=(.8,.85,.9,1)
 out=nodes.new('ShaderNodeOutputMaterial');white.node_tree.links.new(e.outputs[0],out.inputs['Surface']);t.data.materials.append(white)
s.render.filepath=str(O/'Gem-vs-Porcelain-Classic-Painted.png');bpy.ops.render.render(write_still=True)
bpy.ops.wm.save_as_mainfile(filepath=str(O/'MatchedComparison.blend'))
