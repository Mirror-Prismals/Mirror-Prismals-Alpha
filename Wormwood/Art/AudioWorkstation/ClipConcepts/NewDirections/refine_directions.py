import bpy
from pathlib import Path
OUT=Path(__file__).resolve().parent
bpy.ops.wm.open_mainfile(filepath=str(OUT/'NewClipDirections.blend'))
S=bpy.context.scene
# Raise the yarn out of the weave so the signal reads as embroidery, not print.
for o in bpy.data.collections['02 Woven Signal'].objects:
 if o.name.startswith('Woven signal thread'):
  o.location.z+=.065;o.data.bevel_depth=.013
m=bpy.data.materials['Aubergine carbon cloth'];m.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.014,.006,.014,1)
m=bpy.data.materials['Copper gold and olive signal yarn'];m.node_tree.nodes.get('Principled BSDF').inputs['Emission Strength'].default_value=.06
# Keep paper visibly dyed at the thin upper terraces.
for i in range(9):
 m=bpy.data.materials['Dyed paper contour %02d'%i]
 ramp=next(n for n in m.node_tree.nodes if n.type=='VALTORGB').color_ramp
 cols=[(.44+.012*i,.12+.015*i,.05+.01*i),(.66+.01*i,.35+.015*i,.1+.012*i),(.35+.02*i,.43+.014*i,.13+.014*i)]
 for e,c in zip(ramp.elements,cols):e.color=(*c,1)
# Preserve a convenient initial hero in the saved scene.
cs=[bpy.data.collections[n]for n in ['01 Liquid Ink','02 Woven Signal','03 Ember Cut','04 Paper Current']]
for c in cs:c.hide_render=c!=cs[0]
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'NewClipDirections.blend'))
for index in [1,3]:
 c=cs[index]
 for other in cs:other.hide_render=other!=c
 S.render.filepath=str(OUT/('%02d-%s.png'%(index+1,c.name[3:].lower().replace(' ','-'))))
 bpy.ops.render.render(write_still=True)
 print('REFINED',c.name,flush=True)
