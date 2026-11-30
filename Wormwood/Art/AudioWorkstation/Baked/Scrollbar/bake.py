"""Offline only: render the approved standalone scrollbar parts. Never called by the app."""
import bpy
from pathlib import Path
out=Path(__file__).resolve().parent
bpy.context.scene.frame_set(2)
for name in ['Scrollbar housing','Scrollbar thumb']:bpy.data.objects[name].animation_data_clear()
bpy.data.objects['Presentation backdrop only'].hide_render=False
bpy.data.objects['Presentation backdrop only'].visible_camera=False
s=bpy.context.scene;s.render.film_transparent=True;s.render.resolution_x=1024;s.render.resolution_y=192;s.cycles.samples=64
s.camera.location=(0,0,7.5);s.camera.rotation_euler=(0,0,0)
# Preserve the approved reflected environment, viewed straight on.
for name,width in [('Scrollbar housing',8.15),('Scrollbar thumb',2.8)]:
 for n in ['Scrollbar housing','Scrollbar thumb']:bpy.data.objects[n].hide_render=n!=name
 o=bpy.data.objects[name];o.location.x=0
 s.camera.data.ortho_scale=width
 s.render.filepath=str(out/('housing.png' if name.endswith('housing') else 'thumb.png'));bpy.ops.render.render(write_still=True)
 image=bpy.data.images.load(s.render.filepath,check_existing=False)
 pixels=list(image.pixels);w,h=image.size
 occupied=[(i%w,i//w) for i in range(w*h) if pixels[i*4+3]>.015]
 x0=max(0,min(x for x,y in occupied)-3);x1=min(w,max(x for x,y in occupied)+4)
 y0=max(0,min(y for x,y in occupied)-3);y1=min(h,max(y for x,y in occupied)+4)
 cropped=bpy.data.images.new('Cropped glass',width=x1-x0,height=y1-y0,alpha=True)
 cropped.pixels=[v for y in range(y0,y1) for v in pixels[(y*w+x0)*4:(y*w+x1)*4]]
 cropped.scale(1024,64);cropped.filepath_raw=s.render.filepath;cropped.file_format='PNG';cropped.save()

# Persist display-color RGBA pixels in top-down order for the unlit compositor.
import struct,zlib
def decode(path):
 data=path.read_bytes();i=8;packed=b""
 while i<len(data):
  n=struct.unpack(">I",data[i:i+4])[0];kind=data[i+4:i+8];part=data[i+8:i+8+n];i+=12+n
  if kind==b"IHDR":w,h,depth,color,_,_,interlace=struct.unpack(">IIBBBBB",part);assert(depth,color,interlace)==(8,6,0)
  if kind==b"IDAT":packed+=part
 raw=zlib.decompress(packed);stride=w*4;prev=bytearray(stride);result=bytearray();idx=0
 for y in range(h):
  f=raw[idx];idx+=1;row=bytearray(raw[idx:idx+stride]);idx+=stride
  for x in range(stride):
   a=row[x-4] if x>=4 else 0;b=prev[x];c=prev[x-4] if x>=4 else 0
   if f==1:v=a
   elif f==2:v=b
   elif f==3:v=(a+b)//2
   elif f==4:
    p=a+b-c;pa,pb,pc=abs(p-a),abs(p-b),abs(p-c);v=a if pa<=pb and pa<=pc else b if pb<=pc else c
   else:v=0
   row[x]=(row[x]+v)&255
  result.extend(row);prev=row
 return result
(out/'images.rgba8').write_bytes(decode(out/'housing.png')+decode(out/'thumb.png'))
