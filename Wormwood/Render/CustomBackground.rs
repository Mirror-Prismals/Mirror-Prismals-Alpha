//! Independent unlit fullscreen shader; gem artwork never recompiles for backgrounds.
use super::*;
#[path="BackgroundField.rs"]mod field;
pub(super) struct Background {
 api:&'static Api,device:WGPUDevice,format:WGPUTextureFormat,
 shader:WGPUShaderModule,layout:WGPUBindGroupLayout,pipeline_layout:WGPUPipelineLayout,
 pipeline:WGPURenderPipeline,buffer:WGPUBuffer,group:WGPUBindGroup,
 audio:WGPUBuffer,field_buffer:WGPUBuffer,video:WGPUBuffer,field:field::Field,video_enabled:bool,
 parameters:[f32;3],revision:u64,vr:bool,active:bool,size:[f32;2],levels:[f32;2],started:std::time::Instant,
}
impl Background {
 pub unsafe fn new(api:&'static Api,device:WGPUDevice,format:WGPUTextureFormat)->Self{
  let entry=WGPUBindGroupLayoutEntry{binding:0,visibility:WGPUShaderStage_Fragment|WGPUShaderStage_Vertex,buffer:WGPUBufferBindingLayout{type_:WGPUBufferBindingType_Uniform,minBindingSize:112,..Default::default()},..Default::default()};
  let mut entries=vec![entry];for (binding,size)in [(1,2048*16),(2,40000*16),(3,512*288*4)]{entries.push(WGPUBindGroupLayoutEntry{binding,visibility:WGPUShaderStage_Fragment,buffer:WGPUBufferBindingLayout{type_:WGPUBufferBindingType_ReadOnlyStorage,minBindingSize:size,..Default::default()},..Default::default()});}
  let layout=(api.wgpuDeviceCreateBindGroupLayout)(device,&WGPUBindGroupLayoutDescriptor{entryCount:entries.len(),entries:entries.as_ptr(),..Default::default()});
  let pipeline_layout=(api.wgpuDeviceCreatePipelineLayout)(device,&WGPUPipelineLayoutDescriptor{bindGroupLayoutCount:1,bindGroupLayouts:&layout,..Default::default()});
  let buffer=(api.wgpuDeviceCreateBuffer)(device,&WGPUBufferDescriptor{size:112,usage:WGPUBufferUsage_Uniform|WGPUBufferUsage_CopyDst,..Default::default()});
  let binding=WGPUBindGroupEntry{binding:0,buffer,size:112,..Default::default()};
  let buffers:Vec<_>=[2048*16,40000*16,512*288*4].into_iter().map(|size|(api.wgpuDeviceCreateBuffer)(device,&WGPUBufferDescriptor{size,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()})).collect();
  let mut bindings=vec![binding];for(i,&buffer)in buffers.iter().enumerate(){bindings.push(WGPUBindGroupEntry{binding:i as u32+1,buffer,size:[2048*16,40000*16,512*288*4][i],..Default::default()});}
  let group=(api.wgpuDeviceCreateBindGroup)(device,&WGPUBindGroupDescriptor{layout,entryCount:bindings.len(),entries:bindings.as_ptr(),..Default::default()});
  Self{audio:buffers[0],field_buffer:buffers[1],video:buffers[2],field:field::Field::new(),video_enabled:false,api,device,format,shader:ptr::null_mut(),layout,pipeline_layout,pipeline:ptr::null_mut(),buffer,group,parameters:[1.,0.,0.],revision:0,vr:false,active:false,size:[1280.,720.],levels:[0.;2],started:std::time::Instant::now()}
 }
 pub unsafe fn update(&mut self,queue:WGPUQueue,size:[f32;2],levels:[f32;2],revision:u64,source:Option<String>,parameters:[f32;3]){
  self.parameters=parameters;
  self.size=size;self.levels=levels;
  if revision!=self.revision{
   self.revision=revision;
   if let Some(code)=source{
    self.vr=code.starts_with("// Mirror VR mesh");
    match self.compile(&crate::workstation::background::shader(&code)){
     Ok(())=>{self.field.reset(&code);self.video_enabled=code.contains("video_at(");self.active=true;self.started=std::time::Instant::now();},
     Err(e)=>crate::workstation::background::report(e),
    }
   }else{self.active=false;}
  }
  self.tick(queue);
 }
 unsafe fn compile(&mut self,source:&str)->Result<(),String>{
  let api=self.api;let code=WGPUShaderSourceWGSL{chain:WGPUChainedStruct{next:ptr::null(),sType:WGPUSType_ShaderSourceWGSL},code:view(source)};
  let shader=(api.wgpuDeviceCreateShaderModule)(self.device,&WGPUShaderModuleDescriptor{nextInChain:&code.chain,label:view("Custom background"),..Default::default()});
  let target=WGPUColorTargetState{format:self.format,writeMask:WGPUColorWriteMask_All,..Default::default()};
  let fragment=WGPUFragmentState{module:shader,entryPoint:view("background_fragment"),targetCount:1,targets:&target,..Default::default()};
  let depth=WGPUDepthStencilState{format:WGPUTextureFormat_Depth32Float,depthWriteEnabled:if self.vr{WGPUOptionalBool_True}else{WGPUOptionalBool_False},depthCompare:if self.vr{WGPUCompareFunction_LessEqual}else{WGPUCompareFunction_Always},..Default::default()};
  let pipeline=(api.wgpuDeviceCreateRenderPipeline)(self.device,&WGPURenderPipelineDescriptor{label:view("Unlit custom background"),layout:self.pipeline_layout,vertex:WGPUVertexState{module:shader,entryPoint:view("background_vertex"),..Default::default()},fragment:&fragment,depthStencil:&depth,primitive:WGPUPrimitiveState{topology:WGPUPrimitiveTopology_TriangleList,frontFace:WGPUFrontFace_CCW,cullMode:WGPUCullMode_None,..Default::default()},multisample:WGPUMultisampleState{count:1,mask:u32::MAX,..Default::default()},..Default::default()});
  if pipeline.is_null(){(api.wgpuShaderModuleRelease)(shader);return Err("Background pipeline could not be compiled; previous background retained".into());}
  if let Err(e)=check_errors(){(api.wgpuRenderPipelineRelease)(pipeline);(api.wgpuShaderModuleRelease)(shader);return Err(e);}
  if !self.pipeline.is_null(){(api.wgpuRenderPipelineRelease)(self.pipeline);(api.wgpuShaderModuleRelease)(self.shader);}
  self.pipeline=pipeline;self.shader=shader;Ok(())
 }
 pub fn set_parameters(&mut self,parameters:[f32;3]){self.parameters=parameters;}
 pub fn active(&self)->bool{self.active&&!self.pipeline.is_null()}
 pub unsafe fn tick(&mut self,queue:WGPUQueue){
 if !self.active{return;}let audio=crate::workstation::background::audio_snapshot();let energy=audio.iter().map(|a|(a[0]*a[0]+a[1]*a[1])*0.5).sum::<f32>()/audio.len()as f32;self.levels=[energy.sqrt();2];let pixels=self.field.update(&audio,self.started.elapsed().as_secs_f32());
 (self.api.wgpuQueueWriteBuffer)(queue,self.audio,0,audio.as_ptr().cast(),audio.len()*16);(self.api.wgpuQueueWriteBuffer)(queue,self.field_buffer,0,pixels.as_ptr().cast(),pixels.len()*16);if self.video_enabled{let video=crate::workstation::background::video_snapshot();(self.api.wgpuQueueWriteBuffer)(queue,self.video,0,video.as_ptr().cast(),video.len()*4);}
 let parameters=self.parameters;let mut data=[self.size[0].max(1.),self.size[1].max(1.),self.started.elapsed().as_secs_f32(),0.,self.levels[0],self.levels[1],0.,0.,parameters[0],parameters[1],parameters[2],0.].to_vec();for axis in crate::workstation::background::vr_camera(){data.extend(axis);}(self.api.wgpuQueueWriteBuffer)(queue,self.buffer,0,data.as_ptr().cast(),112);}
 pub unsafe fn draw(&self,pass:WGPURenderPassEncoder){(self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.pipeline);(self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());(self.api.wgpuRenderPassEncoderDraw)(pass,if self.vr{3+96*96*6+48*16*8*6}else{3},1,0,0);}
}
impl Drop for Background{fn drop(&mut self){unsafe{let a=self.api;if !self.pipeline.is_null(){(a.wgpuRenderPipelineRelease)(self.pipeline);}if !self.shader.is_null(){(a.wgpuShaderModuleRelease)(self.shader);}(a.wgpuBindGroupRelease)(self.group);for b in [self.buffer,self.audio,self.field_buffer,self.video]{(a.wgpuBufferRelease)(b);}(a.wgpuPipelineLayoutRelease)(self.pipeline_layout);(a.wgpuBindGroupLayoutRelease)(self.layout);}}}
