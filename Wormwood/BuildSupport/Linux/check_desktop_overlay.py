#!/usr/bin/env python3
"""Exercise the real bounded WebGPU DAW window on an X11 Linux desktop.
Only the child process created here receives input. No project edits are made.
"""
import argparse,ctypes as C,os,subprocess,time
from pathlib import Path

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--engine',type=Path,required=True)
parser.add_argument('--root',type=Path,required=True)
parser.add_argument('--output',type=Path,required=True)
a=parser.parse_args();a.output.mkdir(parents=True,exist_ok=True)
x=C.CDLL('libX11.so.6');xt=C.CDLL('libXtst.so.6')
P=C.c_void_p;W=C.c_ulong
x.XOpenDisplay.argtypes=[C.c_char_p];x.XOpenDisplay.restype=P
d=x.XOpenDisplay(None)
if not d:raise SystemExit('An existing X11 desktop is required')
x.XDefaultRootWindow.argtypes=[P];x.XDefaultRootWindow.restype=W
x.XInternAtom.argtypes=[P,C.c_char_p,C.c_int];x.XInternAtom.restype=W
x.XQueryTree.argtypes=[P,W,C.POINTER(W),C.POINTER(W),C.POINTER(C.POINTER(W)),C.POINTER(C.c_uint)]
x.XGetWindowProperty.argtypes=[P,W,W,C.c_long,C.c_long,C.c_int,W,C.POINTER(W),C.POINTER(C.c_int),C.POINTER(W),C.POINTER(W),C.POINTER(C.POINTER(C.c_ubyte))]
x.XFree.argtypes=[P];x.XGetGeometry.argtypes=[P,W,C.POINTER(W),C.POINTER(C.c_int),C.POINTER(C.c_int),C.POINTER(C.c_uint),C.POINTER(C.c_uint),C.POINTER(C.c_uint),C.POINTER(C.c_uint)]
x.XRaiseWindow.argtypes=[P,W];x.XSetInputFocus.argtypes=[P,W,C.c_int,W];x.XFlush.argtypes=[P]
class Attributes(C.Structure):
 _fields_=[('x',C.c_int),('y',C.c_int),('width',C.c_int),('height',C.c_int),('border_width',C.c_int),('depth',C.c_int),('visual',P),('root',W),('class_',C.c_int),('bit_gravity',C.c_int),('win_gravity',C.c_int),('backing_store',C.c_int),('backing_planes',W),('backing_pixel',W),('save_under',C.c_int),('colormap',W),('map_installed',C.c_int),('map_state',C.c_int),('all_event_masks',C.c_long),('your_event_mask',C.c_long),('do_not_propagate_mask',C.c_long),('override_redirect',C.c_int),('screen',P)]
x.XGetWindowAttributes.argtypes=[P,W,C.POINTER(Attributes)]
error_handler_type=C.CFUNCTYPE(C.c_int,P,P)
@error_handler_type
def on_x_error(display,event):return 0
x.XSetErrorHandler.argtypes=[error_handler_type];x.XSetErrorHandler(on_x_error)
x.XStringToKeysym.argtypes=[C.c_char_p];x.XStringToKeysym.restype=W;x.XKeysymToKeycode.argtypes=[P,W];x.XKeysymToKeycode.restype=C.c_ubyte
xt.XTestFakeKeyEvent.argtypes=[P,C.c_uint,C.c_int,W];xt.XTestFakeRelativeMotionEvent.argtypes=[P,C.c_int,C.c_int,W]
x.XWarpPointer.argtypes=[P,W,W,C.c_int,C.c_int,C.c_uint,C.c_uint,C.c_int,C.c_int]
class ClientData(C.Union):
 _fields_=[('l',C.c_long*5)]
class ClientMessage(C.Structure):
 _fields_=[('type',C.c_int),('serial',W),('send_event',C.c_int),('display',P),('window',W),('message_type',W),('format',C.c_int),('data',ClientData)]
class Event(C.Union):
 _fields_=[('client',ClientMessage),('pad',C.c_long*24)]
x.XSendEvent.argtypes=[P,W,C.c_int,C.c_long,C.POINTER(Event)]
class Image(C.Structure):
 _fields_=[('width',C.c_int),('height',C.c_int),('xoffset',C.c_int),('format',C.c_int),('data',P),('byte_order',C.c_int),('bitmap_unit',C.c_int),('bitmap_bit_order',C.c_int),('bitmap_pad',C.c_int),('depth',C.c_int),('bytes_per_line',C.c_int),('bits_per_pixel',C.c_int),('red_mask',W),('green_mask',W),('blue_mask',W)]
x.XGetImage.argtypes=[P,W,C.c_int,C.c_int,C.c_uint,C.c_uint,W,C.c_int];x.XGetImage.restype=C.POINTER(Image);x.XDestroyImage.argtypes=[C.POINTER(Image)]
pid_atom=x.XInternAtom(d,b'_NET_WM_PID',0)
def children(w):
 root=W();parent=W();values=C.POINTER(W)();count=C.c_uint()
 if not x.XQueryTree(d,w,C.byref(root),C.byref(parent),C.byref(values),C.byref(count)):return []
 result=[values[i] for i in range(count.value)]
 if values:x.XFree(values)
 return result

def pid(w):
 typ=W();fmt=C.c_int();count=W();after=W();data=C.POINTER(C.c_ubyte)()
 x.XGetWindowProperty(d,w,pid_atom,0,1,0,0,C.byref(typ),C.byref(fmt),C.byref(count),C.byref(after),C.byref(data))
 value=C.cast(data,C.POINTER(W))[0] if data and count.value and fmt.value==32 else None
 if data:x.XFree(data)
 return value

def find(parent,wanted,depth=0):
 if depth>5:return None
 for w in children(parent):
  if pid(w)==wanted:return w
  found=find(w,wanted,depth+1)
  if found:return found

def capture(w,name):
 root=W();xx=C.c_int();yy=C.c_int();width=C.c_uint();height=C.c_uint();border=C.c_uint();depth=C.c_uint()
 if not x.XGetGeometry(d,w,C.byref(root),C.byref(xx),C.byref(yy),C.byref(width),C.byref(height),C.byref(border),C.byref(depth)):raise RuntimeError('Window geometry unavailable')
 image=x.XGetImage(d,w,0,0,width.value,height.value,W(-1).value,2)
 if not image:raise RuntimeError('Window capture unavailable')
 info=image.contents
 if info.bits_per_pixel!=32 or info.byte_order!=0 or info.red_mask!=0xff0000:raise RuntimeError('Unsupported X11 capture pixel format')
 raw=C.string_at(info.data,info.bytes_per_line*info.height);rows=[]
 for y in range(info.height):
  row=raw[y*info.bytes_per_line:y*info.bytes_per_line+info.width*4];rgb=bytearray(info.width*3)
  rgb[0::3]=row[2::4];rgb[1::3]=row[1::4];rgb[2::3]=row[0::4];rows.append(rgb)
 pixels=b''.join(rows);(a.output/name).write_bytes(f'P6\n{info.width} {info.height}\n255\n'.encode()+pixels)
 size=(info.width,info.height);x.XDestroyImage(image);return size,pixels

def escape():
 code=x.XKeysymToKeycode(d,x.XStringToKeysym(b'Escape'))
 xt.XTestFakeKeyEvent(d,code,1,0);x.XFlush(d);time.sleep(.06);xt.XTestFakeKeyEvent(d,code,0,0);x.XFlush(d)

with (a.output/'session.log').open('w') as log:
 proc=subprocess.Popen([str(a.engine.resolve()),'--daw-only','WebGPU','--frames','900'],cwd=a.root,stdout=log,stderr=subprocess.STDOUT)
 try:
  deadline=time.monotonic()+30;window=None
  while time.monotonic()<deadline and proc.poll() is None:
   window=find(x.XDefaultRootWindow(d),proc.pid)
   attributes=Attributes()
   if window and x.XGetWindowAttributes(d,window,C.byref(attributes)) and attributes.map_state==2:break
   window=None
   time.sleep(.1)
  if not window:raise RuntimeError('Child DAW window did not appear')
  x.XRaiseWindow(d,window);x.XSetInputFocus(d,window,2,0);x.XFlush(d);time.sleep(3)
  size,before=capture(window,'before.ppm')
  escape();time.sleep(.7);_,menu=capture(window,'menu.ppm')
  w,h=size;at=(min(h-1,268)*w+max(0,int(w/2-220)))*3
  color=menu[at:at+3]
  if not (min(color)>150 and max(color)-min(color)<65 and color!=before[at:at+3]):raise RuntimeError(f'Shared menu was not painted: sample {list(color)}')
  escape();time.sleep(.5);_,resumed=capture(window,'resumed.ppm')
  if resumed[at:at+3]==color:raise RuntimeError('Menu did not dismiss')
  x.XWarpPointer(d,0,window,0,0,0,0,w//2,h//2);x.XFlush(d);time.sleep(.1)
  x.XWarpPointer(d,0,window,0,0,0,0,1,h//2);x.XFlush(d);time.sleep(.2)
  xt.XTestFakeRelativeMotionEvent(d,-60,0,0);x.XFlush(d);time.sleep(.4)
  capture(window,'edge-pointer.ppm')
  print('Real WebGPU menu open/resume passed; edge-pointer image captured for review.',flush=True)
  event=Event();event.client.type=33;event.client.display=d;event.client.window=window
  event.client.message_type=x.XInternAtom(d,b'WM_PROTOCOLS',0);event.client.format=32
  event.client.data.l[0]=x.XInternAtom(d,b'WM_DELETE_WINDOW',0)
  x.XSendEvent(d,window,0,0,C.byref(event));x.XFlush(d)
  proc.wait(timeout=15)
  if proc.returncode:raise RuntimeError(f'DAW exited with {proc.returncode}')
 finally:
  if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
