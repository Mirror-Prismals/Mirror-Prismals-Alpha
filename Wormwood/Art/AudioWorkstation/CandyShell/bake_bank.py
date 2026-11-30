"""Executed by make_candy_shell.py -- --bank. Offline component artwork only."""
import numpy as np
import hashlib
BASE=ROOT.parent/'Baked'
OUT=ROOT/'Baked';OUT.mkdir(exist_ok=True)
manifest=json.loads((BASE/'manifest.json').read_text())
original=np.fromfile(BASE/'images.rgba32f',dtype='<f4').reshape(-1,4)
scene.render.image_settings.file_format='PNG';scene.render.film_transparent=False
scene.cycles.samples=64
camera.location=(0,0,4);camera.rotation_euler=(0,0,0)
# Labels and controls are independently placed by the live compositor.
for o in list(scene.objects):
 if o.type not in ('LIGHT','CAMERA') and o.name!='Studio plinth':bpy.data.objects.remove(o,do_unlink=True)
cache={};chunks=[];offset=0
for entry in manifest['entries']:
 name=entry['name'];edge=entry['edge'];w=entry['max'][0]-entry['min'][0];h=entry['max'][1]-entry['min'][1]
 # Keep functional specialized artwork (meters, clips, indicators) intact.
 replace=name.startswith(('Panel','GemButton_')) or name in ('MuteIvory','WideWhiteGem','ChannelBlue','ChannelCyan','ChannelOrange','CompLaneIvory','GemFader_Ivory:slider')
 start=entry['offset'];raw=original[start:start+edge*edge*2].copy().reshape(edge,edge*2,4)
 if replace:
  ratio=round(w/h,3);green=name.startswith(('Panel1','Panel2','GemButton_Stop','GemButton_Rewind','StockEQ'))
  key=(ratio,green,edge,name.startswith('Panel'))
  if key not in cache:
   for o in list(scene.objects):
    if o.type not in ('LIGHT','CAMERA') and o.name!='Studio plinth':bpy.data.objects.remove(o,do_unlink=True)
   ww=.8*min(ratio,1);hh=.8*min(1/ratio,1)
   shell('Bake panel' if name.startswith('Panel') else 'Bake control',0,0,ww,hh,lime if green else lemon)
   camera.data.type='ORTHO';camera.data.ortho_scale=max(ww,hh)*1.03
   scene.render.resolution_x=max(16,round(edge*min(ratio,1)));scene.render.resolution_y=max(16,round(edge*min(1/ratio,1)))
   scene.render.filepath=str(OUT/(name.replace(':','_')+'.png'))
   if not Path(scene.render.filepath).exists():bpy.ops.render.render(write_still=True)
   # Read display-encoded PNG data; flag bypasses runtime AgX (already applied).
   img=bpy.data.images.load(scene.render.filepath,check_existing=False)
   img.scale(edge,edge)
   pix=np.empty(edge*edge*4,dtype=np.float32);img.pixels.foreach_get(pix)
   pix=pix.reshape(edge,edge,4)[::-1].copy()
   # Blender image API returns linear RGB for sRGB images. Encode for compositor.
   rgb=pix[:,:,:3];pix[:,:,:3]=np.where(rgb<=.0031308,rgb*12.92,1.055*np.power(np.maximum(rgb,0),1/2.4)-.055)
   cache[key]=pix;bpy.data.images.remove(img)
  raw[:,:edge]=cache[key]
  # Preserve the runtime's proven depth/material IDs; new rectangle fills old
  # coverage to avoid old faceted silhouettes clipping the new molded shell.
  
  if name.startswith('Panel'):raw[:,edge:,3]=1
  entry['display_encoded']=True
 entry['offset']=offset;entry['bytes']=raw.nbytes;offset+=raw.size//4;chunks.append(raw.reshape(-1,4))
 print('CANDY_BAKE '+name,flush=True)
with (OUT/'images.rgba32f').open('wb') as output:
 for chunk in chunks:output.write(chunk.astype('<f4',copy=False).tobytes())
manifest['artwork']='CandyShell';manifest['source_sha256']=hashlib.sha256((ROOT/'make_candy_shell.py').read_bytes()).hexdigest()
(OUT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('CANDY_BANK_READY',flush=True)
