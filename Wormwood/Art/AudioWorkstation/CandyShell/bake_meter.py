"""Offline casing-only update. Invoked by the CandyShell Blender generator."""
import numpy as np
import hashlib
out=ROOT/'Baked'
manifest=json.loads((out/'manifest.json').read_text())
e=next(e for e in manifest['entries'] if e['name']=='GemMeter_Ivory')
edge=e['edge'];ratio=(e['max'][0]-e['min'][0])/(e['max'][1]-e['min'][1])
for o in list(scene.objects):
 if o.type not in ('LIGHT','CAMERA') and o.name!='Studio plinth':bpy.data.objects.remove(o,do_unlink=True)
w=.8*ratio;h=.8
obj=shell('CandyShell meter housing',0,0,w,h,lime)
# Open the actual meter well through the domed cover. Internal display is
# retained pixel-for-pixel from the original bank using material ID 131.
cut=box('Meter aperture tool',(0,0,.1),(w*(.013/.030),h*(.158/.180),.5),lime,.002)
bpy.context.view_layer.objects.active=obj
bpy.ops.object.modifier_apply(modifier='Molded wall 3 mm')
mod=obj.modifiers.new('Open meter window','BOOLEAN');mod.operation='DIFFERENCE';mod.object=cut
bpy.ops.object.modifier_apply(modifier=mod.name);bpy.data.objects.remove(cut,do_unlink=True)
camera.location=(0,0,4);camera.rotation_euler=(0,0,0);camera.data.ortho_scale=.8*1.03
scene.render.resolution_x=max(16,round(edge*ratio));scene.render.resolution_y=edge
scene.cycles.samples=96;scene.render.filepath=str(out/'GemMeter_CandyShell.png');bpy.ops.render.render(write_still=True)
img=bpy.data.images.load(scene.render.filepath,check_existing=False);img.scale(edge,edge)
pix=np.empty(edge*edge*4,dtype=np.float32);img.pixels.foreach_get(pix);pix=pix.reshape(edge,edge,4)[::-1].copy()
rgb=pix[:,:,:3];pix[:,:,:3]=np.where(rgb<=.0031308,rgb*12.92,1.055*np.power(np.maximum(rgb,0),1/2.4)-.055)
base=json.loads((ROOT.parent/'Baked/manifest.json').read_text());be=next(v for v in base['entries'] if v['name']==e['name'])
with (ROOT.parent/'Baked/images.rgba32f').open('rb') as f:
 f.seek(be['offset']*16);original=np.frombuffer(f.read(be['bytes']),dtype='<f4').copy().reshape(edge,edge*2,4)
mask=np.rint(original[:,edge:,1]).astype(int)==131
# Copy original interior and ALL original coverage/depth/material metadata.
original[:,:edge][~mask]=pix[~mask]
with (out/'images.rgba32f').open('r+b') as f:
 f.seek(e['offset']*16);f.write(original.astype('<f4').tobytes())
e['display_encoded']=True;e['preserved_linear_materials']=[131]
e['casing_source_sha256']=hashlib.sha256(Path(__file__).read_bytes()).hexdigest() if '__file__' in globals() else ''
(out/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('CANDY_METER_CASING_READY; interior pixels preserved:',int(mask.sum()),flush=True)
