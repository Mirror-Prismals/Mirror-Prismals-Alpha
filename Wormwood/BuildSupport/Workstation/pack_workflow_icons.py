"""Pack offline Blender atlases. Run with Blender -b --python this_file.py."""
from pathlib import Path
import bpy, json, numpy as np
root=Path(__file__).resolve().parents[2];out=root/'Art/AudioWorkstation/Baked/WorkflowIcons'
# Preserve the independently baked piano toolbar when refreshing right-panel art.
previous=json.loads((out/'manifest.json').read_text()) if (out/'manifest.json').exists() else {'entries':[]}
previous_pixels=(out/'images.rgba8').read_bytes() if (out/'images.rgba8').exists() else b''
pixels=bytearray();entries=[];atlases={}
for e in json.loads((out/'export.json').read_text()):
 if e['atlas'] not in atlases:
  im=bpy.data.images.load(str(out/e['atlas']));w,h=im.size;arr=np.empty(w*h*4,dtype=np.float32);im.pixels.foreach_get(arr);atlases[e['atlas']]=arr.reshape(h,w,4)
 arr=atlases[e['atlas']];h,w=arr.shape[:2];a,b,c,d=e['bounds']
 crop=arr[max(0,int((1-d)*h)-4):min(h,int((1-b)*h)+5),max(0,int(a*w)-4):min(w,int(c*w)+5)].copy();ch,cw=crop.shape[:2]
 im=bpy.data.images.new(e['name'],width=cw,height=ch,alpha=True,float_buffer=True);im.pixels.foreach_set(crop.ravel());ratio=232/max(cw,ch);nw,nh=max(1,round(cw*ratio)),max(1,round(ch*ratio));im.scale(nw,nh)
 small=np.empty(nw*nh*4,dtype=np.float32);im.pixels.foreach_get(small);canvas=np.zeros((256,256,4),dtype=np.float32);x=(256-nw)//2;y=(256-nh)//2;canvas[y:y+nh,x:x+nw]=small.reshape(nh,nw,4)
 # Byte-backed PNG images expose display-encoded pixels; preserve their color.
 rgba=np.uint8(np.clip(canvas[::-1],0,1)*255+.5)
 entries.append(dict(name=e['name'],offset=len(pixels)//4,width=256,height=256));pixels.extend(rgba.tobytes())
for e in previous['entries']:
 if e['name'].startswith('piano_'):
  entry=dict(e);entry['offset']=len(pixels)//4
  pixels.extend(previous_pixels[e['offset']*4:(e['offset']+e['width']*e['height'])*4]);entries.append(entry)
(out/'images.rgba8').write_bytes(pixels);(out/'manifest.json').write_text(json.dumps(dict(schema=1,source='Offline Blender Cycles; approved workflow concepts',entries=entries),indent=2)+'\n')
