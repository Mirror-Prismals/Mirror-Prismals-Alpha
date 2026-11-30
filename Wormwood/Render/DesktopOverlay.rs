//! WebGPU adapter for the shared desktop display geometry. No UI logic here.
use super::*;
#[path="OverlayGeometry.rs"] mod geometry;
pub(super) use geometry::has_drag_label;
const CAPACITY:usize=65536;
pub(super) struct Overlay{
 api:&'static Api, atlas:geometry::Atlas, texture:WGPUTexture, view:WGPUTextureView,
 sampler:WGPUSampler, buffer:WGPUBuffer, shader:WGPUShaderModule,
 layout:WGPUBindGroupLayout, pipeline_layout:WGPUPipelineLayout, group:WGPUBindGroup,
 pipeline:WGPURenderPipeline,count:u32,
}
impl Overlay {
 pub unsafe fn new(c:&Client,root:&Path)->Result<Self,String>{
  let a=c.api;let atlas=geometry::Atlas::load(root)?;
  let mut p=Self{api:a,atlas,texture:ptr::null_mut(),view:ptr::null_mut(),sampler:ptr::null_mut(),buffer:ptr::null_mut(),shader:ptr::null_mut(),layout:ptr::null_mut(),pipeline_layout:ptr::null_mut(),group:ptr::null_mut(),pipeline:ptr::null_mut(),count:0};
  p.texture=(a.wgpuDeviceCreateTexture)(c.device,&WGPUTextureDescriptor{usage:WGPUTextureUsage_TextureBinding|WGPUTextureUsage_CopyDst,dimension:WGPUTextureDimension_2D,size:WGPUExtent3D{width:p.atlas.width,height:p.atlas.height,depthOrArrayLayers:1},format:WGPUTextureFormat_RGBA8Unorm,mipLevelCount:1,sampleCount:1,..Default::default()});
  if p.texture.is_null(){return Err("desktop overlay atlas texture failed".into());}
  (a.wgpuQueueWriteTexture)(c.queue,&WGPUTexelCopyTextureInfo{texture:p.texture,aspect:WGPUTextureAspect_All,..Default::default()},p.atlas.pixels.as_ptr().cast(),p.atlas.pixels.len(),&WGPUTexelCopyBufferLayout{bytesPerRow:p.atlas.width*4,rowsPerImage:p.atlas.height,..Default::default()},&WGPUExtent3D{width:p.atlas.width,height:p.atlas.height,depthOrArrayLayers:1});
  p.view=(a.wgpuTextureCreateView)(p.texture,ptr::null());
  p.sampler=(a.wgpuDeviceCreateSampler)(c.device,&WGPUSamplerDescriptor{addressModeU:WGPUAddressMode_ClampToEdge,addressModeV:WGPUAddressMode_ClampToEdge,addressModeW:WGPUAddressMode_ClampToEdge,magFilter:WGPUFilterMode_Linear,minFilter:WGPUFilterMode_Linear,mipmapFilter:WGPUMipmapFilterMode_Nearest,lodMaxClamp:1.,maxAnisotropy:1,..Default::default()});
  p.buffer=(a.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{size:(CAPACITY*32)as u64,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
  let layouts=[
   WGPUBindGroupLayoutEntry{binding:0,visibility:WGPUShaderStage_Vertex,buffer:WGPUBufferBindingLayout{type_:WGPUBufferBindingType_ReadOnlyStorage,..Default::default()},..Default::default()},
   WGPUBindGroupLayoutEntry{binding:1,visibility:WGPUShaderStage_Fragment,texture:WGPUTextureBindingLayout{sampleType:WGPUTextureSampleType_Float,viewDimension:WGPUTextureViewDimension_2D,..Default::default()},..Default::default()},
   WGPUBindGroupLayoutEntry{binding:2,visibility:WGPUShaderStage_Fragment,sampler:WGPUSamplerBindingLayout{type_:WGPUSamplerBindingType_Filtering,..Default::default()},..Default::default()}];
  p.layout=(a.wgpuDeviceCreateBindGroupLayout)(c.device,&WGPUBindGroupLayoutDescriptor{entryCount:3,entries:layouts.as_ptr(),..Default::default()});
  p.pipeline_layout=(a.wgpuDeviceCreatePipelineLayout)(c.device,&WGPUPipelineLayoutDescriptor{bindGroupLayoutCount:1,bindGroupLayouts:&p.layout,..Default::default()});
  let entries=[WGPUBindGroupEntry{binding:0,buffer:p.buffer,size:(CAPACITY*32)as u64,..Default::default()},WGPUBindGroupEntry{binding:1,textureView:p.view,..Default::default()},WGPUBindGroupEntry{binding:2,sampler:p.sampler,..Default::default()}];
  p.group=(a.wgpuDeviceCreateBindGroup)(c.device,&WGPUBindGroupDescriptor{layout:p.layout,entryCount:3,entries:entries.as_ptr(),..Default::default()});
  let source=include_str!("DesktopOverlay.wgsl");let wgsl=WGPUShaderSourceWGSL{chain:WGPUChainedStruct{next:ptr::null(),sType:WGPUSType_ShaderSourceWGSL},code:view(source)};
  p.shader=(a.wgpuDeviceCreateShaderModule)(c.device,&WGPUShaderModuleDescriptor{nextInChain:&wgsl.chain,..Default::default()});
  let blend=WGPUBlendState{color:WGPUBlendComponent{operation:WGPUBlendOperation_Add,srcFactor:WGPUBlendFactor_One,dstFactor:WGPUBlendFactor_OneMinusSrcAlpha},alpha:WGPUBlendComponent{operation:WGPUBlendOperation_Add,srcFactor:WGPUBlendFactor_One,dstFactor:WGPUBlendFactor_OneMinusSrcAlpha}};
  let target=WGPUColorTargetState{format:c.format,blend:&blend,writeMask:WGPUColorWriteMask_All,..Default::default()};
  let fragment=WGPUFragmentState{module:p.shader,entryPoint:view("fs"),targetCount:1,targets:&target,..Default::default()};
  p.pipeline=(a.wgpuDeviceCreateRenderPipeline)(c.device,&WGPURenderPipelineDescriptor{layout:p.pipeline_layout,vertex:WGPUVertexState{module:p.shader,entryPoint:view("vs"),..Default::default()},fragment:&fragment,primitive:WGPUPrimitiveState{topology:WGPUPrimitiveTopology_TriangleList,frontFace:WGPUFrontFace_CCW,cullMode:WGPUCullMode_None,..Default::default()},multisample:WGPUMultisampleState{count:1,mask:u32::MAX,..Default::default()},..Default::default()});
  if p.view.is_null()||p.sampler.is_null()||p.buffer.is_null()||p.group.is_null()||p.pipeline.is_null(){return Err("desktop overlay GPU resources failed".into());}
  check_errors()?;Ok(p)
 }
 pub unsafe fn update(&mut self,queue:WGPUQueue,size:[f64;2],menu:Option<&crate::pause_menu::Frame>,pointer:Option<crate::platform_pointer::EdgePointer>,workstation:&Value,drag:&Value)->Result<(),String>{
  let geometry=geometry::build_workstation(&self.atlas,size,menu,pointer,workstation,drag);if geometry.vertices.len()>CAPACITY{return Err("desktop overlay vertex limit".into());}
  self.count=geometry.vertices.len()as u32;
  if self.count>0{(self.api.wgpuQueueWriteBuffer)(queue,self.buffer,0,geometry.vertices.as_ptr().cast(),geometry.vertices.len()*32);}
  Ok(())
 }
 pub unsafe fn draw(&self,encoder:WGPUCommandEncoder,target:WGPUTextureView)->Result<(),String>{
  if self.count==0{return Ok(());}
  let a=self.api;let color=WGPURenderPassColorAttachment{view:target,depthSlice:u32::MAX,loadOp:WGPULoadOp_Load,storeOp:WGPUStoreOp_Store,..Default::default()};
  let pass=(a.wgpuCommandEncoderBeginRenderPass)(encoder,&WGPURenderPassDescriptor{colorAttachmentCount:1,colorAttachments:&color,..Default::default()});
  if pass.is_null(){return Err("desktop overlay pass failed".into());}
  (a.wgpuRenderPassEncoderSetPipeline)(pass,self.pipeline);(a.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());(a.wgpuRenderPassEncoderDraw)(pass,self.count,1,0,0);(a.wgpuRenderPassEncoderEnd)(pass);(a.wgpuRenderPassEncoderRelease)(pass);Ok(())
 }
}
impl Drop for Overlay{fn drop(&mut self){unsafe{let a=self.api;
 if !self.pipeline.is_null(){(a.wgpuRenderPipelineRelease)(self.pipeline);}if !self.group.is_null(){(a.wgpuBindGroupRelease)(self.group);}if !self.pipeline_layout.is_null(){(a.wgpuPipelineLayoutRelease)(self.pipeline_layout);}if !self.layout.is_null(){(a.wgpuBindGroupLayoutRelease)(self.layout);}if !self.shader.is_null(){(a.wgpuShaderModuleRelease)(self.shader);}if !self.buffer.is_null(){(a.wgpuBufferRelease)(self.buffer);}if !self.sampler.is_null(){(a.wgpuSamplerRelease)(self.sampler);}if !self.view.is_null(){(a.wgpuTextureViewRelease)(self.view);}if !self.texture.is_null(){(a.wgpuTextureRelease)(self.texture);}
}}}
#[cfg(test)] mod tests {
 #[test] fn desktop_overlay_shader_validates(){
  let m=naga::front::wgsl::parse_str(include_str!("DesktopOverlay.wgsl")).unwrap();
  naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::empty()).validate(&m).unwrap();
 }
}
