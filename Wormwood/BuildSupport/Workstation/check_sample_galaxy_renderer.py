#!/usr/bin/env python3
"""Headless check of the production Sample Galaxy renderer, no game/profile launch.

Builds a temporary Rust harness around Render/SampleGalaxy.rs and the current
native bindings, runs its actual HDR passes, and saves a readback PPM. Requires
an available Metal adapter (on macOS, run outside the restricted GPU sandbox).
This is renderer execution evidence; a Cardinal comparison needs its matching
camera, sample list, logical size and framebuffer readback separately.
"""
from pathlib import Path
import argparse
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
HARNESS = r'''#![allow(dead_code,unused_imports,nonstandard_style,unsafe_op_in_unsafe_fn)]
mod workstation {pub mod sample_galaxy {#[repr(C)] #[derive(Clone,Copy,Debug,PartialEq)] pub struct Particle {pub position:[f32;3],pub color:[f32;3],pub style:[f32;4],pub detail:[f32;4]}}}
mod render {
use std::{ptr,ffi::c_void,sync::Mutex,time::{Instant,Duration}};
mod wgpu {include!("@BINDINGS@");} use wgpu::*;
static ERRORS:Mutex<Vec<String>>=Mutex::new(Vec::new());
fn view(s:&str)->WGPUStringView {WGPUStringView{data:s.as_ptr().cast(),length:s.len()}}
fn check_errors()->Result<(),String>{let mut e=ERRORS.lock().unwrap();if e.is_empty(){Ok(())}else{Err(std::mem::take(&mut *e).join("; "))}}
unsafe extern "C" fn error(_: *const WGPUDevice,_:WGPUErrorType,m:WGPUStringView,_:*mut c_void,_:*mut c_void){ERRORS.lock().unwrap().push(String::from_utf8_lossy(std::slice::from_raw_parts(m.data.cast(),m.length)).into_owned());}
#[derive(Default)]struct Wait{done:bool,handle:*mut c_void,status:u32}
unsafe extern "C" fn adapter(s:WGPURequestAdapterStatus,h:WGPUAdapter,m:WGPUStringView,p:*mut c_void,_:*mut c_void){if h.is_null(){eprintln!("{}",String::from_utf8_lossy(std::slice::from_raw_parts(m.data.cast(),m.length)));}let w=&mut *p.cast::<Wait>();w.done=true;w.handle=h.cast();w.status=s;}
unsafe extern "C" fn device(s:WGPURequestDeviceStatus,h:WGPUDevice,_:WGPUStringView,p:*mut c_void,_:*mut c_void){let w=&mut *p.cast::<Wait>();w.done=true;w.handle=h.cast();w.status=s;}
unsafe extern "C" fn mapped(s:WGPUMapAsyncStatus,_:WGPUStringView,p:*mut c_void,_:*mut c_void){let w=&mut *p.cast::<Wait>();w.done=true;w.status=s;}
unsafe fn wait(a:&Api,i:WGPUInstance,d:WGPUDevice,w:&mut Wait){let deadline=Instant::now()+Duration::from_secs(15);while !w.done{if !d.is_null(){(a.wgpuDevicePoll)(d,0,ptr::null());}(a.wgpuInstanceProcessEvents)(i);assert!(Instant::now()<deadline,"callback timeout");std::thread::sleep(Duration::from_millis(1));}}
#[path="@RENDERER@"] mod galaxy;
pub unsafe fn run()->Result<(),String>{
let a=Box::leak(Box::new(Api::new("/opt/homebrew/lib/libwgpu_native.dylib").map_err(|e|e.to_string())?));
let i=(a.wgpuCreateInstance)(ptr::null());let mut w=Wait::default();
(a.wgpuInstanceRequestAdapter)(i,&WGPURequestAdapterOptions{featureLevel:WGPUFeatureLevel_Core,backendType:WGPUBackendType_Metal,..Default::default()},WGPURequestAdapterCallbackInfo{mode:WGPUCallbackMode_AllowProcessEvents,callback:Some(adapter),userdata1:(&mut w as *mut Wait).cast(),..Default::default()});wait(a,i,ptr::null_mut(),&mut w);let ad:WGPUAdapter=w.handle.cast();if ad.is_null(){return Err("no Metal adapter".into());}
let mut w=Wait::default();(a.wgpuAdapterRequestDevice)(ad,&WGPUDeviceDescriptor{uncapturedErrorCallbackInfo:WGPUUncapturedErrorCallbackInfo{callback:Some(error),..Default::default()},..Default::default()},WGPURequestDeviceCallbackInfo{mode:WGPUCallbackMode_AllowProcessEvents,callback:Some(device),userdata1:(&mut w as *mut Wait).cast(),..Default::default()});wait(a,i,ptr::null_mut(),&mut w);let d:WGPUDevice=w.handle.cast();if d.is_null(){return Err("no device".into());}let q=(a.wgpuDeviceGetQueue)(d);
let mut renderer=galaxy::Renderer::new(a,d,WGPUTextureFormat_RGBA8Unorm)?;
let bytes=include_bytes!("@AMBIENT@");let ambient:Vec<_>=bytes.chunks_exact(56).map(|p|{let mut f=[0.;14];for(n,b)in p.chunks_exact(4).enumerate(){f[n]=f32::from_le_bytes(b.try_into().unwrap());}crate::workstation::sample_galaxy::Particle{position:f[0..3].try_into().unwrap(),color:f[3..6].try_into().unwrap(),style:f[6..10].try_into().unwrap(),detail:f[10..14].try_into().unwrap()}}).collect();
let frame=galaxy::RenderFrame{size:[512.,320.],camera:[-0.15,0.68,11.5],rotation:0.,time:0.,offset:[0.;2],old_light:[1.01499999,0.99999994,0.974999964],young_light:[0.797292352,1.0173378,1.59989583],ambient:&ambient,samples:&[]};
let encoder=(a.wgpuDeviceCreateCommandEncoder)(d,ptr::null());renderer.prepare(q,encoder,&frame)?;
let extent=WGPUExtent3D{width:512,height:320,depthOrArrayLayers:1};
let tex=(a.wgpuDeviceCreateTexture)(d,&WGPUTextureDescriptor{size:extent,dimension:WGPUTextureDimension_2D,format:WGPUTextureFormat_RGBA8Unorm,mipLevelCount:1,sampleCount:1,usage:WGPUTextureUsage_RenderAttachment|WGPUTextureUsage_CopySrc,..Default::default()});let tv=(a.wgpuTextureCreateView)(tex,ptr::null());
let depth=(a.wgpuDeviceCreateTexture)(d,&WGPUTextureDescriptor{size:extent,dimension:WGPUTextureDimension_2D,format:WGPUTextureFormat_Depth32Float,mipLevelCount:1,sampleCount:1,usage:WGPUTextureUsage_RenderAttachment,..Default::default()});let dv=(a.wgpuTextureCreateView)(depth,ptr::null());
let color=WGPURenderPassColorAttachment{view:tv,depthSlice:u32::MAX,loadOp:WGPULoadOp_Clear,storeOp:WGPUStoreOp_Store,clearValue:WGPUColor{r:0.,g:0.,b:0.,a:1.},..Default::default()};let depth=WGPURenderPassDepthStencilAttachment{view:dv,depthLoadOp:WGPULoadOp_Clear,depthStoreOp:WGPUStoreOp_Store,depthClearValue:1.,..Default::default()};
let pass=(a.wgpuCommandEncoderBeginRenderPass)(encoder,&WGPURenderPassDescriptor{colorAttachmentCount:1,colorAttachments:&color,depthStencilAttachment:&depth,..Default::default()});renderer.draw_clipped(pass,[512,320],[0.,0.,512.,320.]);(a.wgpuRenderPassEncoderEnd)(pass);(a.wgpuRenderPassEncoderRelease)(pass);
let size=512*320*4;let read=(a.wgpuDeviceCreateBuffer)(d,&WGPUBufferDescriptor{size:size as u64,usage:WGPUBufferUsage_CopyDst|WGPUBufferUsage_MapRead,..Default::default()});
(a.wgpuCommandEncoderCopyTextureToBuffer)(encoder,&WGPUTexelCopyTextureInfo{texture:tex,aspect:WGPUTextureAspect_All,..Default::default()},&WGPUTexelCopyBufferInfo{buffer:read,layout:WGPUTexelCopyBufferLayout{bytesPerRow:2048,rowsPerImage:320,..Default::default()}},&extent);
let command=(a.wgpuCommandEncoderFinish)(encoder,ptr::null());(a.wgpuQueueSubmit)(q,1,&command);let mut w=Wait::default();(a.wgpuBufferMapAsync)(read,WGPUMapMode_Read,0,size,WGPUBufferMapCallbackInfo{mode:WGPUCallbackMode_AllowProcessEvents,callback:Some(mapped),userdata1:(&mut w as *mut Wait).cast(),..Default::default()});wait(a,i,d,&mut w);check_errors()?;
let mapped=(a.wgpuBufferGetConstMappedRange)(read,0,size);if mapped.is_null(){return Err("no pixels".into());}let pixels=std::slice::from_raw_parts(mapped.cast::<u8>(),size);let center=(320/2*512+512/2)*4;println!("Sample Galaxy GPU readback center={:?}, nonzero RGB pixels={}",&pixels[center..center+4],pixels.chunks_exact(4).filter(|p|p[0]>5||p[1]>5||p[2]>5).count());assert!(pixels[center..center+3].iter().any(|p|*p>40));let mut ppm=b"P6\n512 320\n255\n".to_vec();for p in pixels.chunks_exact(4){ppm.extend_from_slice(&p[..3]);}std::fs::create_dir_all("@OUTPUT@").unwrap();std::fs::write("@OUTPUT@/renderer.ppm",ppm).unwrap();(a.wgpuBufferUnmap)(read);drop(renderer);Ok(())
}
}
fn main(){unsafe{if let Err(e)=render::run(){eprintln!("{e}");std::process::exit(1);}}}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=ROOT/'output/checks/sample-galaxy-port')
    args = parser.parse_args()
    bindings = sorted((ROOT/'target/debug/build').glob('wormwood-*/out/wgpu.rs'), key=lambda p:p.stat().st_mtime)
    if not bindings:
        parser.error('Build Wormwood once to generate native bindings')
    deps=ROOT/'target/debug/deps'
    loading=sorted(deps.glob('liblibloading-*.rlib'),key=lambda p:p.stat().st_mtime)
    if not loading:
        parser.error('Build Wormwood once to compile libloading')
    source=HARNESS
    for key,value in {'BINDINGS':bindings[-1],'RENDERER':ROOT/'Render/SampleGalaxy.rs',
                      'AMBIENT':ROOT/'Procedures/Assets/SampleGalaxy/ambient.bin',
                      'OUTPUT':args.output.resolve()}.items():
        # Rust file string literals; inputs are local paths, never shell commands.
        escaped=str(value).replace('\\','\\\\').replace('"','\\"')
        source=source.replace('@'+key+'@',escaped)
    with tempfile.TemporaryDirectory(prefix='sample-galaxy-check-') as temporary:
        directory=Path(temporary)
        harness=directory/'check.rs';harness.write_text(source)
        subprocess.run(['rustc','--edition=2024',str(harness),'--extern',f'libloading={loading[-1]}',
                        '-L',f'dependency={deps}','-o',str(directory/'check')],check=True)
        result=subprocess.run([str(directory/'check')],timeout=50)
        raise SystemExit(result.returncode)

if __name__=='__main__':
    main()
